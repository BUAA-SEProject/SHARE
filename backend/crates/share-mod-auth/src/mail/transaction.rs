use super::{AuthMailer, SmtpAuthMailer, channel_unavailable, delivery_failed};
use crate::rate_limit::{AccountMailBucket, AccountMailOp, failed_audit, storage_error};
use crate::registration::{
    RegisterRequest,
    pending::{AccountPending, PreparedRegistration},
};
use serde_json::Value;
use share_core::AppError;
use share_storage::{AppConfig, PgTx};
use sqlx::{Connection, PgPool, Postgres, pool::PoolConnection};
use std::net::IpAddr;
use std::ops::AsyncFnOnce;
use std::time::Duration;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

/// 严格限制含 SMTP 阻塞的邮件事务最大并发数（最多占 4 个 PG 连接），
/// 防止高并发注册/找回密码或 SMTP 抖动耗尽整个 share-api 32 连接池。
static MAIL_TX_SLOTS: Semaphore = Semaphore::const_new(4);

/// The staging callback must write its single outcome audit with the supplied permit details.
/// WithoutMail commits an audited business decision (e.g. duplicate); a staging Err rolls back.
#[must_use]
pub enum StagedMail<T> {
    Deliver {
        recipient: String,
        token: Zeroizing<String>,
        value: T,
    },
    WithoutMail(Result<T, AppError>),
}

struct MailConnection {
    db: PoolConnection<Postgres>,
    retire: bool,
}

impl Drop for MailConnection {
    fn drop(&mut self) {
        if self.retire {
            // Never return session locks to the pool, even on cancellation or audit failure.
            self.db.close_on_drop();
        }
    }
}

/// Execute a token issuer inside the mail transaction. The issuer owns account/token policy;
/// this helper owns admission, delivery, commit, rollback and the separate SMTP failure audit.
/// It never acquires a second pool connection while holding the first.
pub async fn with_token_mail<T>(
    db: &PgPool,
    bucket: &AccountMailBucket,
    op: AccountMailOp,
    request_id: &str,
    mailer: &impl AuthMailer,
    stage: impl AsyncFnOnce(&mut PgTx<'_>, Value) -> Result<StagedMail<T>, AppError>,
) -> Result<T, AppError> {
    let _mail_slot = tokio::time::timeout(Duration::from_secs(3), MAIL_TX_SLOTS.acquire())
        .await
        .map_err(|_| AppError::Unavailable {
            code: "MAIL_SERVICE_BUSY",
            message: "邮件服务繁忙，请稍后重试".into(),
            retryable: true,
        })?
        .map_err(|_| delivery_failed())?;
    let mut conn = MailConnection {
        db: db.acquire().await.map_err(storage_error)?,
        retire: false,
    };
    let mut tx = conn.db.begin().await.map_err(storage_error)?;
    let permit = match bucket.check_in_tx(&mut tx, op, request_id).await {
        Ok(permit) => permit,
        Err(e @ AppError::RateLimited { .. }) => {
            tx.commit().await.map_err(storage_error)?;
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    let staged = stage(&mut tx, permit.audit_details()).await?;
    let result = match staged {
        StagedMail::WithoutMail(decision) => decision,
        StagedMail::Deliver {
            recipient,
            token,
            value,
        } => {
            let sent = match op {
                AccountMailOp::Register | AccountMailOp::ResendActivation => {
                    mailer.send_activation(&recipient, &token).await
                }
                AccountMailOp::RequestPasswordReset => {
                    mailer.send_password_reset(&recipient, &token).await
                }
            };
            if sent.is_err() {
                // Keep the SAME already-owned keys across the mandated rollback -> fresh tx
                // gap. Otherwise a waiter could spend our last slot before the failure audit.
                conn.retire = true;
                for key in bucket.lock_keys() {
                    sqlx::query("SELECT pg_advisory_lock($1)")
                        .bind(key)
                        .execute(&mut *tx)
                        .await
                        .map_err(storage_error)?;
                }
                tx.rollback().await.map_err(storage_error)?;
                let mut audit = conn.db.begin().await.map_err(storage_error)?;
                failed_audit(
                    &mut audit,
                    op,
                    request_id,
                    "smtp_delivery_failed",
                    permit.audit_details(),
                )
                .await?;
                audit.commit().await.map_err(storage_error)?;
                return Err(delivery_failed());
            }
            Ok(value)
        }
    };
    tx.commit().await.map_err(storage_error)?;
    result
}

/// DI02 registration service, not an HTTP route. Config and CPU work precede all database I/O.
pub async fn register_with_mail(
    db: &PgPool,
    config: &AppConfig,
    request: RegisterRequest,
    ip: Option<IpAddr>,
    request_id: &str,
) -> Result<AccountPending, AppError> {
    let capabilities = config.capabilities();
    if !capabilities.registration || !config.email_channel_ready() {
        return Err(channel_unavailable());
    }
    let mailer = SmtpAuthMailer::from_config(config)?;
    let bucket = AccountMailBucket::new(&config.app_secret, request.email_normalized(), ip);
    let prepared = PreparedRegistration::prepare(request, &capabilities).await?;
    with_token_mail(
        db,
        &bucket,
        AccountMailOp::Register,
        request_id,
        &mailer,
        async move |tx, details| {
            let decision = prepared
                .stage_in_tx_with_details(tx, request_id, details)
                .await?;
            Ok(match decision.into_pending() {
                Ok(delivery) => StagedMail::Deliver {
                    recipient: delivery.recipient().to_owned(),
                    token: Zeroizing::new(delivery.token_for_delivery().to_owned()),
                    value: delivery.view,
                },
                Err(duplicate) => StagedMail::WithoutMail(Err(duplicate)),
            })
        },
    )
    .await
}
