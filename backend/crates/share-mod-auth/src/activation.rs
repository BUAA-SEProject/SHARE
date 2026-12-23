//! DI02 activation services; no routes or session creation here.
use crate::account_audit::account_audit;
use crate::auth_inputs::{ActivateAccountRequest, RecoveryEmailRequest};
use crate::mail::{AuthMailer, SmtpAuthMailer, StagedMail, channel_unavailable, with_token_mail};
use crate::rate_limit::{AccountMailBucket, AccountMailOp, storage_error};
use chrono::{DateTime, Utc};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::json;
use share_core::AppError;
use share_domain::AccountId;
use share_storage::{AppConfig, PgTx, record_audit_in_tx, sha256_hex};
use sqlx::{Acquire, FromRow, PgPool};
use std::net::IpAddr;
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Serialize)]
pub struct AccountActive {
    pub id: AccountId,
    pub status: &'static str,
    pub username: String,
    pub display_name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acknowledgement {
    pub request_id: String,
    pub message: String,
}

pub(crate) fn new_mail_token() -> Result<Zeroizing<String>, AppError> {
    let mut bytes = Zeroizing::new([0; 32]);
    OsRng
        .try_fill_bytes(&mut *bytes)
        .map_err(|_| AppError::Internal("无法生成邮件凭据".into()))?;
    Ok(Zeroizing::new(hex::encode(&bytes[..])))
}

pub(crate) async fn insert_activation_token(
    tx: &mut PgTx<'_>,
    account_id: i64,
    token: &str,
) -> Result<DateTime<Utc>, AppError> {
    sqlx::query_scalar(
        "INSERT INTO auth_tokens (account_id,token_kind,token_hash,expires_at)
        VALUES ($1,'activation',$2,now()+interval '30 minutes') RETURNING expires_at",
    )
    .bind(account_id)
    .bind(sha256_hex(token.as_bytes()))
    .fetch_one(&mut **tx)
    .await
    .map_err(storage_error)
}

async fn invalidate_outstanding(tx: &mut PgTx<'_>, account_id: i64) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE auth_tokens SET invalidated_at=now() WHERE account_id=$1
        AND token_kind='activation' AND consumed_at IS NULL AND invalidated_at IS NULL",
    )
    .bind(account_id)
    .execute(&mut **tx)
    .await
    .map_err(storage_error)?;
    Ok(())
}

async fn reject(
    mut tx: PgTx<'_>,
    request_id: &str,
    reason: &'static str,
    error: AppError,
) -> Result<AccountActive, AppError> {
    let audit = account_audit("activate_account", request_id, Some(reason), json!({}));
    record_audit_in_tx(&mut tx, audit)
        .await
        .map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Err(error)
}

#[derive(FromRow)]
struct ActivationToken {
    id: i64,
    account_id: i64,
    token_kind: String,
    used: bool,
    expired: bool,
}

fn expired() -> AppError {
    AppError::Gone {
        code: "TOKEN_EXPIRED",
        message: "激活令牌已过期".into(),
    }
}

