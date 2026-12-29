//! 共享应用层内核（00-foundation 冻结底座）。
//! 提供 AppState、统一 AppError -> HTTP 响应、X-Request-Id / Cache-Control: no-store 中间件、
//! Cookie 会话与 CSRF / Idempotency-Key 校验辅助，以及 7 个跨模块同事务 trait 与 `TxServices`。
//! 组员模块只读引用本 crate，严禁私自修改。

use axum::{
    Json,
    extract::{ConnectInfo, Request},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use share_domain::{AccountId, ErrorResponse, is_valid_idempotency_key};
use share_storage::{AppConfig, StorageError, VerifiedSession, lookup_active_session, sha256_hex};
use sqlx::PgPool;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use thiserror::Error;
use uuid::Uuid;

pub mod tx_handoffs;

use crate::tx_handoffs::TxServices;

pub const HEADER_REQUEST_ID: &str = "x-request-id";
pub const HEADER_CSRF_TOKEN: &str = "x-csrf-token";
pub const HEADER_IDEMPOTENCY_KEY: &str = "idempotency-key";
pub const SESSION_COOKIE_NAME: &str = "share_session";

/// 注入到 Axum Router 与后台工作进程的共享应用状态。
#[derive(Debug, Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<AppConfig>,
    pub tx_services: TxServices,
}

impl AppState {
    pub fn new(pool: PgPool, config: AppConfig) -> Self {
        Self::with_tx_services(pool, config, TxServices::unimplemented())
    }

    pub fn with_tx_services(pool: PgPool, config: AppConfig, tx_services: TxServices) -> Self {
        Self {
            pool,
            config: Arc::new(config),
            tx_services,
        }
    }
}

/// 每次请求注入到 Extensions 的追踪号。
#[derive(Debug, Clone)]
pub struct RequestId(pub String);

/// 每次请求由中间件从 TCP `ConnectInfo<SocketAddr>` 注入的直连来源 IP（供 DI02 限流按来源 IP 计数）。
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub Option<IpAddr>);

/// 提取客户端来源 IP：默认仅信任 TCP 对端地址，仅当 `trust_proxy_headers = true` 时回退读取 `X-Forwarded-For` 首跳。
pub fn resolve_client_ip(
    headers: &HeaderMap,
    peer_ip: Option<IpAddr>,
    trust_proxy_headers: bool,
) -> Option<IpAddr> {
    if trust_proxy_headers
        && let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(first) = xff.split(',').next().map(str::trim)
        && let Ok(parsed) = first.parse::<IpAddr>()
    {
        return Some(parsed);
    }
    peer_ip
}

/// 鉴权后的请求上下文（实时回查 PostgreSQL 会话与账号状态，不信任缓存角色，DI02/DI04）。
#[derive(Debug, Clone)]
pub struct RequestContext {
    pub request_id: String,
    pub session: Option<VerifiedSession>,
}

impl RequestContext {
    pub fn actor_account_id(&self) -> Option<AccountId> {
        self.session.as_ref().map(|s| s.account_public_id)
    }

    pub fn is_admin(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.is_admin)
    }

    pub fn require_session(&self) -> Result<&VerifiedSession, AppError> {
        self.session
            .as_ref()
            .ok_or_else(|| AppError::Unauthenticated("authentication required".to_string()))
    }

    pub fn require_admin(&self) -> Result<&VerifiedSession, AppError> {
        let sess = self.require_session()?;
        if !sess.is_admin {
            return Err(AppError::Forbidden("administrator role required".to_string()));
        }
        Ok(sess)
    }
}

