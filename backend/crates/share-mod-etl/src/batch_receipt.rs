//! A receipt is the immutable response to a committed page. Project both
//! the initial reply and replays from the same persisted representation.
use super::{BatchResult, Execution, storage_error};
use crate::ingest::{Disposition, Outcome};
use serde_json::{Value, json};
use share_core::{AppError, tx_handoffs::BatchProgressUpdate};
use share_storage::PgTx;
use sqlx::Row;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Counts {
    new: i32,
    updated: i32,
    duplicate: i32,
    quarantined: i32,
    reasons: BTreeMap<&'static str, u64>,
    auxiliary: BTreeMap<&'static str, u64>,
}

impl Counts {
    pub(super) fn add(
        &mut self,
        kind: Option<&'static str>,
        out: &Outcome,
        events: i64,
    ) -> Result<(), AppError> {
        match out.disposition {
            Disposition::New => {
                self.new += 1;
                *self
                    .auxiliary
                    .entry(kind.ok_or_else(storage_error)?)
                    .or_default() += 1;
            }
            Disposition::Updated => self.updated += 1,
            Disposition::Duplicate => self.duplicate += 1,
            Disposition::Quarantined => {
                self.quarantined += 1;
                *self
                    .reasons
                    .entry(out.reason.ok_or_else(storage_error)?)
                    .or_default() += 1;
            }
        }
        for (name, delta) in [
            (
                "source_records",
                u64::from(out.disposition != Disposition::Duplicate),
            ),
            ("scholars", out.scholars),
            ("organizations", out.organizations),
            ("contributions", out.contributions),
            ("classifications", out.classifications),
            ("review_cases", out.reviews.len() as u64),
            (
                "outbox_events",
                u64::try_from(events).map_err(|_| storage_error())?,
            ),
        ] {
            *self.auxiliary.entry(name).or_default() += delta;
        }
        Ok(())
    }

    pub(super) fn add_outbox_events(&mut self, events: i64) -> Result<(), AppError> {
        let delta = u64::try_from(events).map_err(|_| storage_error())?;
        *self.auxiliary.entry("outbox_events").or_default() += delta;
        Ok(())
    }

    pub(super) fn progress(self, exec: Execution, cursor: Option<String>) -> BatchProgressUpdate {
        BatchProgressUpdate {
            task_id: exec.task_id,
            expected_execution_version: exec.execution_version,
            lease_token: exec.lease_token,
            processed_delta: (self.new + self.updated + self.duplicate + self.quarantined).into(),
            new_delta: self.new.into(),
            updated_delta: self.updated.into(),
            duplicate_delta: self.duplicate.into(),
            quarantined_delta: self.quarantined.into(),
            quarantine_reason_counts_delta: json!(self.reasons),
            auxiliary_entity_counts_delta: json!(self.auxiliary),
            next_cursor: cursor.map(Value::String),
        }
    }
}

/// The task lock is independent of 02's stop/update row locks. Take a new
/// READ COMMITTED snapshot after waiting, before looking for a receipt.
pub(super) async fn lock_and_replay(
    tx: &mut PgTx<'_>,
    exec: Execution,
    seq: i32,
) -> Result<Option<BatchResult>, AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('share-mod-etl:batch:'||$1::uuid::text,0))",
    )
    .bind(exec.task_id.into_inner())
    .execute(&mut **tx)
    .await
    .map_err(|_| storage_error())?;
    get(tx, exec, seq).await
}

async fn get(
    tx: &mut PgTx<'_>,
    exec: Execution,
    seq: i32,
) -> Result<Option<BatchResult>, AppError> {
    sqlx::query(
       "SELECT b.processed_count,b.new_count,b.updated_count,b.duplicate_count,
            b.quarantined_count,b.quarantine_reason_counts,b.auxiliary_entity_counts,
            COALESCE(b.committed_cursor #>> '{}','') AS committed_cursor,b.committed_at AS saved_at,
            COALESCE((b.auxiliary_entity_counts->>'outbox_events')::bigint,0)>0 AS publication_pending
         FROM collection_batch_receipts b JOIN collection_tasks t ON t.id=b.task_id
         WHERE t.public_id=$1 AND b.batch_seq=$2")
        .bind(exec.task_id.into_inner()).bind(seq)
        .try_map(|r:sqlx::postgres::PgRow|Ok(BatchResult{
            task_id:exec.task_id,
            processed_count:r.try_get("processed_count")?,
            new_count:r.try_get("new_count")?,
            updated_count:r.try_get("updated_count")?,
            duplicate_count:r.try_get("duplicate_count")?,
            quarantined_count:r.try_get("quarantined_count")?,
            quarantine_reason_counts:r.try_get("quarantine_reason_counts")?,
            auxiliary_entity_counts:r.try_get("auxiliary_entity_counts")?,
            committed_cursor:r.try_get("committed_cursor")?,
            saved_at:r.try_get("saved_at")?,
            publication_pending:r.try_get("publication_pending")?,
        }))
        .fetch_optional(&mut **tx).await.map_err(|_|storage_error())
}

pub(super) async fn save(
    tx: &mut PgTx<'_>,
    exec: Execution,
    seq: i32,
    task_db_id: i64,
    u: &BatchProgressUpdate,
) -> Result<BatchResult, AppError> {
    sqlx::query(
        "INSERT INTO collection_batch_receipts
         (task_id,batch_seq,execution_version,processed_count,new_count,updated_count,duplicate_count,
          quarantined_count,quarantine_reason_counts,auxiliary_entity_counts,committed_cursor,committed_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,clock_timestamp())")
        .bind(task_db_id).bind(seq).bind(exec.execution_version)
        .bind(u.processed_delta).bind(u.new_delta).bind(u.updated_delta)
        .bind(u.duplicate_delta).bind(u.quarantined_delta)
        .bind(&u.quarantine_reason_counts_delta).bind(&u.auxiliary_entity_counts_delta)
        .bind(&u.next_cursor).execute(&mut **tx).await.map_err(|_|storage_error())?;
    get(tx, exec, seq).await?.ok_or_else(storage_error)
}
