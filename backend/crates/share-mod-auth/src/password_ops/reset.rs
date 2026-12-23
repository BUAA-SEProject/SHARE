use super::{PasswordOp, invalid_password, replace_password};
use crate::account_audit::account_audit;
use crate::activation::{Acknowledgement, new_mail_token};
use crate::auth_inputs::{ConfirmPasswordResetRequest, RecoveryEmailRequest};
use crate::mail::{AuthMailer, SmtpAuthMailer, StagedMail, channel_unavailable, with_token_mail};
use crate::password::hash_password;
use crate::rate_limit::{AccountMailBucket, AccountMailOp, storage_error};
use serde_json::json;
use share_core::AppError;
use share_storage::{AppConfig, PgTx, record_audit_in_tx, sha256_hex};
use sqlx::{FromRow, PgPool};
use std::net::IpAddr;
use zeroize::Zeroizing;

fn check_channel(config: &AppConfig) -> Result<(), AppError> {
    if !config.maintenance_mode && config.email_channel_ready() {
        Ok(())
    } else {
        Err(channel_unavailable())
    }
}

async fn invalidate_outstanding(tx: &mut PgTx<'_>, account: i64) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE auth_tokens SET invalidated_at=now() WHERE account_id=$1
         AND token_kind='password_reset' AND consumed_at IS NULL AND invalidated_at IS NULL",
    )
    .bind(account)
    .execute(&mut **tx)
    .await
    .map_err(storage_error)?;
    Ok(())
}

pub async fn request_password_reset(
    db: &PgPool,
    config: &AppConfig,
    request: RecoveryEmailRequest,
    ip: Option<IpAddr>,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    check_channel(config)?;
    let mailer = SmtpAuthMailer::from_config(config)?;
    request_password_reset_with_mailer(db, config, request, ip, request_id, &mailer).await
}

pub async fn request_password_reset_with_mailer(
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
    let op = AccountMailOp::RequestPasswordReset;
    with_token_mail(db, &bucket, op, request_id, mailer, async move |tx, details| {
        let account: Option<(i64, String)> = sqlx::query_as(
            "SELECT id,email FROM accounts WHERE email_normalized=$1 AND status='active' FOR UPDATE",
        )
        .bind(email)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage_error)?;
        let ack = Acknowledgement {
            request_id: request_id.to_owned(),
            message: "若账号可恢复，将发送邮件".into(),
        };
        let staged = if let Some((id, recipient)) = account {
            invalidate_outstanding(tx, id).await?;
            let token = new_mail_token()?;
            sqlx::query(
                "INSERT INTO auth_tokens (account_id, token_kind, token_hash, expires_at)
                 VALUES ($1,'password_reset',$2,now()+interval '15 minutes')",
            )
            .bind(id)
            .bind(sha256_hex(token.as_bytes()))
            .execute(&mut **tx)
            .await
            .map_err(storage_error)?;
            StagedMail::Deliver {
                recipient,
                token,
                value: ack,
            }
        } else {
            StagedMail::WithoutMail(Ok(ack))
        };
        let audit = account_audit(op.operation_id(), request_id, None, details);
        record_audit_in_tx(tx, audit)
            .await
            .map_err(storage_error)?;
        Ok(staged)
    })
    .await
}

const PROOF: &str = "SELECT t.id, t.account_id, a.username, a.status='active' AS active,
    t.consumed_at IS NOT NULL OR t.invalidated_at IS NOT NULL AS used,
    t.expires_at <= statement_timestamp() AS expired
    FROM auth_tokens t JOIN accounts a ON a.id=t.account_id
    WHERE t.token_hash=$1 AND t.token_kind='password_reset'";

#[derive(FromRow)]
struct Proof {
    id: i64,
    account_id: i64,
    username: String,
    active: bool,
    used: bool,
    expired: bool,
}

enum Denial {
    Invalid,
    Used,
    Expired,
    Inactive,
    Password,
}

