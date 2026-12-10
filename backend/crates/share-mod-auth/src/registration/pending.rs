//! Registration staging. The caller owns the transaction: do not commit a pending
//! account before the activation delivery step has succeeded. No HTTP route here.
use super::RegisterRequest;
use crate::activation::{insert_activation_token, new_mail_token};
use crate::password::hash_password;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::{AccountId, AuditResult};
use share_storage::{AuditLogInput, CapabilitiesSnapshot, PgTx, record_audit_in_tx};
use uuid::Uuid;
use zeroize::Zeroizing;

fn storage_failure() -> AppError {
    AppError::Internal("注册存储失败".into())
}

/// No credentials in Debug, Serialize, a DB connection string or a query literal.
pub struct PreparedRegistration {
    username: String,
    display_name: String,
    email: String,
    email_key: String,
    password_phc: Zeroizing<String>,
    activation: Zeroizing<String>,
}

#[derive(Serialize)]
pub struct AccountPending {
    pub id: AccountId,
    status: &'static str,
    pub activation_expires_at: DateTime<Utc>,
    pub reservation_expires_at: DateTime<Utc>,
}

/// Only `view` may be serialized. The delivery material never belongs in an API response.
#[must_use]
pub struct PendingDelivery {
    pub view: AccountPending,
    recipient: String,
    activation: Zeroizing<String>,
}
impl PendingDelivery {
    pub fn recipient(&self) -> &str {
        &self.recipient
    }
    pub fn token_for_delivery(&self) -> &str {
        &self.activation
    }
}

/// Duplicate is a business outcome, not a broken transaction: the caller may
/// commit just its failure audit/counters, then return the HTTP conflict.
#[must_use]
pub enum RegistrationDecision {
    Pending(PendingDelivery),
    Duplicate,
}
impl RegistrationDecision {
    pub fn into_pending(self) -> Result<PendingDelivery, AppError> {
        match self {
            Self::Pending(delivery) => Ok(delivery),
            Self::Duplicate => Err(AppError::Conflict {
                code: "DUPLICATE",
                message: "用户名或邮箱已被占用".into(),
            }),
        }
    }
}

impl PreparedRegistration {
    /// Call after admission/rate checks and before opening the registration write transaction.
    pub async fn prepare(
        request: RegisterRequest,
        capabilities: &CapabilitiesSnapshot,
    ) -> Result<Self, AppError> {
        if !capabilities.registration {
            return Err(AppError::Unavailable {
                code: "CHANNEL_UNAVAILABLE",
                message: "注册渠道不可用".into(),
                retryable: false,
            });
        }
        let RegisterRequest {
            username,
            display_name,
            email,
            email_normalized: email_key,
            password,
        } = request;
        let password_phc = hash_password(Zeroizing::new(password)).await?;
        let activation = new_mail_token()?;
        Ok(Self {
            username,
            display_name,
            email,
            email_key,
            password_phc,
            activation,
        })
    }

    pub async fn stage_in_tx(
        self,
        tx: &mut PgTx<'_>,
        request_id: &str,
    ) -> Result<RegistrationDecision, AppError> {
        self.stage_in_tx_with_details(tx, request_id, json!({}))
            .await
    }

    /// For mail orchestration pass only `MailRatePermit::audit_details()`, never request fields.
    pub async fn stage_in_tx_with_details(
        self,
        tx: &mut PgTx<'_>,
        request_id: &str,
        details: Value,
    ) -> Result<RegistrationDecision, AppError> {
        // Keep the two business unique indexes as the concurrent authority. DO NOTHING
        // allows the duplicate branch to write a redacted audit in the same transaction.
        let account: Option<(i64,Uuid,DateTime<Utc>)> = sqlx::query_as(
            "INSERT INTO accounts (username,username_lower,display_name,email,email_normalized,password_hash) \
             VALUES ($1,lower($1),$2,$3,$4,$5) ON CONFLICT DO NOTHING \
             RETURNING id,public_id,created_at + interval '24 hours'"
        ).bind(&self.username).bind(&self.display_name).bind(&self.email).bind(&self.email_key)
         .bind(self.password_phc.as_str()).fetch_optional(&mut **tx).await.map_err(|_| storage_failure())?;
        let Some((internal_id, id, reservation_expires_at)) = account else {
            let duplicate: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE username_lower=lower($1) OR email_normalized=$2)")
                .bind(&self.username).bind(&self.email_key).fetch_one(&mut **tx).await.map_err(|_| storage_failure())?;
            if !duplicate {
                return Err(storage_failure());
            }
            register_audit(tx, request_id, None, details).await?;
            return Ok(RegistrationDecision::Duplicate);
        };
        let activation_expires_at =
            insert_activation_token(tx, internal_id, &self.activation).await?;
        register_audit(tx, request_id, Some(id), details).await?;
        Ok(RegistrationDecision::Pending(PendingDelivery {
            view: AccountPending {
                id: AccountId(id),
                status: "pending",
                activation_expires_at,
                reservation_expires_at,
            },
            recipient: self.email,
            activation: self.activation,
        }))
    }
}

async fn register_audit(
    tx: &mut PgTx<'_>,
    request_id: &str,
    id: Option<Uuid>,
    details: Value,
) -> Result<(), AppError> {
    record_audit_in_tx(
        tx,
        AuditLogInput {
            // Anonymous registration is system-mediated; do not create an actor FK
            // that prevents DI02 from cleaning up an abandoned pending account.
            actor_kind: "system",
            actor_account_db_id: None,
            operator_id: None,
            operation_id: "register",
            target_kind: "account",
            target_public_id: id,
            result: if id.is_some() {
                AuditResult::Succeeded
            } else {
                AuditResult::Failed
            },
            before_version: None,
            after_version: id.map(|_| 1),
            reason: if id.is_some() {
                None
            } else {
                Some("duplicate")
            },
            request_id,
            details,
        },
    )
    .await
    .map_err(|_| storage_failure())?;
    Ok(())
}
