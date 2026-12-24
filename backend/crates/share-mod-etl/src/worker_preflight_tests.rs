//! Opt-in checks with the unchanged migration, real foreign keys and the
//! same transaction doubles as the temporary-table suite. No tasks or
//! source payloads are stored in the configured application database.
use super::{Memory, run_sql};
use crate::{
    batch::{fixtures, process_batch},
    worker::{snapshot, tick_with},
};
use serde_json::{Value, json};
use share_core::{AppError, AppState};
use share_domain::TaskId;
use share_storage::AppConfig;
use sqlx::{
    Connection, PgConnection, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use uuid::Uuid;

const MIGRATION: &str =
    include_str!("../../../../infra/postgres/migrations/0001_initial_schema.sql");

// Never accept a database name from the environment. Only drop a database
// after our CREATE succeeded, and close its pool even on assertion failure.
async fn isolated(test: impl AsyncFnOnce(PgPool) + 'static) {
    let config = AppConfig::from_env().expect("local configuration");
    let options = config
        .database_url
        .parse::<PgConnectOptions>()
        .unwrap_or_else(|_| panic!("invalid database configuration"));
    assert!(
        matches!(options.get_host(), "127.0.0.1" | "::1" | "localhost"),
        "requires local PostgreSQL"
    );
    let mut admin = PgConnection::connect_with(&options.clone().database("postgres"))
        .await
        .unwrap_or_else(|_| panic!("local PostgreSQL unavailable"));
    let name = format!("share_etl_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name} TEMPLATE template0"))
        .execute(&mut admin)
        .await
        .expect("requires local CREATEDB");
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_lazy_with(options.database(&name).options([("search_path", "public")]));
    let db = pool.clone();
    let expected = name.clone();
    let result = tokio::task::LocalSet::new().run_until(async move {
        tokio::task::spawn_local(async move {
            let valid: bool = sqlx::query_scalar(
                "SELECT current_database()=$1 AND current_setting('server_version_num')::int >= 170000
                  AND to_regclass('public.accounts') IS NULL")
                .bind(expected).fetch_one(&db).await.unwrap();
            assert!(valid, "requires a new PostgreSQL 17+ database");
            sqlx::raw_sql(MIGRATION).execute(&db).await.unwrap();
            let fks: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_constraint WHERE connamespace='public'::regnamespace
                 AND contype='f' AND convalidated")
                .fetch_one(&db).await.unwrap();
            assert_eq!(fks, 78);
            share_storage::ensure_initial_schema(&db).await.unwrap();
            test(db).await
        }).await
    }).await;
    // Wait for the single physical connection to close before dropping its database.
    if let Ok(connection) = pool.acquire().await {
        let _ = connection.close().await;
    }
    pool.close().await;
    sqlx::query(&format!("DROP DATABASE {name}"))
        .execute(&mut admin)
        .await
        .expect("test database cleanup");
    if let Err(error) = result {
        std::panic::resume_unwind(error.into_panic());
    }
}

async fn setup(
    pool: PgPool,
    code: &str,
    params: Value,
    size: i32,
) -> (AppState, i64, crate::batch::Execution) {
    let (method, kinds, hosts, endpoints) = match code {
        "file" => (
            "file",
            vec!["paper", "project", "patent", "award"],
            vec![],
            vec![],
        ),
        "openalex" => (
            "api",
            vec!["paper"],
            vec!["api.openalex.org"],
            vec!["https://api.openalex.org/works"],
        ),
        "nsf" => (
            "api",
            vec!["project"],
            vec!["api.nsf.gov"],
            vec!["https://api.nsf.gov/services/v1/awards.json"],
        ),
        _ => unreachable!(),
    };
    let (id,source) = sqlx::query_as(
        "WITH fixture AS (
            INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash,status)
            VALUES ('fixture','fixture','Fixture','test@example.invalid','test@example.invalid','disabled','disabled')
            RETURNING id
         ), source AS (
            INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,allowed_hosts,
                entrypoints,use_basis,mapping_version,status)
            VALUES ($1,$1,$2,$3,$4,$5,'fixture','mapping-v1','enabled') RETURNING id,mapping_version
         )
         INSERT INTO collection_tasks(source_id,data_scope,mapping_version,created_by,status,batch_size,
                lease_token,lease_until,started_at,scope_params)
         SELECT source.id,'real',source.mapping_version,fixture.id,'running',$6,
             gen_random_uuid(),now()+interval '1 hour',now(),$7 FROM fixture,source
         RETURNING public_id, source_id")
        .bind(code).bind(method).bind(kinds).bind(hosts).bind(endpoints).bind(size).bind(params)
        .fetch_one(&pool).await.unwrap();
    let (state, exec) = fixtures::for_task(pool, TaskId(id)).await;
    (state, source, exec)
}