/// 统一业务错误枚举，严格映射至契约 HTTP 状态码与 `ErrorResponse`。
#[derive(Debug, Error)]
pub enum AppError {
    #[error("bad request ({code}): {message}")]
    BadRequest { code: &'static str, message: String },
    #[error("unauthenticated: {0}")]
    Unauthenticated(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict ({code}): {message}")]
    Conflict { code: &'static str, message: String },
    #[error("operation in progress: {0}")]
    OperationInProgress(String),
    #[error("gone ({code}): {message}")]
    Gone { code: &'static str, message: String },
    #[error("payload too large: {0}")]
    PayloadTooLarge(String),
    #[error("unprocessable ({code}): {message}")]
    Unprocessable { code: &'static str, message: String },
    #[error("rate limited (retry after {retry_after_seconds}s): {message}")]
    RateLimited {
        message: String,
        retry_after_seconds: u64,
    },
    #[error("unavailable ({code}): {message}")]
    Unavailable {
        code: &'static str,
        message: String,
        retryable: bool,
    },
    #[error("internal error: {0}")]
    Internal(String),
}

/// 内部扩展标记：供请求追踪中间件把真实 `X-Request-Id` 同步写入 `ErrorResponse` JSON 正文。
#[derive(Debug, Clone)]
struct PendingErrorResponse(ErrorResponse);

impl AppError {
    pub fn rate_limited(message: impl Into<String>, retry_after_seconds: u64) -> Self {
        Self::RateLimited {
            message: message.into(),
            retry_after_seconds: retry_after_seconds.max(1),
        }
    }

    pub fn status_code(&self) -> StatusCode {
        match self {
            Self::BadRequest { .. } => StatusCode::BAD_REQUEST,
            Self::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Conflict { .. } | Self::OperationInProgress(_) => StatusCode::CONFLICT,
            Self::Gone { .. } => StatusCode::GONE,
            Self::PayloadTooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Unprocessable { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            Self::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Unavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn to_response(&self, request_id: impl Into<String>) -> ErrorResponse {
        let (code, message, retryable) = match self {
            Self::BadRequest { code, message } => (*code, message.clone(), false),
            Self::Unauthenticated(m) => ("UNAUTHENTICATED", m.clone(), false),
            Self::Forbidden(m) => ("FORBIDDEN", m.clone(), false),
            Self::NotFound(m) => ("NOT_FOUND", m.clone(), false),
            Self::Conflict { code, message } => (*code, message.clone(), false),
            Self::OperationInProgress(m) => ("OPERATION_IN_PROGRESS", m.clone(), true),
            Self::Gone { code, message } => (*code, message.clone(), false),
            Self::PayloadTooLarge(m) => ("PAYLOAD_TOO_LARGE", m.clone(), false),
            Self::Unprocessable { code, message } => (*code, message.clone(), false),
            Self::RateLimited { message, .. } => ("RATE_LIMITED", message.clone(), true),
            Self::Unavailable {
                code,
                message,
                retryable,
            } => (*code, message.clone(), *retryable),
            Self::Internal(_) => ("INTERNAL_ERROR", "internal server error".to_string(), true),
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

impl From<StorageError> for AppError {
    fn from(value: StorageError) -> Self {
        match value {
            StorageError::InvalidIdempotencyKey => Self::Unprocessable {
                code: "INVALID_IDEMPOTENCY_KEY",
                message: "Idempotency-Key must be 16-128 visible ASCII characters".to_string(),
            },
            StorageError::IdempotencyKeyReused => Self::Conflict {
                code: "IDEMPOTENCY_KEY_REUSED",
                message: "Idempotency-Key already used with different request payload".to_string(),
            },
            StorageError::OperationInProgress => Self::OperationInProgress(
                "Concurrent request with same Idempotency-Key is still in progress; retry shortly"
                    .to_string(),
            ),
            StorageError::MissingConfig(key) => Self::Unavailable {
                code: "CHANNEL_UNAVAILABLE",
                message: format!("Required service configuration missing: {key}"),
                retryable: false,
            },
            StorageError::Db(err) => {
                tracing::error!(error = %err, "database operation failed");
                Self::Internal("database failure".to_string())
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status_code();
        let retry_after = match &self {
            Self::RateLimited {
                retry_after_seconds,
                ..
            } => Some((*retry_after_seconds).max(1)),
            _ => None,
        };
        let fallback_id = Uuid::new_v4().to_string();
        let body = self.to_response(fallback_id);
        let mut resp = (status, Json(body.clone())).into_response();
        resp.extensions_mut().insert(PendingErrorResponse(body));
        if let Some(secs) = retry_after
            && let Ok(val) = HeaderValue::from_str(&secs.to_string())
        {
            resp.headers_mut().insert(header::RETRY_AFTER, val);
        }
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        );
        resp
    }
}

/// 统一请求追踪与 `Cache-Control: no-store` 中间件（不记录任何 Cookie、令牌或凭据，DI27）。
/// 当下游返回 `AppError` 时，自动将真实 `req_id` 同步注入 JSON `ErrorResponse.request_id`，保证头体一致。
pub async fn request_id_and_no_store_middleware(mut req: Request, next: Next) -> Response {
    let req_id = req
        .headers()
        .get(HEADER_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| (0x21..=0x7E).contains(&b)))
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let started = std::time::Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());
    req.extensions_mut().insert(RequestId(req_id.clone()));
    req.extensions_mut().insert(ClientIp(peer_ip));

    let mut resp = next.run(req).await;
    if let Some(PendingErrorResponse(mut err_body)) = resp.extensions_mut().remove::<PendingErrorResponse>() {
        let status = resp.status();
        let preserved_headers = resp.headers().clone();
        err_body.request_id = req_id.clone();
        let mut rebuilt = (status, Json(err_body)).into_response();
        for (name, value) in preserved_headers {
            if let Some(hname) = name
                && hname != header::CONTENT_LENGTH
                && hname != header::CONTENT_TYPE
            {
                rebuilt.headers_mut().append(hname, value);
            }
        }
        resp = rebuilt;
    }

    if let Ok(val) = HeaderValue::from_str(&req_id) {
        resp.headers_mut()
            .insert(HeaderName::from_static(HEADER_REQUEST_ID), val);
    }
    resp.headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));

    let latency_ms = started.elapsed().as_millis() as u64;
    let status = resp.status().as_u16();
    if latency_ms >= 1000 {
        tracing::warn!(
            request_id = %req_id,
            method = %method,
            path = %path,
            status,
            latency_ms,
            "http_request_slow"
        );
    } else {
        tracing::info!(
            request_id = %req_id,
            method = %method,
            path = %path,
            status,
            latency_ms,
            "http_request_completed"
        );
    }
    resp
}

/// 从请求头提取 Cookie 中的 `share_session` 凭据并回查 PostgreSQL 有效会话。
pub async fn authenticate_request(
    pool: &PgPool,
    headers: &HeaderMap,
    request_id: String,
) -> Result<RequestContext, AppError> {
    let session = match extract_cookie_value(headers, SESSION_COOKIE_NAME) {
        Some(raw_secret) => lookup_active_session(pool, raw_secret).await?,
        None => None,
    };
    Ok(RequestContext { request_id, session })
}

/// 校验写请求的 `X-CSRF-Token` 请求头与当前服务端会话匹配（ADR08 / DI02）。
pub fn verify_csrf_header(headers: &HeaderMap, session: &VerifiedSession) -> Result<(), AppError> {
    let token = headers
        .get(HEADER_CSRF_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Forbidden("missing X-CSRF-Token header".to_string()))?;

    if sha256_hex(token.as_bytes()) != session.csrf_token_hash {
        return Err(AppError::Forbidden("invalid X-CSRF-Token".to_string()));
    }
    Ok(())
}

/// 提取并校验 `Idempotency-Key`（DI17：16—128 个可见 ASCII 字符）。
pub fn extract_idempotency_key(headers: &HeaderMap) -> Result<String, AppError> {
    let key = headers
        .get(HEADER_IDEMPOTENCY_KEY)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .ok_or_else(|| AppError::Unprocessable {
            code: "MISSING_IDEMPOTENCY_KEY",
            message: "Idempotency-Key header is required".to_string(),
        })?;
    if !is_valid_idempotency_key(key) {
        return Err(AppError::Unprocessable {
            code: "INVALID_IDEMPOTENCY_KEY",
            message: "Idempotency-Key must be 16-128 visible ASCII characters".to_string(),
        });
    }
    Ok(key.to_string())
}

pub fn extract_cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        if kv.next()?.trim() == name {
            return kv.next().map(str::trim).filter(|v| !v.is_empty());
        }
    }
    None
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

    #[test]
    fn extracts_session_cookie_and_validates_idempotency_key() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("theme=dark; share_session=opaque_token_123"),
        );
        assert_eq!(
            extract_cookie_value(&headers, SESSION_COOKIE_NAME),
            Some("opaque_token_123")
        );

        headers.insert(
            HeaderName::from_static(HEADER_IDEMPOTENCY_KEY),
            HeaderValue::from_static("short"),
        );
        assert!(extract_idempotency_key(&headers).is_err());

        headers.insert(
            HeaderName::from_static(HEADER_IDEMPOTENCY_KEY),
            HeaderValue::from_static("idem-0123456789abcdef"),
        );
        assert_eq!(
            extract_idempotency_key(&headers).unwrap(),
            "idem-0123456789abcdef"
        );
    }
}
