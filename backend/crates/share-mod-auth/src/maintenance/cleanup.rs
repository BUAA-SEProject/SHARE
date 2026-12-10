use crate::account_audit::{account_audit, audit_text};
use crate::rate_limit::storage_error;
use serde::Serialize;
use serde_json::json;
use share_core::AppError;
use share_storage::{PgTx, record_audit_in_tx};
use sqlx::{Acquire, PgPool};
use uuid::Uuid;

const OP: &str = "expire_pending_accounts";
const DUE: &str = "status = 'pending' AND created_at <= now() - interval '24 hours'";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PendingCleanupReport {
    pub scanned: u64,
    pub deleted: u64,
    pub skipped_associated: u64,
}

enum Outcome {
    NoLongerDue,
    Deleted,
    Associated(&'static str),
}

async fn try_delete(tx: &mut PgTx<'_>, id: i64) -> Result<Outcome, AppError> {
    let live: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE account_id = $1 AND revoked_at IS NULL
         AND idle_expires_at > now() AND absolute_expires_at > now())",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage_error)?;
    if live {
        return Ok(Outcome::Associated("active_session"));
    }

    // Nested SQLx transaction = SAVEPOINT. A restrictive FK is authoritative, including
    // references from other modules. Roll back any cascades before recording the anomaly.
    let mut savepoint = tx.begin().await.map_err(storage_error)?;
    let deletion = sqlx::query(&format!("DELETE FROM accounts WHERE id = $1 AND {DUE}"))
        .bind(id)
        .execute(&mut *savepoint)
        .await;
    match deletion {
        Ok(result) => {
            savepoint.commit().await.map_err(storage_error)?;
            Ok(if result.rows_affected() == 1 {
                Outcome::Deleted
            } else {
                Outcome::NoLongerDue
            })
        }
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            savepoint.rollback().await.map_err(storage_error)?;
            Ok(Outcome::Associated("business_association"))
        }
        Err(error) => Err(storage_error(error)),
    }
}

async fn clean_one(
    db: &PgPool,
    id: i64,
    public_id: Uuid,
    request_id: &str,
) -> Result<Outcome, AppError> {
    let mut tx = db.begin().await.map_err(storage_error)?;
    let locked = sqlx::query(&format!(
        "SELECT id FROM accounts WHERE id = $1 AND public_id = $2 AND {DUE} FOR UPDATE"
    ))
    .bind(id)
    .bind(public_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_error)?;
    if locked.is_none() {
        tx.commit().await.map_err(storage_error)?;
        return Ok(Outcome::NoLongerDue);
    }

    let outcome = try_delete(&mut tx, id).await?;
    let mut audit = match outcome {
        Outcome::Deleted => account_audit(OP, request_id, None, json!({})),
        Outcome::Associated(reason) => {
            tracing::warn!(
                target_account_id = %public_id,
                reason,
                "pending_account_cleanup_skipped_unexpected_association"
            );
            account_audit(OP, request_id, Some(reason), json!({"anomaly": true}))
        }
        Outcome::NoLongerDue => {
            tx.commit().await.map_err(storage_error)?;
            return Ok(outcome);
        }
    };
    audit.target_public_id = Some(public_id);
    record_audit_in_tx(&mut tx, audit)
        .await
        .map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Ok(outcome)
}

pub async fn expire_pending_accounts(
    db: &PgPool,
    request_id: &str,
) -> Result<PendingCleanupReport, AppError> {
    let candidates: Vec<(i64, Uuid)> = sqlx::query_as(&format!(
        "SELECT id, public_id FROM accounts WHERE {DUE} ORDER BY created_at ASC, id ASC"
    ))
    .fetch_all(db)
    .await
    .map_err(storage_error)?;
    let mut report = PendingCleanupReport {
        scanned: candidates.len() as u64,
        deleted: 0,
        skipped_associated: 0,
    };
    let request_id = audit_text(request_id);
    for (id, public_id) in candidates {
        match clean_one(db, id, public_id, request_id).await? {
            Outcome::Deleted => report.deleted += 1,
            Outcome::Associated(_) => report.skipped_associated += 1,
            Outcome::NoLongerDue => (),
        }
    }
    Ok(report)
}