// Keep raw fields and cursors out of failure output.
async fn totals(state: &AppState) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
           'counts',jsonb_build_array(processed_count,new_count,updated_count,duplicate_count,quarantined_count),
           'status',status,'version',version,'reasons',quarantine_reason_counts,
           'receipts',(SELECT count(*) FROM collection_batch_receipts),
           'sources',(SELECT count(*) FROM source_records),
           'linked',(SELECT count(achievement_id) FROM source_records),
           'works',(SELECT count(*) FROM achievements),
           'published',(SELECT count(*) FROM achievements WHERE publication_status='published'),
           'pending',(SELECT count(*) FROM achievements WHERE publication_status='pending_review'),
           'future_year',(SELECT count(*) FROM achievements WHERE statistical_year>extract(year FROM current_date)),
           'date_reviews',(SELECT count(*) FROM review_cases WHERE quarantine_reason='project_date'),
           'reviews',(SELECT count(*) FROM review_cases),
           'events',(SELECT count(*) FROM outbox_events),
           'deliveries',(SELECT count(*) FROM outbox_consumer_deliveries),
           'success',(SELECT count(*) FROM audit_logs WHERE result='succeeded'),
           'failed',(SELECT count(*) FROM audit_logs WHERE result='failed'),
           'cursor_ok',cursor_state IS NOT DISTINCT FROM (SELECT committed_cursor
                FROM collection_batch_receipts WHERE task_id=t.id ORDER BY batch_seq DESC LIMIT 1),
           'has_cursor',cursor_state IS NOT NULL)
         FROM collection_tasks t").fetch_one(&state.pool).await.unwrap()
}

#[tokio::test]
#[ignore = "requires local PostgreSQL 17+ with CREATEDB"]
async fn archive_rollback_retry_and_replay() {
    isolated(verify_archive).await;
}

