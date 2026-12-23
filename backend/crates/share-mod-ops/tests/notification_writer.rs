use serde_json::{Value, json};
use share_core::tx_handoffs::NotificationEnqueueInput;
use share_domain::{AccountId, outbox_events::event_type};
use share_mod_ops::notification_tx_writer;
use share_storage::{PgTx, connect_pg_pool, ensure_initial_schema};
use uuid::Uuid;

async fn seed_account(tx: &mut PgTx<'_>) -> AccountId {
    let username = format!("ops{}", &Uuid::new_v4().simple().to_string()[..24]);
    let email = format!("{username}@example.test");
    AccountId(
        sqlx::query_scalar(
            r#"
            INSERT INTO accounts
                (username, username_lower, display_name, email, email_normalized, password_hash, status)
            VALUES ($1, $1, 'Ops test', $2, $2, 'test-hash', 'active')
            RETURNING public_id
            "#,
        )
        .bind(username)
        .bind(email)
        .fetch_one(&mut **tx)
        .await
        .unwrap(),
    )
}

#[tokio::test]
async fn enqueue_deduplicates_per_recipient_and_rolls_back_with_caller() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };
    let pool = connect_pg_pool(&database_url, 2).await.unwrap();
    ensure_initial_schema(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let recipient = seed_account(&mut tx).await;
    let other_recipient = seed_account(&mut tx).await;
    let input = NotificationEnqueueInput {
        recipient_account_id: recipient,
        event_id: Uuid::new_v4(),
        template_code: "claim_approved".into(),
        target_kind: Some("claim".into()),
        target_public_id: Some(Uuid::new_v4()),
        summary: "Claim approved".into(),
        enqueue_email: true,
    };

    let writer = notification_tx_writer();
    let notification_id = writer
        .enqueue_in_app_and_email(&mut tx, input.clone())
        .await
        .unwrap();
    assert_eq!(
        writer
            .enqueue_in_app_and_email(&mut tx, input.clone())
            .await
            .unwrap(),
        notification_id
    );
    let other_notification_id = writer
        .enqueue_in_app_and_email(
            &mut tx,
            NotificationEnqueueInput {
                recipient_account_id: other_recipient,
                enqueue_email: false,
                ..input.clone()
            },
        )
        .await
        .unwrap();
    assert_ne!(notification_id, other_notification_id);

    let notice_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE event_id = $1")
            .bind(input.event_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(notice_count, 2);
    let attempts: Vec<(Uuid, String, i32)> = sqlx::query_as(
        r#"
        SELECT a.public_id, a.status, a.attempt_number
        FROM notification_delivery_attempts a
        JOIN notifications n ON n.id = a.notification_id
        WHERE n.event_id = $1
        "#,
    )
    .bind(input.event_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!((&*attempts[0].1, attempts[0].2), ("pending", 1));
    let deliveries: Vec<(String, Value)> = sqlx::query_as(
        r#"
        SELECT d.consumer_name, e.payload
        FROM outbox_events e JOIN outbox_consumer_deliveries d ON d.outbox_event_id = e.id
        WHERE (e.object_public_id = $1 OR e.object_public_id = $2) AND e.event_type = $3
        "#,
    )
    .bind(notification_id)
    .bind(other_notification_id)
    .bind(event_type::NOTIFICATION_CREATED)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        deliveries,
        vec![(
            "notifier".into(),
            json!({
                "notification_id": notification_id,
                "delivery_attempt_id": attempts[0].0,
                "template_code": input.template_code,
            }),
        )]
    );

    tx.rollback().await.unwrap();
    let remaining: (i64, i64, i64) = sqlx::query_as(
        r#"
        SELECT
            (SELECT count(*) FROM notifications WHERE event_id = $1),
            (SELECT count(*) FROM outbox_events WHERE object_public_id = $2),
            (SELECT count(*) FROM notification_delivery_attempts WHERE public_id = $3)
        "#,
    )
    .bind(input.event_id)
    .bind(notification_id)
    .bind(attempts[0].0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, (0, 0, 0));
}
