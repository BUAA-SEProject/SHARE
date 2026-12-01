//! 共享应用层内核：请求追踪、会话与权限上下文、幂等边界、统一错误映射（00-foundation）。
//! 组员模块只读引用本 crate，严禁私自修改。

use share_domain::{AccountId, ErrorResponse};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct RequestContext {
    pub request_id: String,
    pub actor_account_id: Option<AccountId>,
    pub is_admin: bool,
    pub session_public_id: Option<Uuid>,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("unauthenticated: {0}")]
    Unauthenticated(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict ({code}): {message}")]
    Conflict { code: &'static str, message: String },
    #[error("unprocessable ({code}): {message}")]
    Unprocessable { code: &'static str, message: String },
    #[error("gone ({code}): {message}")]
    Gone { code: &'static str, message: String },
    #[error("unavailable ({code}): {message}")]
    Unavailable { code: &'static str, message: String, retryable: bool },
}

impl AppError {
    pub fn to_response(&self, request_id: impl Into<String>) -> ErrorResponse {
        let (code, message, retryable) = match self {
            Self::Unauthenticated(m) => ("UNAUTHENTICATED", m.clone(), false),
            Self::Forbidden(m) => ("FORBIDDEN", m.clone(), false),
            Self::NotFound(m) => ("NOT_FOUND", m.clone(), false),
            Self::Conflict { code, message } => (*code, message.clone(), false),
            Self::Unprocessable { code, message } => (*code, message.clone(), false),
            Self::Gone { code, message } => (*code, message.clone(), false),
            Self::Unavailable { code, message, retryable } => (*code, message.clone(), *retryable),
        };
        ErrorResponse {
            code: code.to_string(),
            message,
            request_id: request_id.into(),
            retryable,
            details: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_conflict_to_error_response() {
        let err = AppError::Conflict {
            code: "PORTAL_ALREADY_CLAIMED",
            message: "portal already has an active binding".into(),
        };
        let resp = err.to_response("req-42");
        assert_eq!(resp.code, "PORTAL_ALREADY_CLAIMED");
        assert_eq!(resp.request_id, "req-42");
        assert!(!resp.retryable);
    }
}
