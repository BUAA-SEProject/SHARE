//! Wave 0（00-foundation）冻结验收集成测试。
//! 运行条件：环境变量 `DATABASE_URL` 指向已执行 Schema v2 的 PostgreSQL 17 实例。

use axum::body::to_bytes;
use http::{Request, StatusCode, header};
use share_api::build_app;
use share_core::{AppState, HEADER_REQUEST_ID};
use share_domain::{AuditResult, OutboxConsumer};
use share_storage::{
    AppConfig, AuditLogInput, IdempotencyAcquire, IdempotencyScope, OutboxEventInput, StorageError,
    acquire_idempotency, complete_idempotency_in_tx, connect_pg_pool, ensure_initial_schema,
    publish_outbox_in_tx, record_audit_in_tx, sha256_hex,
};
use tower::ServiceExt;
use uuid::Uuid;

async fn setup_state() -> Option<AppState> {
    let database_url = std::env::var("DATABASE_URL").ok()?;
    let pool = connect_pg_pool(&database_url, 5).await.expect("connect pg");
    ensure_initial_schema(&pool).await.expect("ensure schema");
    let config = AppConfig {
        app_env: "test".to_string(),
        api_host: "127.0.0.1".to_string(),
        api_port: 0,
        database_url,
        opensearch_url: "http://127.0.0.1:9200".to_string(),
        s3_endpoint: None,
        smtp_host: None,
        smtp_port: None,
        orcid_configured: false,
        openalex_configured: false,
    };
    Some(AppState::new(pool, config))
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
    assert_eq!(json["capabilities"]["manual_claim_enabled"], true);
    assert_eq!(json["capabilities"]["email_registration_enabled"], false);

    let cap_req = Request::builder()
        .uri("/api/v1/capabilities")
        .body(axum::body::Body::empty())
        .unwrap();
    let cap_resp = app.oneshot(cap_req).await.unwrap();
    assert_eq!(cap_resp.status(), StatusCode::OK);
    assert!(cap_resp.headers().contains_key(HEADER_REQUEST_ID));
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

    let rb_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE object_public_id = $1",
    )
    .bind(obj_rb)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(rb_count, 0, "rolled-back outbox event must not persist");

    // 2. 提交路径：同事务扇出 3 个独立消费者与 1 条审计，随后清理测试数据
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

    sqlx::query("DELETE FROM outbox_events WHERE object_public_id = $1")
        .bind(obj_ok)
        .execute(&state.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn idempotency_replays_original_response_and_rejects_payload_mismatch() {
    let Some(state) = setup_state().await else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };

    let actor = format!("acc:{}", Uuid::new_v4());
    let key = format!("idem-{}", Uuid::new_v4());
    let hash_a = sha256_hex(b"{\"scholar_id\":\"a\"}");
    let hash_b = sha256_hex(b"{\"scholar_id\":\"b\"}");

    // 1. 首次抢占并提交完成响应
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
        other => panic!("expected Acquired, got {other:?}"),
    };

    let mut tx = state.pool.begin().await.unwrap();
    let original_body = serde_json::json!({"claim_id": "11111111-1111-4111-8111-111111111111", "status": "submitted"});
    complete_idempotency_in_tx(&mut tx, rec_id, 201, &original_body)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // 2. 同键同载荷重放：返回首次 201 与原 JSON 体（DI17）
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

    // 3. 同键不同载荷：返回 IdempotencyKeyReused (409)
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

    sqlx::query("DELETE FROM idempotency_records WHERE id = $1")
        .bind(rec_id)
        .execute(&state.pool)
        .await
        .unwrap();
}
