use share_storage::{connect_pg_pool, ensure_initial_schema, run_housekeeping_tick, sha256_hex};
use uuid::Uuid;

#[tokio::test]
async fn housekeeping_prunes_expired_rows_and_preserves_priority_one_outbox() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = connect_pg_pool(&database_url, 4).await.expect("connect pg");
    ensure_initial_schema(&pool).await.expect("ensure schema");

    let tag = Uuid::new_v4().simple().to_string();
    let username = format!("hk_{}", &tag[..16]);
    let email = format!("{username}@example.org");

    let acct_id: i64 = sqlx::query_scalar(
        "INSERT INTO accounts (username, username_lower, display_name, email, email_normalized, password_hash, status)
         VALUES ($1, lower($1), 'HK', $2, lower($2), 'dummy', 'active')
         RETURNING id",
    )
    .bind(&username)
    .bind(&email)
    .fetch_one(&pool)
    .await
    .unwrap();

    let h = |suffix: &str| sha256_hex(format!("{tag}:{suffix}").as_bytes());
    let expired_sess = h("expired_sess");
    let live_sess = h("live_sess");
    let old_tok = h("old_tok");
    let new_tok = h("new_tok");
    let expired_idem = format!("hk-exp-{}", &tag[..16]);
    let live_idem = format!("hk-liv-{}", &tag[..16]);
    let receipt_key = format!("stats:event:hk-{tag}");

    sqlx::query(
        "INSERT INTO sessions (account_id, secret_hash, csrf_token_hash, created_at, last_seen_at, idle_expires_at, absolute_expires_at)
         VALUES ($1, $2, $3, now() - interval '3 days', now() - interval '3 days', now() - interval '2 days', now() + interval '1 day'),
                ($1, $4, $5, now(), now(), now() + interval '20 minutes', now() + interval '1 day')",
    )
    .bind(acct_id)
    .bind(&expired_sess)
    .bind(h("csrf1"))
    .bind(&live_sess)
    .bind(h("csrf2"))
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO auth_tokens (account_id, token_kind, token_hash, created_at, expires_at)
         VALUES ($1, 'activation', $2, now() - interval '11 days', now() - interval '10 days'),
                ($1, 'activation', $3, now(), now() + interval '1 day')",
    )
    .bind(acct_id)
    .bind(&old_tok)
    .bind(&new_tok)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO idempotency_records (actor_key, operation_id, target_id, idempotency_key, request_hash, status, response_status, response_body, created_at, expires_at)
         VALUES ('acc:hk', 'op', $1, $2, $3, 'completed', 200, '{}'::jsonb, now() - interval '2 hours', now() - interval '1 hour'),
                ('acc:hk', 'op', $1, $4, $5, 'completed', 200, '{}'::jsonb, now(), now() + interval '1 hour')",
    )
    .bind(&tag)
    .bind(&expired_idem)
    .bind(h("req1"))
    .bind(&live_idem)
    .bind(h("req2"))
    .execute(&pool)
    .await
    .unwrap();

    let normal_event_id: i64 = sqlx::query_scalar(
        "INSERT INTO outbox_events (object_kind, object_public_id, object_version, event_type, priority, payload, created_at)
         VALUES ('achievement', $1, 1, 'ACHIEVEMENT_UPSERTED', 10, '{}'::jsonb, now() - interval '10 days')
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .fetch_one(&pool)
    .await
    .unwrap();

    let takedown_event_id: i64 = sqlx::query_scalar(
        "INSERT INTO outbox_events (object_kind, object_public_id, object_version, event_type, priority, payload, created_at)
         VALUES ('achievement', $1, 1, 'ACHIEVEMENT_HIDDEN', 1, '{}'::jsonb, now() - interval '10 days')
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO outbox_consumer_deliveries (outbox_event_id, consumer_name, status, processed_at)
         VALUES ($1, 'stats_projector', 'succeeded', now() - interval '5 days'),
                ($2, 'stats_projector', 'succeeded', now() - interval '5 days')",
    )
    .bind(normal_event_id)
    .bind(takedown_event_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version, status, cutoff_at, generated_at)
         VALUES ($1, 'real', 1, 'ready', now() - interval '10 days', now() - interval '10 days')",
    )
    .bind(&receipt_key)
    .execute(&pool)
    .await
    .unwrap();

    // Drain bounded batches until our seeded rows are processed (in case dev DB has other old rows).
    let mut total_removed = 0usize;
    for _ in 0..10 {
        let n = run_housekeeping_tick(&pool).await.unwrap();
        total_removed += n;
        let still_expired: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sessions WHERE secret_hash = $1)")
                .bind(&expired_sess)
                .fetch_one(&pool)
                .await
                .unwrap();
        if !still_expired {
            break;
        }
    }
    assert!(total_removed >= 6, "expected >= 6 pruned rows, got {total_removed}");

    let check_exists = async |sql: &str, bind_str: Option<&str>, bind_i64: Option<i64>| -> bool {
        if let Some(s) = bind_str {
            sqlx::query_scalar(sql).bind(s).fetch_one(&pool).await.unwrap()
        } else {
            sqlx::query_scalar(sql)
                .bind(bind_i64.unwrap())
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };

    assert!(!check_exists("SELECT EXISTS (SELECT 1 FROM sessions WHERE secret_hash = $1)", Some(&expired_sess), None).await);
    assert!(check_exists("SELECT EXISTS (SELECT 1 FROM sessions WHERE secret_hash = $1)", Some(&live_sess), None).await);
    assert!(!check_exists("SELECT EXISTS (SELECT 1 FROM auth_tokens WHERE token_hash = $1)", Some(&old_tok), None).await);
    assert!(check_exists("SELECT EXISTS (SELECT 1 FROM auth_tokens WHERE token_hash = $1)", Some(&new_tok), None).await);
    assert!(!check_exists("SELECT EXISTS (SELECT 1 FROM idempotency_records WHERE idempotency_key = $1)", Some(&expired_idem), None).await);
    assert!(check_exists("SELECT EXISTS (SELECT 1 FROM idempotency_records WHERE idempotency_key = $1)", Some(&live_idem), None).await);
    assert!(!check_exists("SELECT EXISTS (SELECT 1 FROM outbox_events WHERE id = $1)", None, Some(normal_event_id)).await);
    assert!(
        check_exists("SELECT EXISTS (SELECT 1 FROM outbox_events WHERE id = $1)", None, Some(takedown_event_id)).await,
        "priority=1 takedown outbox event must NEVER be pruned"
    );
    assert!(!check_exists("SELECT EXISTS (SELECT 1 FROM stat_summary_meta WHERE summary_key = $1)", Some(&receipt_key), None).await);

    // Clean up our synthetic live/takedown test fixtures.
    sqlx::query("DELETE FROM outbox_events WHERE id = $1")
        .bind(takedown_event_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM idempotency_records WHERE idempotency_key = $1")
        .bind(&live_idem)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM accounts WHERE id = $1")
        .bind(acct_id)
        .execute(&pool)
        .await
        .unwrap();
}
