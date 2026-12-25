use super::*;

#[cfg(feature = "preflight")]
#[path = "worker_preflight_tests.rs"]
mod preflight;
use crate::batch::fixtures::setup;
use serde_json::{Value, json};
use sqlx::Connection;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn invalid_mapping_fails_before_any_io() {
    let (state, _) = setup().await;
    sqlx::query("UPDATE pg_temp.collection_tasks SET mapping_version='obsolete'")
        .execute(&state.pool)
        .await
        .unwrap();
    assert!(matches!(
        crate::run_batch_worker_tick(&state).await,
        Err(AppError::Unavailable {
            code: "MAPPING_VERSION_MISMATCH",
            retryable: false,
            ..
        })
    ));
    let status: String = sqlx::query_scalar("SELECT status FROM pg_temp.collection_tasks")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(status, "failed");
}

#[derive(Default)]
struct Memory {
    input: Vec<u8>,
    gets: AtomicUsize,
    puts: AtomicUsize,
    fail_at: Option<usize>,
}

impl RawStore for Memory {
    async fn get(&self, key: &str, _: usize) -> Result<Vec<u8>, Failure> {
        assert!(key == "imports/fixture");
        self.gets.fetch_add(1, Ordering::Relaxed);
        Ok(self.input.clone())
    }
    async fn put(&self, key: &str, body: Vec<u8>) -> Result<(), Failure> {
        assert_eq!(key, envelope_key(&body));
        assert!(is_valid_envelope_key(key, &body));
        assert!(PreparedSource::parse(&body).is_ok());
        let n = self.puts.fetch_add(1, Ordering::Relaxed) + 1;
        if self.fail_at == Some(n) {
            return Err(Failure::Storage);
        }
        Ok(())
    }
}

#[tokio::test]
async fn archive_limits_parallel_writes_and_keeps_input_order() {
    use crate::source::tests::{paper, prepare};
    #[derive(Default)]
    struct Store {
        active: AtomicUsize,
        peak: AtomicUsize,
    }
    impl RawStore for Store {
        async fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, Failure> {
            unreachable!()
        }

        async fn put(&self, _: &str, _: Vec<u8>) -> Result<(), Failure> {
            let n = self.active.fetch_add(1, Ordering::Relaxed) + 1;
            self.peak.fetch_max(n, Ordering::Relaxed);
            for _ in 0..=16 - n {
                tokio::task::yield_now().await;
            }
            self.active.fetch_sub(1, Ordering::Relaxed);
            Ok(())
        }
    }
    let store = Store::default();
    let rows: Vec<_> = (0..19)
        .map(|i| prepare(&paper(&format!("r{i}"), "论文")))
        .collect();
    let keys = archive_keys(&store, &rows).await.unwrap();
    assert_eq!(store.peak.load(Ordering::Relaxed), 16);
    assert_eq!(keys.len(), rows.len());
    for (key, row) in keys.iter().zip(&rows) {
        let raw_bytes = row.private_bytes();
        assert_eq!(key, &envelope_key(&raw_bytes));
        assert!(is_valid_envelope_key(key, &raw_bytes));
        let legacy = format!("etl/envelopes/{}.json", sha256_hex(&raw_bytes));
        assert!(is_valid_envelope_key(&legacy, &raw_bytes));
    }
    let failing = Memory {
        fail_at: Some(17),
        ..Memory::default()
    };
    assert_eq!(archive_keys(&failing, &rows).await, Err(Failure::Storage));
}

async fn run_sql(state: &AppState, sql: &str) {
    sqlx::raw_sql(sql)
        .execute(&state.pool)
        .await
        .unwrap_or_else(|_| panic!("fixture setup failed"));
}

async fn seed(state: &AppState) {
    run_sql(
        state,
        r#"UPDATE pg_temp.collection_tasks SET batch_size=2,
        scope_params='{"dataset_name":"normalized-records.jsonl"}'"#,
    )
    .await;
}