pub async fn activate_account(
    db: &PgPool,
    request: ActivateAccountRequest,
    request_id: &str,
) -> Result<AccountActive, AppError> {
    let key = sha256_hex(request.token_for_lookup().as_bytes());
    let mut tx = db.begin().await.map_err(storage_error)?;
    // All issuers/consumers lock the parent before its tokens. This also serializes
    // two distinct links for one account against a concurrent resend.
    sqlx::query(
        "SELECT id FROM accounts WHERE id=(SELECT account_id FROM auth_tokens
        WHERE token_hash=$1 AND token_kind='activation') FOR UPDATE",
    )
    .bind(&key)
    .execute(&mut *tx)
    .await
    .map_err(storage_error)?;
    let token: Option<ActivationToken> = sqlx::query_as(
        "SELECT id, account_id, token_kind, (consumed_at IS NOT NULL OR invalidated_at IS NOT NULL) AS used,
         expires_at <= statement_timestamp() AS expired FROM auth_tokens WHERE token_hash=$1 FOR UPDATE")
        .bind(key).fetch_optional(&mut *tx).await.map_err(storage_error)?;
    let Some(token) = token.filter(|t| t.token_kind == "activation") else {
        return reject(
            tx,
            request_id,
            "invalid_token",
            AppError::Unprocessable {
                code: "INVALID_TOKEN",
                message: "激活令牌无效".into(),
            },
        )
        .await;
    };
    if token.used {
        return reject(
            tx,
            request_id,
            "token_used",
            AppError::Conflict {
                code: "TOKEN_USED",
                message: "激活令牌已使用或失效".into(),
            },
        )
        .await;
    }
    if token.expired {
        return reject(tx, request_id, "token_expired", expired()).await;
    }
    // Savepoint: ACCOUNT_NOT_PENDING must undo consumption but commit its failure audit.
    let mut change = tx.begin().await.map_err(storage_error)?;
    let consumed = sqlx::query(
        "UPDATE auth_tokens SET consumed_at=now() WHERE id=$1
        AND consumed_at IS NULL AND invalidated_at IS NULL AND expires_at > now()
        AND expires_at > statement_timestamp()",
    )
    .bind(token.id)
    .execute(&mut *change)
    .await
    .map_err(storage_error)?;
    if consumed.rows_affected() != 1 {
        change.rollback().await.map_err(storage_error)?;
        return reject(tx, request_id, "token_expired", expired()).await;
    }
    let updated: Option<(Uuid, String, String, i64)> = sqlx::query_as(
        "UPDATE accounts SET status='active', version=version+1, updated_at=now()
         WHERE id=$1 AND status='pending' RETURNING public_id,username,display_name,version",
    )
    .bind(token.account_id)
    .fetch_optional(&mut *change)
    .await
    .map_err(storage_error)?;
    let Some((id, username, display_name, version)) = updated else {
        change.rollback().await.map_err(storage_error)?;
        return reject(
            tx,
            request_id,
            "account_not_pending",
            AppError::Conflict {
                code: "ACCOUNT_NOT_PENDING",
                message: "账号不是待激活状态".into(),
            },
        )
        .await;
    };
    change.commit().await.map_err(storage_error)?;
    invalidate_outstanding(&mut tx, token.account_id).await?;
    let mut audit = account_audit("activate_account", request_id, None, json!({}));
    audit.actor_kind = "account";
    audit.actor_account_db_id = Some(token.account_id);
    audit.target_public_id = Some(id);
    audit.before_version = Some(version - 1);
    audit.after_version = Some(version);
    record_audit_in_tx(&mut tx, audit)
        .await
        .map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Ok(AccountActive {
        id: AccountId(id),
        status: "active",
        username,
        display_name,
    })
}

fn check_channel(config: &AppConfig) -> Result<(), AppError> {
    if config.capabilities().registration && config.email_channel_ready() {
        Ok(())
    } else {
        Err(channel_unavailable())
    }
}

pub async fn resend_activation(
    db: &PgPool,
    config: &AppConfig,
    request: RecoveryEmailRequest,
    ip: Option<IpAddr>,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    check_channel(config)?;
    let mailer = SmtpAuthMailer::from_config(config)?;
    resend_activation_with_mailer(db, config, request, ip, request_id, &mailer).await
}

pub async fn resend_activation_with_mailer(
    db: &PgPool,
    config: &AppConfig,
    request: RecoveryEmailRequest,
    ip: Option<IpAddr>,
    request_id: &str,
    mailer: &impl AuthMailer,
) -> Result<Acknowledgement, AppError> {
    check_channel(config)?;
    let email = request.email_normalized();
    let bucket = AccountMailBucket::new(&config.app_secret, email, ip);
    let op = AccountMailOp::ResendActivation;
    with_token_mail(
        db,
        &bucket,
        op,
        request_id,
        mailer,
        async move |tx, details| {
            let account: Option<(i64, String, String)> = sqlx::query_as(
                "SELECT id,email,status FROM accounts WHERE email_normalized=$1 FOR UPDATE",
            )
            .bind(email)
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage_error)?;
            let ack = Acknowledgement {
                request_id: request_id.to_owned(),
                message: "若该邮箱对应未激活账号，我们将发送激活邮件".into(),
            };
            let staged = match account {
                Some((id, recipient, status)) if status == "pending" => {
                    invalidate_outstanding(tx, id).await?;
                    let token = new_mail_token()?;
                    insert_activation_token(tx, id, &token).await?;
                    StagedMail::Deliver {
                        recipient,
                        token,
                        value: ack,
                    }
                }
                _ => StagedMail::WithoutMail(Ok(ack)),
            };
            let audit = account_audit(op.operation_id(), request_id, None, details);
            record_audit_in_tx(tx, audit).await.map_err(storage_error)?;
            Ok(staged)
        },
    )
    .await
}
