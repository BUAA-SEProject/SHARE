//! Private path-style S3 requests, matching the RustFS bootstrap. The only
//! endpoint, bucket and signing identity come from server configuration.
use super::{Failure, RawStore};
use crate::source::store::valid_object_key;
use chrono::Utc;
use hmac::{Hmac, Mac};
use reqwest::{Client, Method, Url, header, redirect};
use sha2::Sha256;
use share_storage::{AppConfig, sha256_hex};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

type UploadCache = Mutex<VecDeque<(String, usize, Arc<Vec<u8>>)>>;

/// 缓存最近 2 份离线上传原始文件（单份上限 20 MiB），避免多批离线导入每批重复从 RustFS 下载 20 MiB。
static UPLOAD_CACHE: OnceLock<UploadCache> = OnceLock::new();

fn upload_cache() -> &'static UploadCache {
    UPLOAD_CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(2)))
}

pub(super) struct Archive {
    config: AppConfig,
    client: Client,
}

fn shared_s3_client() -> Result<Client, Failure> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .no_proxy()
                .redirect(redirect::Policy::none())
                .retry(reqwest::retry::never())
                .pool_max_idle_per_host(32)
                .timeout(Duration::from_secs(30))
                .build()
                .ok()
        })
        .clone()
        .ok_or(Failure::Configuration)
}

fn mac(key: &[u8], value: &str) -> [u8; 32] {
    let mut h = Hmac::<Sha256>::new_from_slice(key).expect("HMAC supports arbitrary key lengths");
    h.update(value.as_bytes());
    h.finalize().into_bytes().into()
}

fn location(endpoint: &str, bucket: &str, key: &str) -> Result<Url, Failure> {
    if !valid_object_key(key) || !valid_object_key(bucket) || bucket.contains('/') {
        return Err(Failure::InvalidInput);
    }
    let mut url = Url::parse(endpoint).map_err(|_| Failure::Configuration)?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host().is_none()
        || url.path() != "/"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Failure::Configuration);
    }
    url.set_path(&format!("/{bucket}/{key}"));
    Ok(url)
}

impl Archive {
    pub(super) fn new(config: &AppConfig) -> Result<Self, Failure> {
        let client = shared_s3_client()?;
        Ok(Self {
            client,
            config: config.clone(),
        })
    }

    async fn signed_request(
        &self,
        method: Method,
        key: &str,
        body: Vec<u8>,
    ) -> Result<reqwest::Response, Failure> {
        let config = &self.config;
        fn value(v: Option<&str>) -> Result<&str, Failure> {
            v.filter(|v| !v.trim().is_empty())
                .ok_or(Failure::Configuration)
        }
        let url = location(
            value(config.s3_endpoint.as_deref())?,
            &config.s3_bucket_raw_sources,
            key,
        )?;
        let access = value(config.s3_access_key.as_deref())?;
        let secret = value(config.s3_secret_key.as_deref())?;
        let region = &config.s3_region;
        let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
        let now = Utc::now();
        let date = now.format("%Y%m%d").to_string();
        let timestamp = now.format("%Y%m%dT%H%M%SZ").to_string();
        let digest = sha256_hex(&body);
        let signed = "host;x-amz-content-sha256;x-amz-date";
        let canonical = format!(
            "{method}\n{}\n\nhost:{host}\nx-amz-content-sha256:{digest}\nx-amz-date:{timestamp}\n\n{signed}\n{digest}",
            url.path()
        );
        let scope = format!("{date}/{region}/s3/aws4_request");
        let message = format!(
            "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{}",
            sha256_hex(canonical.as_bytes())
        );
        let day_key = mac(format!("AWS4{secret}").as_bytes(), &date);
        let signing = mac(&mac(&mac(&day_key, region), "s3"), "aws4_request");
        let signature = hex::encode(mac(&signing, &message));
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={signed}, Signature={signature}"
        );
        let mut auth =
            header::HeaderValue::from_str(&authorization).map_err(|_| Failure::Configuration)?;
        auth.set_sensitive(true);
        let response = self
            .client
            .request(method, url)
            .header("x-amz-content-sha256", digest)
            .header("x-amz-date", timestamp)
            .header(header::AUTHORIZATION, auth)
            .body(body)
            .send()
            .await
            .map_err(|_| Failure::Storage)?;
        Ok(response)
    }

    async fn request(
        &self,
        method: Method,
        key: &str,
        body: Vec<u8>,
    ) -> Result<reqwest::Response, Failure> {
        #[cfg(test)]
        let deleting = method == Method::DELETE;
        let response = self.signed_request(method, key, body).await?;
        match response.status().as_u16() {
            200 => Ok(response),
            #[cfg(test)]
            204 if deleting => Ok(response),
            401 | 403 => Err(Failure::Configuration),
            _ => Err(Failure::Storage),
        }
    }
}

