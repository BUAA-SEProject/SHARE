use super::{VIEW_COLUMNS, di17_error, lock_admin_guard, require_admin};
use crate::account_audit::{account_audit, audit_text};
use crate::admin_inputs::{SetAccountStatusRequest, TargetStatus};
use crate::{AccountView, rate_limit::storage_error};
use axum::http::HeaderMap;
use serde_json::{Value, json};
use share_core::{AppError, extract_idempotency_key, verify_csrf_header};
use share_domain::AccountId;
use share_storage::{
    AuditLogInput, IdempotencyAcquire, IdempotencyScope, PgTx, StorageError, VerifiedSession,
    acquire_idempotency, complete_idempotency_in_tx, record_audit_in_tx, release_idempotency,
    sha256_hex,
};
use sqlx::PgPool;

const OP: &str = "set_account_status";

fn status_name(status: TargetStatus) -> &'static str {
    match status {
        TargetStatus::Active => "active",
        TargetStatus::Disabled => "disabled",
    }
}

struct Change<'a> {
    actor: &'a VerifiedSession,
    target: AccountId,
    request_id: &'a str,
}

impl Change<'_> {
    fn audit(&self, failure: Option<&'static str>, details: Value) -> AuditLogInput<'_> {
        let mut audit = account_audit(OP, audit_text(self.request_id), failure, details);
        audit.actor_kind = "account";
        audit.actor_account_db_id = Some(self.actor.account_db_id);
        audit.target_public_id = Some(self.target.0);
        audit
    }

    async fn reject<T>(
        &self,
        mut tx: PgTx<'_>,
        reason: &'static str,
        before_version: Option<i64>,
        error: AppError,
    ) -> Result<T, AppError> {
        let mut audit = self.audit(Some(reason), json!({}));
        audit.before_version = before_version;
        // An unauthenticated actor need not have an account row to reference.
        if matches!(error, AppError::Unauthenticated(_)) {
            audit.actor_kind = "system";
            audit.actor_account_db_id = None;
        }
        record_audit_in_tx(&mut tx, audit)
            .await
            .map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        Err(error)
    }

    async fn authorize(&self, db: &PgPool) -> Result<(), AppError> {
        let mut tx = db.begin().await.map_err(storage_error)?;
        match require_admin(&mut tx, self.actor, false).await {
            Ok(()) => tx.commit().await.map_err(storage_error),
            Err(e @ (AppError::Unauthenticated(_) | AppError::Forbidden(_))) => {
                self.reject(tx, "admin_required", None, e).await
            }
            Err(e) => Err(e),
        }
    }

    // Independent from the self-disable check. Under a genuine active administrator,
    // the two denials coincide when the target is the sole active administrator.
    async fn require_spare_admin<'db>(
        &self,
        mut tx: PgTx<'db>,
        version: i64,
    ) -> Result<PgTx<'db>, AppError> {
        let admins: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM accounts WHERE is_admin AND status = 'active'",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(storage_error)?;
        if admins <= 1 {
            return self
                .reject(
                    tx,
                    "last_admin_forbidden",
                    Some(version),
                    AppError::Forbidden("不能禁用最后一个有效管理员".into()),
                )
                .await;
        }
        Ok(tx)
    }

    async fn apply(
        &self,
        db: &PgPool,
        record_id: i64,
        request: &SetAccountStatusRequest,
    ) -> Result<AccountView, AppError> {
        let mut tx = db.begin().await.map_err(storage_error)?;
        lock_admin_guard(&mut tx).await?;
        // Lock order: global guard -> acting account -> target account -> target sessions.
        // At entry an inactive account is 401. An already-admitted administrator losing
        // authority while waiting for the guard loses this administrative race with 403.
        match require_admin(&mut tx, self.actor, true).await {
            Ok(()) => (),
            Err(AppError::Unauthenticated(_) | AppError::Forbidden(_)) => {
                return self
                    .reject(
                        tx,
                        "admin_authority_lost",
                        None,
                        AppError::Forbidden("管理员权限已失效".into()),
                    )
                    .await;
            }
            Err(e) => return Err(e),
        }
        let target: Option<(i64, String, bool, i64)> = sqlx::query_as(
            "SELECT id, status, is_admin, version FROM accounts WHERE public_id = $1 FOR UPDATE",
        )
        .bind(self.target.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_error)?;
        let Some((id, old_status, is_admin, version)) = target else {
            return self
                .reject(
                    tx,
                    "account_not_found",
                    None,
                    AppError::NotFound("账号不存在".into()),
                )
                .await;
        };
        let disabling = request.status() == TargetStatus::Disabled;
        if disabling && id == self.actor.account_db_id {
            return self
                .reject(
                    tx,
                    "self_disable_forbidden",
                    Some(version),
                    AppError::Forbidden("不能禁用自己".into()),
                )
                .await;
        }
        if disabling && is_admin && old_status == "active" {
            tx = self.require_spare_admin(tx, version).await?;
        }
        if request.expected_version() != version {
            return self
                .reject(
                    tx,
                    "version_conflict",
                    Some(version),
                    AppError::Conflict {
                        code: "VERSION_CONFLICT",
                        message: "账号版本已变更".into(),
                    },
                )
                .await;
        }
        // The only transition out of pending is email activation (states.json). Also
        // disallow pending -> disabled -> active as an indirect activation bypass.
        if old_status == "pending" {
            return self
                .reject(
                    tx,
                    "invalid_state_transition",
                    Some(version),
                    AppError::Conflict {
                        code: "INVALID_STATE_TRANSITION",
                        message: "账号尚未完成邮箱激活".into(),
                    },
                )
                .await;
        }
        let new_status = status_name(request.status());
        let row = sqlx::query(&format!(
            "UPDATE accounts SET status = $2, version = version + 1, updated_at = now()
             WHERE id = $1 AND version = $3 RETURNING {VIEW_COLUMNS}"
        ))
        .bind(id)
        .bind(new_status)
        .bind(request.expected_version())
        .fetch_one(&mut *tx)
        .await
        .map_err(storage_error)?;
        if disabling {
            sqlx::query(
                "UPDATE sessions SET revoked_at = now(), revoke_reason = 'account_disabled'
                         WHERE account_id = $1 AND revoked_at IS NULL",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?;
        }
        let view = AccountView::from_row(&row, Some(self.actor.account_public_id))
            .map_err(storage_error)?;
        let mut audit = self.audit(
            None,
            json!({"from_status": old_status, "to_status": new_status}),
        );
        audit.before_version = Some(version);
        audit.after_version = Some(view.version);
        audit.reason = Some(audit_text(request.reason()));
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

/// Request-facing adapter for an authenticated session. Check CSRF even for a DI17 replay.
/// No HTTP route is mounted at this stage.
pub async fn set_account_status_from_headers(
    db: &PgPool,
    actor: &VerifiedSession,
    target_id: AccountId,
    headers: &HeaderMap,
    request: SetAccountStatusRequest,
    request_id: &str,
) -> Result<AccountView, AppError> {
    verify_csrf_header(headers, actor)?;
    let key = extract_idempotency_key(headers)?;
    set_account_status(db, actor, target_id, &key, request, request_id).await
}

/// Transaction service. As for `change_password`, a request caller must first authenticate
/// the session and verify its CSRF header; use `set_account_status_from_headers` for the latter.
pub async fn set_account_status(
    db: &PgPool,
    actor: &VerifiedSession,
    target_id: AccountId,
    idempotency_key: &str,
    request: SetAccountStatusRequest,
    request_id: &str,
) -> Result<AccountView, AppError> {
    let change = Change {
        actor,
        target: target_id,
        request_id,
    };
    change.authorize(db).await?;
    let actor_key = format!("account:{}", actor.account_public_id.0);
    let target = target_id.0.to_string();
    // Lexicographic keys keep the canonical bytes independent of serde_json map features.
    let payload = json!({
        "expected_version": request.expected_version(),
        "reason": request.reason(),
        "status": status_name(request.status()),
        "target_id": target,
    });
    let hash = sha256_hex(&serde_json::to_vec(&payload).map_err(storage_error)?);
    let scope = IdempotencyScope {
        actor_key: &actor_key,
        operation_id: OP,
        target_id: &target,
        idempotency_key,
        request_hash: &hash,
    };
    match acquire_idempotency(db, scope).await {
        Ok(IdempotencyAcquire::Replayed { body, .. }) => {
            // Acquisition can wait behind another writer. Do not replay on stale authority.
            change.authorize(db).await?;
            serde_json::from_value(body).map_err(storage_error)
        }
        Ok(IdempotencyAcquire::Acquired(id)) => {
            let result = change.apply(db, id, &request).await;
            if result.is_err() {
                release_idempotency(db, id).await.map_err(di17_error)?;
            }
            result
        }
        Err(
            e @ (StorageError::IdempotencyKeyReused
            | StorageError::InvalidIdempotencyKey
            | StorageError::OperationInProgress),
        ) => {
            let error = di17_error(e);
            let reason = match &error {
                AppError::Conflict { .. } => "idempotency_key_reused",
                AppError::OperationInProgress(_) => "operation_in_progress",
                _ => "invalid_idempotency_key",
            };
            change
                .reject(
                    db.begin().await.map_err(storage_error)?,
                    reason,
                    None,
                    error,
                )
                .await
        }
        Err(e) => Err(di17_error(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use share_storage::ensure_initial_schema;
    use uuid::Uuid;

    #[test]
    fn audit_free_text_does_not_persist_addresses_or_credential_digests() {
        for input in [
            "please check a@example.test".to_owned(),
            format!("copied {}", "f".repeat(64)),
            "copied $argon2id$v=19$fixture".to_owned(),
        ] {
            assert_eq!(audit_text(&input), "[redacted]");
        }
        assert_eq!(audit_text("工单 702 已复核"), "工单 702 已复核");
    }

    // Exercise the count guard independently, without weakening entry authorization or
    // fabricating a second active admin to reach it through the public service.
    #[sqlx::test(migrations = false)]
    async fn last_admin_guard_counts_only_active_admins_and_commits_its_denial(db: PgPool) {
        ensure_initial_schema(&db).await.unwrap();
        sqlx::query("INSERT INTO accounts (username, username_lower, display_name, email, email_normalized,
            password_hash, status, is_admin) SELECT name, lower(name), name, name || '@example.test',
            lower(name) || '@example.test', 'unused', state, admin FROM (VALUES
            ('Sole','active',true), ('Inactive','disabled',true), ('Member','active',false)) AS a(name,state,admin)")
            .execute(&db).await.unwrap();
        let (id, public): (i64, Uuid) =
            sqlx::query_as("SELECT id, public_id FROM accounts WHERE username='Sole'")
                .fetch_one(&db)
                .await
                .unwrap();
        // This isolated guard uses only the actor identity for its audit, not session credentials.
        let actor = VerifiedSession {
            session_public_id: Uuid::nil(),
            account_db_id: id,
            account_public_id: AccountId(public),
            is_admin: true,
            csrf_token_hash: String::new(),
            idle_expires_at: Utc::now(),
            absolute_expires_at: Utc::now(),
        };
        let change = Change {
            actor: &actor,
            target: AccountId(public),
            request_id: "sole-guard",
        };
        let denied = change
            .require_spare_admin(db.begin().await.unwrap(), 1)
            .await;
        assert!(matches!(denied, Err(AppError::Forbidden(_))));
        let logged: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM audit_logs WHERE operation_id=$1
            AND request_id='sole-guard' AND actor_account_id=$2 AND target_public_id=$3 AND result='failed'
            AND reason='last_admin_forbidden' AND before_version=1 AND after_version IS NULL)")
            .bind(OP).bind(id).bind(public).fetch_one(&db).await.unwrap();
        assert!(logged);
    }
}
