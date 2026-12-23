//! Internal maintenance operations. Trust in the deployment operator belongs at the CLI boundary.
//!
//! `expire-pending-accounts` (with or without `--once`) runs exactly one cleanup pass.
//! The deployment operator must arrange periodic invocation via cron, a systemd timer or a
//! container job and monitor its exit status. This module does not deploy or run a scheduler.

mod cleanup;
pub mod cli;
pub use cleanup::{PendingCleanupReport, expire_pending_accounts};

use crate::account_audit::{account_audit, audit_text};
use crate::admin::{VIEW_COLUMNS, di17_error, lock_admin_guard};
use crate::{AccountView, rate_limit::storage_error};
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::{AccountId, is_valid_idempotency_key};
use share_storage::{
    AuditLogInput, IdempotencyAcquire, IdempotencyScope, PgTx, StorageError, acquire_idempotency,
    complete_idempotency_in_tx, record_audit_in_tx, release_idempotency, sha256_hex,
};
use sqlx::PgPool;

const SET_ROLE: &str = "set_admin_role";

#[derive(Clone)]
pub struct SetAdminRoleCommand {
    target_id: AccountId,
    operator_id: String,
    is_admin: bool,
    reason: String,
    idempotency_key: String,
}

impl std::fmt::Debug for SetAdminRoleCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetAdminRoleCommand")
            .field("target_id", &self.target_id)
            .field("is_admin", &self.is_admin)
            .finish_non_exhaustive()
    }
}

impl SetAdminRoleCommand {
    pub fn new(
        target_id: AccountId,
        operator_id: impl AsRef<str>,
        is_admin: bool,
        reason: impl AsRef<str>,
        idempotency_key: impl AsRef<str>,
    ) -> Result<Self, AppError> {
        let raw_operator = operator_id.as_ref();
        let operator = raw_operator.trim();
        let reason = reason.as_ref().trim();
        let key = idempotency_key.as_ref();
        if raw_operator.chars().any(char::is_control)
            || raw_operator.contains(['\u{2028}', '\u{2029}'])
            || !(1..=128).contains(&operator.chars().count())
            || reason.contains('\0')
            || !(1..=1000).contains(&reason.chars().count())
            || !is_valid_idempotency_key(key)
        {
            return Err(AppError::Unprocessable {
                code: "INVALID_INPUT",
                message: "维护者、理由或幂等键无效".into(),
            });
        }
        Ok(Self {
            target_id,
            operator_id: operator.to_owned(),
            is_admin,
            reason: reason.to_owned(),
            idempotency_key: key.to_owned(),
        })
    }

    pub fn target_id(&self) -> AccountId {
        self.target_id
    }

    pub fn operator_id(&self) -> &str {
        &self.operator_id
    }

    pub fn is_admin(&self) -> bool {
        self.is_admin
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn idempotency_key(&self) -> &str {
        &self.idempotency_key
    }
}

struct RoleChange<'a> {
    command: &'a SetAdminRoleCommand,
    actor_key: String,
    request_id: &'a str,
}

