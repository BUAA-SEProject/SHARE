use super::*;
use crate::source::tests::{at, paper, prepare};
use crate::{cie, envelope::archive};
use share_storage::AppConfig;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

pub(crate) async fn pool() -> PgPool {
    let config = AppConfig::from_env().expect("local test configuration");
    let options = config
        .database_url
        .parse::<PgConnectOptions>()
        .expect("database configuration")
        .options([("search_path", "pg_temp")]);
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TEMP TABLE data_sources (LIKE public.data_sources INCLUDING ALL);
         CREATE TEMP TABLE collection_tasks (LIKE public.collection_tasks INCLUDING ALL);
         CREATE TEMP TABLE source_records (LIKE public.source_records INCLUDING ALL);
         INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,use_basis,mapping_version,status)
         SELECT name,name,'file',ARRAY['paper','project','patent','award'],'fixture','mapping-v1','enabled'
         FROM unnest(ARRAY['file','bundle']) AS name;"
    ).execute(&pool).await.unwrap();
    pool
}

pub(crate) async fn task(pool: &PgPool, code: &str, scope: &str) -> TaskId {
    TaskId(
        sqlx::query_scalar(
            "INSERT INTO collection_tasks
        (source_id,data_scope,mapping_version,created_by,status,lease_token,lease_until,started_at)
        SELECT id,$2,mapping_version,1,'running',gen_random_uuid(),now()+interval '1 hour',now()
        FROM data_sources WHERE source_code=$1 RETURNING public_id",
        )
        .bind(code)
        .bind(scope)
        .fetch_one(pool)
        .await
        .unwrap(),
    )
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn versions_preserve_metadata_history_and_rollback() {
    let pool = pool().await;
    let id = task(&pool, "file", "real").await;
    let long = "甲".repeat(500);
    let first = paper(&long, "Title");
    let mut tx = pool.begin().await.unwrap();
    let a = save(&mut tx, id, prepare(&first), "raw/a").await.unwrap();
    assert_eq!(
        (a.content_version, a.duplicate, a.previous_id),
        (1, false, None)
    );
    assert!(matches!(a.cleaned, Some(Cleaned::Paper(_))));
    tx.commit().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE source_records SET achievement_id=17 WHERE public_id=$1")
        .bind(a.public_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let again = PreparedSource::from_record(
        &first,
        "second edition",
        "fixture",
        at() + chrono::Duration::days(1),
    )
    .unwrap();
    let dup = save(&mut tx, id, again, "raw/b").await.unwrap();
    assert!(dup.duplicate && dup.cleaned.is_none());
    assert_eq!(dup.public_id, a.public_id);
    let b = save(&mut tx, id, prepare(&paper(&long, "Changed")), "raw/c")
        .await
        .unwrap();
    assert_eq!(
        (b.content_version, b.duplicate, b.previous_id),
        (2, false, Some(a.public_id))
    );
    assert_ne!(a.public_id, b.public_id);
    let replay = save(&mut tx, id, prepare(&first), "raw/d").await.unwrap();
    assert!(replay.duplicate && replay.cleaned.is_none());
    assert_eq!(replay.public_id, a.public_id);
    let history:Vec<(i32,Option<i64>,String)> = sqlx::query_as(
        "SELECT content_version,achievement_id,raw_object_key FROM source_records ORDER BY content_version")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(
        history,
        vec![(1, Some(17), "raw/a".into()), (2, None, "raw/c".into())]
    );
    let matches: bool = sqlx::query_scalar(
        "SELECT r.source_record_key LIKE '~etl:key:%' AND r.use_basis='fixture'
            AND r.rule_version=$1 AND r.source_url='https://example.org/item'
            AND r.fetched_at=$2 AND r.payload_hash=$3 AND t.public_id=$4
         FROM source_records r JOIN collection_tasks t ON t.id=r.task_id WHERE r.public_id=$5",
    )
    .bind(RULE_VERSION)
    .bind(at())
    .bind(prepare(&first).envelope.content_hash)
    .bind(id.into_inner())
    .bind(a.public_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(matches);
    tx.rollback().await.unwrap();
    let remaining: (i64, i32) =
        sqlx::query_as("SELECT count(*),max(content_version) FROM source_records")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining, (1, 1));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn registry_scope_basis_and_private_reference_are_checked_before_writing() {
    let pool = pool().await;
    let real = task(&pool, "file", "real").await;
    let bundle = task(&pool, "bundle", "real").await;
    let mut original = pool.begin().await.unwrap();
    let prior = save(
        &mut original,
        real,
        prepare(&paper("k", "Title")),
        "raw/real",
    )
    .await
    .unwrap();
    original.commit().await.unwrap();
    sqlx::query("UPDATE collection_tasks SET status='succeeded',lease_token=NULL,lease_until=NULL,finished_at=now() WHERE public_id=$1")
        .bind(real.into_inner()).execute(&pool).await.unwrap();
    let sim = task(&pool, "file", "simulated").await;
    let mut tx = pool.begin().await.unwrap();
    let row = paper("k", "Title");
    for raw in [
        "",
        "/local",
        "raw/../file",
        "https://example.org/raw",
        "raw?query",
        "a\\b",
        "raw//file",
    ] {
        assert!(matches!(
            save(&mut tx, bundle, prepare(&row), raw).await,
            Err(SaveError::InvalidObjectKey)
        ));
    }
    assert!(matches!(
        save(&mut tx, sim, prepare(&row), "raw/1").await,
        Err(SaveError::TaskMismatch)
    ));
    assert!(matches!(
        save(&mut tx, real, prepare(&row), "raw/1").await,
        Err(SaveError::TaskMismatch)
    ));
    let bad = PreparedSource::from_record(&row, "v2", "other", at()).unwrap();
    assert!(matches!(
        save(&mut tx, bundle, bad, "raw/1").await,
        Err(SaveError::TaskMismatch)
    ));
    let first = save(&mut tx, bundle, prepare(&row), "raw/1").await.unwrap();
    let mut other = paper("k", "Title");
    other.source = "other".into();
    let second = save(&mut tx, bundle, prepare(&other), "raw/2")
        .await
        .unwrap();
    assert_ne!(first.public_id, second.public_id);
    other.source = "file".into();
    other.data_scope = DataScope::Simulated;
    let third = save(&mut tx, sim, prepare(&other), "raw/3").await.unwrap();
    assert_eq!(third.content_version, 1);
    let counts: (i64, i64) =
        sqlx::query_as("SELECT count(*),count(DISTINCT source_record_key) FROM source_records")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(counts, (4, 4));
    assert_ne!(prior.public_id, third.public_id);
    let separate: bool = sqlx::query_scalar(
        "SELECT count(DISTINCT source_id)=1 AND count(DISTINCT data_scope)=2
        AND max(content_version)=1 FROM source_records WHERE public_id IN ($1,$2)",
    )
    .bind(prior.public_id)
    .bind(third.public_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(separate);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn archived_sources_and_personal_rows_do_not_create_achievements() {
    let pool = pool().await;
    let id = task(&pool, "bundle", "real").await;
    let mut tx = pool.begin().await.unwrap();
    let mut rows: Vec<_> = archive().unwrap().map(Result::unwrap).collect();
    rows.extend(cie::archive().unwrap());
    let mut duplicates = 0;
    for (index, row) in rows.iter().enumerate() {
        let stored = save(&mut tx, id, prepare(row), &format!("raw/{index}"))
            .await
            .unwrap();
        if stored.duplicate {
            duplicates += 1;
        }
    }
    assert_eq!(duplicates, 169);
    let totals:(i64,i64,i64,i64,i64)=sqlx::query_as(
        "SELECT count(*),count(achievement_id),count(*) FILTER(WHERE quality_status='normalized'),
            count(*) FILTER(WHERE quality_status='pending_link' AND quarantine_reason='missing_application_number'),
            count(*) FILTER(WHERE quality_status='out_of_scope' AND quarantine_reason='out_of_scope')
         FROM source_records").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(totals, (505, 0, 413, 64, 28));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn unlinked_and_invalid_rows_replay_without_replacing_valid_evidence() {
    let pool = pool().await;
    let id = task(&pool, "file", "real").await;
    let mut tx = pool.begin().await.unwrap();
    let a = prepare(&paper("", "One"));
    let colliding = a.envelope.source_record_key.clone();
    let saved = save(&mut tx, id, a, "raw/a").await.unwrap();
    assert!(
        save(&mut tx, id, prepare(&paper("", "One")), "raw/b")
            .await
            .unwrap()
            .duplicate
    );
    let b = save(&mut tx, id, prepare(&paper("", "Two")), "raw/c")
        .await
        .unwrap();
    let c = save(&mut tx, id, prepare(&paper(&colliding, "One")), "raw/d")
        .await
        .unwrap();
    assert_ne!(b.public_id, saved.public_id);
    assert_ne!(c.public_id, saved.public_id);
    let mut invalid = paper("bad", "Malformed");
    invalid.source_fields.clear();
    save(&mut tx, id, prepare(&invalid), "raw/e").await.unwrap();
    let results:(i64,i64,i64)=sqlx::query_as("SELECT count(*),
        count(*) FILTER (WHERE quality_status='pending_link' AND quarantine_reason='missing_source_identity'),
        count(*) FILTER (WHERE quality_status='quarantined' AND quarantine_reason='invalid_paper')
        FROM source_records WHERE content_version=1")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(results, (4, 2, 1));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn file_row_errors_keep_only_immutable_locators_and_never_count_failed_files() {
    use crate::envelope::RowError;
    let pool = pool().await;
    let id = task(&pool, "file", "real").await;
    let mut tx = pool.begin().await.unwrap();
    let file = sha256_hex(b"fixture");
    let rejected = |line, reason| {
        PreparedSource::rejected_line(&file, line, reason, DataScope::Real, "fixture", at())
    };
    for reason in [
        RowError::FileLimit,
        RowError::UnrecognizableFile,
        RowError::ReadFailed,
    ] {
        assert!(rejected(1, reason).is_err());
    }
    assert!(rejected(0, RowError::Malformed).is_err());
    for (i, reason) in [
        RowError::Malformed,
        RowError::InvalidEnvelope,
        RowError::Scope,
        RowError::Oversize,
    ]
    .into_iter()
    .enumerate()
    {
        let source = rejected(i + 1, reason).unwrap();
        let replay = PreparedSource::parse(&source.private_bytes()).unwrap();
        assert_eq!(replay.quality, source.quality);
        let first = save(&mut tx, id, source, "raw/file").await.unwrap();
        assert!(first.cleaned.is_none() && !first.duplicate);
        let again = save(&mut tx, id, replay, "raw/file").await.unwrap();
        assert!(again.duplicate && again.public_id == first.public_id);
    }
    let totals: (i64, i64) = sqlx::query_as(
        "SELECT count(*),count(DISTINCT quarantine_reason)
        FROM source_records WHERE quality_status='quarantined' AND achievement_id IS NULL
        AND raw_object_key='raw/file' AND source_record_key LIKE '~etl:line:real:%'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(totals, (4, 4));
}
