use super::*;
use crate::scholar_store::insert_scholar;
use serde_json::json;
use share_storage::AppConfig;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use uuid::Uuid;

fn page() -> Value {
    json!({"kind":"public_url", "url":"https://faculty.example.edu/person", "explanation":"机构主页核实"})
}

fn request() -> Value {
    json!({
        "scholar_spec": {
            "name":"同名", "aliases":[], "biography":"", "topic_ids":[],
            "source_author_key":null, "orcid":null, "evidence":[page()]
        },
        "evidence":[page()]
    })
}

fn parse(value: Value) -> CreateScholarInput {
    let input: CreateScholarInput = serde_json::from_value(value).unwrap();
    input.validate().unwrap();
    input
}

// The search path never resolves an unqualified write to a persistent table,
// even if the connection is replaced. LIKE copies Schema v2 checks and indexes.
async fn test_pool() -> PgPool {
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
        "CREATE TEMP TABLE idempotency_records (LIKE public.idempotency_records INCLUDING ALL);
         CREATE TEMP TABLE scholars (LIKE public.scholars INCLUDING ALL);
         CREATE TEMP TABLE scholar_source_mappings (LIKE public.scholar_source_mappings INCLUDING ALL);
         CREATE TEMP TABLE source_records (LIKE public.source_records INCLUDING ALL);
         CREATE TEMP TABLE topics (LIKE public.topics INCLUDING ALL);"
    ).execute(&pool).await.unwrap();
    pool
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn canonical_replay_preserves_full_author_key_both_evidence_lists_and_actor_scope() {
    let pool = test_pool().await;
    let actor = AccountId::new();
    let key = Uuid::new_v4().to_string();
    let mut data = request();
    let prefix = "甲".repeat(240);
    data["scholar_spec"]["source_author_key"] = json!(format!("{prefix}1"));
    let original = parse(data.clone());
    let first = create_idempotently(&pool, actor, &key, &original, async |_, _| {
        Ok(json!({"result":"first"}))
    })
    .await
    .unwrap();
    assert_eq!(first, (StatusCode::CREATED, json!({"result":"first"})));
    let reordered = parse(json!({"evidence":data["evidence"],"scholar_spec":data["scholar_spec"]}));
    let replay = create_idempotently(&pool, actor, &key, &reordered, async |_, _| {
        panic!("replay must skip creation")
    })
    .await
    .unwrap();
    assert_eq!(replay, first);
    for (path, replacement) in [
        ("/scholar_spec/source_author_key", format!("{prefix}2")),
        ("/scholar_spec/evidence/0/explanation", "另一份说明".into()),
        ("/evidence/0/explanation", "其他依据".into()),
    ] {
        let mut changed = data.clone();
        *changed.pointer_mut(path).unwrap() = json!(replacement);
        let err = create_idempotently(&pool, actor, &key, &parse(changed), async |_, _| {
            panic!("conflicts must skip creation")
        })
        .await
        .unwrap_err();
        assert!(matches!(
            err,
            AppError::Conflict {
                code: "IDEMPOTENCY_KEY_REUSED",
                ..
            }
        ));
    }
    let (_, body) = create_idempotently(&pool, AccountId::new(), &key, &original, async |_, _| {
        Ok(json!({"result":"other"}))
    })
    .await
    .unwrap();
    assert_eq!(body["result"], "other");
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn failed_work_rolls_back_and_immediately_releases_the_key() {
    let pool = test_pool().await;
    let actor = AccountId::new();
    let key = Uuid::new_v4().to_string();
    let input = parse(request());
    let failed = create_idempotently(&pool, actor, &key, &input, async |tx, _| {
        sqlx::query("INSERT INTO scholars(name, normalized_name) VALUES ('test', 'test')")
            .execute(&mut **tx)
            .await
            .unwrap();
        Err(AppError::Internal("injected failure".into()))
    })
    .await;
    assert!(matches!(failed, Err(AppError::Internal(_))));
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM scholars), (SELECT count(*) FROM idempotency_records)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0));
    let (status, _) = create_idempotently(&pool, actor, &key, &input, async |_, _| {
        Ok(json!({"result":"retried"}))
    })
    .await
    .unwrap();
    assert_eq!(status, StatusCode::CREATED);
}