/// 离线回填按对象键读取，无需预先知道对象大小。
pub struct S3Archive(Archive);

impl S3Archive {
    pub fn new(config: &AppConfig) -> Result<Self, String> {
        Archive::new(config)
            .map(Self)
            .map_err(|_| "无法初始化 S3 客户端".into())
    }

    pub async fn get_optional(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        const LIMIT: usize = 20 * 1024 * 1024;
        let mut response = self
            .0
            .signed_request(Method::GET, key, vec![])
            .await
            .map_err(|e| format!("S3 读取失败 {e:?}"))?;
        match response.status().as_u16() {
            404 => return Ok(None),
            200 => {}
            status => return Err(format!("S3 返回 HTTP {status}")),
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "S3 对象读取中断")? {
            if chunk.len() > LIMIT - body.len() {
                return Err("S3 对象超过 20 MiB".into());
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Some(body))
    }
}

impl RawStore for Archive {
    async fn get(&self, key: &str, size: usize) -> Result<Vec<u8>, Failure> {
        self.get_shared(key, size).await.map(|b| (*b).clone())
    }
    async fn get_shared(&self, key: &str, size: usize) -> Result<Arc<Vec<u8>>, Failure> {
        if !(1..=20 * 1024 * 1024).contains(&size) {
            return Err(Failure::Limit);
        }
        let cacheable = key.starts_with("imports/") || key.starts_with("uploads/");
        if cacheable
            && let Ok(cache) = upload_cache().lock()
            && let Some((_, _, bytes)) = cache.iter().find(|(k, sz, _)| k == key && *sz == size)
        {
            return Ok(Arc::clone(bytes));
        }
        let mut response = self.request(Method::GET, key, vec![]).await?;
        if response.content_length().is_some_and(|n| n != size as u64) {
            return Err(Failure::Integrity);
        }
        let mut body = Vec::with_capacity(size);
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Storage)? {
            if chunk.len() > size - body.len() {
                return Err(Failure::Integrity);
            }
            body.extend_from_slice(&chunk);
        }
        if body.len() != size {
            return Err(Failure::Integrity);
        }
        let shared = Arc::new(body);
        if cacheable && let Ok(mut cache) = upload_cache().lock() {
            cache.retain(|(k, _, _)| k != key);
            if cache.len() >= 2 {
                cache.pop_back();
            }
            cache.push_front((key.to_owned(), size, Arc::clone(&shared)));
        }
        Ok(shared)
    }
    async fn put(&self, key: &str, body: Vec<u8>) -> Result<(), Failure> {
        self.request(Method::PUT, key, body).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Use only a fresh, synthetic object on the local development service.
    // Never operate on an existing task, import, or production endpoint.
    #[tokio::test]
    #[ignore = "requires local RustFS with initialized private raw bucket"]
    async fn local_private_archive_round_trip() {
        use reqwest::Method;
        let config = AppConfig::from_env().expect("test configuration");
        let url = Url::parse(config.s3_endpoint.as_deref().expect("local object store"))
            .expect("valid endpoint");
        assert!(matches!(
            url.host_str(),
            Some("localhost" | "127.0.0.1" | "[::1]")
        ));
        let archive = Archive::new(&config).unwrap();
        let key = format!("etl/test/{}.json", uuid::Uuid::new_v4());
        let bytes = br#"{"synthetic":true}"#.to_vec();
        archive.put(&key, bytes.clone()).await.unwrap();
        let fetched = archive.get(&key, bytes.len()).await;
        let wrong_size = archive.get(&key, bytes.len() + 1).await;
        archive
            .request(Method::DELETE, &key, Vec::new())
            .await
            .expect("remove this test's object");
        assert!(fetched.is_ok_and(|b| b == bytes));
        assert!(matches!(wrong_size, Err(Failure::Integrity)));
    }

    #[test]
    fn private_keys_cannot_change_the_endpoint_or_bucket() {
        let endpoint = "https://example.org:9010";
        for key in [
            "",
            "../other",
            "/path",
            "a/../file",
            "%2e%2e/other",
            "a?b",
            "a\\b",
            "a#b",
            "//b",
        ] {
            assert!(location(endpoint, "raw", key).is_err());
        }
        for url in [
            "file:///tmp",
            "https://example.org/path",
            "https://example.org?q",
            "https://example.org#other",
        ] {
            assert!(location(url, "raw", "imports/a").is_err());
        }
        assert_eq!(
            location(endpoint, "raw", "imports/1/a-b.json")
                .unwrap()
                .as_str(),
            "https://example.org:9010/raw/imports/1/a-b.json"
        );
    }
}