async fn verify_archive(pool: PgPool) {
    let (state, source, mut exec) = setup(
        pool,
        "file",
        json!({"dataset_name":"normalized-records.jsonl"}),
        250,
    )
    .await;
    // Fail COMMIT after progress, audits and deliveries have been written.
    // Only SQLSTATE 23503 advances the non-transactional witness.
    run_sql(
        &state,
        "CREATE TEMP SEQUENCE fk_fault;
             CREATE FUNCTION pg_temp.reject_receipt() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                IF NOT (SELECT is_called FROM pg_temp.fk_fault) THEN
                    UPDATE collection_batch_receipts SET task_id=-1 WHERE task_id=NEW.task_id;
                END IF;
                RETURN NEW;
             EXCEPTION WHEN foreign_key_violation THEN
                PERFORM nextval('pg_temp.fk_fault');
                RAISE;
             END $$;
             CREATE CONSTRAINT TRIGGER fk_fault AFTER INSERT ON collection_batch_receipts
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION pg_temp.reject_receipt()",
    )
    .await;
    assert!(matches!(
        tick_with(&state, &Memory::default()).await,
        Err(AppError::Unavailable {
            code: "STORAGE_FAILURE",
            retryable: true,
            ..
        })
    ));
    let failed = totals(&state).await;
    assert_eq!(failed["counts"], json!([0, 0, 0, 0, 0]));
    for key in [
        "sources",
        "works",
        "receipts",
        "events",
        "deliveries",
        "reviews",
        "success",
    ] {
        assert_eq!(failed[key], 0, "{key}");
    }
    assert_eq!(failed["failed"], 1);
    assert_eq!(failed["has_cursor"], false);
    (exec.execution_version, exec.lease_token) = sqlx::query_as(
        "UPDATE collection_tasks SET status='running',execution_version=execution_version+1,
               lease_token=gen_random_uuid(),lease_until=now()+interval '1 hour',version=version+1
             WHERE status='retrying' AND retry_count=1 AND failure_code='STORAGE_FAILURE'
               AND (SELECT is_called FROM pg_temp.fk_fault)
             RETURNING execution_version,lease_token",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    eprintln!("archive FK rollback: {failed}");

    let mut pages = vec![];
    for seq in 1..=2 {
        let mut conn = state.pool.acquire().await.unwrap();
        let task = snapshot(&mut conn, exec, source).await.unwrap().unwrap();
        let raw = Memory::default();
        let page = task
            .read(&state, &mut conn, exec.task_id, &raw)
            .await
            .unwrap();
        let batch = task.archive(&raw, page, seq).await.unwrap();
        drop(conn);
        assert_eq!(tick_with(&state, &Memory::default()).await.unwrap(), 1);
        let progress = totals(&state).await;
        assert_eq!(progress["cursor_ok"], true);
        assert_eq!(progress["has_cursor"], seq == 1);
        assert_eq!(progress["receipts"], seq);
        pages.push(batch);
    }
    let saved = totals(&state).await;
    assert_eq!(saved["counts"], json!([487, 410, 1, 0, 76]));
    assert_eq!(
        saved["reasons"],
        json!({"missing_application_number":64,"orphan_supplement":2,"out_of_scope":10})
    );
    assert_eq!(saved["sources"], 487);
    assert_eq!(saved["linked"], 411);
    assert_eq!(saved["works"], 410);
    assert_eq!(saved["status"], "succeeded");
    assert_eq!(saved["failed"], 1);
    assert_eq!(saved["success"], 413);
    // The number of projects eligible for publication depends on the
    // capture year. Compare the live totals to both persisted receipts.
    let (reviews, events): (i64, i64) = sqlx::query_as(
        "SELECT sum((auxiliary_entity_counts->>'review_cases')::integer),
                sum((auxiliary_entity_counts->>'outbox_events')::integer)
         FROM collection_batch_receipts",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(events > 0 && reviews >= 64);
    assert_eq!(saved["reviews"], reviews);
    assert_eq!(saved["events"], events);
    assert_eq!(saved["deliveries"], 2 * events);
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_records WHERE quality_status='pending_link'
             AND achievement_id IS NULL AND quarantine_reason='missing_application_number'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(pending, 64);
    for page in pages {
        let seq = page.batch_seq;
        let replay = process_batch(&state, exec, page).await.unwrap();
        let matches: bool = sqlx::query_scalar(
            "SELECT committed_at=$2 AND processed_count=$3 AND COALESCE(committed_cursor #>> '{}','')=$4
                 AND new_count=$5 AND updated_count=$6 AND duplicate_count=$7 AND quarantined_count=$8
                 AND quarantine_reason_counts=$9 AND auxiliary_entity_counts=$10
             FROM collection_batch_receipts WHERE batch_seq=$1",
        )
        .bind(seq)
        .bind(replay.saved_at)
        .bind(replay.processed_count)
        .bind(replay.committed_cursor)
        .bind(replay.new_count)
        .bind(replay.updated_count)
        .bind(replay.duplicate_count)
        .bind(replay.quarantined_count)
        .bind(replay.quarantine_reason_counts)
        .bind(replay.auxiliary_entity_counts)
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert!(matches);
    }
    assert_eq!(totals(&state).await, saved);
    eprintln!("archive replay, 78 foreign keys, pending_link={pending}: {saved}");
}

async fn live(code: &'static str, kind: &'static str, params: Value) {
    isolated(async move |pool| {
        let (state, _, _) = setup(pool, code, params, 5).await;
        let result = tick_with(&state, &Memory::default()).await;
        let saved = totals(&state).await;
        eprintln!("{code} first batch: {saved}");
        if let Err(AppError::Unavailable { code: error, .. }) = result {
            assert_eq!(saved["failed"], 1);
            assert_eq!(saved["receipts"], 0);
            assert_eq!(saved["sources"], 0);
            assert_eq!(saved["has_cursor"], false);
            panic!("{code}: {error}");
        }
        assert!(matches!(result, Ok(1)));
        assert_eq!(saved["receipts"], 1);
        assert_eq!(saved["cursor_ok"], true);
        assert_eq!(saved["failed"], 0);
        let count = saved["counts"][0].as_i64().unwrap();
        assert!((1..=5).contains(&count));
        assert_eq!(saved["sources"], count);
        let linked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM source_records r JOIN achievements a ON r.achievement_id=a.id
             JOIN data_sources d ON r.source_id=d.id JOIN collection_tasks t ON t.id=r.task_id
             WHERE d.source_code=$1 AND a.type=$2 AND r.data_scope='real' AND t.source_id=d.id",
        )
        .bind(code)
        .bind(kind)
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert!(linked > 0);
        assert_eq!(saved["linked"], linked);
        assert_eq!(saved["works"], saved["counts"][1]);
        assert_eq!(
            saved["published"].as_i64().unwrap() + saved["pending"].as_i64().unwrap(),
            saved["works"]
        );
        assert_eq!(saved["deliveries"], 2 * saved["events"].as_i64().unwrap());
    })
    .await;
}

#[tokio::test]
#[ignore = "requires local CREATEDB and live NSF"]
async fn nsf_first_batch() {
    live("nsf", "project", json!({"keyword":"data"})).await;
}

#[tokio::test]
#[ignore = "requires local CREATEDB and configured live OpenAlex"]
async fn openalex_first_batch() {
    live("openalex", "paper", json!({"publication_year":2024})).await;
}

#[tokio::test]
#[ignore = "需要可创建隔离数据库的本地 PostgreSQL 17"]
async fn governance_migrations_preserve_origins_and_policy_on_replay() {
    isolated(async |pool| {
        sqlx::raw_sql("INSERT INTO scholars(name,normalized_name) VALUES('甲','甲'),('乙','乙');
            INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,use_basis,mapping_version)
            VALUES('fixture','测试','file','{paper}','公开','1');
            INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id) VALUES(1,'a',1);
            UPDATE ai_governance_policy SET auto_enabled=false;
            INSERT INTO governance_dirty_buckets(name_key) VALUES('甲');")
            .execute(&pool).await.unwrap();
        share_storage::ensure_initial_schema(&pool).await.unwrap();
        sqlx::query("UPDATE scholar_source_mappings SET scholar_id=2").execute(&pool).await.unwrap();
        share_storage::ensure_initial_schema(&pool).await.unwrap();
        let ok:bool=sqlx::query_scalar("SELECT (SELECT origin_scholar_id=1 AND scholar_id=2 FROM scholar_source_mappings)
            AND (SELECT count(*)=1 AND bool_and(NOT auto_enabled) FROM ai_governance_policy)")
            .fetch_one(&pool).await.unwrap();
        assert!(ok);
        assert!(sqlx::query("INSERT INTO governance_dirty_buckets(name_key) VALUES('甲')")
            .execute(&pool).await.unwrap_err().as_database_error().unwrap().is_unique_violation());
        assert!(sqlx::query("INSERT INTO disambiguation_exclusions(pair_kind,primary_scholar_id)
            VALUES('contribution_target',1)").execute(&pool).await.unwrap_err().as_database_error().unwrap().is_check_violation());
    }).await;
}
