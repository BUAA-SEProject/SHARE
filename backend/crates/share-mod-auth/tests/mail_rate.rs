use serde_json::Value;
use share_core::AppError;
use share_domain::AuditResult;
use share_mod_auth::rate_limit::{AccountMailBucket, AccountMailOp};
use share_storage::{AuditLogInput, PgTx, ensure_initial_schema, record_audit_in_tx};
use sqlx::PgPool;
use std::time::Duration;
use tokio::{sync::Barrier, time::timeout};

use AccountMailOp::{Register, RequestPasswordReset, ResendActivation};

const EMAIL: &str = "reader@example.test";
const V4: &str = "192.0.2.81";
const MAPPED: &str = "::ffff:192.0.2.81";

fn bucket(email: &str, ip: Option<&str>) -> AccountMailBucket {
    AccountMailBucket::new("test-key", email, ip.map(|value| value.parse().unwrap()))
}

async fn attempt(
    mut tx: PgTx<'_>,
    bucket: &AccountMailBucket,
    op: AccountMailOp,
) -> Result<(), AppError> {
    let result = match bucket.check_in_tx(&mut tx, op, "rate-test").await {
        Ok(permit) => {
            record_audit_in_tx(
                &mut tx,
                AuditLogInput {
                    actor_kind: "system",
                    actor_account_db_id: None,
                    operator_id: None,
                    operation_id: op.operation_id(),
                    target_kind: "account",
                    target_public_id: None,
                    result: AuditResult::Succeeded,
                    before_version: None,
                    after_version: None,
                    reason: None,
                    request_id: "rate-test",
                    details: permit.audit_details(),
                },
            )
            .await
            .unwrap();
            Ok(())
        }
        Err(e @ AppError::RateLimited { .. }) => Err(e),
        Err(_) => panic!("unexpected admission error"),
    };
    tx.commit().await.unwrap();
    result
}

async fn charge(
    db: &PgPool,
    bucket: &AccountMailBucket,
    op: AccountMailOp,
) -> Result<(), AppError> {
    attempt(db.begin().await.unwrap(), bucket, op).await
}

fn retry(result: Result<(), AppError>) -> u64 {
    let Err(AppError::RateLimited {
        retry_after_seconds,
        ..
    }) = result
    else {
        panic!("expected 429");
    };
    retry_after_seconds
}

#[sqlx::test(migrations = false)]
async fn persisted_email_quota_and_exact_retry_after(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let key = bucket(EMAIL, None);
    for _ in 0..5 {
        charge(&db, &key, Register).await.unwrap();
    }
    // A new pool (not PgPool::clone) and fresh bucket, with no process-memory history.
    let options = db.connect_options().as_ref().clone();
    db.close().await;
    let restarted = sqlx::postgres::PgPoolOptions::new()
        .connect_with(options)
        .await
        .unwrap();
    let key = bucket(EMAIL, None);
    let after = retry(charge(&restarted, &key, Register).await);
    assert!((1..=3600).contains(&after));

    let mut tx = restarted.begin().await.unwrap();
    sqlx::query("UPDATE audit_logs SET created_at=now()-interval '3598.75 seconds' WHERE details->'rate_counted'='true'::jsonb")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(retry(attempt(tx, &key, Register).await), 2);
    // Denials neither occupy a slot nor restart an expired window.
    sqlx::query(
        "UPDATE audit_logs SET created_at=now()-interval '1 hour' WHERE result='succeeded'",
    )
    .execute(&restarted)
    .await
    .unwrap();
    charge(&restarted, &key, Register).await.unwrap();
    let denials: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE details->>'limit_kind'='email_hour'
         AND NOT (details ? 'ip_hash') AND reason='rate_limited' AND details->'rate_counted'='false'::jsonb",
    )
    .fetch_one(&restarted)
    .await
    .unwrap();
    assert_eq!(denials, 2);
    restarted.close().await;
}

