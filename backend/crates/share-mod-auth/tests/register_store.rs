//! sqlx creates isolated databases. No fixture writes go to the application tables in the dev DB.
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde_json::json;
use share_mod_auth::registration::{
    RegisterRequest,
    pending::{PreparedRegistration, RegistrationDecision},
};
use share_storage::{CapabilitiesSnapshot, ensure_initial_schema, sha256_hex};
use sqlx::PgPool;
use tokio::sync::Barrier;
use uuid::Uuid;

fn caps(on: bool) -> CapabilitiesSnapshot {
    CapabilitiesSnapshot {
        registration: on,
        claim_email: on,
        claim_orcid: false,
        claim_manual: true,
        maintenance: false,
    }
}
fn input(name: &str, email: &str, pw: &str) -> RegisterRequest {
    serde_json::from_value(
        json!({"username":name,"email":email,"password":pw,"display_name":"研究员"}),
    )
    .unwrap()
}
async fn prepared(name: &str, email: &str, pw: &str) -> PreparedRegistration {
    PreparedRegistration::prepare(input(name, email, pw), &caps(true))
        .await
        .unwrap()
}
async fn counts(db: &PgPool) -> (i64, i64, i64) {
    sqlx::query_as("SELECT (SELECT count(*) FROM accounts),(SELECT count(*) FROM auth_tokens),(SELECT count(*) FROM audit_logs)").fetch_one(db).await.unwrap()
}

