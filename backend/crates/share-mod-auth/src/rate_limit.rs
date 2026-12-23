//! DI02/DI03: committed, counted account-mail audits are the only quota state.
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use share_core::AppError;
use share_domain::AuditResult;
use share_storage::{AuditLogInput, PgTx, record_audit_in_tx};
use std::net::IpAddr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AccountMailOp {
    Register,
    ResendActivation,
    RequestPasswordReset,
}

impl AccountMailOp {
    pub fn operation_id(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::ResendActivation => "resend_activation",
            Self::RequestPasswordReset => "request_password_reset",
        }
    }
}

pub(crate) fn digest(secret: &str, domain: &[u8], value: &str) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC key length");
    mac.update(domain);
    mac.update(value.as_bytes());
    mac.finalize().into_bytes().into()
}

pub(crate) fn storage_error(_: impl std::fmt::Display) -> AppError {
    // Driver errors (especially constraint violations) may contain sensitive row values.
    AppError::Internal("账号存储失败".into())
}

pub struct AccountMailBucket {
    email: [u8; 32],
    ip: Option<[u8; 32]>,
}

/// Use the permit in exactly one outcome audit before releasing the transaction locks.
#[must_use]
pub struct MailRatePermit<'a>(&'a AccountMailBucket);

impl MailRatePermit<'_> {
    pub fn audit_details(&self) -> Value {
        self.0.details(true)
    }
}

impl AccountMailBucket {
    /// `email_normalized` is the uniqueness key from RegisterRequest / RecoveryEmailRequest.
    pub fn new(app_secret: &str, email_normalized: &str, ip: Option<IpAddr>) -> Self {
        Self {
            email: digest(
                app_secret,
                b"share/account_mail/v1/email\0",
                email_normalized,
            ),
            ip: ip.map(|ip| {
                digest(
                    app_secret,
                    b"share/account_mail/v1/ip\0",
                    &ip.to_canonical().to_string(),
                )
            }),
        }
    }

    fn details(&self, counted: bool) -> Value {
        let mut details = json!({"rate_bucket": "account_mail", "rate_counted": counted,
            "email_hash": hex::encode(self.email)});
        if let Some(ip) = self.ip {
            details["ip_hash"] = hex::encode(ip).into();
        }
        details
    }

    pub(crate) fn lock_keys(&self) -> Vec<i64> {
        // A truncated-key collision only serializes unrelated requests. Counts use all 256 bits.
        let mut keys: Vec<_> = std::iter::once(&self.email)
            .chain(self.ip.as_ref())
            .map(|hash| i64::from_be_bytes(hash[..8].try_into().expect("SHA-256 prefix")))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// READ COMMITTED (PG default): count in a *new statement* after all locks are held.
    /// On RateLimited commit the denial audit; on any infrastructure error roll back.
    pub async fn check_in_tx(
        &self,
        tx: &mut PgTx<'_>,
        op: AccountMailOp,
        request_id: &str,
    ) -> Result<MailRatePermit<'_>, AppError> {
        for key in self.lock_keys() {
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(key)
                .execute(&mut **tx)
                .await
                .map_err(storage_error)?;
        }
        let denied: Option<(String, i64)> = sqlx::query_as(include_str!("rate_window.sql"))
            .bind(hex::encode(self.email))
            .bind(self.ip.map(hex::encode))
            .bind(op != AccountMailOp::Register)
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage_error)?;
        if let Some((kind, seconds)) = denied {
            let mut details = self.details(false);
            details["limit_kind"] = kind.into();
            failed_audit(tx, op, request_id, "rate_limited", details).await?;
            return Err(AppError::rate_limited(
                "账号邮件请求过于频繁",
                seconds.max(1) as u64,
            ));
        }
        Ok(MailRatePermit(self))
    }
}

pub(crate) async fn failed_audit(
    tx: &mut PgTx<'_>,
    op: AccountMailOp,
    request_id: &str,
    reason: &'static str,
    details: Value,
) -> Result<(), AppError> {
    record_audit_in_tx(
        tx,
        AuditLogInput {
            actor_kind: "system",
            actor_account_db_id: None,
            operator_id: None,
            operation_id: op.operation_id(),
            target_kind: "account",
            target_public_id: None,
            result: AuditResult::Failed,
            before_version: None,
            after_version: None,
            reason: Some(reason),
            request_id,
            details,
        },
    )
    .await
    .map_err(storage_error)?;
    Ok(())
}
