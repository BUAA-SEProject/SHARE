//! Wave 0（00-foundation）冻结验收集成测试。
//! 运行条件：环境变量 `DATABASE_URL` 指向已执行 Schema v2 的 PostgreSQL 17 实例。

use axum::{Extension, Router, body::to_bytes, middleware, routing::get};
use chrono::{Duration, Utc};
use http::{Request, StatusCode, header};
use share_api::{build_app, build_app_state};
use share_core::{
    AppError, AppState, ClientIp, HEADER_REQUEST_ID, request_id_and_no_store_middleware,
};
use share_domain::{AuditResult, OutboxConsumer};
use share_storage::{
    AppConfig, AuditLogInput, IdempotencyAcquire, IdempotencyScope, OutboxEventInput, StorageError,
    acquire_idempotency, complete_idempotency_in_tx, connect_pg_pool, derive_csrf_token,
    ensure_initial_schema, lookup_active_session, publish_outbox_in_tx, record_audit_in_tx,
    release_idempotency, sha256_hex,
};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;
use uuid::Uuid;

fn test_config(database_url: String) -> AppConfig {
    AppConfig {
        app_env: "test".to_string(),
        api_host: "127.0.0.1".to_string(),
        api_port: 0,
        app_secret: "test-app-secret-for-csrf-derivation-only".to_string(),
        public_base_url: None,
        trust_proxy_headers: false,
        database_url,
        opensearch_url: "http://127.0.0.1:9200".to_string(),
        opensearch_works_index: "share_works".to_string(),
        opensearch_scholars_index: "share_scholars".to_string(),
        s3_endpoint: Some("http://127.0.0.1:9000".to_string()),
        s3_region: "us-east-1".to_string(),
        s3_access_key: Some("test-s3-key".to_string()),
        s3_secret_key: Some("super-secret-s3-value".to_string()),
        s3_bucket_raw_sources: "share-raw-sources".to_string(),
        s3_bucket_claim_proofs: "share-claim-proofs".to_string(),
        smtp_host: Some("127.0.0.1".to_string()),
        smtp_port: Some(1025),
        smtp_from: None,
        smtp_tls_enabled: false,
        smtp_password: Some("super-secret-smtp-pass".to_string()),
        smtp_secret_configured: true,
        orcid_client_id: Some("orcid-id".to_string()),
        orcid_client_secret: Some("super-secret-orcid-value".to_string()),
        orcid_configured: true,
        orcid_redirect_uri: None,
        orcid_env: Some("sandbox".to_string()),
        openalex_api_key: Some("super-secret-openalex-key".to_string()),
        openalex_configured: true,
        maintenance_mode: false,
    }
}

async fn setup_state() -> Option<AppState> {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").ok()?;
    let pool = connect_pg_pool(&database_url, 5).await.expect("connect pg");
    ensure_initial_schema(&pool).await.expect("ensure schema");
    Some(build_app_state(pool, test_config(database_url)))
}

#[test]
fn app_config_debug_redacts_secrets_and_csrf_derivation_is_deterministic() {
    let cfg = test_config("postgresql://u:secret-db-pass@127.0.0.1:5432/share".to_string());
    let dbg = format!("{cfg:?}");
    for secret in [
        "test-app-secret-for-csrf-derivation-only",
        "secret-db-pass",
        "super-secret-s3-value",
        "super-secret-smtp-pass",
        "super-secret-orcid-value",
        "super-secret-openalex-key",
    ] {
        assert!(!dbg.contains(secret), "AppConfig Debug leaked secret: {secret}");
    }

    let t1 = derive_csrf_token(&cfg.app_secret, "raw-cookie-session-1");
    let t2 = derive_csrf_token(&cfg.app_secret, "raw-cookie-session-1");
    let t3 = derive_csrf_token(&cfg.app_secret, "raw-cookie-session-2");
    assert_eq!(t1, t2, "get_session must re-derive identical csrf_token on page refresh");
    assert_ne!(t1, t3, "different sessions must have distinct csrf_tokens");
    assert_eq!(t1.len(), 64);
}

