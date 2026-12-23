//! DI21 不透明检索游标：绑定 mode / 查询指纹 / 快照 / 翻页位置；400/409/410。

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use share_core::AppError;

use crate::ports::SnapshotStats;
use crate::query::{SearchMode, SearchQuery};

pub(crate) const CURSOR_TTL: Duration = Duration::minutes(10);
const CURSOR_PREFIX: &str = "share-search-cursor-v1";

/// 服务端游标载荷（对外不透明，仅经 `encode` / `decode` 进出）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchCursorPayload {
    pub mode: SearchMode,
    pub snapshot_id: String,
    pub query_fingerprint: String,
    pub expires_at: DateTime<Utc>,
    /// OpenSearch `search_after` 等位置凭据；首屏可为空数组。
    pub search_after: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<SnapshotStats>,
}

impl SearchCursorPayload {
    pub fn new_first_page(
        mode: SearchMode,
        snapshot_id: impl Into<String>,
        query_fingerprint: impl Into<String>,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            mode,
            snapshot_id: snapshot_id.into(),
            query_fingerprint: query_fingerprint.into(),
            expires_at: now + CURSOR_TTL,
            search_after: Vec::new(),
            total: None,
            stats: None,
        }
    }
}

impl SearchQuery {
    /// 与游标绑定的稳定指纹（不含 `cursor` 本身）。
    pub fn fingerprint(&self) -> String {
        self.fingerprint_for(None)
    }

    pub(crate) fn fingerprint_for(&self, scholar_id: Option<share_domain::ScholarId>) -> String {
        #[derive(Serialize)]
        struct Fingerprint<'a> {
            operation: &'static str,
            scholar_id: Option<uuid::Uuid>,
            mode: SearchMode,
            q: &'a str,
            year_from: Option<i32>,
            year_to: Option<i32>,
            topic_ids: Vec<String>,
            organization_ids: Vec<String>,
            organization_role: Option<crate::query::OrganizationRole>,
            data_scope: &'a str,
            types: Vec<&'a str>,
            sort: Option<&'a str>,
            page_size: i32,
            #[serde(skip_serializing_if = "Vec::is_empty")]
            portal_order: &'a Vec<uuid::Uuid>,
        }

        let mut topic_ids: Vec<String> = self
            .topic_ids
            .iter()
            .map(|u| u.as_hyphenated().to_string())
            .collect();
        topic_ids.sort();
        let mut organization_ids: Vec<String> = self
            .organization_ids
            .iter()
            .map(|u| u.as_hyphenated().to_string())
            .collect();
        organization_ids.sort();

        let types: Vec<&str> = self
            .types
            .iter()
            .map(|t| match t {
                share_domain::AchievementType::Paper => "paper",
                share_domain::AchievementType::Patent => "patent",
                share_domain::AchievementType::Project => "project",
                share_domain::AchievementType::Award => "award",
            })
            .collect();

        let sort = self.sort.map(crate::query::SearchSort::name);

        let fp = Fingerprint {
            operation: match (self.mode, scholar_id) {
                (_, Some(_)) => "list_scholar_achievements",
                (SearchMode::Scholar, None) => "search_scholars",
                (SearchMode::Achievement, None) => "search_achievements",
            },
            scholar_id: scholar_id.map(|id| id.0),
            mode: self.mode,
            q: &self.q,
            year_from: self.year_from,
            year_to: self.year_to,
            topic_ids,
            organization_ids,
            organization_role: self.organization_role,
            data_scope: crate::response::data_scope_wire(self.data_scope),
            types,
            sort,
            page_size: self.page_size,
            portal_order: &self.portal_order,
        };
        let json = serde_json::to_vec(&fp).expect("fingerprint serialization");
        hex::encode(Sha256::digest(json))
    }
}

/// 签发不透明游标（HMAC-SHA256 + base64url 载荷）。
pub fn encode_cursor(app_secret: &str, payload: &SearchCursorPayload) -> Result<String, AppError> {
    let body = serde_json::to_vec(payload).map_err(|e| AppError::Internal(e.to_string()))?;
    let body_b64 = base64_url_encode(&body);
    let mac = hmac_sha256_hex(app_secret, &body);
    Ok(format!("{CURSOR_PREFIX}.{body_b64}.{mac}"))
}

