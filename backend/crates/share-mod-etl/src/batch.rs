//! ADR02. Internal collector operations only. A verified source is paired
//! with the opaque reference already written to the private object store.
use crate::source::PreparedSource;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use share_core::{AppError, AppState};
use share_domain::TaskId;
use uuid::Uuid;

/// Captured before fetching. Never borrow a replacement worker's lease.
#[derive(Clone, Copy)]
pub struct Execution {
    pub task_id: TaskId,
    pub execution_version: i64,
    pub lease_token: Uuid,
}

/// Only constructed by the collector from verified envelopes and its paging
/// state. No wire decoder or HTTP handler accepts this capability.
pub struct Batch {
    pub batch_seq: i32,
    pub source_envelopes: Vec<(PreparedSource, String)>,
    pub cursor: Option<String>,
    pub last: bool,
}

#[derive(Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BatchResult {
    pub task_id: TaskId,
    pub processed_count: i32,
    pub new_count: i32,
    pub updated_count: i32,
    pub duplicate_count: i32,
    pub quarantined_count: i32,
    pub quarantine_reason_counts: Value,
    pub auxiliary_entity_counts: Value,
    pub committed_cursor: String,
    pub saved_at: DateTime<Utc>,
    pub publication_pending: bool,
}

#[path = "batch_receipt.rs"]
mod receipt;

use crate::{
    ingest::{self, IngestError},
    source::SaveError,
};
use serde_json::json;
use share_core::tx_handoffs::TaskFailureUpdate;
use share_domain::AuditResult;
use share_storage::{AuditLogInput, PgTx, record_audit_in_tx};

fn storage_error() -> AppError {
    AppError::Unavailable {
        code: "STORAGE_FAILURE",
        message: "批次存储失败".into(),
        retryable: true,
    }
}

fn stale() -> AppError {
    AppError::Conflict {
        code: "STOPPED_OR_STALE_EXECUTION",
        message: "任务执行已失效或批号不连续".into(),
    }
}

fn ingest_error(err: IngestError) -> AppError {
    match err {
        IngestError::Source(SaveError::TaskMismatch) => stale(),
        IngestError::Source(SaveError::InvalidObjectKey | SaveError::VersionOverflow) => {
            AppError::Unavailable {
                code: "STORAGE_FAILURE",
                message: "来源存储引用或版本无效".into(),
                retryable: false,
            }
        }
        _ => storage_error(),
    }
}

// The task row stays unlocked during ingestion so a stop can take effect.
// Lock it only at the commit boundary and re-read the wall clock after any wait.
#[derive(sqlx::FromRow)]
struct ActiveTask {
    id: i64,
    batch_size: i32,
    version: i64,
    lease_until: DateTime<Utc>,
}

async fn active(
    tx: &mut PgTx<'_>,
    exec: Execution,
    seq: i32,
    lock: bool,
) -> Result<ActiveTask, AppError> {
    let mut sql = String::from(
        "SELECT t.id,t.batch_size,t.version,t.lease_until FROM collection_tasks t
         JOIN data_sources d ON d.id=t.source_id
         WHERE t.public_id=$1 AND t.execution_version=$2 AND t.lease_token=$3
           AND t.status='running' AND d.status='enabled' AND t.lease_until>clock_timestamp()
           AND $4::bigint=1+COALESCE((SELECT max(batch_seq)::bigint
                  FROM collection_batch_receipts WHERE task_id=t.id),0)",
    );
    if lock {
        sql.push_str(" FOR SHARE OF d FOR NO KEY UPDATE OF t");
    }
    let task = sqlx::query_as::<_, ActiveTask>(&sql)
        .bind(exec.task_id.into_inner())
        .bind(exec.execution_version)
        .bind(exec.lease_token)
        .bind(seq)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| storage_error())?
        .ok_or_else(stale)?;
    if lock {
        task.check_deadline(tx).await?;
    }
    Ok(task)
}

impl ActiveTask {
    async fn check_deadline(&self, tx: &mut PgTx<'_>) -> Result<(), AppError> {
        if !sqlx::query_scalar::<_, bool>("SELECT clock_timestamp() < $1")
            .bind(self.lease_until)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| storage_error())?
        {
            return Err(stale());
        }
        Ok(())
    }

    // Even while this transaction holds the task lock, a writer in this
    // transaction may change the lease. Validate the row it actually left.
    async fn check_progress(&self, tx: &mut PgTx<'_>, exec: Execution) -> Result<(), AppError> {
        let valid = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM collection_tasks t
              JOIN data_sources d ON d.id=t.source_id
              WHERE t.id=$1 AND t.public_id=$2 AND t.execution_version=$3
                AND t.lease_token=$4 AND t.lease_until>clock_timestamp()
                AND t.status='running' AND d.status='enabled')",
        )
        .bind(self.id)
        .bind(exec.task_id.into_inner())
        .bind(exec.execution_version)
        .bind(exec.lease_token)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| storage_error())?;
        if !valid {
            return Err(stale());
        }
        Ok(())
    }

    fn check_size(&self, n: usize) -> Result<(), AppError> {
        if n > 1000 || n > self.batch_size as usize {
            return Err(AppError::Unprocessable {
                code: "INVALID_INPUT",
                message: "超过批次大小".into(),
            });
        }
        Ok(())
    }
}

