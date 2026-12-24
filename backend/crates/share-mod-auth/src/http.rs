//! HTTP boundary for accounts, credentials and browser sessions.
use crate::admin_inputs::{AccountListParams, AccountPath, SetAccountStatusRequest};
use crate::auth_inputs::{
    ActivateAccountRequest, ChangePasswordRequest, ConfirmPasswordResetRequest, LoginRequest,
    RecoveryEmailRequest,
};
use crate::registration::{RegisterRequest, pending::AccountPending};
use crate::{
    AccountActive, AccountPage, AccountView, Acknowledgement, SessionView, activation, admin, mail,
    password_ops, sessions,
};
use axum::{
    Json,
    body::Bytes,
    extract::{FromRequest, FromRequestParts, Path, Request, State},
    http::{
        HeaderMap, HeaderValue, StatusCode, Uri,
        header::{CONTENT_TYPE, SET_COOKIE},
        request::Parts,
    },
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use share_core::{
    AppError, AppState, ClientIp, HEADER_CSRF_TOKEN, RequestId, SESSION_COOKIE_NAME,
    authenticate_request, extract_cookie_value, extract_idempotency_key, resolve_client_ip,
    verify_csrf_header,
};
use share_storage::{AppConfig, VerifiedSession};
use std::{convert::Infallible, net::IpAddr};
use uuid::Uuid;

pub(super) const MAX_JSON_BYTES: usize = 64 * 1024;

pub(super) struct StrictJson<T>(T);

fn invalid_json() -> AppError {
    AppError::BadRequest {
        code: "INVALID_JSON",
        message: "Invalid JSON request".into(),
    }
}

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for StrictJson<T> {
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let content_types = req.headers().get_all(CONTENT_TYPE);
        let mut types = content_types.iter();
        let json = types
            .next()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
        if !json || types.next().is_some() {
            return Err(invalid_json());
        }
        // Bytes enforces DefaultBodyLimit even for streams without Content-Length.
        let bytes = Bytes::from_request(req, state).await.map_err(|e| {
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                AppError::PayloadTooLarge("JSON body too large".into())
            } else {
                invalid_json()
            }
        })?;
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid_json())?;
        // Decode the original text so DTOs see duplicate keys. On a data error,
        // verify syntax to the very end: a bad field must not mask trailing garbage.
        serde_json::from_str(text).map(Self).map_err(|err| {
            if err.is_data() && serde_json::from_str::<&RawValue>(text).is_ok() {
                AppError::Unprocessable {
                    code: "INVALID_INPUT",
                    message: "Invalid request input".into(),
                }
            } else {
                invalid_json()
            }
        })
    }
}

pub(super) struct RequestMeta {
    id: String,
    ip: Option<IpAddr>,
}

fn request_id(parts: &Parts) -> String {
    parts
        .extensions
        .get::<RequestId>()
        .map_or_else(|| Uuid::new_v4().to_string(), |id| id.0.clone())
}

impl FromRequestParts<AppState> for RequestMeta {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Infallible> {
        let id = request_id(parts);
        let peer = parts.extensions.get::<ClientIp>().and_then(|ip| ip.0);
        let ip = resolve_client_ip(&parts.headers, peer, state.config.trust_proxy_headers);
        Ok(Self { id, ip })
    }
}

pub(super) async fn register(
    State(state): State<AppState>,
    meta: RequestMeta,
    StrictJson(req): StrictJson<RegisterRequest>,
) -> Result<(StatusCode, Json<AccountPending>), AppError> {
    let view = mail::register_with_mail(&state.pool, &state.config, req, meta.ip, &meta.id).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

pub(super) async fn activate(
    State(state): State<AppState>,
    meta: RequestMeta,
    StrictJson(req): StrictJson<ActivateAccountRequest>,
) -> Result<Json<AccountActive>, AppError> {
    activation::activate_account(&state.pool, req, &meta.id)
        .await
        .map(Json)
}

pub(super) async fn resend(
    State(state): State<AppState>,
    meta: RequestMeta,
    StrictJson(req): StrictJson<RecoveryEmailRequest>,
) -> Result<Json<Acknowledgement>, AppError> {
    activation::resend_activation(&state.pool, &state.config, req, meta.ip, &meta.id)
        .await
        .map(Json)
}

fn sensitive_header(value: &str) -> Result<HeaderValue, AppError> {
    let mut header = HeaderValue::from_str(value)
        .map_err(|_| AppError::Internal("Invalid session response header".into()))?;
    header.set_sensitive(true);
    Ok(header)
}

// Use exactly the same scope and transport policy when issuing and expiring the cookie.
fn session_cookie(config: &AppConfig, secret: Option<&str>) -> Result<HeaderValue, AppError> {
    let secure = !matches!(config.app_env.as_str(), "development" | "test")
        || config
            .public_base_url
            .as_deref()
            .is_some_and(|url| url.starts_with("https://"));
    let (value, max_age) = secret.map_or(("", 0), |s| (s, 43_200));
    let suffix = if secure { "; Secure" } else { "" };
    sensitive_header(&format!(
        "{SESSION_COOKIE_NAME}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{suffix}"
    ))
}

fn session_response(view: SessionView) -> Result<Response, AppError> {
    let csrf = sensitive_header(&view.csrf_token)?;
    let mut response = Json(view).into_response();
    response.headers_mut().insert(HEADER_CSRF_TOKEN, csrf);
    Ok(response)
}

pub(super) async fn login(
    State(state): State<AppState>,
    meta: RequestMeta,
    StrictJson(req): StrictJson<LoginRequest>,
) -> Result<Response, AppError> {
    let session = sessions::login(&state.pool, &state.config, req, meta.ip, &meta.id).await?;
    let cookie = session_cookie(&state.config, Some(session.cookie_secret()))?;
    let mut response = session_response(session.view)?;
    response.headers_mut().insert(SET_COOKIE, cookie);
    Ok(response)
}

pub(super) async fn get_session(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let secret = extract_cookie_value(&headers, SESSION_COOKIE_NAME)
        .ok_or_else(|| AppError::Unauthenticated("authentication required".into()))?;
    session_response(sessions::get_session(&state.pool, &state.config, secret).await?)
}

pub(super) async fn logout(
    State(state): State<AppState>,
    meta: RequestMeta,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, meta.id.clone()).await?;
    let session = ctx.require_session()?;
    verify_csrf_header(&headers, session)?;
    let ack = sessions::logout(&state.pool, session, &meta.id).await?;
    cleared_session_response(ack, &state.config)
}

