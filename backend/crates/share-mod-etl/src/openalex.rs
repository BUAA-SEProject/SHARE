//! One registered OpenAlex source per worker. Scheduling and committing a
//! cursor belong to the task transaction, never to this HTTP adapter.
use crate::envelope::SourceRecord;
pub use crate::transport::FetchError;
use crate::transport::{self, MAX_PAGE_BYTES, Pacer};
use chrono::NaiveDate;
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Map, Value, json};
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
    pub total_count: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenAlexResponse {
    meta: Map<String, Value>,
    results: Vec<Map<String, Value>>,
    #[serde(default, rename = "group_by")]
    _group_by: Vec<Value>,
}

pub(crate) fn window_filter(window: Window) -> Result<String, FetchError> {
    Ok(match window {
        Window::UpdatedSince(date) => format!("from_updated_date:{date}"),
        Window::PublicationYear(year @ 1000..=9999) => format!("publication_year:{year}"),
        _ => return Err(FetchError::InvalidWindow),
    })
}

fn page_url(window: Window, cursor: Option<&str>) -> Result<Url, FetchError> {
    let filter = window_filter(window)?;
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

fn work_record(mut fields: Map<String, Value>) -> Result<SourceRecord, FetchError> {
    normalize_topics(&mut fields);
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
    parse_results(bytes, current_cursor, PAGE_SIZE, work_record)
}

pub(crate) fn parse_results(
    bytes: &[u8],
    current_cursor: &str,
    page_size: usize,
    record: fn(Map<String, Value>) -> Result<SourceRecord, FetchError>,
) -> Result<Page, FetchError> {
    if bytes.len() > MAX_PAGE_BYTES {
        return Err(FetchError::InvalidResponse);
    }
    let response: OpenAlexResponse =
        serde_json::from_slice(bytes).map_err(|_| FetchError::InvalidResponse)?;
    if response.results.len() > page_size || !response._group_by.is_empty() {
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
        .map(record)
        .collect::<Result<_, _>>()?;
    Ok(Page {
        records,
        next_cursor,
        total_count: response.meta.get("count").and_then(Value::as_u64),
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

    pub(crate) async fn count(&self, filter: &str, term: Option<&str>) -> Result<u64, FetchError> {
        count(ENDPOINT, filter, term, self.key).await
    }

    pub async fn read_query(
        &mut self,
        query: &WorksQuery,
        cursor: Option<&str>,
    ) -> Result<Page, FetchError> {
        self.read_sized(query, cursor, MAX_WORKS_PAGE_SIZE).await
    }

    pub(crate) async fn read_sized(
        &mut self,
        query: &WorksQuery,
        cursor: Option<&str>,
        size: usize,
    ) -> Result<Page, FetchError> {
        let key = self.key;
        let bytes = self
            .clock
            .request(query.page_url(cursor, size)?, &mut async |url| {
                fetch(url, key).await
            })
            .await?;
        parse_results(&bytes, cursor.unwrap_or("*"), size, work_record)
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

pub(crate) async fn fetch(mut url: Url, key: &str) -> Result<Vec<u8>, FetchError> {
    url.query_pairs_mut().append_pair("api_key", key);
    transport::fetch(HOST, url).await
}

pub(crate) async fn count(
    endpoint: &str,
    filter: &str,
    term: Option<&str>,
    key: &str,
) -> Result<u64, FetchError> {
    let mut url = query_url(endpoint, filter, term, 1, None);
    url.query_pairs_mut().append_pair("select", "id");
    let bytes = fetch(url, key).await?;
    let response: Value =
        serde_json::from_slice(&bytes).map_err(|_| FetchError::InvalidResponse)?;
    response["meta"]["count"]
        .as_u64()
        .ok_or(FetchError::InvalidResponse)
}

pub const MAX_WORKS_PAGE_SIZE: usize = 200;

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpactTier {
    #[default]
    All,
    #[serde(rename = "top_10_percent")]
    Top10Percent,
    #[serde(rename = "top_1_percent")]
    Top1Percent,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorksQuery {
    pub keyword: Option<String>,
    pub institution_ids: Vec<String>,
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    pub publication_year: Option<u16>,
    pub from_updated_date: Option<NaiveDate>,
    pub impact_tier: ImpactTier,
    pub work_types: Vec<String>,
    pub field_id: Option<String>,
    pub max_records: Option<usize>,
}

pub(crate) fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn valid_id(s: &str, prefix: char) -> bool {
    s.strip_prefix(prefix).is_some_and(digits)
}

pub(crate) fn year_filter(
    key: &str,
    from: Option<u16>,
    to: Option<u16>,
) -> Result<Option<String>, FetchError> {
    if [from, to]
        .into_iter()
        .flatten()
        .any(|v| !(1000..=9999).contains(&v))
    {
        return Err(FetchError::InvalidWindow);
    }
    Ok(Some(match (from, to) {
        (Some(a), Some(b)) if a > b => return Err(FetchError::InvalidWindow),
        (Some(a), Some(b)) if a == b => format!("{key}:{a}"),
        (Some(a), Some(b)) => format!("{key}:{a}-{b}"),
        (Some(a), None) => format!("{key}:>={a}"),
        (None, Some(b)) => format!("{key}:<={b}"),
        (None, None) => return Ok(None),
    }))
}

pub(crate) fn keyword(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

pub(crate) fn query_url(
    endpoint: &str,
    filter: &str,
    search: Option<&str>,
    size: usize,
    cursor: Option<&str>,
) -> Url {
    let mut url = Url::parse(endpoint).unwrap();
    url.query_pairs_mut()
        .append_pair("per_page", &size.to_string());
    if !filter.is_empty() {
        url.query_pairs_mut().append_pair("filter", filter);
    }
    if let Some(term) = search {
        url.query_pairs_mut().append_pair("search", term);
    }
    if let Some(token) = cursor {
        url.query_pairs_mut().append_pair("cursor", token);
    }
    url
}

impl WorksQuery {
    pub(crate) fn filter(&self) -> Result<String, FetchError> {
        if self
            .max_records
            .is_some_and(|n| !(1..=200_000).contains(&n))
            || self.institution_ids.iter().any(|s| !valid_id(s, 'I'))
            || self.work_types.iter().any(|s| {
                !matches!(
                    s.as_str(),
                    "article" | "conference-paper" | "preprint" | "review"
                )
            })
            || self.field_id.as_deref().is_some_and(|s| !digits(s))
            || (self.publication_year.is_some()
                && (self.from_updated_date.is_some()
                    || self.year_from.is_some()
                    || self.year_to.is_some()))
        {
            return Err(FetchError::InvalidWindow);
        }
        let mut filters = Vec::new();
        if !self.institution_ids.is_empty() {
            filters.push(format!(
                "authorships.institutions.id:{}",
                self.institution_ids.join("|")
            ));
        }
        filters.extend(year_filter(
            "publication_year",
            self.publication_year.or(self.year_from),
            self.publication_year.or(self.year_to),
        )?);
        if let Some(date) = self.from_updated_date {
            filters.push(format!("from_updated_date:{date}"));
        }
        match self.impact_tier {
            ImpactTier::All => (),
            ImpactTier::Top10Percent => {
                filters.push("citation_normalized_percentile.is_in_top_10_percent:true".into())
            }
            ImpactTier::Top1Percent => {
                filters.push("citation_normalized_percentile.is_in_top_1_percent:true".into())
            }
        }
        if !self.work_types.is_empty() {
            filters.push(format!("type:{}", self.work_types.join("|")));
        }
        if let Some(id) = &self.field_id {
            filters.push(format!("primary_topic.field.id:fields/{id}"));
        }
        if filters.is_empty() && keyword(&self.keyword).is_none() {
            return Err(FetchError::InvalidWindow);
        }
        Ok(filters.join(","))
    }

    pub fn url(&self, cursor: Option<&str>) -> Result<Url, FetchError> {
        self.page_url(cursor, MAX_WORKS_PAGE_SIZE)
    }

    pub(crate) fn page_url(&self, cursor: Option<&str>, size: usize) -> Result<Url, FetchError> {
        let mut url = query_url(
            ENDPOINT,
            &self.filter()?,
            keyword(&self.keyword),
            size,
            Some(cursor.unwrap_or("*")),
        );
        url.query_pairs_mut().append_pair(
            "select",
            concat!(
                "id,title,type,doi,publication_year,publication_date,authorships,",
                "keywords,primary_topic,topics,primary_location,open_access,updated_date"
            ),
        );
        Ok(url)
    }
}

pub(crate) fn field_entry(topic: &Value) -> Option<Value> {
    let field = &topic["field"];
    let code = field["id"]
        .as_str()?
        .strip_prefix("https://openalex.org/fields/")?;
    digits(code).then(|| {
        json!({"source_system":"openalex-field","source_version":"v1",
        "source_code":code,"display_name":field["display_name"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or(code)})
    })
}

fn normalize_topics(fields: &mut Map<String, Value>) {
    if let Some(topics) = fields.get_mut("topics").and_then(Value::as_array_mut)
        && !topics.is_empty()
    {
        let mut seen = std::collections::HashSet::new();
        topics.retain_mut(|topic| {
            let Some(entry) = field_entry(topic) else {
                return true;
            };
            *topic = entry;
            seen.insert(topic["source_code"].clone())
        });
    } else if let Some(entry) = fields.get("primary_topic").and_then(field_entry) {
        fields.insert("topics".into(), Value::Array(vec![entry]));
    }
}

#[cfg(test)]
#[path = "openalex_tests.rs"]
mod tests;

#[test]
fn structured_works_url_and_field_topics() {
    let query: WorksQuery = serde_json::from_value(json!({
        "institution_ids":["I1","I2"],"year_from":2022,"year_to":2026,
        "impact_tier":"top_10_percent","work_types":["review","article"],"field_id":"17"
    }))
    .unwrap();
    let url = query.url(None).unwrap();
    let params = url
        .query_pairs()
        .into_owned()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(
        params["filter"],
        "authorships.institutions.id:I1|I2,publication_year:2022-2026,citation_normalized_percentile.is_in_top_10_percent:true,type:review|article,primary_topic.field.id:fields/17"
    );
    assert_eq!(params["per_page"], "200");
    assert!(params["select"].contains(",primary_topic,"));
    let incremental: WorksQuery = serde_json::from_value(json!({
        "from_updated_date":"2024-02-29","impact_tier":"top_1_percent"
    }))
    .unwrap();
    assert_eq!(
        incremental.filter().unwrap(),
        "from_updated_date:2024-02-29,citation_normalized_percentile.is_in_top_1_percent:true"
    );
    let field = json!({"id":"https://openalex.org/fields/17","display_name":"学科"});
    let mut item = json!({"id":"https://openalex.org/W1","title":"综述","type":"review","authorships":[],
        "primary_topic":{"field":field},"topics":[{"id":"https://openalex.org/T11636","field":field,"display_name":"主题"},{"field":field}]});
    for _ in 0..2 {
        let row = work_record(item.as_object().unwrap().clone()).unwrap();
        let topics = crate::paper::clean_paper(&row, 2026).unwrap().topics;
        assert_eq!(
            topics,
            [
                json!({"source_system":"openalex-field","source_version":"v1",
            "source_code":"17","display_name":"学科"})
            ]
        );
        item["topics"] = json!([]);
    }
}