async fn source(pool: &PgPool, source_id: i64, version: i32) -> Value {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO source_records
            (source_id, source_record_key, content_version, payload_hash, raw_object_key,
             use_basis, data_scope, rule_version, quality_status, fetched_at)
         VALUES ($1, 'work', $2, repeat('a',64), 'fixture', 'open', 'real', 'v1', 'normalized', now())
         RETURNING public_id"
    ).bind(source_id).bind(version).fetch_one(pool).await.unwrap();
    json!({"kind":"source_record", "source_record_id":id, "source_version":version, "explanation":"来源署名"})
}

fn from_record(record: &Value) -> Value {
    let mut data = request();
    data["scholar_spec"]["source_author_key"] = json!("A123");
    data["scholar_spec"]["evidence"] = json!([record]);
    data["evidence"] = json!([record]);
    data
}

async fn assert_rejected(pool: &PgPool, data: Value, status: StatusCode) {
    let mut tx = pool.begin().await.unwrap();
    let input: CreateScholarInput = serde_json::from_value(data).unwrap();
    let result = match input.validate() {
        Ok(()) => insert_scholar(&mut tx, &input).await,
        Err(err) => Err(err),
    };
    assert_eq!(result.unwrap_err().status_code(), status);
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn same_names_stay_separate_and_either_evidence_list_can_confirm_publication() {
    let pool = test_pool().await;
    let record = source(&pool, 1, 1).await;
    let mut tx = pool.begin().await.unwrap();
    for (index, location) in [None, Some("/evidence"), Some("/scholar_spec/evidence")]
        .into_iter()
        .enumerate()
    {
        let mut data = from_record(&record);
        data["scholar_spec"]["source_author_key"] = json!(format!("person-{index}"));
        if let Some(path) = location {
            *data.pointer_mut(path).unwrap() = json!([page()]);
        }
        let id = insert_scholar(&mut tx, &parse(data)).await.unwrap();
        let (status, key, evidence): (String, String, Value) = sqlx::query_as(
            "SELECT s.publication_status, m.external_author_key, m.evidence
             FROM scholars s JOIN scholar_source_mappings m ON s.id=m.scholar_id
             WHERE s.public_id=$1 AND m.source_id=1 AND m.status='active'",
        )
        .bind(id.into_inner())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(key, format!("person-{index}"));
        assert_eq!(status, if index == 0 { "candidate" } else { "published" });
        let refs = evidence.as_array().unwrap();
        assert!(refs.contains(&record));
        if index != 0 {
            assert!(refs.contains(&page()));
        }
    }
    let id = insert_scholar(&mut tx, &parse(request())).await.unwrap();
    let state: String =
        sqlx::query_scalar("SELECT publication_status FROM scholars WHERE public_id=$1")
            .bind(id.into_inner())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(state, "published");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM scholars")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(count, 4);
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn rejects_stale_missing_or_non_current_source_despite_public_page() {
    let pool = test_pool().await;
    let old = source(&pool, 1, 1).await;
    let current = source(&pool, 1, 2).await;
    for path in ["/evidence", "/scholar_spec/evidence"] {
        let mut data = request();
        *data.pointer_mut(path).unwrap() = json!([old]);
        assert_rejected(&pool, data.clone(), StatusCode::CONFLICT).await;
        let mut changed = current.clone();
        changed["source_version"] = json!(1);
        *data.pointer_mut(path).unwrap() = json!([changed]);
        assert_rejected(&pool, data.clone(), StatusCode::CONFLICT).await;
        changed["source_record_id"] = json!(Uuid::new_v4());
        *data.pointer_mut(path).unwrap() = json!([changed]);
        assert_rejected(&pool, data, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn author_mapping_requires_one_source_and_never_overwrites_existing_decisions() {
    let pool = test_pool().await;
    let record = source(&pool, 1, 1).await;
    let second = source(&pool, 2, 1).await;
    let mut data = from_record(&record);
    data["evidence"] = json!([second]);
    assert_rejected(&pool, data, StatusCode::UNPROCESSABLE_ENTITY).await;
    let mut data = request();
    data["scholar_spec"]["source_author_key"] = json!("ambiguous");
    assert_rejected(&pool, data, StatusCode::UNPROCESSABLE_ENTITY).await;
    let mut data = from_record(&record);
    let prefix = "名".repeat(240);
    data["scholar_spec"]["source_author_key"] = json!(format!("{prefix}A"));
    let mut tx = pool.begin().await.unwrap();
    let original = insert_scholar(&mut tx, &parse(data.clone())).await.unwrap();
    tx.commit().await.unwrap();
    data["scholar_spec"]["source_author_key"] = json!(format!("{prefix}B"));
    for state in ["active", "rejected", "reassigned"] {
        sqlx::query("UPDATE scholar_source_mappings SET status=$1")
            .bind(state)
            .execute(&pool)
            .await
            .unwrap();
        assert_rejected(&pool, data.clone(), StatusCode::CONFLICT).await;
        let row: (Uuid, String, String) = sqlx::query_as(
            "SELECT s.public_id,m.status,m.external_author_key FROM scholar_source_mappings m
             JOIN scholars s ON s.id=m.scholar_id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row, (original.into_inner(), state.into(), prefix.clone()));
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn rejects_unconfirmed_identity_unusable_evidence_and_unknown_topics() {
    let pool = test_pool().await;
    let record = source(&pool, 1, 1).await;
    let mut weak = from_record(&record);
    weak["scholar_spec"]["source_author_key"] = Value::Null;
    assert_rejected(&pool, weak.clone(), StatusCode::UNPROCESSABLE_ENTITY).await;
    weak["scholar_spec"]["orcid"] = json!("0000-0002-1825-0097");
    assert_rejected(&pool, weak, StatusCode::UNPROCESSABLE_ENTITY).await;
    for (path, value) in [
        ("/evidence/0/explanation", json!("  ")),
        (
            "/scholar_spec/evidence/0/url",
            json!("https://localhost/person"),
        ),
        ("/evidence/0/url", json!("https://127.0.0.1/person")),
        ("/scholar_spec/topic_ids", json!([Uuid::new_v4()])),
    ] {
        let mut data = request();
        *data.pointer_mut(path).unwrap() = value;
        assert_rejected(&pool, data, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn pending_audit_rolls_back_scholar_mapping_and_reservation_together() {
    let pool = test_pool().await;
    let data = from_record(&source(&pool, 1, 1).await);
    let actor = AccountId::new();
    let key = Uuid::new_v4().to_string();
    let mut stale = data.clone();
    stale["evidence"][0]["source_version"] = json!(3);
    let invalid = create_idempotently(&pool, actor, &key, &parse(stale), create_in_tx).await;
    assert!(matches!(invalid, Err(AppError::Conflict { .. })));
    let result = create_idempotently(&pool, actor, &key, &parse(data), create_in_tx).await;
    assert!(matches!(
        result,
        Err(AppError::Unavailable {
            code: "SCHOLAR_CREATE_UNAVAILABLE",
            ..
        })
    ));
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM scholars), (SELECT count(*) FROM scholar_source_mappings),
                (SELECT count(*) FROM idempotency_records)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn checks_scope_quality_topic_and_orcid_before_accepting_a_mapping() {
    let pool = test_pool().await;
    let r = source(&pool, 1, 1).await;
    let mut data = from_record(&r);
    data["evidence"] = json!([page()]);
    data["scholar_spec"]["orcid"] = json!("0000-0002-1825-0097");
    let topic: Uuid = sqlx::query_scalar(
        "INSERT INTO topics(system,system_version,code,name,active)
        VALUES ('topic','topic-v1','cs','计算机',false) RETURNING public_id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    data["scholar_spec"]["topic_ids"] = json!([topic]);
    assert_rejected(&pool, data.clone(), StatusCode::UNPROCESSABLE_ENTITY).await;
    sqlx::query("UPDATE topics SET active=true")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE source_records SET data_scope='simulated'")
        .execute(&pool)
        .await
        .unwrap();
    let second = source(&pool, 2, 1).await;
    let mut mixed = data.clone();
    mixed["scholar_spec"]["source_author_key"] = Value::Null;
    mixed["evidence"] = json!([page(), second]);
    assert_rejected(&pool, mixed, StatusCode::UNPROCESSABLE_ENTITY).await;
    sqlx::query("UPDATE source_records SET quality_status='out_of_scope' WHERE source_id=1")
        .execute(&pool)
        .await
        .unwrap();
    assert_rejected(&pool, data.clone(), StatusCode::UNPROCESSABLE_ENTITY).await;
    sqlx::query("UPDATE source_records SET quality_status='normalized' WHERE source_id=1")
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let id = insert_scholar(&mut tx, &parse(data.clone())).await.unwrap();
    let stored: (String, Vec<Uuid>, String) = sqlx::query_as(
        "SELECT data_scope,display_topic_ids,orcid FROM scholars WHERE public_id=$1",
    )
    .bind(id.into_inner())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        stored,
        (
            "simulated".into(),
            vec![topic],
            "0000-0002-1825-0097".into()
        )
    );
    tx.commit().await.unwrap();
    data["scholar_spec"]["source_author_key"] = json!("different");
    assert_rejected(&pool, data, StatusCode::CONFLICT).await;
}