fn cleared_session_response(
    ack: Acknowledgement,
    config: &AppConfig,
) -> Result<Response, AppError> {
    let mut response = Json(ack).into_response();
    response
        .headers_mut()
        .insert(SET_COOKIE, session_cookie(config, None)?);
    Ok(response)
}

pub(super) async fn request_password_reset(
    State(state): State<AppState>,
    meta: RequestMeta,
    StrictJson(req): StrictJson<RecoveryEmailRequest>,
) -> Result<Json<Acknowledgement>, AppError> {
    password_ops::request_password_reset(&state.pool, &state.config, req, meta.ip, &meta.id)
        .await
        .map(Json)
}

pub(super) async fn confirm_password_reset(
    State(state): State<AppState>,
    meta: RequestMeta,
    StrictJson(req): StrictJson<ConfirmPasswordResetRequest>,
) -> Result<Json<Acknowledgement>, AppError> {
    password_ops::confirm_password_reset(&state.pool, req, &meta.id)
        .await
        .map(Json)
}

// Check live authority before path/body validation or consulting the replay record.
pub(super) struct WriteAccess<const ADMIN: bool> {
    session: VerifiedSession,
    key: String,
    request_id: String,
}

impl<const ADMIN: bool> FromRequestParts<AppState> for WriteAccess<ADMIN> {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let ctx = authenticate_request(&state.pool, &parts.headers, request_id(parts)).await?;
        let session = if ADMIN {
            ctx.require_admin()?
        } else {
            ctx.require_session()?
        };
        verify_csrf_header(&parts.headers, session)?;
        Ok(Self {
            key: extract_idempotency_key(&parts.headers)?,
            session: session.clone(),
            request_id: ctx.request_id,
        })
    }
}

pub(super) async fn change_password(
    State(state): State<AppState>,
    access: WriteAccess<false>,
    StrictJson(req): StrictJson<ChangePasswordRequest>,
) -> Result<Response, AppError> {
    let ack = password_ops::change_password(
        &state.pool,
        &state.config,
        &access.session,
        &access.key,
        req,
        &access.request_id,
    )
    .await?;
    cleared_session_response(ack, &state.config)
}

pub(super) async fn list_accounts(
    State(state): State<AppState>,
    meta: RequestMeta,
    headers: HeaderMap,
    uri: Uri,
) -> Result<Json<AccountPage>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, meta.id).await?;
    let admin = ctx.require_admin()?;
    let params = AccountListParams::from_uri(&uri)?;
    admin::list_accounts(&state.pool, admin, params)
        .await
        .map(Json)
}

impl FromRequestParts<AppState> for AccountPath {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        Path::<Self>::from_request_parts(parts, state)
            .await
            .map(|Path(path)| path)
            .map_err(|_| AppError::Unprocessable {
                code: "INVALID_INPUT",
                message: "Invalid account ID".into(),
            })
    }
}

pub(super) async fn set_account_role(
    State(state): State<AppState>,
    access: WriteAccess<true>,
    path: AccountPath,
    StrictJson(req): StrictJson<crate::admin_inputs::SetAccountRoleRequest>,
) -> Result<Json<AccountView>, AppError> {
    crate::maintenance::set_account_role(
        &state.pool,
        &access.session,
        path.account_id,
        &access.key,
        req,
        &access.request_id,
    )
    .await
    .map(Json)
}

pub(super) async fn set_account_status(
    State(state): State<AppState>,
    access: WriteAccess<true>,
    path: AccountPath,
    StrictJson(req): StrictJson<SetAccountStatusRequest>,
) -> Result<Json<AccountView>, AppError> {
    admin::set_account_status(
        &state.pool,
        &access.session,
        path.account_id,
        &access.key,
        req,
        &access.request_id,
    )
    .await
    .map(Json)
}