async fn audit(
    tx: &mut PgTx<'_>,
    exec: Execution,
    seq: i32,
    task: &ActiveTask,
    result: AuditResult,
    reason: &str,
    summary: Value,
) -> Result<(), AppError> {
    // Task versions can advance more than once on the last page.
    let version: i64 = sqlx::query_scalar("SELECT version FROM collection_tasks WHERE id=$1")
        .bind(task.id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| storage_error())?;
    record_audit_in_tx(
        tx,
        AuditLogInput {
            actor_kind: "system",
            actor_account_db_id: None,
            operator_id: None,
            operation_id: "process_batch",
            target_kind: "collection_task",
            target_public_id: Some(exec.task_id.into_inner()),
            result,
            before_version: Some(task.version),
            after_version: Some(version),
            reason: Some(reason),
            request_id: &exec.task_id.into_inner().to_string(),
            details: json!({"actor":"source_worker","batch_seq":seq,
            "execution_version":exec.execution_version,"summary":summary}),
        },
    )
    .await
    .map_err(|_| storage_error())?;
    Ok(())
}

async fn apply(
    tx: &mut PgTx<'_>,
    state: &AppState,
    exec: Execution,
    batch: Batch,
) -> Result<BatchResult, AppError> {
    let seq = batch.batch_seq;
    if let Some(saved) = receipt::lock_and_replay(tx, exec, seq).await? {
        return Ok(saved);
    }
    let n = batch.source_envelopes.len();
    active(tx, exec, seq, false).await?.check_size(n)?;
    let mut counts = receipt::Counts::default();
    for (source, key) in batch.source_envelopes {
        let kind = source.kind_name();
        let out = ingest::ingest(tx, exec.task_id, source, &key)
            .await
            .map_err(ingest_error)?;
        // The next observation may change the same object again.
        let published = events::publish(tx, &out)
            .await
            .map_err(|_| storage_error())?;
        counts.add(kind, &out, published)?;
        for input in out.reviews {
            state
                .tx_services
                .review_case
                .open_auto_case(tx, input)
                .await?;
        }
    }
    let progress = counts.progress(exec, batch.cursor);
    let task = active(tx, exec, seq, true).await?;
    task.check_size(n)?;
    let saved = receipt::save(tx, exec, seq, task.id, &progress).await?;
    let owner = &state.tx_services.collection_task;
    owner.commit_batch_progress(tx, progress).await?;
    if batch.last {
        task.check_progress(tx, exec).await?;
        owner
            .mark_task_succeeded(tx, exec.task_id, exec.execution_version, exec.lease_token)
            .await?;
    }
    audit(
        tx,
        exec,
        seq,
        &task,
        AuditResult::Succeeded,
        "batch_committed",
        json!({
            "processed":saved.processed_count,"new":saved.new_count,"updated":saved.updated_count,
            "duplicate":saved.duplicate_count,"quarantined":saved.quarantined_count,
            "reasons":saved.quarantine_reason_counts,"auxiliary":saved.auxiliary_entity_counts,
            "last":batch.last
        }),
    )
    .await?;
    if batch.last {
        // Success clears the lease, so bound finalization by its prior expiry.
        task.check_deadline(tx).await?;
    } else {
        task.check_progress(tx, exec).await?;
    }
    Ok(saved)
}

/// A failed transaction has released its lock. A competing worker may have
/// committed this batch in the meantime, or COMMIT may have lost its reply.
/// Prefer the saved receipt and never fail a newer execution.
async fn report_failure(
    state: &AppState,
    exec: Execution,
    seq: i32,
    err: AppError,
) -> Result<BatchResult, AppError> {
    let (code, retryable) = match &err {
        AppError::Unavailable {
            code: "TX_HANDOFF_NOT_IMPLEMENTED",
            ..
        } => ("TX_HANDOFF_NOT_IMPLEMENTED", false),
        AppError::Unavailable { retryable, .. } => ("STORAGE_FAILURE", *retryable),
        AppError::Conflict { .. } | AppError::Unprocessable { .. } => return Err(err),
        _ => ("STORAGE_FAILURE", true),
    };
    let mut tx = state.pool.begin().await.map_err(|_| storage_error())?;
    if let Some(saved) = receipt::lock_and_replay(&mut tx, exec, seq).await? {
        tx.commit().await.map_err(|_| storage_error())?;
        return Ok(saved);
    }
    let task = active(&mut tx, exec, seq, true).await?;
    let message = "批次未提交";
    state
        .tx_services
        .collection_task
        .mark_task_failed_or_retrying(
            &mut tx,
            TaskFailureUpdate {
                task_id: exec.task_id,
                expected_execution_version: exec.execution_version,
                lease_token: exec.lease_token,
                retryable,
                error_code: code.into(),
                error_message: message.into(),
            },
        )
        .await?;
    audit(
        &mut tx,
        exec,
        seq,
        &task,
        AuditResult::Failed,
        code,
        json!({"error_code":code,"retryable":retryable}),
    )
    .await?;
    task.check_deadline(&mut tx).await?;
    tx.commit().await.map_err(|_| storage_error())?;
    Err(AppError::Unavailable {
        code,
        message: message.into(),
        retryable,
    })
}

/// Internal source_worker operation. Idempotency is scoped to the task
/// and sequence, independently of worker replacement and terminal status.
pub async fn process_batch(
    state: &AppState,
    execution: Execution,
    batch: Batch,
) -> Result<BatchResult, AppError> {
    let seq = batch.batch_seq;
    let mut tx = state.pool.begin().await.map_err(|_| storage_error())?;
    let error = match apply(&mut tx, state, execution, batch).await {
        Ok(saved) => match tx.commit().await {
            Ok(()) => return Ok(saved),
            Err(_) => storage_error(),
        },
        Err(err) => {
            tx.rollback().await.map_err(|_| storage_error())?;
            err
        }
    };
    report_failure(state, execution, seq, error).await
}
#[path = "batch_events.rs"]
mod events;

#[cfg(test)]
#[path = "batch_fence_tests.rs"]
mod fence_tests;
#[cfg(test)]
#[path = "batch_fixtures.rs"]
mod fixtures;
#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
