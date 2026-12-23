//! Test doubles for the 02 and 06 transaction handoffs. Each single-connection
//! pool is restricted to pg_temp or a freshly created preflight database.
use super::Execution;
use async_trait::async_trait;
use share_core::{
    AppError, AppState,
    tx_handoffs::{
        AutoReviewCaseInput, BatchProgressUpdate, CollectionTaskTxWriter, ReviewCaseTxWriter,
        TaskFailureUpdate, TxServices,
    },
};
use share_domain::{ReviewCaseId, TaskId};
use share_storage::{AppConfig, PgTx};
use sqlx::postgres::PgQueryResult;
use std::sync::Arc;
use uuid::Uuid;

pub(crate) async fn setup() -> (AppState, Execution) {
    let (pool, task_id) = crate::ingest::tests::setup().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE collection_batch_receipts (LIKE public.collection_batch_receipts INCLUDING ALL);
         CREATE TEMP TABLE outbox_events (LIKE public.outbox_events INCLUDING ALL);
         CREATE TEMP TABLE outbox_consumer_deliveries (LIKE public.outbox_consumer_deliveries INCLUDING ALL);
         CREATE TEMP TABLE ownership_bindings (LIKE public.ownership_bindings INCLUDING ALL);",
    )
    .execute(&pool)
    .await
    .unwrap();
    for_task(pool, task_id).await
}

pub(crate) async fn for_task(pool: sqlx::PgPool, task_id: TaskId) -> (AppState, Execution) {
    sqlx::raw_sql(
        "CREATE FUNCTION pg_temp.add_counts(base jsonb, delta jsonb) RETURNS jsonb
         LANGUAGE SQL IMMUTABLE AS $$
            SELECT base || COALESCE(jsonb_object_agg(key,
                COALESCE((base->>key)::bigint, 0) + value::bigint), '{}'::jsonb)
            FROM jsonb_each_text(delta)
         $$;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (execution_version, lease_token) = sqlx::query_as(
        "SELECT execution_version,lease_token FROM collection_tasks WHERE public_id=$1",
    )
    .bind(task_id.into_inner())
    .fetch_one(&pool)
    .await
    .unwrap();
    let execution = Execution {
        task_id,
        execution_version,
        lease_token,
    };
    let config = AppConfig::from_env().expect("local test configuration");
    let mut services = TxServices::unimplemented();
    services.collection_task = Arc::new(Fixture);
    services.review_case = Arc::new(Fixture);
    (
        AppState::with_tx_services(pool, config, services),
        execution,
    )
}

struct Fixture;

fn storage(_: sqlx::Error) -> AppError {
    AppError::Unavailable {
        code: "STORAGE_FAILURE",
        message: "fixture write failed".into(),
        retryable: true,
    }
}

fn applied(result: Result<PgQueryResult, sqlx::Error>) -> Result<(), AppError> {
    if result.map_err(storage)?.rows_affected() != 1 {
        return Err(AppError::Conflict {
            code: "STOPPED_OR_STALE_EXECUTION",
            message: "inactive task execution".into(),
        });
    }
    Ok(())
}

#[async_trait]
impl CollectionTaskTxWriter for Fixture {
    async fn commit_batch_progress(
        &self,
        tx: &mut PgTx<'_>,
        u: BatchProgressUpdate,
    ) -> Result<(), AppError> {
        applied(sqlx::query(
            "UPDATE collection_tasks SET
             processed_count=processed_count+$4,new_count=new_count+$5,updated_count=updated_count+$6,
             duplicate_count=duplicate_count+$7,quarantined_count=quarantined_count+$8,
             quarantine_reason_counts=pg_temp.add_counts(quarantine_reason_counts,$9),
             auxiliary_entity_counts=pg_temp.add_counts(auxiliary_entity_counts,$10),
             cursor_state=$11,retry_count=0,failure_code=NULL,failure_message=NULL,
             version=version+1,updated_at=clock_timestamp()
             WHERE public_id=$1 AND status='running' AND execution_version=$2
               AND lease_token=$3 AND lease_until>clock_timestamp()",
        )
        .bind(u.task_id.into_inner())
        .bind(u.expected_execution_version)
        .bind(u.lease_token)
        .bind(u.processed_delta)
        .bind(u.new_delta)
        .bind(u.updated_delta)
        .bind(u.duplicate_delta)
        .bind(u.quarantined_delta)
        .bind(u.quarantine_reason_counts_delta)
        .bind(u.auxiliary_entity_counts_delta)
        .bind(u.next_cursor)
        .execute(&mut **tx)
        .await)
    }

    async fn mark_task_succeeded(
        &self,
        tx: &mut PgTx<'_>,
        task_id: TaskId,
        expected_execution_version: i64,
        lease_token: Uuid,
    ) -> Result<(), AppError> {
        applied(
            sqlx::query(
                "UPDATE collection_tasks SET status='succeeded',finished_at=clock_timestamp(),
             lease_token=NULL,lease_until=NULL,version=version+1,updated_at=clock_timestamp()
             WHERE public_id=$1 AND status='running' AND execution_version=$2
               AND lease_token=$3 AND lease_until>clock_timestamp()",
            )
            .bind(task_id.into_inner())
            .bind(expected_execution_version)
            .bind(lease_token)
            .execute(&mut **tx)
            .await,
        )
    }

    async fn mark_task_failed_or_retrying(
        &self,
        tx: &mut PgTx<'_>,
        u: TaskFailureUpdate,
    ) -> Result<(), AppError> {
        applied(
            sqlx::query(
                "UPDATE collection_tasks SET
             status=CASE WHEN $4 AND retry_count<3 THEN 'retrying' ELSE 'failed' END,
             finished_at=CASE WHEN $4 AND retry_count<3 THEN NULL ELSE clock_timestamp() END,
             next_attempt_at=CASE WHEN $4 AND retry_count<3
                THEN clock_timestamp()+(2 << retry_count::integer)*interval '1 second'
                ELSE next_attempt_at END,
             retry_count=CASE WHEN $4 AND retry_count<3 THEN retry_count+1 ELSE retry_count END,
             failure_code=$5,failure_message=$6,lease_token=NULL,lease_until=NULL,
             version=version+1,updated_at=clock_timestamp()
             WHERE public_id=$1 AND status='running' AND execution_version=$2
               AND lease_token=$3 AND lease_until>clock_timestamp()",
            )
            .bind(u.task_id.into_inner())
            .bind(u.expected_execution_version)
            .bind(u.lease_token)
            .bind(u.retryable)
            .bind(u.error_code)
            .bind(u.error_message)
            .execute(&mut **tx)
            .await,
        )
    }
}

#[async_trait]
impl ReviewCaseTxWriter for Fixture {
    async fn open_auto_case(
        &self,
        tx: &mut PgTx<'_>,
        input: AutoReviewCaseInput,
    ) -> Result<ReviewCaseId, AppError> {
        sqlx::query_scalar(
            "INSERT INTO review_cases
             (case_type,severity,target_type,target_public_id,source_record_ids,quarantine_reason,candidates)
             VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING public_id",
        )
        .bind(input.case_type)
        .bind(input.severity)
        .bind(input.target_type)
        .bind(input.target_public_id)
        .bind(input.source_record_ids)
        .bind(input.quarantine_reason)
        .bind(input.candidates)
        .fetch_one(&mut **tx)
        .await
        .map(ReviewCaseId)
        .map_err(storage)
    }
}