async fn progress(state: &AppState) -> (String, i64, i64, i64) {
    sqlx::query_as("SELECT status,processed_count,(SELECT count(*) FROM pg_temp.collection_batch_receipts),
        (SELECT count(*) FROM pg_temp.source_records) FROM pg_temp.collection_tasks ORDER BY id DESC LIMIT 1")
        .fetch_one(&state.pool).await.unwrap()
}

async fn upload(state: &AppState) -> Memory {
    let row = json!({"kind":"paper","source":"file","source_record_id":"fixture",
        "source_url":"https://example.org/source","title":"Fixture","source_fields":{"type":"article"}});
    let input = format!("{row}\nbad\n{row}").into_bytes();
    run_sql(
        state,
        "CREATE TEMP TABLE import_previews (LIKE public.import_previews INCLUDING ALL);
        CREATE TEMP TABLE stored_import_files (LIKE public.stored_import_files INCLUDING ALL)",
    )
    .await;
    sqlx::query(
        "INSERT INTO pg_temp.stored_import_files
        (uploader_account_id,declared_format,object_key,sha256,byte_size,expires_at)
        VALUES(1,'jsonl','imports/fixture',$1,$2,now()-interval '1 day')",
    )
    .bind(sha256_hex(&input))
    .bind(input.len() as i64)
    .execute(&state.pool)
    .await
    .unwrap();
    run_sql(state,"INSERT INTO pg_temp.import_previews
        (uploader_account_id,source_id,source_version,import_file_id,file_sha256,mapping_version,
        data_scope,total_rows,invalid_rows,sample_rows,consumed_at,expires_at)
        SELECT 1,t.source_id,1,f.id,f.sha256,t.mapping_version,t.data_scope,3,1,'[]',
        now()-interval '3 days',now()-interval '2 days' FROM pg_temp.collection_tasks t
        CROSS JOIN pg_temp.stored_import_files f;
        UPDATE pg_temp.collection_tasks SET preview_id=(SELECT id FROM pg_temp.import_previews),batch_size=2").await;
    Memory {
        input,
        ..Default::default()
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn only_dispatched_tasks_run_and_the_worker_uses_saved_cursors() {
    let (state, _) = setup().await;
    seed(&state).await;
    let raw = Memory::default();
    run_sql(
        &state,
        "UPDATE pg_temp.collection_tasks SET lease_until=clock_timestamp()",
    )
    .await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    run_sql(
        &state,
        "UPDATE pg_temp.collection_tasks SET status='queued',lease_until=NULL,lease_token=NULL",
    )
    .await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    run_sql(&state,"UPDATE pg_temp.collection_tasks SET status='running',lease_until=now()+interval '1 hour',lease_token=gen_random_uuid();
        UPDATE pg_temp.data_sources SET status='disabled'").await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    run_sql(&state, "UPDATE pg_temp.data_sources SET status='enabled'").await;
    assert_eq!(raw.puts.load(Ordering::Relaxed), 0);
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 1);
    assert_eq!(progress(&state).await, ("running".into(), 2, 1, 2));
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 1);
    assert_eq!(progress(&state).await, ("running".into(), 4, 2, 4));
    run_sql(
        &state,
        "UPDATE pg_temp.collection_tasks SET cursor_state=NULL",
    )
    .await;
    assert!(matches!(
        tick_with(&state, &raw).await,
        Err(AppError::Unavailable {
            code: "INVALID_CURSOR",
            ..
        })
    ));
    assert_eq!(progress(&state).await, ("failed".into(), 4, 2, 4));
    assert_eq!(raw.puts.load(Ordering::Relaxed), 4);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn an_upload_cannot_be_promoted_to_a_trusted_dataset_on_resume() {
    let (state, _) = setup().await;
    let raw = upload(&state).await;
    run_sql(&state,r#"UPDATE pg_temp.collection_tasks SET status='stopped',finished_at=now(),lease_token=NULL,lease_until=NULL;
        INSERT INTO pg_temp.collection_tasks (source_id,parent_task_id,data_scope,mapping_version,created_by,
         batch_size,status,lease_token,lease_until,scope_params)
        SELECT source_id,id,data_scope,mapping_version,1,batch_size,'running',gen_random_uuid(),now()+interval '1 hour',
            '{"dataset_name":"normalized-records.jsonl"}'
        FROM pg_temp.collection_tasks"#).await;
    assert!(matches!(
        tick_with(&state, &raw).await,
        Err(AppError::Unavailable {
            code: "IMPORT_INTEGRITY_MISMATCH",
            ..
        })
    ));
    assert_eq!(progress(&state).await, ("failed".into(), 0, 0, 0));
    assert_eq!(
        raw.gets.load(Ordering::Relaxed) + raw.puts.load(Ordering::Relaxed),
        0
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn invalid_input_on_one_source_does_not_starve_other_sources() {
    let (state, _) = setup().await;
    seed(&state).await;
    run_sql(&state,r#"UPDATE pg_temp.collection_tasks SET scope_params='{"dataset_name":"extra","path":"forbidden"}';
        INSERT INTO pg_temp.collection_tasks (source_id,data_scope,mapping_version,created_by,
            batch_size,status,lease_token,lease_until,scope_params)
        SELECT id,'real',mapping_version,1,2,'running',gen_random_uuid(),now()+interval '1 hour',
            '{"dataset_name":"normalized-records.jsonl"}' FROM pg_temp.data_sources WHERE source_code='bundle'"#).await;
    let raw = Memory::default();
    assert!(matches!(
        tick_with(&state, &raw).await,
        Err(AppError::Unavailable {
            code: "INVALID_INPUT",
            ..
        })
    ));
    assert_eq!(progress(&state).await, ("running".into(), 2, 1, 2));
    assert_eq!(raw.puts.load(Ordering::Relaxed), 2);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn api_cooldown_survives_new_clients_and_blocks_unregistered_sources() {
    let (state, _) = setup().await;
    seed(&state).await;
    let raw = Memory::default();
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 1);
    // Use database time to keep the gate closed deterministically.
    run_sql(&state,r#"UPDATE pg_temp.collection_batch_receipts SET committed_at=now()+interval '1 minute';
        UPDATE pg_temp.data_sources SET acquisition_method='api',source_code='nsf',
         entrypoints=ARRAY['https://example.org/awards'],allowed_hosts=ARRAY['example.org'] WHERE source_code='file';
        UPDATE pg_temp.collection_tasks SET scope_params='{"keyword":"physics"}',cursor_state=NULL;
        UPDATE pg_temp.collection_batch_receipts SET committed_cursor=NULL"#).await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    run_sql(&state,r#"UPDATE pg_temp.collection_tasks SET status='stopped',finished_at=now(),lease_token=NULL,lease_until=NULL;
        INSERT INTO pg_temp.collection_tasks (source_id,parent_task_id,data_scope,mapping_version,created_by,
            batch_size,status,lease_token,lease_until,scope_params)
        SELECT source_id,id,'real',mapping_version,1,2,'running',gen_random_uuid(),now()+interval '1 hour',scope_params
        FROM pg_temp.collection_tasks"#).await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    run_sql(
        &state,
        "UPDATE pg_temp.collection_batch_receipts SET committed_at=now()-interval '2 seconds'",
    )
    .await;
    assert!(matches!(
        tick_with(&state, &raw).await,
        Err(AppError::Unavailable {
            code: "SOURCE_UNREGISTERED",
            ..
        })
    ));
    assert_eq!(progress(&state).await, ("failed".into(), 0, 1, 2));
    assert_eq!(raw.puts.load(Ordering::Relaxed), 2);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn source_lock_prevents_a_second_collector_from_fetching() {
    let (state, _) = setup().await;
    seed(&state).await;
    let public: Uuid =
        sqlx::query_scalar("SELECT public_id FROM pg_temp.data_sources WHERE source_code='file'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    let conn = PgConnection::connect_with(&state.pool.connect_options())
        .await
        .unwrap_or_else(|_| panic!("test connection failed"));
    let lock = PgAdvisoryLock::new(format!("share-mod-etl:worker:{public}"));
    let guard = lock.acquire(conn).await.unwrap();
    let raw = Memory::default();
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    assert_eq!(raw.puts.load(Ordering::Relaxed), 0);
    guard.release_now().await.unwrap();
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 1);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn partial_archive_failure_is_retryable_and_cannot_advance_a_receipt() {
    let (state, _) = setup().await;
    seed(&state).await;
    let raw = Memory {
        fail_at: Some(2),
        ..Default::default()
    };
    assert!(matches!(
        tick_with(&state, &raw).await,
        Err(AppError::Unavailable {
            code: "STORAGE_FAILURE",
            retryable: true,
            ..
        })
    ));
    assert_eq!(progress(&state).await, ("retrying".into(), 0, 0, 0));
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    run_sql(&state,"UPDATE pg_temp.collection_tasks SET status='running',
        execution_version=execution_version+1, lease_token=gen_random_uuid(),lease_until=now()+interval '1 hour'").await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 1);
    assert_eq!(progress(&state).await, ("running".into(), 2, 1, 2));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn consumed_preview_reads_full_original_and_resume_follows_its_parent() {
    let (state, _) = setup().await;
    let raw = upload(&state).await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 1);
    assert_eq!(progress(&state).await, ("running".into(), 2, 1, 2));
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT new_count,quarantined_count,estimated_total FROM pg_temp.collection_tasks",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(counts, (1, 1, 3));
    run_sql(&state,"UPDATE pg_temp.collection_tasks SET status='stopped',finished_at=now(),lease_token=NULL,lease_until=NULL;
        INSERT INTO pg_temp.collection_tasks (source_id,parent_task_id,data_scope,mapping_version,created_by,
         batch_size,status,lease_token,lease_until,cursor_state)
        SELECT source_id,id,data_scope,mapping_version,2,batch_size,'running',gen_random_uuid(),now()+interval '1 hour',cursor_state
        FROM pg_temp.collection_tasks").await;
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 1);
    assert_eq!(progress(&state).await, ("succeeded".into(), 1, 2, 2));
    let remaining: i64 = sqlx::query_scalar(
        "SELECT estimated_total FROM pg_temp.collection_tasks WHERE parent_task_id IS NOT NULL",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(remaining, 1);
    let seq: (i32, i32) = sqlx::query_as(
        "SELECT max(batch_seq),sum(duplicate_count)::int FROM pg_temp.collection_batch_receipts",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(seq, (1, 1));
    assert_eq!(tick_with(&state, &raw).await.unwrap(), 0);
    assert_eq!(raw.gets.load(Ordering::Relaxed), 2);
    assert_eq!(raw.puts.load(Ordering::Relaxed), 3);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn preview_requires_owner_version_scope_consumption_and_the_same_bytes() {
    let (state, exec) = setup().await;
    let mut raw = upload(&state).await;
    let mut conn = state.pool.acquire().await.unwrap();
    for update in [
        "UPDATE pg_temp.import_previews SET consumed_at=NULL",
        "UPDATE pg_temp.import_previews SET source_version=2",
        "UPDATE pg_temp.import_previews SET mapping_version='v2'",
        "UPDATE pg_temp.import_previews SET data_scope='simulated'",
        "UPDATE pg_temp.stored_import_files SET uploader_account_id=2",
        "UPDATE pg_temp.collection_tasks SET created_by=2",
        "UPDATE pg_temp.stored_import_files SET sha256=repeat('0',64)",
    ] {
        let mut tx = conn.begin().await.unwrap();
        sqlx::query(update).execute(&mut *tx).await.unwrap();
        assert!(original(&mut tx, exec.task_id).await.unwrap().is_none());
        tx.rollback().await.unwrap();
    }
    drop(conn);
    raw.input[0] = b'!';
    assert!(matches!(
        tick_with(&state, &raw).await,
        Err(AppError::Unavailable {
            code: "IMPORT_INTEGRITY_MISMATCH",
            retryable: false,
            ..
        })
    ));
    assert_eq!(progress(&state).await, ("failed".into(), 0, 0, 0));
    assert_eq!(raw.puts.load(Ordering::Relaxed), 0);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn stale_input_after_download_cannot_commit_or_fail_a_new_execution() {
    let (state, exec) = setup().await;
    seed(&state).await;
    let raw = Memory::default();
    let mut conn = state.pool.acquire().await.unwrap();
    let source = sqlx::query_scalar("SELECT source_id FROM pg_temp.collection_tasks")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let task = snapshot(&mut conn, exec, source).await.unwrap().unwrap();
    let page = task
        .read(&state, &mut conn, exec.task_id, &raw)
        .await
        .unwrap();
    let total = page.total_count;
    let input = task.archive(&raw, page, 1).await.unwrap();
    sqlx::query("UPDATE pg_temp.data_sources SET version=version+1")
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(matches!(
        batch::process_on(&mut conn, &state, exec, input, Some(&task.stamp), total).await,
        Err(AppError::Conflict {
            code: "STOPPED_OR_STALE_EXECUTION",
            ..
        })
    ));
    sqlx::query("UPDATE pg_temp.collection_tasks SET execution_version=execution_version+1,lease_token=gen_random_uuid()")
        .execute(&mut *conn).await.unwrap();
    assert!(matches!(
        batch::fail_on(
            &mut conn,
            &state,
            exec,
            1,
            Some(&task.stamp),
            Failure::Storage.report(Utc::now())
        )
        .await,
        Err(AppError::Conflict { .. })
    ));
    drop(conn);
    assert_eq!(progress(&state).await, ("running".into(), 0, 0, 0));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn exhausted_api_retries_do_not_restart_and_long_limits_record_next_time() {
    let (state, exec) = setup().await;
    let now: DateTime<Utc> = "2026-12-21T00:00:00Z".parse().unwrap();
    for e in [
        FetchError::Transient,
        FetchError::Authorization,
        FetchError::InvalidResponse,
        FetchError::Rejected(410),
    ] {
        assert!(!Failure::Fetch(e).report(now).retryable);
    }
    let failure = Failure::Fetch(FetchError::RateLimited(Duration::from_secs(901))).report(now);
    let mut conn = state.pool.acquire().await.unwrap();
    assert!(matches!(
        batch::fail_on(&mut conn, &state, exec, 1, None, failure).await,
        Err(AppError::Unavailable {
            code: "SOURCE_RATE_LIMITED",
            retryable: false,
            ..
        })
    ));
    drop(conn);
    let (msg, details): (String, Value) = sqlx::query_as(
        "SELECT t.failure_message,a.details FROM pg_temp.collection_tasks t
        JOIN pg_temp.audit_logs a ON a.target_public_id=t.public_id",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(msg.contains("2026-12-21T00:15:01"));
    assert_eq!(
        details["summary"],
        json!({"error_code":"SOURCE_RATE_LIMITED","retryable":false,
        "next_allowed_at":"2026-12-21T00:15:01Z"})
    );
}

#[tokio::test(start_paused = true)]
async fn pipeline_rate_limit_returns_to_scheduler_without_holding_lease() {
    let mut pacer = crate::transport::Pacer::default();
    pacer.defer_rate_limits = true;
    let now = Utc::now();
    let mut calls = 0;
    let error = pacer
        .request(
            url::Url::parse("https://api.nsf.gov/").unwrap(),
            &mut async |_| {
                calls += 1;
                Err(FetchError::RateLimited(Duration::from_secs(120)))
            },
        )
        .await
        .unwrap_err();
    assert_eq!(calls, 1);
    let report = Failure::Fetch(error).report(now);
    assert_eq!(report.code, "SOURCE_RATE_LIMITED");
    assert!(report.retryable);
    assert_eq!(
        report.next_allowed_at,
        Some(now + chrono::Duration::seconds(120))
    );
    assert!(
        !Failure::Fetch(FetchError::RateLimited(Duration::from_secs(901)))
            .report(now)
            .retryable
    );
}

#[test]
fn pipeline_upload_metadata_must_match_preview() {
    let file = Upload {
        file_ref: Uuid::new_v4(),
        object_key: "fixture".into(),
        declared_format: "jsonl".into(),
        sha256: "a".repeat(64),
        byte_size: 1,
    };
    file.check_scope(&json!({})).unwrap();
    file.check_scope(
        &json!({"file_ref":file.file_ref,"sha256":file.sha256,"file_sha256":file.sha256}),
    )
    .unwrap();
    assert_eq!(
        file.check_scope(&json!({"sha256":"wrong"})),
        Err(Failure::Integrity)
    );
    assert_eq!(
        file.check_scope(&json!({"dataset_name":"demo"})),
        Err(Failure::InvalidInput)
    );
}

#[test]
fn pipeline_dataset_scope_must_match_the_task() {
    let params = json!({"dataset_name":"demo-supplement-10000-v1","data_scope":"simulated"});
    assert!(Dataset::parse(&params, DataScope::Simulated).is_ok());
    assert!(matches!(
        Dataset::parse(&params, DataScope::Real),
        Err(Failure::Scope)
    ));
    assert!(
        Dataset::parse(
            &json!({"dataset_name":"normalized-records.jsonl"}),
            DataScope::Real
        )
        .is_ok()
    );
    assert!(
        Dataset::parse(
            &json!({"dataset_name":"demo","file_ref":"other"}),
            DataScope::Simulated
        )
        .is_err()
    );
}