#[tokio::test]
async fn closed_registration_stops_before_any_storage_is_needed() {
    let pw = Uuid::new_v4().to_string();
    let e =
        PreparedRegistration::prepare(input("Author_01", "Author@example.org", &pw), &caps(false))
            .await
            .err()
            .unwrap();
    assert_eq!(e.status_code(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(e.to_response("test").code, "CHANNEL_UNAVAILABLE");
}

#[sqlx::test(migrations = false)]
async fn committed_pending_is_private_and_has_the_contract_lifetimes(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let pw = Uuid::new_v4().to_string();
    let first = prepared("Author_01", " A.B+Lab@BÜCHER.example ", &pw).await;
    let mut tx = db.begin().await.unwrap();
    let delivery = first
        .stage_in_tx(&mut tx, "cp3-commit")
        .await
        .unwrap()
        .into_pending()
        .unwrap();
    // A different connection cannot see an incomplete account or its audit.
    assert_eq!(counts(&db).await, (0, 0, 0));
    tx.commit().await.unwrap();
    assert_eq!(counts(&db).await, (1, 1, 1));
    let (account_created,token_created,expires,phc,metadata_ok):(DateTime<Utc>,DateTime<Utc>,DateTime<Utc>,String,bool)=sqlx::query_as(
        "SELECT a.created_at,t.created_at,t.expires_at,a.password_hash, (a.status='pending' AND NOT a.is_admin AND a.version=1 AND a.username_lower='author_01' AND a.email_normalized='a.b+lab@xn--bcher-kva.example' AND t.token_kind='activation' AND t.consumed_at IS NULL AND t.invalidated_at IS NULL AND t.token_hash=$2 AND l.actor_kind='system' AND l.actor_account_id IS NULL AND l.operation_id='register' AND l.result='succeeded' AND l.reason IS NULL AND l.details='{}'::jsonb) FROM accounts a JOIN auth_tokens t ON t.account_id=a.id JOIN audit_logs l ON l.target_public_id=a.public_id WHERE a.public_id=$1"
    ).bind(delivery.view.id.0).bind(sha256_hex(delivery.token_for_delivery().as_bytes())).fetch_one(&db).await.unwrap();
    assert!(metadata_ok);
    assert_eq!(delivery.recipient(), "A.B+Lab@xn--bcher-kva.example");
    assert_eq!(expires - token_created, chrono::Duration::minutes(30));
    assert_eq!(delivery.view.activation_expires_at, expires);
    assert_eq!(
        delivery.view.reservation_expires_at - account_created,
        chrono::Duration::hours(24)
    );
    assert_eq!(delivery.token_for_delivery().len(), 64);
    let view = serde_json::to_value(&delivery.view).unwrap();
    assert_eq!(view.as_object().unwrap().len(), 4);
    assert_eq!(view["status"], "pending");
    assert_eq!(view["id"], delivery.view.id.0.to_string());
    assert!(
        view.get("activation_expires_at").is_some() && view.get("reservation_expires_at").is_some()
    );
    assert!(phc.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
    let parsed = PasswordHash::new(&phc).unwrap();
    assert!(
        Argon2::default()
            .verify_password(pw.as_bytes(), &parsed)
            .is_ok()
    );
    assert!(
        Argon2::default()
            .verify_password(Uuid::new_v4().as_bytes(), &parsed)
            .is_err()
    );
    // The same input password is salted independently and fresh activation material is issued.
    let second = prepared("Author_02", "other@example.org", &pw).await;
    let mut tx = db.begin().await.unwrap();
    let next = second
        .stage_in_tx(&mut tx, "cp3-second")
        .await
        .unwrap()
        .into_pending()
        .unwrap();
    tx.commit().await.unwrap();
    let different: bool =
        sqlx::query_scalar("SELECT password_hash <> $1 FROM accounts WHERE public_id=$2")
            .bind(&phc)
            .bind(next.view.id.0)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(different && delivery.token_for_delivery() != next.token_for_delivery());
}

#[sqlx::test(migrations = false)]
async fn rollback_and_audit_failure_leave_no_partial_account(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let pw = Uuid::new_v4().to_string();
    for fail_audit in [false, true] {
        let registration = prepared("Author_01", "author@example.org", &pw).await;
        let mut tx = db.begin().await.unwrap();
        let request_id = if fail_audit {
            "x".repeat(65)
        } else {
            "cp3-rollback".into()
        };
        let staged = registration.stage_in_tx(&mut tx, &request_id).await;
        if fail_audit {
            assert!(matches!(staged, Err(share_core::AppError::Internal(_))));
        } else {
            assert!(matches!(staged, Ok(RegistrationDecision::Pending(_))));
        }
        tx.rollback().await.unwrap();
        assert_eq!(counts(&db).await, (0, 0, 0));
    }
}

async fn compete(
    db: &PgPool,
    start: &Barrier,
    prepared: PreparedRegistration,
    request_id: &str,
) -> bool {
    let mut tx = db.begin().await.unwrap();
    start.wait().await;
    let outcome = prepared.stage_in_tx(&mut tx, request_id).await.unwrap();
    let result = outcome.into_pending();
    if let Err(e) = &result {
        assert_eq!(e.status_code(), StatusCode::CONFLICT);
    }
    tx.commit().await.unwrap();
    result.is_ok()
}

#[sqlx::test(migrations = false)]
async fn concurrent_and_normalized_duplicates_commit_only_a_failure_audit(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let pw = Uuid::new_v4().to_string();
    let a = prepared("Author_01", "Person+Lab@bücher.example", &pw).await;
    let b = prepared("author_01", "person+lab@xn--bcher-kva.example", &pw).await;
    let start = Barrier::new(2);
    let (one, two) = tokio::join!(
        compete(&db, &start, a, "cp3-a"),
        compete(&db, &start, b, "cp3-b")
    );
    assert_ne!(one, two);
    for (name, email) in [
        ("AUTHOR_01", "different@example.org"),
        ("OtherName", "PERSON+LAB@BÜCHER.EXAMPLE"),
    ] {
        let p = prepared(name, email, &pw).await;
        let mut tx = db.begin().await.unwrap();
        assert!(matches!(
            p.stage_in_tx(&mut tx, "cp3-duplicate").await.unwrap(),
            RegistrationDecision::Duplicate
        ));
        tx.commit().await.unwrap();
    }
    assert_eq!(counts(&db).await, (1, 1, 4));
    let redacted:i64=sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE operation_id='register' AND result='failed' AND reason='duplicate' AND actor_account_id IS NULL AND target_public_id IS NULL AND details='{}'::jsonb").fetch_one(&db).await.unwrap();
    assert_eq!(redacted, 3);
}
