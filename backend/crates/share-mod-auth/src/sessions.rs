//! DI02 / DI04 service operations. The HTTP layer alone receives the Cookie secret.
use crate::account_audit::account_audit;
use crate::activation::Acknowledgement;
use crate::auth_inputs::LoginRequest;
use crate::login::with_verified_login;
use crate::rate_limit::storage_error;
use chrono::{DateTime, Utc};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::json;
use share_core::AppError;
use share_domain::AccountId;
use share_storage::{
    AppConfig, PgTx, VerifiedSession, derive_csrf_token, lookup_active_session, record_audit_in_tx,
    sha256_hex,
};
use sqlx::{PgConnection, PgPool, Row, postgres::PgRow, types::Json};
use std::net::IpAddr;
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountView {
    pub id: AccountId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_bindings: Option<Vec<AccountBinding>>,
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub role: String,
    pub status: String,
    pub version: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountBinding {
    pub scholar_id: Uuid,
    pub scholar_name: String,
    pub publication_status: String,
    pub bound_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveBindingSummary {
    #[serde(default)]
    pub scholar_name: Option<String>,
    pub id: Uuid,
    pub scholar_id: Uuid,
    pub version: i64,
}

#[derive(Serialize)]
pub struct SessionView {
    pub account: AccountView,
    pub session_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub idle_expires_at: DateTime<Utc>,
    pub absolute_expires_at: DateTime<Utc>,
    pub active_bindings: Vec<ActiveBindingSummary>,
    pub csrf_token: String,
}

pub struct LoginSession {
    pub view: SessionView,
    cookie_secret: Zeroizing<String>,
}

impl LoginSession {
    pub fn cookie_secret(&self) -> &str {
        self.cookie_secret.as_str()
    }
}

fn invalid_session() -> AppError {
    AppError::Unauthenticated("会话无效或已过期".into())
}

impl AccountView {
    pub(crate) fn from_row(row: &PgRow, viewer: Option<AccountId>) -> Result<Self, sqlx::Error> {
        let id = AccountId(row.try_get("account_public_id")?);
        let email: String = row.try_get("email")?;
        Ok(Self {
            id,
            active_bindings: None,
            username: row.try_get("username")?,
            display_name: row.try_get("display_name")?,
            email: if Some(id) == viewer {
                email
            } else {
                crate::mask_email(&email)
            },
            role: if row.try_get("is_admin")? {
                "admin"
            } else {
                "researcher"
            }
            .into(),
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            created_at: row.try_get("account_created_at")?,
        })
    }
}

impl SessionView {
    fn from_row(row: PgRow, csrf_token: String) -> Result<Self, sqlx::Error> {
        Ok(Self {
            account: AccountView::from_row(
                &row,
                Some(AccountId(row.try_get("account_public_id")?)),
            )?,
            session_id: row.try_get("session_id")?,
            created_at: row.try_get("created_at")?,
            idle_expires_at: row.try_get("idle_expires_at")?,
            absolute_expires_at: row.try_get("absolute_expires_at")?,
            active_bindings: row
                .try_get::<Json<Vec<ActiveBindingSummary>>, _>("bindings")?
                .0,
            csrf_token,
        })
    }
}

/// One statement snapshot: do not combine a stale account/role with newer bindings.
async fn read_session_view(
    conn: &mut PgConnection,
    account_id: i64,
    session_id: Uuid,
    csrf_token: String,
) -> Result<SessionView, AppError> {
    let row = sqlx::query(
        "SELECT a.public_id AS account_public_id, a.username, a.display_name, a.email,
                a.is_admin, a.status, a.version, a.created_at AS account_created_at,
                t.public_id AS session_id, t.created_at, t.idle_expires_at, t.absolute_expires_at,
                COALESCE((SELECT jsonb_agg(jsonb_build_object('id', b.public_id,
                          'scholar_id', s.public_id, 'scholar_name',s.name, 'version', b.version) ORDER BY b.created_at, b.id)
                    FROM ownership_bindings b JOIN scholars s ON s.id = b.scholar_id
                    WHERE b.account_id = a.id AND b.status = 'active'), '[]'::jsonb) AS bindings
         FROM accounts a JOIN sessions t ON t.account_id = a.id
         WHERE a.id = $1 AND t.public_id = $2 AND a.status = 'active' AND t.revoked_at IS NULL
           AND t.idle_expires_at > statement_timestamp() AND t.absolute_expires_at > statement_timestamp()",
    )
    .bind(account_id)
    .bind(session_id)
    .fetch_optional(conn)
    .await
    .map_err(storage_error)?
    .ok_or_else(invalid_session)?;
    SessionView::from_row(row, csrf_token).map_err(storage_error)
}

/// Called only while the password-verified account is locked FOR UPDATE.
async fn issue_session(
    tx: &mut PgTx<'_>,
    account_id: i64,
    config: &AppConfig,
) -> Result<LoginSession, AppError> {
    // Reserve one slot: keep the newest four valid sessions, even if older data was over limit.
    sqlx::query(
        "UPDATE sessions SET revoked_at = statement_timestamp(), revoke_reason = 'session_limit'
         WHERE id IN (SELECT id FROM sessions WHERE account_id = $1 AND revoked_at IS NULL
           AND idle_expires_at > statement_timestamp() AND absolute_expires_at > statement_timestamp()
           ORDER BY created_at DESC, id DESC OFFSET 4) AND revoked_at IS NULL",
    )
    .bind(account_id)
    .execute(&mut **tx)
    .await
    .map_err(storage_error)?;

    let mut bytes = Zeroizing::new([0u8; 32]);
    OsRng
        .try_fill_bytes(&mut *bytes)
        .map_err(|_| AppError::Internal("无法生成会话凭据".into()))?;
    let cookie_secret = Zeroizing::new(hex::encode(&bytes[..]));
    let csrf_token = derive_csrf_token(&config.app_secret, &cookie_secret);
    // Stamp creation *after* acquiring the lock, not at the start of a waiting transaction.
    let session_id = sqlx::query_scalar(
        "INSERT INTO sessions (account_id, secret_hash, csrf_token_hash, created_at, last_seen_at,
                               idle_expires_at, absolute_expires_at)
         VALUES ($1, $2, $3, statement_timestamp(), statement_timestamp(),
                 statement_timestamp() + interval '30 minutes', statement_timestamp() + interval '12 hours')
         RETURNING public_id",
    )
    .bind(account_id)
    .bind(sha256_hex(cookie_secret.as_bytes()))
    .bind(sha256_hex(csrf_token.as_bytes()))
    .fetch_one(&mut **tx)
    .await
    .map_err(storage_error)?;
    let view = read_session_view(tx, account_id, session_id, csrf_token).await?;
    Ok(LoginSession {
        view,
        cookie_secret,
    })
}

pub async fn login(
    db: &PgPool,
    config: &AppConfig,
    request: LoginRequest,
    ip: Option<IpAddr>,
    request_id: &str,
) -> Result<LoginSession, AppError> {
    with_verified_login(db, config, request, ip, request_id, async |tx, account| {
        let session = issue_session(tx, account.account_db_id, config).await?;
        let id = session.view.session_id;
        Ok((session, Some(id)))
    })
    .await
}

pub async fn get_session(
    db: &PgPool,
    config: &AppConfig,
    raw_cookie_secret: &str,
) -> Result<SessionView, AppError> {
    let verified = lookup_active_session(db, raw_cookie_secret)
        .await
        .map_err(storage_error)?
        .ok_or_else(invalid_session)?;
    let csrf_token = derive_csrf_token(&config.app_secret, raw_cookie_secret);
    if sha256_hex(csrf_token.as_bytes()) != verified.csrf_token_hash {
        return Err(invalid_session());
    }
    let mut conn = db.acquire().await.map_err(storage_error)?;
    read_session_view(
        &mut conn,
        verified.account_db_id,
        verified.session_public_id,
        csrf_token,
    )
    .await
}

pub async fn logout(
    db: &PgPool,
    verified: &VerifiedSession,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    let mut tx = db.begin().await.map_err(storage_error)?;
    // Match login's account -> session lock order. The audit FK needs KEY SHARE
    // on the account anyway; taking it after the session can deadlock with eviction.
    sqlx::query("SELECT id FROM accounts WHERE id = $1 FOR KEY SHARE")
        .bind(verified.account_db_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_error)?
        .ok_or_else(invalid_session)?;
    let revoked = sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoke_reason = 'logout'
         WHERE public_id = $1 AND account_id = $2 AND revoked_at IS NULL",
    )
    .bind(verified.session_public_id)
    .bind(verified.account_db_id)
    .execute(&mut *tx)
    .await
    .map_err(storage_error)?;
    if revoked.rows_affected() != 1 {
        return Err(invalid_session());
    }
    let mut audit = account_audit("logout", request_id, None, json!({}));
    audit.actor_kind = "account";
    audit.actor_account_db_id = Some(verified.account_db_id);
    audit.target_kind = "session";
    audit.target_public_id = Some(verified.session_public_id);
    record_audit_in_tx(&mut tx, audit)
        .await
        .map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Ok(Acknowledgement {
        request_id: request_id.to_owned(),
        message: "已退出当前会话".into(),
    })
}
