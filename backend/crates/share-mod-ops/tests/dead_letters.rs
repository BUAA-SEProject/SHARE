use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    middleware,
};
use serde_json::Value;
use share_core::{AppState, request_id_and_no_store_middleware};
use share_storage::{AppConfig, PgTx, connect_pg_pool, ensure_initial_schema, sha256_hex};
use tower::ServiceExt;
use uuid::Uuid;

async fn account_with_session(tx: &mut PgTx<'_>, is_admin: bool) -> (i64, Uuid, String) {
    let username = format!("ops{}", &Uuid::new_v4().simple().to_string()[..24]);
    let email = format!("{username}@example.test");
    let (id, public_id) = sqlx::query_as(
        r#"
        INSERT INTO accounts
            (username, username_lower, display_name, email, email_normalized, password_hash, status, is_admin)
        VALUES ($1, $1, 'Ops test', $2, $2, 'test-hash', 'active', $3)
        RETURNING id, public_id
        "#,
    )
    .bind(username)
    .bind(email)
    .bind(is_admin)
    .fetch_one(&mut **tx)
    .await
    .unwrap();
    let token = Uuid::new_v4().simple().to_string();
    sqlx::query(
        r#"
        INSERT INTO sessions (account_id, secret_hash, csrf_token_hash, idle_expires_at, absolute_expires_at)
        VALUES ($1, $2, $2, now() + interval '20 minutes', now() + interval '1 hour')
        "#,
    )
    .bind(id)
    .bind(sha256_hex(token.as_bytes()))
    .execute(&mut **tx)
    .await
    .unwrap();
    (id, public_id, token)
}

