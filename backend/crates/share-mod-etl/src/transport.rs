//! Shared pacing and HTTPS policy. Each adapter supplies a fixed host and
//! creates its own query before dispatch. The transport holds no credentials.
use reqwest::{Client, Url, header, redirect};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime},
};
use tokio::time::{Instant, sleep_until};

pub(crate) const MAX_PAGE_BYTES: usize = 32 * 1024 * 1024;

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
    CursorExpired,
    InvalidResponse,
    PagingUnverified,
}

fn retry_after(value: &str) -> Option<Duration> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    httpdate::parse_http_date(value)
        .ok()
        .map(|at| at.duration_since(SystemTime::now()).unwrap_or_default())
}

pub(crate) fn response_status(
    status: u16,
    content_type: Option<&str>,
    delay: Option<&str>,
) -> Result<(), FetchError> {
    let json = content_type.is_some_and(|s| {
        s.split(';').next().is_some_and(|m| {
            let mime = m.trim();
            mime.eq_ignore_ascii_case("application/json")
                || mime.eq_ignore_ascii_case("application/stream+json")
        })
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
pub(crate) struct Pacer {
    next_request: Option<Instant>,
    // 后台任务由 02 持久化限流退避，避免等待期间租约失效。
    pub(crate) defer_rate_limits: bool,
}

impl Pacer {
    pub(crate) async fn request(
        &mut self,
        url: Url,
        send: &mut impl AsyncFnMut(Url) -> Result<Vec<u8>, FetchError>,
    ) -> Result<Vec<u8>, FetchError> {
        for attempt in 0..=3 {
            if let Some(at) = self.next_request {
                sleep_until(at).await;
            }
            self.next_request = Some(Instant::now() + Duration::from_secs(1));
            let error = match send(url.clone()).await {
                Ok(bytes) => return Ok(bytes),
                Err(e) => e,
            };
            let minimum = match error {
                FetchError::Transient => Duration::ZERO,
                FetchError::RateLimited(d)
                    if !self.defer_rate_limits && d <= Duration::from_secs(900) =>
                {
                    d
                }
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

pub(crate) fn public_ip(addr: IpAddr) -> bool {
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

pub(crate) async fn fetch(host: &str, url: Url) -> Result<Vec<u8>, FetchError> {
    let client = pinned_client(host, &url).await?;
    send(client.get(url)).await
}

pub(crate) async fn post_json(
    host: &str,
    url: Url,
    bearer_token: &str,
    body: Vec<u8>,
) -> Result<Vec<u8>, FetchError> {
    let client = pinned_client(host, &url).await?;
    send(
        client
            .post(url)
            .bearer_auth(bearer_token)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body),
    )
    .await
}

const PINNED_CLIENT_TTL: Duration = Duration::from_secs(60);

async fn pinned_client(host: &str, url: &Url) -> Result<Client, FetchError> {
    if url.scheme() != "https" || url.host_str() != Some(host) || url.port().is_some() {
        return Err(FetchError::Unregistered);
    }
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Client)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some((created, client)) = guard.get(host)
        && created.elapsed() < PINNED_CLIENT_TTL
    {
        return Ok(client.clone());
    }
    let addresses: Vec<_> = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::net::lookup_host((host, 443)),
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
        .resolve_to_addrs(host, &addresses)
        .pool_max_idle_per_host(4)
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| FetchError::Unconfigured)?;
    if let Ok(mut guard) = cache.lock() {
        guard.insert(host.to_owned(), (Instant::now(), client.clone()));
    }
    Ok(client)
}

async fn send(request: reqwest::RequestBuilder) -> Result<Vec<u8>, FetchError> {
    let mut response = request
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