#[tokio::test]
async fn middleware_sets_request_id_and_no_store_on_health_and_capabilities() {
    let Some(state) = setup_state().await else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };
    let app = build_app(state);

    let req = Request::builder()
        .uri("/api/v1/health")
        .header(HEADER_REQUEST_ID, "freeze-check-001")
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(HEADER_REQUEST_ID).unwrap().to_str().unwrap(),
        "freeze-check-001"
    );
    assert_eq!(
        resp.headers().get(header::CACHE_CONTROL).unwrap().to_str().unwrap(),
        "no-store"
    );
    let body = to_bytes(resp.into_body(), 65536).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["database"], "ok");
    assert_eq!(json["capabilities"]["claim_manual"], true);
    assert_eq!(json["capabilities"]["registration"], false);
    assert_eq!(json["capabilities"]["maintenance"], false);

    // 验证 GET /api/v1/capabilities 严格返回 responses.json#Capabilities 规定的 5 个布尔字段
    let cap_req = Request::builder()
        .uri("/api/v1/capabilities")
        .body(axum::body::Body::empty())
        .unwrap();
    let cap_resp = app.oneshot(cap_req).await.unwrap();
    assert_eq!(cap_resp.status(), StatusCode::OK);
    assert!(cap_resp.headers().contains_key(HEADER_REQUEST_ID));
    let cap_body = to_bytes(cap_resp.into_body(), 65536).await.unwrap();
    let cap_json: serde_json::Value = serde_json::from_slice(&cap_body).unwrap();
    let cap_obj = cap_json.as_object().unwrap();
    assert_eq!(cap_obj.len(), 5, "capabilities must contain exactly 5 public boolean flags");
    assert_eq!(cap_json["registration"], false);
    assert_eq!(cap_json["claim_email"], false);
    assert_eq!(cap_json["claim_orcid"], false);
    assert_eq!(cap_json["claim_manual"], true);
    assert_eq!(cap_json["maintenance"], false);
    assert!(!cap_obj.contains_key("openalex_key_configured"));
}

#[tokio::test]
async fn error_response_matches_request_id_header_and_sets_retry_after_on_429() {
    async fn conflict_handler() -> Result<&'static str, AppError> {
        Err(AppError::Conflict {
            code: "VERSION_CONFLICT",
            message: "expected version mismatch".to_string(),
        })
    }

    async fn rate_limited_handler() -> Result<&'static str, AppError> {
        Err(AppError::rate_limited("too many requests", 45))
    }

    async fn in_progress_handler() -> Result<&'static str, AppError> {
        Err(AppError::from(StorageError::OperationInProgress))
    }

    let app = Router::new()
        .route("/conflict", get(conflict_handler))
        .route("/rate-limit", get(rate_limited_handler))
        .route("/in-progress", get(in_progress_handler))
        .layer(middleware::from_fn(request_id_and_no_store_middleware));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/conflict")
                .header(HEADER_REQUEST_ID, "req-err-sync-001")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert_eq!(
        resp.headers().get(HEADER_REQUEST_ID).unwrap().to_str().unwrap(),
        "req-err-sync-001"
    );
    let body = to_bytes(resp.into_body(), 65536).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["code"], "VERSION_CONFLICT");
    assert_eq!(json["request_id"], "req-err-sync-001");

    let rl_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/rate-limit")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rl_resp.status(), StatusCode::TOO_MANY_REQUESTS);
    let hdr_req_id = rl_resp
        .headers()
        .get(HEADER_REQUEST_ID)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert_eq!(
        rl_resp.headers().get(header::RETRY_AFTER).unwrap().to_str().unwrap(),
        "45"
    );
    let rl_body = to_bytes(rl_resp.into_body(), 65536).await.unwrap();
    let rl_json: serde_json::Value = serde_json::from_slice(&rl_body).unwrap();
    assert_eq!(rl_json["code"], "RATE_LIMITED");
    assert_eq!(rl_json["retryable"], true);
    assert_eq!(rl_json["request_id"], hdr_req_id);
    assert_ne!(rl_json["request_id"], "pending-request-id");

    // DI17: OPERATION_IN_PROGRESS 必须为 409 且 retryable = true
    let ip_resp = app
        .oneshot(
            Request::builder()
                .uri("/in-progress")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ip_resp.status(), StatusCode::CONFLICT);
    let ip_body = to_bytes(ip_resp.into_body(), 65536).await.unwrap();
    let ip_json: serde_json::Value = serde_json::from_slice(&ip_body).unwrap();
    assert_eq!(ip_json["code"], "OPERATION_IN_PROGRESS");
    assert_eq!(ip_json["retryable"], true);
}

