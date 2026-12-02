//! Registration staging. The caller owns the transaction: do not commit a pending
//! account before the activation delivery step has succeeded. No HTTP route here.
use super::RegisterRequest;
use argon2::{Algorithm, Argon2, Params, PasswordHasher, Version, password_hash::SaltString};
use chrono::{DateTime, Utc};
use rand_core::{OsRng, RngCore};
use serde::Serialize;
use share_core::AppError;
use share_domain::{AccountId, AuditResult};
use share_storage::{AuditLogInput, CapabilitiesSnapshot, PgTx, record_audit_in_tx, sha256_hex};
use tokio::sync::Semaphore;
use uuid::Uuid;
use zeroize::Zeroizing;

// PHC strings encode algorithm, version, parameters and a fresh 128-bit salt.
// Upgrade on verified login, not by hashing a stored PHC string a second time.
const MEMORY_KIB: u32 = 19 * 1024;
const PASSES: u32 = 2;
const LANES: u32 = 1;
static HASH_SLOTS: Semaphore = Semaphore::const_new(4);

fn storage_failure() -> AppError {
    AppError::Internal("注册存储失败".into())
}
fn crypto_failure() -> AppError {
    AppError::Internal("无法生成注册凭据".into())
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
        let password = Zeroizing::new(password);
        let slot = HASH_SLOTS
            .try_acquire()
            .map_err(|_| AppError::Unavailable {
                code: "HASH_CAPACITY",
                message: "密码服务繁忙".into(),
                retryable: true,
            })?;
        let password_phc = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let mut salt = [0u8; 16];
            OsRng
                .try_fill_bytes(&mut salt)
                .map_err(|_| crypto_failure())?;
            let salt = SaltString::encode_b64(&salt).map_err(|_| crypto_failure())?;
            let params =
                Params::new(MEMORY_KIB, PASSES, LANES, Some(32)).map_err(|_| crypto_failure())?;
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password(password.as_bytes(), &salt)
                .map(|phc| Zeroizing::new(phc.to_string()))
                .map_err(|_| crypto_failure())
        })
        .await
        .map_err(|_| crypto_failure())??;
        let mut entropy = Zeroizing::new([0u8; 32]);
        OsRng
            .try_fill_bytes(&mut *entropy)
            .map_err(|_| crypto_failure())?;
        let activation = Zeroizing::new(hex::encode(&entropy[..]));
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
            register_audit(tx, request_id, None).await?;
            return Ok(RegistrationDecision::Duplicate);
        };
        let activation_expires_at = sqlx::query_scalar(
            "INSERT INTO auth_tokens (account_id,token_kind,token_hash,expires_at) \
             VALUES ($1,'activation',$2,now()+interval '30 minutes') RETURNING expires_at",
        )
        .bind(internal_id)
        .bind(sha256_hex(self.activation.as_bytes()))
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| storage_failure())?;
        register_audit(tx, request_id, Some(id)).await?;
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
            details: serde_json::json!({}),
        },
    )
    .await
    .map_err(|_| storage_failure())?;
    Ok(())
}