async fn get(router: Router, token: &str, query: &str) -> (StatusCode, Value) {
    let response = router
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/admin/delivery-dead-letters{query}"))
                .header(header::COOKIE, format!("share_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn lists_only_latest_dead_attempts_with_admin_pagination() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };
    let pool = connect_pg_pool(&database_url, 2).await.unwrap();
    ensure_initial_schema(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let (admin, _, admin_session) = account_with_session(&mut tx, true).await;
    let (recipient, recipient_id, user_session) = account_with_session(&mut tx, false).await;

    let mut current_dead_ids = Vec::new();
    for (status, latest, code) in [
        ("dead", true, "SMTP_TIMEOUT"),
        ("dead", true, "legacy text: should not be returned"),
        ("sent", true, "SMTP_TIMEOUT"),
        ("dead", false, "SMTP_TIMEOUT"),
    ] {
        let notification: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO notifications (recipient_account_id, event_id, template_code, summary)
            VALUES ($1, $2, 'test', 'Test')
            RETURNING id
            "#,
        )
        .bind(recipient)
        .bind(Uuid::new_v4())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let attempt: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO notification_delivery_attempts
              (notification_id, recipient_account_id, status, is_latest, last_error_code, created_at)
            VALUES ($1, $2, $3, $4, $5, '2199-01-01T00:00:00Z')
            RETURNING public_id
            "#,
        )
        .bind(notification)
        .bind(recipient)
        .bind(status)
        .bind(latest)
        .bind(code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        if status == "dead" && latest {
            current_dead_ids.push(attempt.to_string());
        }
    }
    tx.commit().await.unwrap();

    let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
    let router = Router::new()
        .nest("/api/v1", share_mod_ops::router())
        .layer(middleware::from_fn(request_id_and_no_store_middleware))
        .with_state(state);
    let (forbidden, _) = get(router.clone(), &user_session, "").await;
    let (invalid, _) = get(router.clone(), &admin_session, "?unexpected=true").await;
    let (invalid_size, _) = get(router.clone(), &admin_session, "?page_size=51").await;
    let (first_status, first) = get(router.clone(), &admin_session, "?page_size=1").await;
    let cursor = first["next_cursor"].as_str().unwrap_or_default();
    let (second_status, second) = get(
        router,
        &admin_session,
        &format!("?page_size=1&cursor={cursor}"),
    )
    .await;

    let mut tx = pool.begin().await.unwrap();
    for statement in [
        "DELETE FROM notification_delivery_attempts WHERE recipient_account_id = $1",
        "DELETE FROM notifications WHERE recipient_account_id = $1",
    ] {
        sqlx::query(statement)
            .bind(recipient)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM accounts WHERE id IN ($1, $2)")
        .bind(admin)
        .bind(recipient)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(forbidden, StatusCode::FORBIDDEN);
    assert_eq!(invalid, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid_size, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(first_status, StatusCode::OK);
    assert_eq!(second_status, StatusCode::OK);
    assert_eq!(first["total"], second["total"]);
    assert_eq!(first["page_size"], 1);
    let items = [&first["items"][0], &second["items"][0]];
    let mut actual_ids = items.map(|item| item["id"].as_str().unwrap().to_owned());
    actual_ids.sort();
    current_dead_ids.sort();
    assert_eq!(actual_ids.as_slice(), current_dead_ids);
    for item in items {
        assert_eq!(item["recipient_id"], recipient_id.to_string());
        assert_eq!(item["channel"], "email");
        assert_eq!(item["status"], "dead");
        assert_eq!(item["attempt_count"], 1);
        assert!(item["next_attempt_at"].is_null());
        assert_eq!(item.as_object().unwrap().len(), 13);
        assert!(item["recipient_display_name"].is_string());
        assert!(
            item["recipient_email_masked"]
                .as_str()
                .unwrap()
                .starts_with("***@")
        );
        assert!(item["template_label"].is_string() && item["error_label"].is_string());
    }
    assert!(items.iter().any(|item| item["last_error_code"].is_null()));
    assert!(
        items
            .iter()
            .any(|item| item["last_error_code"] == "SMTP_TIMEOUT")
    );
}

async fn request(
    router: Router,
    method: &str,
    path: &str,
    token: &str,
    key: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, format!("share_session={token}"))
        .header("X-CSRF-Token", token)
        .header("Idempotency-Key", key)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn notifications_and_audit_enforce_permissions_and_redaction() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = connect_pg_pool(&database_url, 5).await.unwrap();
    ensure_initial_schema(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let (admin, admin_public, admin_session) = account_with_session(&mut tx, true).await;
    let (user, user_public, user_session) = account_with_session(&mut tx, false).await;
    let event = Uuid::new_v4();
    let notification: Uuid = sqlx::query_scalar(
        "INSERT INTO notifications (recipient_account_id, event_id, template_code, summary) VALUES ($1, $2, 'test', 'test') RETURNING public_id",
    ).bind(user).bind(event).fetch_one(&mut *tx).await.unwrap();
    let path = format!("/api/v1/notifications/{notification}/read");
    let reason_canary = "sensitive fixture";
    let request_id = format!("test-{}", Uuid::new_v4());
    let audit_id = share_storage::record_audit_in_tx(&mut tx, share_storage::AuditLogInput {
        actor_kind: "account", actor_account_db_id: Some(admin), operator_id: None,
        operation_id: "test_audit_redaction", target_kind: "notification", target_public_id: Some(notification),
        result: share_domain::AuditResult::Succeeded, before_version: Some(2), after_version: Some(3),
        reason: Some(reason_canary), request_id: &request_id,
        details: serde_json::json!({"actor_role":"admin","evidence_version":4,"proof":{"body":reason_canary}}),
    }).await.unwrap();
    tx.commit().await.unwrap();
    let router = Router::new()
        .nest("/api/v1", share_mod_ops::router())
        .layer(middleware::from_fn(request_id_and_no_store_middleware))
        .with_state(AppState::new(pool.clone(), AppConfig::from_env().unwrap()));

    let list = "/api/v1/notifications?unread_only=true";
    let key = "notification-test-key-01";
    let (list_status, initial) =
        request(router.clone(), "GET", list, &user_session, key, None).await;
    let (denied_read, _) = request(router.clone(), "POST", &path, &admin_session, key, None).await;
    let (read_status, read) =
        request(router.clone(), "POST", &path, &user_session, key, None).await;
    let (_, replay) = request(router.clone(), "POST", &path, &user_session, key, None).await;
    let (_, second_key) = request(
        router.clone(),
        "POST",
        &path,
        &user_session,
        "notification-test-key-02",
        None,
    )
    .await;
    let (_, after) = request(router.clone(), "GET", list, &user_session, key, None).await;
    let now = chrono::Utc::now();
    let from = (now - chrono::TimeDelta::days(2)).format("%Y-%m-%dT%H:%M:%SZ");
    let to = (now + chrono::TimeDelta::days(2)).format("%Y-%m-%dT%H:%M:%SZ");
    let audit = format!(
        "/api/v1/admin/audit-logs?actor_id={admin_public}&target_id={notification}&action=test_audit_redaction&time_from={from}&time_to={to}"
    );
    let (forbidden, _) = request(router.clone(), "GET", &audit, &user_session, key, None).await;
    let (audit_status, audited) = request(router, "GET", &audit, &admin_session, key, None).await;

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM audit_logs WHERE public_id = $1 OR (target_public_id = $2 AND operation_id = 'read_notification')")
        .bind(audit_id).bind(notification).execute(&mut *tx).await.unwrap();
    sqlx::query("DELETE FROM idempotency_records WHERE actor_key IN ($1,$2)")
        .bind(admin_public.to_string())
        .bind(user_public.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM notifications WHERE public_id = $1")
        .bind(notification)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM accounts WHERE id IN ($1,$2)")
        .bind(admin)
        .bind(user)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(list_status, StatusCode::OK);
    assert_eq!(initial["total"], 1);
    assert_eq!(initial["items"][0]["target_id"], Uuid::nil().to_string());
    assert_eq!(denied_read, StatusCode::NOT_FOUND);
    assert_eq!(read_status, StatusCode::OK);
    assert!(!read["read_at"].is_null());
    assert_eq!(read, replay);
    assert_eq!(read, second_key);
    assert_eq!(after["total"], 0);
    assert_eq!(forbidden, StatusCode::FORBIDDEN);
    assert_eq!(audit_status, StatusCode::OK);
    assert_eq!(audited["total"], 1);
    assert_eq!(audited["items"][0]["before_version"], 2);
    assert_eq!(audited["items"][0]["after_version"], 3);
    assert_eq!(
        audited["items"][0]["field_diff"],
        serde_json::json!({"evidence_version":4})
    );
    assert!(!audited.to_string().contains(reason_canary));
}

#[tokio::test]
async fn smtp_retries_and_manual_retry_target_only_the_failed_recipient() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let Ok(mailpit_host) = std::env::var("SHARE_OPS_MAILPIT_HOST") else {
        eprintln!("skipping live SMTP test: SHARE_OPS_MAILPIT_HOST not set");
        return;
    };
    let pool = connect_pg_pool(&database_url, 5).await.unwrap();
    ensure_initial_schema(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let (admin, admin_public, admin_session) = account_with_session(&mut tx, true).await;
    let (failed, failed_public, _) = account_with_session(&mut tx, false).await;
    let (sent, sent_public, _) = account_with_session(&mut tx, false).await;
    let event = Uuid::new_v4();
    let writer = share_mod_ops::notification_tx_writer();
    let scholar: i64 = sqlx::query_scalar("INSERT INTO scholars (name, normalized_name) VALUES ('Ops fixture', 'ops fixture') RETURNING id")
        .fetch_one(&mut *tx).await.unwrap();
    let claim: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO claim_applications (applicant_account_id, scholar_id, claim_status,
            control_status, control_channel, materials, reviewer_account_id, reviewed_at)
        VALUES ($1, $2, 'approved', 'manual_verified', 'manual', '[{}]', $3, now())
        RETURNING id
    "#,
    )
    .bind(failed)
    .bind(scholar)
    .bind(admin)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let binding: i64 = sqlx::query_scalar(r#"
        INSERT INTO ownership_bindings (scholar_id, account_id, approved_claim_id) VALUES ($1, $2, $3) RETURNING id
    "#).bind(scholar).bind(failed).bind(claim).fetch_one(&mut *tx).await.unwrap();
    let mut notices = Vec::new();
    for account in [failed_public, sent_public] {
        notices.push(
            writer
                .enqueue_in_app_and_email(
                    &mut tx,
                    share_core::tx_handoffs::NotificationEnqueueInput {
                        recipient_account_id: share_domain::AccountId(account),
                        event_id: event,
                        template_code: "claim_approved".into(),
                        target_kind: None,
                        target_public_id: None,
                        summary: format!("SHARE integration {event}"),
                        enqueue_email: true,
                    },
                )
                .await
                .unwrap(),
        );
    }
    let (failed_attempt,): (Uuid,) = sqlx::query_as(
        "SELECT a.public_id FROM notification_delivery_attempts a JOIN notifications n ON n.id=a.notification_id WHERE n.event_id=$1 AND a.recipient_account_id=$2",
    ).bind(event).bind(failed).fetch_one(&mut *tx).await.unwrap();
    sqlx::query("UPDATE notification_delivery_attempts SET next_retry_at = now() + interval '1 day' WHERE public_id=$1")
        .bind(failed_attempt).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();

    let mut config = AppConfig::from_env().unwrap();
    config.app_env = "test".into();
    config.smtp_host = Some(mailpit_host);
    config.smtp_password = None;
    config.smtp_tls_enabled = false;
    let good = AppState::new(pool.clone(), config.clone());
    let healthy_processed = share_mod_ops::run_notifier_tick(&good).await.unwrap();
    config.smtp_host = Some("127.0.0.1".into());
    config.smtp_port = Some(1);
    let bad = AppState::new(pool.clone(), config);
    let mut failures = Vec::new();
    for _ in 0..6 {
        sqlx::query(
            "UPDATE notification_delivery_attempts SET status=CASE WHEN attempt_number=1 THEN 'sending' ELSE status END, next_retry_at=now() WHERE public_id=$1",
        )
        .bind(failed_attempt)
        .execute(&pool)
        .await
        .unwrap();
        share_mod_ops::run_notifier_tick(&bad).await.unwrap();
        let state: (String, i32, i64) = sqlx::query_as(
            "SELECT status, attempt_number, round(extract(epoch from next_retry_at - now()))::bigint FROM notification_delivery_attempts WHERE public_id=$1"
        ).bind(failed_attempt).fetch_one(&pool).await.unwrap();
        let delivery: (String, i32, bool, bool, bool) = sqlx::query_as(
            "SELECT d.status,d.attempts,d.available_at=a.next_retry_at,
                    d.processed_at IS NOT NULL,d.last_error_code=a.last_error_code
             FROM notification_delivery_attempts a
             JOIN outbox_events e ON e.payload->>'delivery_attempt_id'=a.public_id::text
             JOIN outbox_consumer_deliveries d ON d.outbox_event_id=e.id
             WHERE a.public_id=$1 AND d.consumer_name='notifier'",
        )
        .bind(failed_attempt)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            delivery,
            (
                state.0.clone(),
                failures.len() as i32 + 1,
                true,
                state.0 == "dead",
                true
            )
        );
        failures.push(state);
    }
    let router = Router::new()
        .nest("/api/v1", share_mod_ops::router())
        .layer(middleware::from_fn(request_id_and_no_store_middleware))
        .with_state(good.clone());
    let binding_after_failures: (String, i64) =
        sqlx::query_as("SELECT status, version FROM ownership_bindings WHERE id=$1")
            .bind(binding)
            .fetch_one(&pool)
            .await
            .unwrap();
    let url = format!("/api/v1/admin/delivery-dead-letters/{failed_attempt}/retry");
    let body = serde_json::json!({"reason":"local integration test"});
    let ((retry_status, scheduled), (replay_status, replay)) = tokio::join!(
        request(
            router.clone(),
            "POST",
            &url,
            &admin_session,
            "mail-retry-test-0001",
            Some(body.clone())
        ),
        request(
            router.clone(),
            "POST",
            &url,
            &admin_session,
            "mail-retry-test-0001",
            Some(body.clone())
        ),
    );
    let (old_rejected, _) = request(
        router.clone(),
        "POST",
        &url,
        &admin_session,
        "mail-retry-test-0002",
        Some(body.clone()),
    )
    .await;
    let (conflict_replayed, _) = request(
        router,
        "POST",
        &url,
        &admin_session,
        "mail-retry-test-0002",
        Some(body),
    )
    .await;
    let audit_count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE target_public_id=$1 AND operation_id='retry_dead_letter'")
        .bind(failed_attempt).fetch_one(&pool).await.unwrap();
    let recovery_processed = share_mod_ops::run_notifier_tick(&good).await.unwrap();
    let succeeded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications n JOIN outbox_events e ON e.object_public_id=n.public_id
         JOIN outbox_consumer_deliveries d ON d.outbox_event_id=e.id
         WHERE n.event_id=$1 AND d.consumer_name='notifier' AND d.status='succeeded'
           AND d.attempts=1 AND d.processed_at IS NOT NULL AND d.last_error_code IS NULL"
    ).bind(event).fetch_one(&pool).await.unwrap();
    assert_eq!(succeeded, 2);
    let delivery_states: Vec<(i64, bool, String, i32)> = sqlx::query_as(
        r#"
        SELECT a.recipient_account_id, a.is_latest, a.status, a.attempt_number
        FROM notification_delivery_attempts a JOIN notifications n ON n.id=a.notification_id
        WHERE n.event_id=$1 ORDER BY a.id
    "#,
    )
    .bind(event)
    .fetch_all(&pool)
    .await
    .unwrap();
    let notice_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE event_id=$1")
            .bind(event)
            .fetch_one(&pool)
            .await
            .unwrap();

    let binding_after_recovery: (String, i64) =
        sqlx::query_as("SELECT status, version FROM ownership_bindings WHERE id=$1")
            .bind(binding)
            .fetch_one(&pool)
            .await
            .unwrap();

    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "DELETE FROM audit_logs WHERE target_public_id=$1 AND operation_id='retry_dead_letter'",
    )
    .bind(failed_attempt)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("DELETE FROM idempotency_records WHERE actor_key=$1")
        .bind(admin_public.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM outbox_events WHERE object_public_id=ANY($1) AND object_kind='notification'",
    )
    .bind(notices)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("DELETE FROM notification_delivery_attempts WHERE recipient_account_id IN ($1,$2)")
        .bind(failed)
        .bind(sent)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM notifications WHERE event_id=$1")
        .bind(event)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM ownership_bindings WHERE id=$1")
        .bind(binding)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM claim_applications WHERE id=$1")
        .bind(claim)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM scholars WHERE id=$1")
        .bind(scholar)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM accounts WHERE id IN ($1,$2,$3)")
        .bind(admin)
        .bind(failed)
        .bind(sent)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(healthy_processed >= 1);
    for (index, delay) in [60_i64, 300, 1800, 7200, 43200].into_iter().enumerate() {
        assert_eq!(failures[index].0, "pending");
        assert!((failures[index].2 - delay).abs() <= 2);
    }
    assert_eq!((&*failures[5].0, failures[5].1), ("dead", 6));
    assert_eq!(retry_status, StatusCode::OK);
    assert_eq!(replay_status, StatusCode::OK);
    assert_eq!(conflict_replayed, StatusCode::CONFLICT);
    assert_eq!(audit_count, 2);
    assert_eq!(scheduled, replay);
    assert_eq!(old_rejected, StatusCode::CONFLICT);
    assert!(recovery_processed >= 1);
    assert_eq!(notice_count, 2);
    assert_eq!(binding_after_failures, ("active".into(), 1));
    assert_eq!(binding_after_recovery, binding_after_failures);
    assert_eq!(
        delivery_states,
        [
            (failed, false, "dead".into(), 6),
            (sent, true, "sent".into(), 1),
            (failed, true, "sent".into(), 7)
        ]
    );
}

#[tokio::test]
async fn inbox_counts_all_kinds_before_paging_and_recuses_submitter() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = connect_pg_pool(&url, 2).await.unwrap();
    ensure_initial_schema(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let (admin, _, _) = account_with_session(&mut tx, true).await;
    let (user, _, _) = account_with_session(&mut tx, false).await;
    let name = format!("收件箱测试{}", Uuid::new_v4().simple());
    let scholar: i64 = sqlx::query_scalar(
        "INSERT INTO scholars(name,normalized_name,publication_status)
        VALUES($1,$1,'published') RETURNING id",
    )
    .bind(&name)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for statement in [
        "INSERT INTO claim_applications(scholar_id,applicant_account_id,control_channel,materials)
            VALUES($1,$2,'manual','[{}]')",
        "INSERT INTO submissions(scholar_id,submitter_account_id,achievement_payload,status)
            VALUES($1,$2,jsonb_build_object('achievement_spec',jsonb_build_object('type','paper','title','论文')),'submitted')",
        "INSERT INTO corrections(target_type,target_public_id,target_version,submitter_account_id,patch,evidence,status)
            SELECT 'scholar',public_id,version,$2,'[]','[]','submitted' FROM scholars WHERE id=$1",
        "INSERT INTO privacy_requests(scholar_id,requester_account_id,request_type,contact_email,control_channel,materials,reason)
            VALUES($1,$2,'other','test@example.org','manual','[]','修改信息')",
    ] {
        sqlx::query(statement).bind(scholar).bind(admin).execute(&mut *tx).await.unwrap();
    }
    sqlx::query("WITH claim AS (INSERT INTO claim_applications(scholar_id,applicant_account_id,control_channel,materials,
         claim_status,reviewer_account_id,reviewed_at) VALUES($1,$2,'manual','[{}]','approved',$3,now()) RETURNING id),
         binding AS (INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id)
         SELECT $1,$2,id FROM claim RETURNING id)
         INSERT INTO ownership_disputes(scholar_id,target_binding_id,target_binding_version,initiator_account_id,evidence,reason)
         SELECT $1,id,1,$3,'[]','核实归属' FROM binding")
        .bind(scholar).bind(user).bind(admin).execute(&mut *tx).await.unwrap();
    let inbox = |kind: &'static str, offset: i64| {
        sqlx::query_scalar::<_, Value>(include_str!("../src/inbox.sql"))
            .bind(admin)
            .bind(kind)
            .bind(name.clone())
            .bind(offset)
            .bind(20_i64)
    };
    let all = inbox("all", 0).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(all["total"], 5);
    for item in all["items"].as_array().unwrap() {
        assert_eq!(item["self_submitted"], true);
        assert_eq!(item["allowed_actions"], serde_json::json!([]));
        assert!(item["blocked_reason"].is_string());
        assert_eq!(all["counts"][item["kind"].as_str().unwrap()], 1);
    }
    let empty = inbox("claim", 1).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(empty["total"], 1);
    assert_eq!(empty["counts"]["all"], 5);
    assert_eq!(empty["items"], serde_json::json!([]));
    tx.rollback().await.unwrap();
}
