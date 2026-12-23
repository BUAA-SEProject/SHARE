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
        Ok((StatusCode::CREATED, json!({"result":"first"})))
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
        Ok((StatusCode::CREATED, json!({"result":"other"})))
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
        Ok((StatusCode::CREATED, json!({"result":"retried"})))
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
        .bind(id.id.into_inner())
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
            .bind(id.id.into_inner())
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
        assert_eq!(
            row,
            (original.id.into_inner(), state.into(), prefix.clone())
        );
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

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, header},
    middleware,
};
use share_core::{
    HEADER_CSRF_TOKEN, HEADER_IDEMPOTENCY_KEY, HEADER_REQUEST_ID, SESSION_COOKIE_NAME,
    request_id_and_no_store_middleware,
};
use tower::ServiceExt;

// Each fixture gets a fresh connection with only pg_temp in the search path.
// Session material is generated per test, never logged, and only digests go into SQL.
struct Site {
    pool: PgPool,
    app: Router,
    account: i64,
    session: String,
    csrf: String,
}

impl Site {
    async fn new() -> Self {
        let pool = test_pool().await;
        sqlx::raw_sql(
            "CREATE TEMP TABLE accounts (LIKE public.accounts INCLUDING ALL);
             CREATE TEMP TABLE sessions (LIKE public.sessions INCLUDING ALL);
             CREATE TEMP TABLE audit_logs (LIKE public.audit_logs INCLUDING ALL);
             CREATE TEMP TABLE outbox_events (LIKE public.outbox_events INCLUDING ALL);
             CREATE TEMP TABLE outbox_consumer_deliveries (LIKE public.outbox_consumer_deliveries INCLUDING ALL);
             CREATE TEMP TABLE contributions (LIKE public.contributions INCLUDING ALL);
             CREATE TEMP TABLE data_sources (LIKE public.data_sources INCLUDING ALL);
             INSERT INTO data_sources (source_code,name,acquisition_method,allowed_types,use_basis,mapping_version)
                VALUES ('demo','Demo Archive','file',ARRAY['paper'],'public','v1');"
        ).execute(&pool).await.unwrap();
        let account: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (username,username_lower,display_name,email,email_normalized,password_hash,status,is_admin)
             VALUES ('adminTest','admintest','Test','test@example.org','test@example.org',
                     gen_random_uuid()::text,'active',true) RETURNING id"
        ).fetch_one(&pool).await.unwrap();
        let session = Uuid::new_v4().to_string();
        let csrf = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO sessions (account_id,secret_hash,csrf_token_hash,idle_expires_at,absolute_expires_at)
             VALUES ($1,$2,$3,now()+interval '20 minutes',now()+interval '1 hour')"
        ).bind(account).bind(sha256_hex(session.as_bytes())).bind(sha256_hex(csrf.as_bytes()))
            .execute(&pool).await.unwrap();
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        let app = Router::new()
            .nest("/api/v1", crate::router())
            .layer(middleware::from_fn(request_id_and_no_store_middleware))
            .with_state(state);
        Self {
            pool,
            app,
            account,
            session,
            csrf,
        }
    }

    fn post(&self, key: &str, data: &Value) -> Request<Body> {
        Request::post("/api/v1/admin/scholars")
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("{SESSION_COOKIE_NAME}={}", self.session),
            )
            .header(HEADER_CSRF_TOKEN, &self.csrf)
            .header(HEADER_IDEMPOTENCY_KEY, key)
            .body(Body::from(serde_json::to_vec(data).unwrap()))
            .unwrap()
    }

    async fn send(&self, mut req: Request<Body>, expected: StatusCode) -> Value {
        let trace = Uuid::new_v4().to_string();
        req.headers_mut()
            .insert(HEADER_REQUEST_ID, trace.parse().unwrap());
        let response = self.app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), expected);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(response.headers()[HEADER_REQUEST_ID], trace);
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        if !expected.is_success() {
            assert_eq!(body["request_id"], trace);
            assert!(body["retryable"].is_boolean());
        }
        body
    }

    async fn counts(&self) -> (i64, i64, i64, i64, i64, i64) {
        sqlx::query_as(
            "SELECT (SELECT count(*) FROM scholars), (SELECT count(*) FROM scholar_source_mappings),
                    (SELECT count(*) FROM audit_logs), (SELECT count(*) FROM outbox_events),
                    (SELECT count(*) FROM outbox_consumer_deliveries), (SELECT count(*) FROM idempotency_records)"
        ).fetch_one(&self.pool).await.unwrap()
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn http_create_replays_once_and_audits_only_safe_fields() {
    let site = Site::new().await;
    let key = Uuid::new_v4().to_string();
    let mut data = request();
    data["scholar_spec"]["aliases"] = json!(["测试别名"]);
    data["scholar_spec"]["biography"] = json!("仅简介");
    let body = site.send(site.post(&key, &data), StatusCode::CREATED).await;
    let id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let time = body["public_updated_at"].as_str().unwrap();
    chrono::DateTime::parse_from_rfc3339(time).unwrap();
    assert_eq!(
        body,
        json!({
            "id":id,"name":"同名","aliases":["测试别名"],"biography":"仅简介",
            "topic_ids":[],"status":"published","version":1,
            "claim_state":"unclaimed","ordered_achievement_ids":[],"portal_version":1,
            "public_updated_at":time,"source_refs":[{"public_url":"https://faculty.example.edu/person",
                "source_name":"faculty.example.edu","captured_at":time}]
        })
    );
    let replay = site.send(site.post(&key, &data), StatusCode::CREATED).await;
    assert_eq!(replay, body);
    data["evidence"][0]["explanation"] = json!("已更新的理由");
    let conflict = site
        .send(site.post(&key, &data), StatusCode::CONFLICT)
        .await;
    assert_eq!(conflict["code"], "IDEMPOTENCY_KEY_REUSED");
    assert_eq!(site.counts().await, (1, 0, 1, 1, 2, 1));
    let (actor, details, reason): (i64, Value, String) = sqlx::query_as(
        "SELECT actor_account_id,details,reason FROM audit_logs
         WHERE actor_kind='account' AND operation_id='create_scholar' AND target_kind='scholar'
           AND target_public_id=$1 AND result='succeeded' AND before_version IS NULL
           AND after_version=1 AND request_id <> ''",
    )
    .bind(id)
    .fetch_one(&site.pool)
    .await
    .unwrap();
    assert_eq!(actor, site.account);
    assert_eq!(details["role"], "admin");
    for value in [
        "同名",
        "仅简介",
        "测试别名",
        "机构主页核实",
        "faculty.example.edu",
    ] {
        assert!(!details.to_string().contains(value) && !reason.contains(value));
    }
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM outbox_events WHERE object_kind='scholar' AND object_public_id=$1
         AND object_version=1 AND event_type='SCHOLAR_UPSERTED' AND priority=10",
    )
    .bind(id)
    .fetch_one(&site.pool)
    .await
    .unwrap();
    assert_eq!(
        payload,
        json!({"data_scope":"real","claim_state":"unclaimed"})
    );
    let delivered: Vec<String> = sqlx::query_scalar(
        "SELECT consumer_name FROM outbox_consumer_deliveries d JOIN outbox_events e
         ON d.outbox_event_id=e.id WHERE status='pending' AND e.object_public_id=$1 ORDER BY consumer_name"
    ).bind(id).fetch_all(&site.pool).await.unwrap();
    assert_eq!(delivered, ["search_projector", "stats_projector"]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn http_authorization_precedes_replay_and_invalid_input_never_reserves_a_key() {
    let site = Site::new().await;
    let key = Uuid::new_v4().to_string();
    let data = request();
    for (name, status) in [
        ("cookie", StatusCode::UNAUTHORIZED),
        (HEADER_CSRF_TOKEN, StatusCode::FORBIDDEN),
        (HEADER_IDEMPOTENCY_KEY, StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let mut req = site.post(&key, &data);
        req.headers_mut().remove(name);
        site.send(req, status).await;
    }
    let mut broken = site.post(&key, &data);
    *broken.body_mut() = Body::from("{");
    site.send(broken, StatusCode::BAD_REQUEST).await;
    let mut extra = data.clone();
    extra["scholar_spec"]["admin_override"] = json!(true);
    site.send(site.post(&key, &extra), StatusCode::UNPROCESSABLE_ENTITY)
        .await;
    site.send(site.post("short", &data), StatusCode::UNPROCESSABLE_ENTITY)
        .await;
    assert_eq!(site.counts().await, (0, 0, 0, 0, 0, 0));
    site.send(site.post(&key, &data), StatusCode::CREATED).await;
    sqlx::query("UPDATE accounts SET is_admin=false WHERE id=$1")
        .bind(site.account)
        .execute(&site.pool)
        .await
        .unwrap();
    site.send(site.post(&key, &data), StatusCode::FORBIDDEN)
        .await;
    let denied: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE result='failed' AND actor_account_id=$1
         AND operation_id='create_scholar' AND target_public_id IS NULL
         AND reason='admin_required' AND details=jsonb_build_object('role','researcher')",
    )
    .bind(site.account)
    .fetch_one(&site.pool)
    .await
    .unwrap();
    assert_eq!(denied, 1);
    sqlx::query("UPDATE accounts SET status='disabled' WHERE id=$1")
        .bind(site.account)
        .execute(&site.pool)
        .await
        .unwrap();
    site.send(site.post(&key, &data), StatusCode::UNAUTHORIZED)
        .await;
    assert_eq!(site.counts().await, (1, 0, 2, 1, 2, 1));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn http_ac09_creates_distinct_namesakes_and_leaves_unresolved_credit_untouched() {
    let site = Site::new().await;
    let record = source(&site.pool, 1, 1).await;
    sqlx::raw_sql(
        "UPDATE source_records SET source_url='https://archive.example.edu/work';
         INSERT INTO contributions (achievement_id,raw_name,role_code) VALUES (1,'同名','author');",
    )
    .execute(&site.pool)
    .await
    .unwrap();
    let data = from_record(&record);
    let key = Uuid::new_v4().to_string();
    let candidate = site.send(site.post(&key, &data), StatusCode::CREATED).await;
    assert_eq!(candidate["status"], "candidate");
    assert_eq!(candidate["source_refs"].as_array().unwrap().len(), 1);
    let reference = &candidate["source_refs"][0];
    assert_eq!(reference["source_name"], "Demo Archive");
    assert_eq!(reference["public_url"], "https://archive.example.edu/work");
    assert_eq!(reference.as_object().unwrap().len(), 3);
    chrono::DateTime::parse_from_rfc3339(reference["captured_at"].as_str().unwrap()).unwrap();
    assert_eq!(site.counts().await, (1, 1, 1, 0, 0, 1));
    let public = site
        .send(
            site.post(&Uuid::new_v4().to_string(), &request()),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(public["name"], candidate["name"]);
    assert_ne!(public["id"], candidate["id"]);
    assert_eq!(public["status"], "published");
    let unlinked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM contributions WHERE raw_name='同名' AND status='unresolved' AND scholar_id IS NULL"
    ).fetch_one(&site.pool).await.unwrap();
    assert_eq!(unlinked, 1);
    let next_key = Uuid::new_v4().to_string();
    let conflict = site
        .send(site.post(&next_key, &data), StatusCode::CONFLICT)
        .await;
    assert_eq!(conflict["code"], "VERSION_OR_STATE_CONFLICT");
    let _new = source(&site.pool, 1, 2).await;
    let replay = site
        .send(site.post(&next_key, &data), StatusCode::CONFLICT)
        .await;
    assert_ne!(replay["request_id"], conflict["request_id"]);
    assert_eq!(replay["message"], conflict["message"]);
    let stale = site
        .send(
            site.post(&Uuid::new_v4().to_string(), &data),
            StatusCode::CONFLICT,
        )
        .await;
    assert_ne!(stale["message"], conflict["message"]);
    assert_eq!(
        site.send(site.post(&key, &data), StatusCode::CREATED).await,
        candidate
    );
    let failed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE result='failed' AND operation_id='create_scholar'",
    )
    .fetch_one(&site.pool)
    .await
    .unwrap();
    assert_eq!(failed, 2);
    assert_eq!(site.counts().await, (2, 1, 4, 1, 2, 4));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn http_omits_missing_and_non_public_source_urls() {
    let site = Site::new().await;
    let mut data = from_record(&source(&site.pool, 1, 1).await);
    for (index, url) in [
        None,
        Some("http://archive.example.edu/work"),
        Some("https://archive.local/work"),
        Some("https://127.0.0.1/work"),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("UPDATE pg_temp.source_records SET source_url=$1")
            .bind(url)
            .execute(&site.pool)
            .await
            .unwrap();
        data["scholar_spec"]["source_author_key"] = json!(format!("person-{index}"));
        let body = site
            .send(
                site.post(&Uuid::new_v4().to_string(), &data),
                StatusCode::CREATED,
            )
            .await;
        assert_eq!(body["source_refs"], json!([]));
        assert_eq!(body["status"], "candidate");
    }
    assert_eq!(site.counts().await, (4, 4, 4, 0, 0, 4));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn http_audit_or_delivery_failure_reverts_every_write_and_allows_retry() {
    for table in ["audit_logs", "outbox_consumer_deliveries"] {
        let site = Site::new().await;
        let mut data = from_record(&source(&site.pool, 1, 1).await);
        data["evidence"] = json!([page()]);
        let key = Uuid::new_v4().to_string();
        // Only test-local relations are changed. Application writes still use share-storage.
        let constraint = if table == "audit_logs" {
            "result <> 'succeeded'"
        } else {
            "consumer_name <> 'stats_projector'"
        };
        sqlx::query(&format!(
            "ALTER TABLE pg_temp.{table} ADD CONSTRAINT fail_write CHECK ({constraint})"
        ))
        .execute(&site.pool)
        .await
        .unwrap();
        let err = site
            .send(site.post(&key, &data), StatusCode::INTERNAL_SERVER_ERROR)
            .await;
        assert_eq!(err["code"], "INTERNAL_ERROR");
        assert_eq!(site.counts().await, (0, 0, 0, 0, 0, 0));
        sqlx::query(&format!(
            "ALTER TABLE pg_temp.{table} DROP CONSTRAINT fail_write"
        ))
        .execute(&site.pool)
        .await
        .unwrap();
        site.send(site.post(&key, &data), StatusCode::CREATED).await;
        assert_eq!(site.counts().await, (1, 1, 1, 1, 2, 1));
    }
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
    .bind(id.id.into_inner())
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