/// 校验并解码游标；`expected_fingerprint` 为当前请求查询指纹。
pub fn decode_cursor(
    app_secret: &str,
    token: &str,
    expected_fingerprint: &str,
    now: DateTime<Utc>,
) -> Result<SearchCursorPayload, AppError> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 || parts[0] != CURSOR_PREFIX {
        return Err(invalid_cursor("cursor format is invalid"));
    }
    let body = base64_url_decode(parts[1]).map_err(|_| invalid_cursor("cursor payload is corrupt"))?;
    let expected_mac = hmac_sha256_hex(app_secret, &body);
    if !constant_time_eq(expected_mac.as_bytes(), parts[2].as_bytes()) {
        return Err(invalid_cursor("cursor signature is invalid"));
    }
    let payload: SearchCursorPayload =
        serde_json::from_slice(&body).map_err(|_| invalid_cursor("cursor payload is corrupt"))?;

    if payload.query_fingerprint != expected_fingerprint {
        return Err(AppError::Conflict {
            code: "QUERY_CHANGED",
            message: "query parameters changed; restart search without the old cursor".to_string(),
        });
    }
    if now >= payload.expires_at {
        return Err(AppError::Gone {
            code: "CURSOR_EXPIRED",
            message: "cursor expired; restart search".to_string(),
        });
    }
    Ok(payload)
}

fn invalid_cursor(message: impl Into<String>) -> AppError {
    AppError::BadRequest {
        code: "INVALID_CURSOR",
        message: message.into(),
    }
}

fn hmac_sha256_hex(app_secret: &str, message: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let key_bytes = app_secret.as_bytes();
    let mut key_block = [0u8; BLOCK_SIZE];
    if key_bytes.len() > BLOCK_SIZE {
        let digest = Sha256::digest(key_bytes);
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key_bytes.len()].copy_from_slice(key_bytes);
    }
    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(b"share-search-cursor-v1:");
    inner.update(message);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    hex::encode(outer.finalize())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn base64_url_encode(data: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, data)
}

fn base64_url_decode(data: &str) -> Result<Vec<u8>, ()> {
    base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, data).map_err(|_| ())
}

// SearchMode must be Serialize for fingerprint/cursor — add in query.rs

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::SearchQuery;

    const SECRET: &str = "test-app-secret-for-cursor";

    fn sample_query() -> SearchQuery {
        SearchQuery::parse_body_json(r#"{"search_query":{"mode":"achievement","q":"graph"}}"#)
            .unwrap()
    }

    #[test]
    fn round_trip_cursor() {
        let q = sample_query();
        let fp = q.fingerprint();
        let now = Utc::now();
        let payload =
            SearchCursorPayload::new_first_page(SearchMode::Achievement, "snap-1", fp.clone(), now);
        let token = encode_cursor(SECRET, &payload).unwrap();
        let decoded = decode_cursor(SECRET, &token, &fp, now).unwrap();
        assert_eq!(decoded.snapshot_id, "snap-1");
        assert_eq!(decoded.query_fingerprint, fp);
    }

    #[test]
    fn damaged_cursor_is_400() {
        let q = sample_query();
        let err = decode_cursor(SECRET, "not-a-cursor", &q.fingerprint(), Utc::now()).unwrap_err();
        assert!(matches!(
            err,
            AppError::BadRequest {
                code: "INVALID_CURSOR",
                ..
            }
        ));
    }

    #[test]
    fn tampered_mac_is_400() {
        let q = sample_query();
        let fp = q.fingerprint();
        let payload =
            SearchCursorPayload::new_first_page(SearchMode::Achievement, "snap-1", fp.clone(), Utc::now());
        let mut token = encode_cursor(SECRET, &payload).unwrap();
        token.push('x');
        let err = decode_cursor(SECRET, &token, &fp, Utc::now()).unwrap_err();
        assert!(matches!(
            err,
            AppError::BadRequest {
                code: "INVALID_CURSOR",
                ..
            }
        ));
    }

    #[test]
    fn query_change_is_409() {
        let q = sample_query();
        let fp = q.fingerprint();
        let payload =
            SearchCursorPayload::new_first_page(SearchMode::Achievement, "snap-1", fp, Utc::now());
        let token = encode_cursor(SECRET, &payload).unwrap();
        let other = SearchQuery::parse_body_json(
            r#"{"search_query":{"mode":"achievement","q":"other"}}"#,
        )
        .unwrap();
        let err = decode_cursor(SECRET, &token, &other.fingerprint(), Utc::now()).unwrap_err();
        assert!(matches!(
            err,
            AppError::Conflict {
                code: "QUERY_CHANGED",
                ..
            }
        ));
    }

    #[test]
    fn expired_cursor_is_410() {
        let q = sample_query();
        let fp = q.fingerprint();
        let now = Utc::now();
        let mut payload =
            SearchCursorPayload::new_first_page(SearchMode::Achievement, "snap-1", fp.clone(), now);
        payload.expires_at = now - Duration::seconds(1);
        let token = encode_cursor(SECRET, &payload).unwrap();
        let err = decode_cursor(SECRET, &token, &fp, now).unwrap_err();
        assert!(matches!(
            err,
            AppError::Gone {
                code: "CURSOR_EXPIRED",
                ..
            }
        ));
    }
}