impl RoleChange<'_> {
    fn audit(&self, failure: Option<&'static str>, details: Value) -> AuditLogInput<'_> {
        let mut audit = account_audit(SET_ROLE, audit_text(self.request_id), failure, details);
        audit.actor_kind = "operator";
        let operator = self.command.operator_id();
        // Retain attribution without copying an email address or pasted digest into the audit.
        audit.operator_id = Some(if audit_text(operator) == operator {
            operator
        } else {
            &self.actor_key
        });
        audit.target_public_id = Some(self.command.target_id().0);
        audit
    }

    async fn reject(
        &self,
        mut tx: PgTx<'_>,
        version: Option<i64>,
        reason: &'static str,
        error: AppError,
    ) -> Result<AccountView, AppError> {
        let mut audit = self.audit(Some(reason), json!({}));
        audit.before_version = version;
        record_audit_in_tx(&mut tx, audit)
            .await
            .map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        Err(error)
    }

    async fn apply(&self, db: &PgPool, record_id: i64) -> Result<AccountView, AppError> {
        let mut tx = db.begin().await.map_err(storage_error)?;
        lock_admin_guard(&mut tx).await?;
        let target: Option<(i64, String, bool, i64)> = sqlx::query_as(
            "SELECT id, status, is_admin, version FROM accounts WHERE public_id = $1 FOR UPDATE",
        )
        .bind(self.command.target_id().0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_error)?;
        let Some((id, status, was_admin, version)) = target else {
            return self
                .reject(
                    tx,
                    None,
                    "account_not_found",
                    AppError::NotFound("账号不存在".into()),
                )
                .await;
        };
        let grant = self.command.is_admin();
        if grant && status != "active" {
            return self
                .reject(
                    tx,
                    Some(version),
                    "account_not_active",
                    AppError::Conflict {
                        code: "INVALID_STATE_TRANSITION",
                        message: "只能授予已激活账号管理员角色".into(),
                    },
                )
                .await;
        }
        if !grant && was_admin && status == "active" {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM accounts WHERE is_admin AND status = 'active'",
            )
            .fetch_one(&mut *tx)
            .await
            .map_err(storage_error)?;
            if count <= 1 {
                return self
                    .reject(
                        tx,
                        Some(version),
                        "last_admin_forbidden",
                        AppError::Forbidden("不能收回最后一个有效管理员的角色".into()),
                    )
                    .await;
            }
        }
        if was_admin == grant {
            return self
                .reject(
                    tx,
                    Some(version),
                    "no_role_change",
                    AppError::Conflict {
                        code: "NO_ROLE_CHANGE",
                        message: "管理员角色未改变".into(),
                    },
                )
                .await;
        }

        let row = sqlx::query(&format!(
            "UPDATE accounts SET is_admin = $2, version = version + 1, updated_at = now()
             WHERE id = $1 RETURNING {VIEW_COLUMNS}"
        ))
        .bind(id)
        .bind(grant)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage_error)?;
        // A deployment operator is never the account itself, even for a nil public UUID.
        let view = AccountView::from_row(&row, None).map_err(storage_error)?;
        let mut audit = self.audit(
            None,
            json!({"from_is_admin": was_admin, "to_is_admin": grant}),
        );
        audit.reason = Some(audit_text(self.command.reason()));
        audit.before_version = Some(version);
        audit.after_version = Some(view.version);
        record_audit_in_tx(&mut tx, audit)
            .await
            .map_err(storage_error)?;
        let body = serde_json::to_value(&view).map_err(storage_error)?;
        complete_idempotency_in_tx(&mut tx, record_id, 200, &body)
            .await
            .map_err(di17_error)?;
        tx.commit().await.map_err(storage_error)?;
        Ok(view)
    }
}

pub async fn set_admin_role(
    db: &PgPool,
    command: SetAdminRoleCommand,
    request_id: &str,
) -> Result<AccountView, AppError> {
    let change = RoleChange {
        actor_key: format!(
            "operator:sha256:{}",
            sha256_hex(command.operator_id().as_bytes()),
        ),
        command: &command,
        request_id,
    };
    let target = command.target_id().0.to_string();
    let payload = json!({
        "is_admin": command.is_admin(),
        "reason": command.reason(),
        "target_id": target,
    });
    let hash = sha256_hex(&serde_json::to_vec(&payload).map_err(storage_error)?);
    let scope = IdempotencyScope {
        actor_key: &change.actor_key,
        operation_id: SET_ROLE,
        target_id: &target,
        idempotency_key: command.idempotency_key(),
        request_hash: &hash,
    };
    match acquire_idempotency(db, scope).await {
        Ok(IdempotencyAcquire::Replayed { body, .. }) => {
            serde_json::from_value(body).map_err(storage_error)
        }
        Ok(IdempotencyAcquire::Acquired(id)) => {
            // apply owns the business transaction; every returned failure releases the DI17 slot.
            let result = change.apply(db, id).await;
            if result.is_err() {
                release_idempotency(db, id).await.map_err(di17_error)?;
            }
            result
        }
        Err(error @ (StorageError::IdempotencyKeyReused | StorageError::OperationInProgress)) => {
            let reason = if matches!(error, StorageError::IdempotencyKeyReused) {
                "idempotency_key_reused"
            } else {
                "operation_in_progress"
            };
            let tx = db.begin().await.map_err(storage_error)?;
            change.reject(tx, None, reason, di17_error(error)).await
        }
        Err(error) => Err(di17_error(error)),
    }
}