impl Denial {
    async fn reject(self, mut tx: PgTx<'_>, request_id: &str) -> Result<Acknowledgement, AppError> {
        let (reason, error) = match self {
            Self::Invalid => (
                "invalid_token",
                AppError::Unprocessable {
                    code: "INVALID_TOKEN",
                    message: "重置令牌无效".into(),
                },
            ),
            Self::Used => (
                "token_used",
                AppError::Conflict {
                    code: "TOKEN_USED",
                    message: "重置令牌已使用或失效".into(),
                },
            ),
            Self::Expired => (
                "token_expired",
                AppError::Gone {
                    code: "TOKEN_EXPIRED",
                    message: "重置令牌已过期".into(),
                },
            ),
            Self::Inactive => (
                "account_not_active",
                AppError::Forbidden("账号不可重置".into()),
            ),
            Self::Password => ("invalid_input", invalid_password()),
        };
        let audit = account_audit(
            PasswordOp::Reset.operation_id(),
            request_id,
            Some(reason),
            json!({}),
        );
        record_audit_in_tx(&mut tx, audit)
            .await
            .map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        Err(error)
    }
}

fn validate(
    proof: Option<Proof>,
    request: &ConfirmPasswordResetRequest,
) -> Result<(Proof, &str), Denial> {
    let proof = proof.ok_or(Denial::Invalid)?;
    if proof.used {
        return Err(Denial::Used);
    }
    if proof.expired {
        return Err(Denial::Expired);
    }
    if !proof.active {
        return Err(Denial::Inactive);
    }
    let new_password = request
        .new_password_for(&proof.username)
        .ok_or(Denial::Password)?;
    Ok((proof, new_password))
}

pub async fn confirm_password_reset(
    db: &PgPool,
    request: ConfirmPasswordResetRequest,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    let digest = sha256_hex(request.token_for_lookup().as_bytes());
    let snapshot = sqlx::query_as(PROOF)
        .bind(&digest)
        .fetch_optional(db)
        .await
        .map_err(storage_error)?;
    let (snapshot, new_password) = match validate(snapshot, &request) {
        Ok(valid) => valid,
        Err(denial) => {
            let tx = db.begin().await.map_err(storage_error)?;
            return denial.reject(tx, request_id).await;
        }
    };
    let phc = hash_password(Zeroizing::new(new_password.to_owned())).await?;

    // Match the issuer's account -> token lock order. Re-read after waiting for the parent;
    // neither the unlocked proof nor the transaction start time grants permission to consume.
    let mut tx = db.begin().await.map_err(storage_error)?;
    sqlx::query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(snapshot.account_id)
        .execute(&mut *tx)
        .await
        .map_err(storage_error)?;
    let locked_sql = format!("{PROOF} AND a.id=$2 FOR UPDATE OF t");
    let locked = sqlx::query_as(&locked_sql)
        .bind(&digest)
        .bind(snapshot.account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_error)?;
    let (token, _) = match validate(locked, &request) {
        Ok(valid) => valid,
        Err(denial) => return denial.reject(tx, request_id).await,
    };
    let consumed = sqlx::query(
        "UPDATE auth_tokens SET consumed_at=now() WHERE id=$1 AND consumed_at IS NULL
         AND invalidated_at IS NULL AND expires_at > now() AND expires_at > statement_timestamp()",
    )
    .bind(token.id)
    .execute(&mut *tx)
    .await
    .map_err(storage_error)?;
    if consumed.rows_affected() != 1 {
        return Denial::Expired.reject(tx, request_id).await;
    }
    invalidate_outstanding(&mut tx, token.account_id).await?;
    let ack = replace_password(
        &mut tx,
        token.account_id,
        &phc,
        PasswordOp::Reset,
        request_id,
    )
    .await?;
    tx.commit().await.map_err(storage_error)?;
    Ok(ack)
}