#[sqlx::test(migrations = false)]
async fn mapped_ip_shares_twenty_slots_and_only_digests_reach_audit(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    for i in 0..20 {
        let key = bucket(&format!("reader{i}@example.test"), Some(V4));
        charge(&db, &key, Register).await.unwrap();
    }
    let key = bucket(EMAIL, Some(MAPPED));
    assert!((1..=3600).contains(&retry(charge(&db, &key, RequestPasswordReset).await)));
    let (count, hashes): (i64, i64) =
        sqlx::query_as("SELECT count(*), count(DISTINCT (details->>'ip_hash')) FROM audit_logs")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!((count, hashes), (21, 1));
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_logs WHERE reason='rate_limited' AND result='failed'
         AND actor_kind='system' AND target_kind='account' AND target_public_id IS NULL
         AND operation_id='request_password_reset'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(details["limit_kind"] == "ip_hour" && details["rate_counted"].as_bool() == Some(false));
    assert_eq!(details.as_object().unwrap().len(), 5);
    for key in ["email_hash", "ip_hash"] {
        let digest = details[key].as_str().unwrap();
        assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    let rows: Vec<String> = sqlx::query_scalar("SELECT to_jsonb(a)::text FROM audit_logs a")
        .fetch_all(&db)
        .await
        .unwrap();
    for row in rows {
        assert!(
            ["@example.test", V4, MAPPED, "test-key"]
                .iter()
                .all(|s| !row.contains(*s))
        );
    }
    // The same inputs under a different application secret must produce different digests.
    let alternate = AccountMailBucket::new("other-test-key", EMAIL, Some(V4.parse().unwrap()));
    let mut tx = db.begin().await.unwrap();
    let other = alternate
        .check_in_tx(&mut tx, Register, "different-key")
        .await
        .unwrap()
        .audit_details();
    assert!(other["email_hash"] != details["email_hash"] && other["ip_hash"] != details["ip_hash"]);
    tx.rollback().await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn both_recovery_ops_share_registration_cooldown_after_restart(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    charge(&db, &bucket(EMAIL, Some(V4)), Register)
        .await
        .unwrap();
    let options = db.connect_options().as_ref().clone();
    db.close().await;
    let restarted = sqlx::postgres::PgPoolOptions::new()
        .connect_with(options)
        .await
        .unwrap();
    let key = bucket(EMAIL, None);
    for op in [ResendActivation, RequestPasswordReset] {
        assert!((1..=60).contains(&retry(charge(&restarted, &key, op).await)));
    }
    let mut tx = restarted.begin().await.unwrap();
    sqlx::query(
        "UPDATE audit_logs SET created_at=now()-interval '59.5 seconds' WHERE result='succeeded'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(retry(attempt(tx, &key, ResendActivation).await), 1);
    for op in [ResendActivation, RequestPasswordReset] {
        sqlx::query(
            "UPDATE audit_logs SET created_at=now()-interval '61 seconds' WHERE result='succeeded'",
        )
        .execute(&restarted)
        .await
        .unwrap();
        charge(&restarted, &key, op).await.unwrap();
        assert!(retry(charge(&restarted, &key, ResendActivation).await) >= 1);
    }
    restarted.close().await;
}

// Hold distinct connections at the barrier, so both transactions exist before either lock query.
async fn race(
    db: &PgPool,
    a: (AccountMailBucket, AccountMailOp),
    b: (AccountMailBucket, AccountMailOp),
) {
    let start = Barrier::new(2);
    let worker = async |(key, op): (AccountMailBucket, AccountMailOp)| {
        let tx = db.begin().await.unwrap();
        start.wait().await;
        attempt(tx, &key, op).await
    };
    let (one, two) = timeout(Duration::from_secs(10), async {
        tokio::join!(worker(a), worker(b))
    })
    .await
    .expect("mail admission deadlocked");
    assert_ne!(one.is_ok(), two.is_ok());
    assert!(retry(one.and(two)) >= 1);
}

#[sqlx::test(migrations = false)]
async fn concurrent_last_slot_and_first_resend_are_serialized(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    for _ in 0..4 {
        charge(&db, &bucket(EMAIL, None), Register).await.unwrap();
    }
    race(
        &db,
        (bucket(EMAIL, Some(V4)), Register),
        (bucket(EMAIL, None), Register),
    )
    .await;
    // Use an independent IP bucket with one remaining slot; vary the email keys.
    let ip = "198.51.100.7";
    for i in 0..19 {
        charge(
            &db,
            &bucket(&format!("ip{i}@example.test"), Some(ip)),
            Register,
        )
        .await
        .unwrap();
    }
    race(
        &db,
        (bucket("one@example.test", Some(ip)), Register),
        (bucket("two@example.test", Some(ip)), Register),
    )
    .await;
    race(
        &db,
        (bucket("other@example.test", Some(V4)), ResendActivation),
        (bucket("other@example.test", None), RequestPasswordReset),
    )
    .await;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE details->'rate_counted'='true'::jsonb",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 5 + 20 + 1);
}

#[sqlx::test(migrations = false)]
async fn smtp_rollback_cannot_give_its_last_slot_to_a_queued_waiter(db: PgPool) {
    use share_mod_auth::mail::{AuthMailer, StagedMail, with_token_mail};
    use tokio::sync::Notify;
    use zeroize::Zeroizing;

    struct FailedDelivery;
    #[async_trait::async_trait]
    impl AuthMailer for FailedDelivery {
        async fn send_activation(&self, _: &str, _: &str) -> Result<(), AppError> {
            Err(AppError::Internal("injected failure".into()))
        }
        async fn send_password_reset(&self, _: &str, _: &str) -> Result<(), AppError> {
            unreachable!()
        }
    }

    ensure_initial_schema(&db).await.unwrap();
    let key = bucket(EMAIL, Some(V4));
    for _ in 0..4 {
        charge(&db, &key, Register).await.unwrap();
    }
    let mut waiter = db.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *waiter)
        .await
        .unwrap();
    let admitted = Notify::new();
    let first = with_token_mail(
        &db,
        &key,
        Register,
        "last-slot",
        &FailedDelivery,
        async |tx, _details| {
            admitted.notify_one();
            // Observe the waiter blocked by THIS connection, rather than guessing with a sleep.
            loop {
                let waiting: bool =
                    sqlx::query_scalar("SELECT pg_backend_pid() = ANY(pg_blocking_pids($1))")
                        .bind(pid)
                        .fetch_one(&mut **tx)
                        .await
                        .unwrap();
                if waiting {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Ok(StagedMail::Deliver {
                recipient: EMAIL.to_owned(),
                token: Zeroizing::new(String::from("fixture")),
                value: (),
            })
        },
    );
    let next = async {
        admitted.notified().await;
        attempt(waiter, &key, Register).await
    };
    let (failed, denied) = timeout(Duration::from_secs(10), async { tokio::join!(first, next) })
        .await
        .expect("failure-audit lock handoff stalled");
    assert!(matches!(
        failed,
        Err(AppError::Unavailable {
            code: "MAIL_DELIVERY_FAILED",
            ..
        })
    ));
    assert!(retry(denied) >= 1);
    let charged: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE details->'rate_counted'='true'::jsonb",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(charged, 5);
}
