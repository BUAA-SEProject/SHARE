//! 每次建连固定在本次检查通过的 DNS 地址，禁止代理和客户端自动重定向。
use super::*;
use reqwest::{Client, Url, redirect::Policy};
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !matches!(
            v.octets(),
            [0 | 10 | 127, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [224..=255, ..]
                | [168, 63, 129, 16]
        ),
        IpAddr::V6(v) => {
            matches!(v.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    v.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002, ..] | [0x3fff, ..]
                )
        }
    }
}
pub(super) fn host(h: &str) -> bool {
    valid(h, 253)
        && h.contains('.')
        && h.parse::<IpAddr>().is_err()
        && h.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && ![
            ".local",
            ".internal",
            ".localhost",
            ".lan",
            ".home",
            ".arpa",
        ]
        .iter()
        .any(|x| h.to_ascii_lowercase().ends_with(x))
}
pub(super) fn allowed(s: &str, hosts: &[String], entries: &[String]) -> Result<Url> {
    let u = Url::parse(s).map_err(|_| invalid("入口地址格式错误"))?;
    let h = u
        .domain()
        .ok_or_else(|| invalid("需要已登记的 HTTPS 域名"))?;
    ensure(
        valid(s, 2048)
            && s.starts_with("https://")
            && !s.contains(char::is_whitespace)
            && !s.contains('\\')
            && host(h)
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && u.fragment().is_none()
            && hosts.iter().any(|v| v.eq_ignore_ascii_case(h)),
    )?;
    let path = u.path().to_lowercase();
    ensure(
        !["%2f", "%5c", "%25", "%00"]
            .iter()
            .any(|x| path.contains(x)),
    )?;
    ensure(entries.iter().filter_map(|v| Url::parse(v).ok()).any(|e| {
        let prefix = e.path().trim_end_matches('*').trim_end_matches('/');
        e.origin() == u.origin()
            && (u.path() == prefix
                || u.path()
                    .strip_prefix(prefix)
                    .is_some_and(|v| v.starts_with('/')))
    }))?;
    Ok(u)
}
async fn addresses(u: &Url) -> Result<Vec<SocketAddr>> {
    let h = u.domain().ok_or_else(|| invalid("无有效域名"))?;
    let a: Vec<_> = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((h, 443)))
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?
        .collect();
    ensure(!a.is_empty() && a.iter().all(|s| public(s.ip())))?;
    Ok(a)
}
pub(super) async fn check_scope(v: &Value, hosts: &[String], entries: &[String]) -> Result<()> {
    let mut stack = vec![v];
    let mut count = 0;
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(a) => stack.extend(a),
            Value::Object(o) => {
                for (k, item) in o {
                    ensure(
                        !sensitive(k)
                            && !matches!(
                                k.to_lowercase().as_str(),
                                "host"
                                    | "domain"
                                    | "path"
                                    | "endpoint"
                                    | "headers"
                                    | "proxy"
                                    | "base_url"
                            ),
                    )?;
                    if k.to_ascii_lowercase().ends_with("url") {
                        ensure(item.as_str().is_some_and(|s| s.starts_with("https://")))?
                    }
                    stack.push(item);
                }
            }
            Value::String(s) => {
                ensure(!sensitive(s) && !s.contains('\0') && !s.starts_with("//"))?;
                if s.contains("://") {
                    count += 1;
                    ensure(count <= 8)?;
                    addresses(&allowed(s, hosts, entries)?).await?;
                }
            }
            _ => (),
        }
    }
    Ok(())
}
/// 仅请求已登记入口，返回体最多 20 MiB。每一跳都独立校验，包括跨域跳转。
pub async fn fetch_registered(
    url: &str,
    hosts: &[String],
    entries: &[String],
    timeout: u64,
) -> Result<Vec<u8>> {
    let mut u = allowed(url, hosts, entries)?;
    for hop in 0..=3 {
        let addrs = addresses(&u).await?;
        let client = Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(timeout.clamp(1, 120)))
            .resolve_to_addrs(u.domain().ok_or_else(conflict)?, &addrs)
            .build()
            .map_err(|_| unavailable())?;
        let mut r = client
            .get(u.clone())
            .send()
            .await
            .map_err(|_| unavailable())?;
        if r.status().is_redirection() {
            ensure(hop < 3)?;
            let loc = r
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .ok_or_else(|| invalid("缺少重定向地址"))?;
            if u.query_pairs().any(|(key, _)| key == "api_key") {
                return Err(invalid("带凭据的请求不跟随重定向"));
            }
            let next = u.join(loc).map_err(|_| invalid("重定向地址无效"))?;
            u = allowed(next.as_str(), hosts, entries)?;
            continue;
        }
        if !r.status().is_success() {
            return Err(unavailable());
        }
        let mut data = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_| unavailable())? {
            if data.len() + chunk.len() > files::MAX {
                return Err(files::large());
            }
            data.extend_from_slice(&chunk);
        }
        return Ok(data);
    }
    Err(invalid("重定向超过三次"))
}
pub(super) async fn verify_openalex(
    cfg: &AppConfig,
    hosts: &[String],
    entries: &[String],
    timeout: u64,
) -> Result<()> {
    let key = cfg
        .openalex_api_key
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(unavailable)?;
    let mut cursor = "*".to_owned();
    for page in 0..2 {
        let mut url = Url::parse("https://api.openalex.org/works").map_err(|_| unavailable())?;
        url.query_pairs_mut()
            .append_pair("per-page", "100")
            .append_pair("cursor", &cursor)
            .append_pair("api_key", key);
        let data = fetch_registered(url.as_str(), hosts, entries, timeout).await?;
        let v: Value = serde_json::from_slice(&data).map_err(|_| unavailable())?;
        if v["results"].as_array().is_none_or(Vec::is_empty) {
            return Err(unavailable());
        }
        if page == 0 {
            cursor = v["meta"]["next_cursor"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(unavailable)?
                .to_owned();
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ac32_network() {
        for ip in [
            "127.0.0.1",
            "10.1.1.1",
            "169.254.169.254",
            "100.100.100.200",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "fe80::1",
        ] {
            assert!(!public(ip.parse().unwrap()))
        }
        let h = ["example.org".into()];
        let e = ["https://example.org/docs".into()];
        for url in [
            "https://example.org/docs2",
            "http://example.org/docs",
            "https://example.org/docs/../private",
            "https://example.org@other.org/docs",
            "https://127.0.0.1/docs",
        ] {
            assert!(allowed(url, &h, &e).is_err())
        }
        assert!(allowed("https://example.org/docs/a", &h, &e).is_ok());
    }
}
