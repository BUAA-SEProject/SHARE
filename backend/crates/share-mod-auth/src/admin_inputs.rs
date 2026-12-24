//! Admin account inputs. Parsing is not authorization or a version check against storage.
use axum::{extract::Query, http::Uri};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, de::Error};
use share_core::AppError;
use share_domain::AccountId;
use uuid::Uuid;

use crate::input_fields::object_fields;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AccountFilter {
    Pending,
    Active,
    Disabled,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TargetStatus {
    Active,
    Disabled,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountPath {
    #[serde(deserialize_with = "lowercase_id")]
    pub account_id: AccountId,
}

fn lowercase_id<'de, D: Deserializer<'de>>(de: D) -> Result<AccountId, D::Error> {
    let s = String::deserialize(de)?;
    Uuid::parse_str(&s)
        .ok()
        .filter(|id| id.to_string() == s)
        .map(AccountId)
        .ok_or_else(|| D::Error::custom("invalid account ID"))
}

#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
pub struct SetAccountStatusRequest(#[serde(deserialize_with = "object_fields")] StatusFields);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusFields {
    #[serde(deserialize_with = "positive_version")]
    expected_version: i64,
    status: TargetStatus,
    #[serde(deserialize_with = "reason")]
    reason: String,
}
fn positive_version<'de, D: Deserializer<'de>>(de: D) -> Result<i64, D::Error> {
    let v = i64::deserialize(de)?;
    (v >= 1)
        .then_some(v)
        .ok_or_else(|| D::Error::custom("invalid version"))
}
fn reason<'de, D: Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let s = String::deserialize(de)?;
    (!s.trim().is_empty() && !s.contains('\0') && s.chars().count() <= 1000)
        .then_some(s)
        .ok_or_else(|| D::Error::custom("invalid reason"))
}
impl SetAccountStatusRequest {
    pub fn expected_version(&self) -> i64 {
        self.0.expected_version
    }
    pub fn status(&self) -> TargetStatus {
        self.0.status
    }
    pub fn reason(&self) -> &str {
        &self.0.reason
    }
}

/// DI17 admin keyset: created_at DESC, public_id ASC. This is a position, not an authorization token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountCursor {
    pub created_at: DateTime<Utc>,
    pub id: AccountId,
}
impl AccountCursor {
    pub fn encode(&self) -> String {
        let mut bytes = [0u8; 25];
        bytes[0] = 1;
        bytes[1..9].copy_from_slice(&self.created_at.timestamp_micros().to_be_bytes());
        bytes[9..].copy_from_slice(self.id.0.as_bytes());
        URL_SAFE_NO_PAD.encode(bytes)
    }
    fn decode(s: &str) -> Option<Self> {
        if s.len() != 34 {
            return None;
        }
        let bytes: [u8; 25] = URL_SAFE_NO_PAD.decode(s).ok()?.try_into().ok()?;
        if bytes[0] != 1 {
            return None;
        }
        Some(Self {
            created_at: DateTime::from_timestamp_micros(i64::from_be_bytes(
                bytes[1..9].try_into().ok()?,
            ))?,
            id: AccountId(Uuid::from_slice(&bytes[9..]).ok()?),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListFields {
    role: Option<Role>,
    q: Option<String>,
    status: Option<AccountFilter>,
    page_size: Option<u8>,
    cursor: Option<String>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    User,
}

#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
pub struct SetAccountRoleRequest(
    #[serde(deserialize_with = "object_fields")] pub(crate) RoleFields,
);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoleFields {
    pub role: Role,
    #[serde(deserialize_with = "positive_version")]
    pub expected_version: i64,
    #[serde(deserialize_with = "reason")]
    pub reason: String,
}

pub struct AccountListParams {
    pub role: Option<Role>,
    pub q: Option<String>,
    pub status: Option<AccountFilter>,
    pub page_size: u8,
    pub cursor: Option<AccountCursor>,
}
impl AccountListParams {
    pub fn from_uri(uri: &Uri) -> Result<Self, AppError> {
        let invalid = || AppError::Unprocessable {
            code: "INVALID_INPUT",
            message: "账号查询参数无效".into(),
        };
        let Query(ListFields {
            q,
            role,
            status,
            page_size,
            cursor,
        }) = Query::try_from_uri(uri).map_err(|_| invalid())?;
        let page_size = page_size.unwrap_or(20);
        if !(1..=50).contains(&page_size)
            || q.as_ref()
                .is_some_and(|v| v.chars().count() > 200 || v.contains('\0'))
        {
            return Err(invalid());
        }
        let cursor = cursor
            .map(|v| {
                AccountCursor::decode(&v).ok_or_else(|| AppError::BadRequest {
                    code: "INVALID_CURSOR",
                    message: "账号列表游标无效".into(),
                })
            })
            .transpose()?;
        Ok(Self {
            q,
            role,
            status,
            page_size,
            cursor,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn role_change_requires_named_fields_and_reason() {
        let parse = serde_json::from_str::<SetAccountRoleRequest>;
        assert!(parse(r#"{"role":"user","expected_version":1,"reason":"交接"}"#).is_ok());
        for invalid in [
            r#"{"role":"admin","expected_version":1,"reason":"   "}"#,
            r#"{"role":"admin","expected_version":1,"reason":"交接","extra":1}"#,
            r#"{"role":"owner","expected_version":1,"reason":"交接"}"#,
            r#"["user",1,"交接"]"#,
        ] {
            assert!(parse(invalid).is_err());
        }
    }
}
