//! DI02 login gate. Credential checks and session issuance share the same account row lock.
mod rate;

use crate::account_audit::account_audit;
use crate::auth_inputs::LoginRequest;
use crate::password::{DUMMY_PHC, PasswordCheck, verify_password};
use crate::rate_limit::storage_error;
use chrono::{DateTime, Utc};
use rate::LoginIp;
use share_core::AppError;
use share_domain::AccountId;
use share_storage::{AppConfig, PgTx, record_audit_in_tx};
use sqlx::{Connection, FromRow, PgConnection, PgPool};
use std::net::IpAddr;
use uuid::Uuid;

/// Internal service result for 3.6, intentionally neither Debug nor Serialize.
pub struct VerifiedLoginAccount {
    pub account_db_id: i64,
    pub public_id: AccountId,
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub is_admin: bool,
    pub version: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct CurrentAccount {
    id: i64,
    public_id: Uuid,
    username: String,
    display_name: String,
    email: String,
    is_admin: bool,
    version: i64,
    created_at: DateTime<Utc>,
    status: String,
    password_hash: String,
    locked_seconds: Option<i64>,
}

fn invalid() -> AppError {
    AppError::Unauthenticated("账号或密码错误".into())
}

fn locked(remaining: i64) -> AppError {
    AppError::rate_limited("账号暂时锁定，请稍后重试", remaining.max(1) as u64)
}

async fn reject<T>(
    mut tx: PgTx<'_>,
    bucket: &LoginIp,
    request_id: &str,
    reason: &'static str,
    error: AppError,
) -> Result<T, AppError> {
    let audit = account_audit("login", request_id, Some(reason), bucket.details(true));
    record_audit_in_tx(&mut tx, audit)
        .await
        .map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Err(error)
}

pub async fn verify_login_credentials(
    db: &PgPool,
    config: &AppConfig,
    request: LoginRequest,
    ip: Option<IpAddr>,
    request_id: &str,
) -> Result<VerifiedLoginAccount, AppError> {
    with_verified_login(db, config, request, ip, request_id, async |_, account| {
        Ok((account, None))
    })
    .await
}

/// Run the success action under the account row lock. A returned session id changes
/// the target of the single counted audit from the verified account to that session.
pub(crate) async fn with_verified_login<T>(
    db: &PgPool,
    config: &AppConfig,
    request: LoginRequest,
    ip: Option<IpAddr>,
    request_id: &str,
    finish: impl AsyncFnOnce(&mut PgTx<'_>, VerifiedLoginAccount) -> Result<(T, Option<Uuid>), AppError>,
) -> Result<T, AppError> {
    let bucket = LoginIp::new(&config.app_secret, ip);
    let mut gate = bucket.admit(db, request_id).await?;
    let result = verify_admitted(gate.connection(), &bucket, &request, request_id, finish).await;
    gate.release(&bucket).await?;
    result
}

async fn verify_admitted<T>(
    conn: &mut PgConnection,
    bucket: &LoginIp,
    request: &LoginRequest,
    request_id: &str,
    finish: impl AsyncFnOnce(&mut PgTx<'_>, VerifiedLoginAccount) -> Result<(T, Option<Uuid>), AppError>,
) -> Result<T, AppError> {
    loop {
        let snapshot: Option<(i64, String, Option<i64>)> = sqlx::query_as(
            "SELECT id,password_hash,ceil(extract(epoch FROM locked_until - clock_timestamp()))::bigint
             FROM accounts WHERE username_lower=lower($1)")
            .bind(request.username()).fetch_optional(&mut *conn).await.map_err(storage_error)?;
        let Some((id, phc, remaining)) = snapshot else {
            verify_password(request.password_for_verification(), DUMMY_PHC).await?;
            let tx = conn.begin().await.map_err(storage_error)?;
            return reject(tx, bucket, request_id, "invalid_credentials", invalid()).await;
        };
        if let Some(s) = remaining.filter(|s| *s > 0) {
            let tx = conn.begin().await.map_err(storage_error)?;
            return reject(tx, bucket, request_id, "account_locked", locked(s)).await;
        }
        let check = verify_password(request.password_for_verification(), &phc).await?;
        let mut tx = conn.begin().await.map_err(storage_error)?;
        let current: Option<CurrentAccount> = sqlx::query_as(
            "SELECT id,public_id,username,display_name,email,is_admin,version,created_at,status,
             password_hash,ceil(extract(epoch FROM locked_until - clock_timestamp()))::bigint AS locked_seconds
             FROM accounts WHERE id=$1 FOR UPDATE")
            .bind(id).fetch_optional(&mut *tx).await.map_err(storage_error)?;
        let Some(account) = current else {
            return reject(tx, bucket, request_id, "invalid_credentials", invalid()).await;
        };
        if let Some(s) = account.locked_seconds.filter(|s| *s > 0) {
            return reject(tx, bucket, request_id, "account_locked", locked(s)).await;
        }
        if account.password_hash != phc {
            // Password changed or was upgraded while Argon2 ran. Never use a stale verdict.
            tx.rollback().await.map_err(storage_error)?;
            continue;
        }
        let PasswordCheck::Verified { replacement } = check else {
            // Already checked under the row lock: a non-null deadline here has expired.
            sqlx::query(
                "UPDATE accounts SET
                failed_login_count=CASE WHEN locked_until IS NOT NULL THEN 1
                                        ELSE least(failed_login_count+1,5) END,
                locked_until=CASE WHEN locked_until IS NULL AND failed_login_count>=4
                                  THEN statement_timestamp()+interval '15 minutes' END
                WHERE id=$1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?;
            return reject(tx, bucket, request_id, "invalid_credentials", invalid()).await;
        };
        match account.status.as_str() {
            "pending" => {
                return reject(
                    tx,
                    bucket,
                    request_id,
                    "account_pending",
                    AppError::Forbidden("账号尚未激活，请先完成邮箱激活".into()),
                )
                .await;
            }
            "disabled" => {
                return reject(
                    tx,
                    bucket,
                    request_id,
                    "account_disabled",
                    AppError::Forbidden("账号已被禁用".into()),
                )
                .await;
            }
            "active" => {}
            _ => return Err(AppError::Internal("无效账号状态".into())),
        }
        sqlx::query("UPDATE accounts SET failed_login_count=0, locked_until=NULL,
                password_hash=coalesce($2,password_hash), updated_at=statement_timestamp()
                WHERE id=$1 AND (failed_login_count<>0 OR locked_until IS NOT NULL OR $2 IS NOT NULL)")
            .bind(id).bind(replacement.as_ref().map(|phc| phc.as_str()))
            .execute(&mut *tx).await.map_err(storage_error)?;
        let mut audit = account_audit("login", request_id, None, bucket.details(true));
        audit.actor_kind = "account";
        audit.actor_account_db_id = Some(account.id);
        audit.target_public_id = Some(account.public_id);
        let verified = VerifiedLoginAccount {
            account_db_id: account.id,
            public_id: AccountId(account.public_id),
            username: account.username,
            display_name: account.display_name,
            email: account.email,
            is_admin: account.is_admin,
            version: account.version,
            created_at: account.created_at,
        };
        let (result, session_id) = finish(&mut tx, verified).await?;
        if let Some(id) = session_id {
            audit.target_kind = "session";
            audit.target_public_id = Some(id);
            audit.details["stage"] = "session".into();
        }
        record_audit_in_tx(&mut tx, audit)
            .await
            .map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        return Ok(result);
    }
}
