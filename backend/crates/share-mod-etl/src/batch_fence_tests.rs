//! DI09. Each fixture uses a single PostgreSQL connection and only pg_temp
//! tables. No worker lease or record payload is included in assertion output.
use super::*;
use crate::source::tests::{paper, prepare};

fn batch(seq: i32) -> Batch {
    Batch {
        batch_seq: seq,
        source_envelopes: vec![(prepare(&paper("item", "Study")), "raw/1".into())],
        cursor: Some("next".into()),
        last: false,
    }
}

async fn snapshot(state: &AppState, owner: Execution) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'status',t.status, 'execution',t.execution_version, 'version',t.version,
            'owner',t.lease_token IS NOT DISTINCT FROM $2, 'deadline',t.lease_until,
            'cursor',t.cursor_state, 'finished',t.finished_at, 'retries',t.retry_count,
            'failure',t.failure_code, 'processed',t.processed_count, 'new',t.new_count,
            'updated',t.updated_count, 'duplicates',t.duplicate_count,
            'quarantined',t.quarantined_count, 'reasons',t.quarantine_reason_counts,
            'auxiliary',t.auxiliary_entity_counts, 'source_status',d.status,
            'receipts',(SELECT jsonb_agg(to_jsonb(b) ORDER BY b.batch_seq)
                        FROM pg_temp.collection_batch_receipts b WHERE b.task_id=t.id),
            'sources',(SELECT count(*) FROM pg_temp.source_records),
            'works',(SELECT count(*) FROM pg_temp.achievements),
            'reviews',(SELECT count(*) FROM pg_temp.review_cases),
            'audit',(SELECT count(*) FROM pg_temp.audit_logs),
            'events',(SELECT count(*) FROM pg_temp.outbox_events),
            'deliveries',(SELECT count(*) FROM pg_temp.outbox_consumer_deliveries))
         FROM pg_temp.collection_tasks t JOIN pg_temp.data_sources d ON d.id=t.source_id
         WHERE t.public_id=$1",
    )
    .bind(owner.task_id.into_inner())
    .bind(owner.lease_token)
    .fetch_one(&state.pool)
    .await
    .expect("temporary batch state")
}

async fn rejected(state: &AppState, owner: Execution, submitted: Execution, seq: i32) {
    let before = snapshot(state, owner).await;
    let Err(err) = process_batch(state, submitted, batch(seq)).await else {
        panic!("stale execution or skipped batch was committed")
    };
    assert_eq!(err.status_code().as_u16(), 409);
    assert!(
        snapshot(state, owner).await == before,
        "a rejected batch changed durable state"
    );
}

