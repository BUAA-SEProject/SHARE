//! One registered OpenAlex source per worker. Scheduling and committing a
//! cursor belong to the task transaction, never to this HTTP adapter.
use crate::envelope::SourceRecord;
pub use crate::transport::FetchError;
use crate::transport::{self, MAX_PAGE_BYTES, Pacer};
use chrono::NaiveDate;
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Map, Value};
use share_core::AppState;
use share_domain::{AchievementType, DataScope};

const HOST: &str = "api.openalex.org";
const ENDPOINT: &str = "https://api.openalex.org/works";
const PAGE_SIZE: usize = 100;

/// DI07: a source without updated-date access is scheduled by year instead.
/// Never silently replace a failed cursor with an unfiltered request.
#[derive(Clone, Copy)]
pub enum Window {
    UpdatedSince(NaiveDate),
    PublicationYear(u16),
}

pub struct Page {
    pub records: Vec<SourceRecord>,
    pub next_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorksResponse {
    meta: Map<String, Value>,
    results: Vec<Map<String, Value>>,
    #[serde(default, rename = "group_by")]
    _group_by: Vec<Value>,
}

fn page_url(window: Window, cursor: Option<&str>) -> Result<Url, FetchError> {
    let filter = match window {
        Window::UpdatedSince(date) => format!("from_updated_date:{date}"),
        Window::PublicationYear(year @ 1000..=9999) => format!("publication_year:{year}"),
        _ => return Err(FetchError::InvalidWindow),
    };
    let selected = concat!(
        "id,title,type,doi,publication_year,publication_date,authorships,",
        "keywords,topics,primary_location,open_access,updated_date"
    );
    let mut url = Url::parse(ENDPOINT).expect("fixed OpenAlex endpoint");
    url.query_pairs_mut()
        .append_pair("per_page", &PAGE_SIZE.to_string())
        .append_pair("filter", &filter)
        .append_pair("cursor", cursor.unwrap_or("*"))
        .append_pair("select", selected);
    Ok(url)
}

fn work_record(fields: Map<String, Value>) -> Result<SourceRecord, FetchError> {
    let id = fields
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| {
            id.strip_prefix("https://openalex.org/W").is_some_and(|n| {
                !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && id.len() <= 320
            })
        })
        .ok_or(FetchError::InvalidResponse)?;
    // An explicitly untitled work can be quarantined by C02. A missing
    // selected field or incompatible type indicates a broken API response.
    let title = match fields.get("title") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => String::new(),
        _ => return Err(FetchError::InvalidResponse),
    };
    if !fields.get("type").is_some_and(Value::is_string)
        || !matches!(
            fields.get("authorships"),
            Some(Value::Array(_) | Value::Null)
        )
    {
        return Err(FetchError::InvalidResponse);
    }
    Ok(SourceRecord {
        source: "openalex".into(),
        source_record_id: id.into(),
        source_url: Some(id.into()),
        kind: AchievementType::Paper,
        title,
        data_scope: DataScope::Real,
        source_fields: fields,
        fields: Map::new(),
    })
}

pub fn parse_page(bytes: &[u8], current_cursor: &str) -> Result<Page, FetchError> {
    if bytes.len() > MAX_PAGE_BYTES {
        return Err(FetchError::InvalidResponse);
    }
    let response: WorksResponse =
        serde_json::from_slice(bytes).map_err(|_| FetchError::InvalidResponse)?;
    if response.results.len() > PAGE_SIZE || !response._group_by.is_empty() {
        return Err(FetchError::InvalidResponse);
    }
    let next_cursor = match response.meta.get("next_cursor") {
        Some(Value::Null) => None,
        Some(Value::String(s))
            if !s.trim().is_empty()
                && s != "*"
                && s != current_cursor
                && !response.results.is_empty() =>
        {
            Some(s.clone())
        }
        _ => return Err(FetchError::InvalidResponse),
    };
    let records = response
        .results
        .into_iter()
        .map(work_record)
        .collect::<Result<_, _>>()?;
    Ok(Page {
        records,
        next_cursor,
    })
}

impl Pacer {
    async fn read(
        &mut self,
        window: Window,
        cursor: Option<&str>,
        send: &mut impl AsyncFnMut(Url) -> Result<Vec<u8>, FetchError>,
    ) -> Result<Page, FetchError> {
        let bytes = self.request(page_url(window, cursor)?, send).await?;
        parse_page(&bytes, cursor.unwrap_or("*"))
    }
}

async fn check_two_pages(
    clock: &mut Pacer,
    window: Window,
    send: &mut impl AsyncFnMut(Url) -> Result<Vec<u8>, FetchError>,
) -> Result<(), FetchError> {
    let first = clock.read(window, None, send).await?;
    let cursor = first.next_cursor.ok_or(FetchError::PagingUnverified)?;
    let second = clock.read(window, Some(&cursor), send).await?;
    if !second.records.iter().any(|r| {
        first
            .records
            .iter()
            .all(|a| a.source_record_id != r.source_record_id)
    }) {
        return Err(FetchError::PagingUnverified);
    }
    Ok(())
}

fn registered(hosts: &[String], entrypoints: &[String]) -> bool {
    hosts.iter().any(|h| h.eq_ignore_ascii_case(HOST)) && entrypoints.iter().any(|e| e == ENDPOINT)
}

/// Credentials are borrowed from AppState only by the live transport. The
/// worker persists just the opaque next cursor, never the request URL.
pub struct OpenAlex<'a> {
    key: &'a str,
    pub(crate) clock: Pacer,
}

impl<'a> OpenAlex<'a> {
    pub fn new(
        state: &'a AppState,
        allowed_hosts: &[String],
        entrypoints: &[String],
    ) -> Result<Self, FetchError> {
        if !registered(allowed_hosts, entrypoints) {
            return Err(FetchError::Unregistered);
        }
        let key = state
            .config
            .openalex_api_key
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or(FetchError::Unconfigured)?;
        Ok(Self {
            key,
            clock: Pacer::default(),
        })
    }

    /// Registration probe only. This never changes source status or progress.
    pub async fn verify_paging(&mut self, window: Window) -> Result<(), FetchError> {
        let key = self.key;
        check_two_pages(&mut self.clock, window, &mut async |url| {
            fetch(url, key).await
        })
        .await
    }

    /// Fetch one page for a task whose source has already been enabled.
    pub async fn read_page(
        &mut self,
        window: Window,
        cursor: Option<&str>,
    ) -> Result<Page, FetchError> {
        let key = self.key;
        self.clock
            .read(window, cursor, &mut async |url| fetch(url, key).await)
            .await
    }
}

async fn fetch(mut url: Url, key: &str) -> Result<Vec<u8>, FetchError> {
    url.query_pairs_mut().append_pair("api_key", key);
    transport::fetch(HOST, url).await
}

#[cfg(test)]
#[path = "openalex_tests.rs"]
mod tests;
