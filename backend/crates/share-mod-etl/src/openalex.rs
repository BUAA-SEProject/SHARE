//! One registered OpenAlex source per worker. Scheduling and committing a
//! cursor belong to the task transaction, never to this HTTP adapter.
use crate::envelope::SourceRecord;
use chrono::NaiveDate;
use reqwest::{Client, Url, header, redirect};
use serde::Deserialize;
use serde_json::{Map, Value};
use share_core::AppState;
use share_domain::{AchievementType, DataScope};
use std::{
    net::IpAddr,
    time::{Duration, SystemTime},
};
use tokio::time::{Instant, sleep_until};

const HOST: &str = "api.openalex.org";
const ENDPOINT: &str = "https://api.openalex.org/works";
const MAX_PAGE_BYTES: usize = 32 * 1024 * 1024;
const PAGE_SIZE: usize = 100;

/// DI07: a source without updated-date access is scheduled by year instead.
/// Never silently replace a failed cursor with an unfiltered request.
#[derive(Clone, Copy)]
pub enum Window {
    UpdatedSince(NaiveDate),
    PublicationYear(u16),
}

/// Exclude URLs, cursors, upstream text and transport errors from diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    Unconfigured,
    Unregistered,
    InvalidWindow,
    Authorization,
    Transient,
    RateLimited(Duration),
    Rejected(u16),
    InvalidResponse,
    PagingUnverified,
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

fn retry_after(value: &str) -> Option<Duration> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    httpdate::parse_http_date(value)
        .ok()
        .map(|at| at.duration_since(SystemTime::now()).unwrap_or_default())
}

fn response_status(
    status: u16,
    content_type: Option<&str>,
    delay: Option<&str>,
) -> Result<(), FetchError> {
    let json = content_type.is_some_and(|s| {
        s.split(';')
            .next()
            .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
    });
    match status {
        200 if json => Ok(()),
        200 | 202 => Err(FetchError::InvalidResponse),
        401 | 403 => Err(FetchError::Authorization),
        429 => Err(FetchError::RateLimited(
            delay.and_then(retry_after).unwrap_or_default(),
        )),
        500..=599 => Err(delay
            .and_then(retry_after)
            .map_or(FetchError::Transient, FetchError::RateLimited)),
        n => Err(FetchError::Rejected(n)),
    }
}

#[derive(Default)]
struct Pacer {
    next_request: Option<Instant>,
}

impl Pacer {
    async fn read(
        &mut self,
        window: Window,
        cursor: Option<&str>,
        send: &mut impl AsyncFnMut(Url) -> Result<Vec<u8>, FetchError>,
    ) -> Result<Page, FetchError> {
        let url = page_url(window, cursor)?;
        for attempt in 0..=3 {
            if let Some(at) = self.next_request {
                sleep_until(at).await;
            }
            self.next_request = Some(Instant::now() + Duration::from_secs(1));
            let error = match send(url.clone()).await {
                Ok(bytes) => return parse_page(&bytes, cursor.unwrap_or("*")),
                Err(e) => e,
            };
            let minimum = match error {
                FetchError::Transient => Duration::ZERO,
                FetchError::RateLimited(d) if d <= Duration::from_secs(900) => d,
                _ => return Err(error),
            };
            if attempt == 3 {
                return Err(error);
            }
            let jitter = Duration::from_millis(u64::from(uuid::Uuid::new_v4().as_bytes()[0]) % 100);
            let delay = Duration::from_secs(2 << attempt) + jitter;
            self.next_request = Some(Instant::now() + delay.max(minimum));
        }
        unreachable!("the final attempt always returns")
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

fn public_ip(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !(a == 100 && (64..128).contains(&b))
                && !(a == 192 && b == 0 && c == 0)
                && !(a == 198 && (b == 18 || b == 19))
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            // Only ordinary global unicast. Reject mapped, local, transition
            // and documentation ranges before pinning the DNS result.
            (0x2000..0x4000).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && !(a == 0x3fff && b < 0x1000)
        }
    }
}

/// Credentials are borrowed from AppState only by the live transport. The
/// worker persists just the opaque next cursor, never the request URL.
pub struct OpenAlex<'a> {
    key: &'a str,
    clock: Pacer,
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
    let addresses: Vec<_> = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::net::lookup_host((HOST, 443)),
    )
    .await
    .map_err(|_| FetchError::Transient)?
    .map_err(|_| FetchError::Transient)?
    .collect();
    if addresses.is_empty() {
        return Err(FetchError::Transient);
    }
    if addresses.iter().any(|a| !public_ip(a.ip())) {
        return Err(FetchError::Unregistered);
    }
    // Bind the HTTPS connection to the addresses just checked. Never send
    // credentials to a redirect target or a machine-configured proxy.
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(redirect::Policy::none())
        .retry(reqwest::retry::never())
        .resolve_to_addrs(HOST, &addresses)
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| FetchError::Unconfigured)?;
    url.query_pairs_mut().append_pair("api_key", key);
    let mut response = client
        .get(url)
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| FetchError::Transient)?;
    let headers = response.headers();
    response_status(
        response.status().as_u16(),
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|s| s.to_str().ok()),
        headers
            .get(header::RETRY_AFTER)
            .and_then(|s| s.to_str().ok()),
    )?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| FetchError::Transient)? {
        if chunk.len() > MAX_PAGE_BYTES - body.len() {
            return Err(FetchError::InvalidResponse);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
#[path = "openalex_tests.rs"]
mod tests;