async fn stop(state: &AppState, owner: Execution) {
    let stopped = sqlx::query(
        "UPDATE pg_temp.collection_tasks SET status='stopped',lease_token=NULL,lease_until=NULL,
           finished_at=clock_timestamp(),execution_version=execution_version+1,version=version+1
         WHERE public_id=$1 AND status='running'",
    )
    .bind(owner.task_id.into_inner())
    .execute(&state.pool)
    .await
    .unwrap();
    assert_eq!(stopped.rows_affected(), 1);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn no_sequence_gaps_before_or_after_an_existing_receipt() {
    let (state, owner) = super::fixtures::setup().await;
    rejected(&state, owner, owner, 2).await;
    assert!(process_batch(&state, owner, batch(1)).await.is_ok());
    rejected(&state, owner, owner, 3).await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn wrong_execution_version_or_lease_cannot_advance_or_fail_the_owner() {
    let (state, owner) = super::fixtures::setup().await;
    rejected(
        &state,
        owner,
        Execution {
            execution_version: owner.execution_version + 1,
            ..owner
        },
        1,
    )
    .await;
    rejected(
        &state,
        owner,
        Execution {
            lease_token: Uuid::new_v4(),
            ..owner
        },
        1,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn stopped_or_expired_owner_cannot_commit_a_new_batch() {
    let (state, owner) = super::fixtures::setup().await;
    sqlx::query("UPDATE pg_temp.collection_tasks SET lease_until=clock_timestamp()-interval '1 minute' WHERE public_id=$1")
        .bind(owner.task_id.into_inner()).execute(&state.pool).await.unwrap();
    rejected(&state, owner, owner, 1).await;
    stop(&state, owner).await;
    rejected(&state, owner, owner, 1).await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn disabled_or_blocked_source_refuses_even_a_live_owner() {
    let (state, owner) = super::fixtures::setup().await;
    for status in ["disabled", "blocked"] {
        let updated = sqlx::query(
            "UPDATE pg_temp.data_sources d SET status=$1 FROM pg_temp.collection_tasks t
             WHERE t.public_id=$2 AND d.id=t.source_id",
        )
        .bind(status)
        .bind(owner.task_id.into_inner())
        .execute(&state.pool)
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        rejected(&state, owner, owner, 1).await;
    }
}

// A PostgreSQL sequence survives rollback. It proves the source write was
// reached, so an early 409 cannot accidentally pass a late-fence test.
async fn revoke_after_insert(mode: &str) {
    let (state, owner) = super::fixtures::setup().await;
    sqlx::raw_sql(
        "CREATE TEMP SEQUENCE attempted_source;
         CREATE FUNCTION pg_temp.revoke_execution() RETURNS trigger LANGUAGE plpgsql AS $f$
         BEGIN
             PERFORM nextval('pg_temp.attempted_source');
             IF TG_ARGV[0]='version' THEN
                 UPDATE pg_temp.collection_tasks SET execution_version=execution_version+1 WHERE id=NEW.task_id;
             ELSIF TG_ARGV[0]='lease' THEN
                 UPDATE pg_temp.collection_tasks SET lease_token=gen_random_uuid() WHERE id=NEW.task_id;
             ELSIF TG_ARGV[0]='stop' THEN
                 UPDATE pg_temp.collection_tasks SET status='stopped',lease_token=NULL,
                    lease_until=NULL,finished_at=clock_timestamp() WHERE id=NEW.task_id;
             ELSE
                 UPDATE pg_temp.collection_tasks SET lease_until=clock_timestamp() WHERE id=NEW.task_id;
             END IF;
             RETURN NEW;
         END;
         $f$;")
        .execute(&state.pool).await.unwrap();
    sqlx::query(&format!(
        "CREATE TRIGGER revoke_execution AFTER INSERT ON pg_temp.source_records
         FOR EACH ROW EXECUTE FUNCTION pg_temp.revoke_execution('{mode}')"
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    rejected(&state, owner, owner, 1).await;
    let fired: bool = sqlx::query_scalar("SELECT is_called FROM pg_temp.attempted_source")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert!(fired, "the source insert was never attempted");
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn revoked_execution_version_during_ingest_rolls_back_the_whole_batch() {
    revoke_after_insert("version").await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn replaced_lease_during_ingest_rolls_back_the_whole_batch() {
    revoke_after_insert("lease").await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn stop_during_ingest_prevents_a_late_commit() {
    revoke_after_insert("stop").await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn expiration_after_transaction_start_uses_wall_clock_at_commit() {
    revoke_after_insert("expiry").await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn committed_receipt_survives_stop_without_reprocessing_or_advancing() {
    let (state, owner) = super::fixtures::setup().await;
    let Ok(saved) = process_batch(&state, owner, batch(1)).await else {
        panic!("first batch did not commit")
    };
    stop(&state, owner).await;
    let stopped = snapshot(&state, owner).await;
    assert_eq!(stopped["receipts"].as_array().unwrap().len(), 1);
    let Ok(replay) = process_batch(&state, owner, batch(1)).await else {
        panic!("receipt unavailable after stop")
    };
    assert!(
        saved == replay,
        "replay must return the exact saved response"
    );
    assert!(
        snapshot(&state, owner).await == stopped,
        "receipt replay changed durable state"
    );
    rejected(&state, owner, owner, 2).await;
}
// The fixture connection owns all pg_temp data. A fresh, read-only session
// takes only the task's advisory lock, then asks PostgreSQL who it blocks.
#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn task_advisory_lock_serializes_batch_before_one_commit() {
    use sqlx::{Connection, PgConnection};
    use tokio::time::{Duration, sleep, timeout};

    let (state, owner) = super::fixtures::setup().await;
    let worker_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let mut other = PgConnection::connect_with(&state.pool.connect_options())
        .await
        .unwrap_or_else(|_| panic!("could not open independent test connection"));
    let mut blocker = other.begin().await.unwrap();
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *blocker)
        .await
        .unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('share-mod-etl:batch:'||$1::uuid::text,0))",
    )
    .bind(owner.task_id.into_inner())
    .execute(&mut *blocker)
    .await
    .unwrap();

    let pending = process_batch(&state, owner, batch(1));
    tokio::pin!(pending);
    let limit = Duration::from_secs(5);
    tokio::select! {
        _ = &mut pending => panic!("worker completed before task lock release"),
        waited = timeout(limit,async{
            loop{
                let blocked:bool=sqlx::query_scalar(
                    "SELECT pg_backend_pid()=ANY(pg_blocking_pids($1))")
                    .bind(worker_pid).fetch_one(&mut *blocker).await.unwrap();
                if blocked{break}
                sleep(Duration::from_millis(10)).await;
            }
        }) => waited.expect("worker did not wait on the task lock"),
    }
    blocker.rollback().await.unwrap();
    let Ok(Ok(saved)) = timeout(limit, pending).await else {
        panic!("worker failed to commit after release")
    };
    let committed = snapshot(&state, owner).await;
    assert_eq!(committed["processed"], 1);
    assert_eq!(committed["receipts"].as_array().unwrap().len(), 1);
    assert_eq!(committed["sources"], 1);
    assert_eq!(committed["works"], 1);
    let Ok(replay) = process_batch(&state, owner, batch(1)).await else {
        panic!("receipt unavailable")
    };
    assert!(saved == replay);
    assert!(snapshot(&state, owner).await == committed);
}