#[tokio::test]
async fn tcp_connect_info_populates_client_ip_extension_for_rate_limiting() {
    async fn echo_ip(Extension(ClientIp(ip)): Extension<ClientIp>) -> String {
        ip.map(|v| v.to_string()).unwrap_or_else(|| "none".to_string())
    }

    let app = Router::new()
        .route("/whoami", get(echo_ip))
        .layer(middleware::from_fn(request_id_and_no_store_middleware));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"GET /whoami HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    server.abort();
    assert!(raw.contains("200 OK"), "unexpected response: {raw}");
    assert!(raw.ends_with("127.0.0.1"), "expected peer IP 127.0.0.1, got: {raw}");
}

#[tokio::test]
async fn outbox_and_audit_transaction_rolls_back_and_commits_atomically() {
    let Some(state) = setup_state().await else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };

    // 1. 回滚路径：事务回滚后 outbox_events、outbox_consumer_deliveries、audit_logs 均不得残留
    let obj_rb = Uuid::new_v4();
    {
        let mut tx = state.pool.begin().await.unwrap();
        publish_outbox_in_tx(
            &mut tx,
            OutboxEventInput {
                object_kind: "achievement",
                object_public_id: obj_rb,
                object_version: 1,
                event_type: "ACHIEVEMENT_HIDDEN",
                priority: 1,
                payload: serde_json::json!({"reason": "rollback_test"}),
                consumers: &[
                    OutboxConsumer::SearchProjector,
                    OutboxConsumer::StatsProjector,
                    OutboxConsumer::Notifier,
                ],
            },
        )
        .await
        .unwrap();
        record_audit_in_tx(
            &mut tx,
            AuditLogInput {
                actor_kind: "system",
                actor_account_db_id: None,
                operator_id: None,
                operation_id: "set_publication",
                target_kind: "achievement",
                target_public_id: Some(obj_rb),
                result: AuditResult::Succeeded,
                before_version: Some(1),
                after_version: Some(2),
                reason: Some("rollback_test"),
                request_id: "req-rb-1",
                details: serde_json::json!({}),
            },
        )
        .await
        .unwrap();
        tx.rollback().await.unwrap();
    }

    let rb_outbox_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE object_public_id = $1",
    )
    .bind(obj_rb)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(rb_outbox_count, 0, "rolled-back outbox event must not persist");

    let rb_audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE target_public_id = $1",
    )
    .bind(obj_rb)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(rb_audit_count, 0, "rolled-back audit log must not persist");

    // 2. 提交路径：同事务扇出 3 个独立消费者并写入 1 条审计，提交后两者均可见
    let obj_ok = Uuid::new_v4();
    {
        let mut tx = state.pool.begin().await.unwrap();
        publish_outbox_in_tx(
            &mut tx,
            OutboxEventInput {
                object_kind: "achievement",
                object_public_id: obj_ok,
                object_version: 1,
                event_type: "ACHIEVEMENT_PUBLISHED",
                priority: 10,
                payload: serde_json::json!({}),
                consumers: &[
                    OutboxConsumer::SearchProjector,
                    OutboxConsumer::StatsProjector,
                    OutboxConsumer::Notifier,
                ],
            },
        )
        .await
        .unwrap();
        record_audit_in_tx(
            &mut tx,
            AuditLogInput {
                actor_kind: "system",
                actor_account_db_id: None,
                operator_id: None,
                operation_id: "set_publication",
                target_kind: "achievement",
                target_public_id: Some(obj_ok),
                result: AuditResult::Succeeded,
                before_version: Some(1),
                after_version: Some(2),
                reason: Some("commit_test"),
                request_id: "req-ok-1",
                details: serde_json::json!({"published": true}),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let consumer_count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM outbox_consumer_deliveries d
        JOIN outbox_events e ON e.id = d.outbox_event_id
        WHERE e.object_public_id = $1
        "#,
    )
    .bind(obj_ok)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(consumer_count, 3);

    let ok_audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE target_public_id = $1 AND request_id = 'req-ok-1'",
    )
    .bind(obj_ok)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(ok_audit_count, 1, "committed audit log must persist atomically");

    sqlx::query("DELETE FROM outbox_events WHERE object_public_id = $1")
        .bind(obj_ok)
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM audit_logs WHERE target_public_id = $1")
        .bind(obj_ok)
        .execute(&state.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn idempotency_replays_rejects_mismatch_and_releases_on_rollback() {
    let Some(state) = setup_state().await else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };

    let actor = format!("acc:{}", Uuid::new_v4());
    let key = format!("idem-{}", Uuid::new_v4());
    let hash_a = sha256_hex(b"{\"scholar_id\":\"a\"}");
    let hash_b = sha256_hex(b"{\"scholar_id\":\"b\"}");

    // 1. 模拟业务失败回滚：释放 in_progress 占位后同键可立即重试成功
    let aborted_id = match acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor,
            operation_id: "create_claim",
            target_id: "",
            idempotency_key: &key,
            request_hash: &hash_a,
        },
    )
    .await
    .unwrap()
    {
        IdempotencyAcquire::Acquired(id) => id,
        other => panic!("expected Acquired, got {other:?}"),
    };
    release_idempotency(&state.pool, aborted_id).await.unwrap();

    // 2. 重试抢占并提交完成响应
    let rec_id = match acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor,
            operation_id: "create_claim",
            target_id: "",
            idempotency_key: &key,
            request_hash: &hash_a,
        },
    )
    .await
    .unwrap()
    {
        IdempotencyAcquire::Acquired(id) => id,
        other => panic!("expected Acquired after release, got {other:?}"),
    };

    let mut tx = state.pool.begin().await.unwrap();
    let original_body = serde_json::json!({"claim_id": "11111111-1111-4111-8111-111111111111", "status": "submitted"});
    complete_idempotency_in_tx(&mut tx, rec_id, 201, &original_body)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // 已提交的记录调用 release_idempotency 不得被误删
    release_idempotency(&state.pool, rec_id).await.unwrap();

    // 3. 同键同载荷重放：返回首次 201 与原 JSON 体（DI17）
    let replay = acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor,
            operation_id: "create_claim",
            target_id: "",
            idempotency_key: &key,
            request_hash: &hash_a,
        },
    )
    .await
    .unwrap();
    match replay {
        IdempotencyAcquire::Replayed { status, body } => {
            assert_eq!(status, 201);
            assert_eq!(body, original_body);
        }
        other => panic!("expected Replayed, got {other:?}"),
    }

    // 4. 同键不同载荷：返回 IdempotencyKeyReused (409)
    let conflict = acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor,
            operation_id: "create_claim",
            target_id: "",
            idempotency_key: &key,
            request_hash: &hash_b,
        },
    )
    .await;
    assert!(matches!(conflict, Err(StorageError::IdempotencyKeyReused)));

    // 5. Fencing 验证：若占位已因超时被回收并由请求 B 接管，旧请求 A 提交必须失败（影响 0 行 -> OperationInProgress）
    let race_key = format!("idem-race-{}", Uuid::new_v4());
    let id_a = match acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor,
            operation_id: "create_claim",
            target_id: "",
            idempotency_key: &race_key,
            request_hash: &hash_a,
        },
    )
    .await
    .unwrap()
    {
        IdempotencyAcquire::Acquired(id) => id,
        other => panic!("expected Acquired for A, got {other:?}"),
    };
    // 模拟 A 占位超时（超过 2 分钟），B 合法回收并接管执行权
    sqlx::query("UPDATE idempotency_records SET created_at = now() - INTERVAL '3 minutes' WHERE id = $1")
        .bind(id_a)
        .execute(&state.pool)
        .await
        .unwrap();
    let id_b = match acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor,
            operation_id: "create_claim",
            target_id: "",
            idempotency_key: &race_key,
            request_hash: &hash_a,
        },
    )
    .await
    .unwrap()
    {
        IdempotencyAcquire::Acquired(id) => id,
        other => panic!("expected Acquired for B after stale reclamation, got {other:?}"),
    };
    assert_ne!(id_a, id_b);

    // 旧请求 A 尝试提交必须被 fencing 拦截并回滚，绝不能与 B 双提交
    let mut tx_a = state.pool.begin().await.unwrap();
    let stale_res = complete_idempotency_in_tx(&mut tx_a, id_a, 201, &original_body).await;
    assert!(
        matches!(stale_res, Err(StorageError::OperationInProgress)),
        "stale owner A must be fenced out on commit"
    );
    tx_a.rollback().await.unwrap();

    // 合法持有者 B 正常提交成功
    let mut tx_b = state.pool.begin().await.unwrap();
    complete_idempotency_in_tx(&mut tx_b, id_b, 201, &original_body)
        .await
        .unwrap();
    tx_b.commit().await.unwrap();

    sqlx::query("DELETE FROM idempotency_records WHERE id IN ($1, $2)")
        .bind(rec_id)
        .bind(id_b)
        .execute(&state.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn lookup_active_session_slides_idle_window_capped_by_absolute_expiry() {
    let Some(state) = setup_state().await else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };

    let suffix = Uuid::new_v4().simple().to_string();
    let username = format!("u_{}", &suffix[..12]);
    let email = format!("{username}@example.edu");
    let raw_secret = format!("session-secret-{suffix}");
    let secret_hash = sha256_hex(raw_secret.as_bytes());
    let csrf_hash = sha256_hex(b"csrf-token-test");

    let account_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO accounts (username, username_lower, display_name, email, email_normalized, password_hash, status)
        VALUES ($1, lower($1), 'Freeze Tester', $2, lower($2), 'argon2id$placeholder', 'active')
        RETURNING id
        "#,
    )
    .bind(&username)
    .bind(&email)
    .fetch_one(&state.pool)
    .await
    .unwrap();

    let now = Utc::now();
    let initial_idle = now + Duration::minutes(2);
    let absolute_exp = now + Duration::minutes(10);

    sqlx::query(
        r#"
        INSERT INTO sessions (account_id, secret_hash, csrf_token_hash, idle_expires_at, absolute_expires_at)
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(account_id)
    .bind(&secret_hash)
    .bind(&csrf_hash)
    .bind(initial_idle)
    .bind(absolute_exp)
    .execute(&state.pool)
    .await
    .unwrap();

    let verified = lookup_active_session(&state.pool, &raw_secret)
        .await
        .unwrap()
        .expect("active session must be found");
    assert!(
        verified.idle_expires_at > initial_idle,
        "active request must slide idle_expires_at forward"
    );
    assert!(
        verified.idle_expires_at <= verified.absolute_expires_at,
        "slid idle_expires_at must never exceed absolute_expires_at"
    );

    sqlx::query("DELETE FROM accounts WHERE id = $1")
        .bind(account_id)
        .execute(&state.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn public_dictionary_and_home_keep_their_cache_policy() {
    let Some(state) = setup_state().await else {
        return;
    };
    let app = build_app(state);
    for (uri, policy) in [
        (
            "/api/v1/topics?system=topic&system_version=topic-v1",
            "public, max-age=300, stale-while-revalidate=60",
        ),
        (
            "/api/v1/public/home-overview",
            "no-store",
        ),
    ] {
        let request = Request::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], policy);
    }
}
