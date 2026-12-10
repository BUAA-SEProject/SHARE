//! R4 service-level regression tests with an isolated PostgreSQL schema and local SMTP peer.
#[path = "support/smtp.rs"]
mod smtp;

use argon2::{Argon2, PasswordHasher, password_hash::SaltString};
use async_trait::async_trait;
use axum::http::HeaderMap;
use serde_json::{Value, json};
use share_core::{AppError, verify_csrf_header};
use share_mod_auth::{
    Acknowledgement, LoginSession,
    auth_inputs::{ChangePasswordRequest, ConfirmPasswordResetRequest, RecoveryEmailRequest},
    change_password, confirm_password_reset, login,
    mail::AuthMailer,
    request_password_reset, request_password_reset_with_mailer,
};
use share_storage::{
    AppConfig, VerifiedSession, ensure_initial_schema, lookup_active_session, release_idempotency,
    sha256_hex,
};
use smtp::{IP, Reply, TO, config, counts, peer};
use sqlx::PgPool;
use std::{net::IpAddr, sync::LazyLock, time::Duration};
use uuid::Uuid;

const NAME: &str = "PasswordResearcher"; // Long enough to reach the authoritative-username guard.
const OLD: &str = "old fixture phrase";
const NEW: &str = "new fixture phrase";
const OTHER: &str = "alternative fixture phrase";
const KEY: &str = "change-password-test-01";
static FIXTURE_PHC: LazyLock<String> = LazyLock::new(|| {
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).unwrap();
    Argon2::default()
        .hash_password(OLD.as_bytes(), &salt)
        .unwrap()
        .to_string()
});

fn ip() -> Option<IpAddr> {
    Some(IP.parse().unwrap())
}

async fn seed(db: &PgPool, name: &str, email: &str, status: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,status,password_hash)
         VALUES ($1,lower($1),'研究者',$2,lower($2),$3,$4) RETURNING id",
    )
    .bind(name).bind(email).bind(status).bind(FIXTURE_PHC.as_str())
    .fetch_one(db).await.unwrap_or_else(|_| panic!("could not seed account"))
}

async fn seed_token(db: &PgPool, account: i64, kind: &str, expired: bool) -> String {
    let raw = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO auth_tokens(account_id,token_kind,token_hash,created_at,expires_at)
         VALUES ($1,$2,$3,now()-interval '1 hour',
         CASE WHEN $4 THEN now()-interval '1 second' ELSE now()+interval '15 minutes' END)",
    )
    .bind(account)
    .bind(kind)
    .bind(sha256_hex(raw.as_bytes()))
    .bind(expired)
    .execute(db)
    .await
    .unwrap();
    raw
}

fn recovery(email: &str) -> RecoveryEmailRequest {
    serde_json::from_value(json!({"email": email})).unwrap()
}

fn reset(raw: &str, new: &str) -> ConfirmPasswordResetRequest {
    serde_json::from_value(json!({"reset_token": raw, "new_password": new})).unwrap()
}

fn change(old: &str, new: &str) -> ChangePasswordRequest {
    serde_json::from_value(json!({"old_password": old, "new_password": new})).unwrap()
}

fn error<T>(result: Result<T, AppError>, status: u16, code: &str) {
    let Err(err) = result else {
        panic!("expected operation to fail")
    };
    assert_eq!(err.status_code().as_u16(), status);
    assert!(err.to_response("test").code == code);
    if status == 429 {
        assert!(matches!(
            err,
            AppError::RateLimited {
                retry_after_seconds: 1..=60,
                ..
            }
        ));
    }
}

async fn assert_private(db: &PgPool, secrets: &[&str]) {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT to_jsonb(a)::text FROM audit_logs a UNION ALL
         SELECT to_jsonb(i)::text FROM idempotency_records i",
    )
    .fetch_all(db)
    .await
    .unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        let text = row.to_lowercase();
        for value in [OLD, NEW, OTHER, TO, IP].iter().chain(secrets) {
            assert!(
                !text.contains(&value.to_lowercase()),
                "sensitive data persisted"
            );
        }
    }
}

struct NoMail;
#[async_trait]
impl AuthMailer for NoMail {
    async fn send_activation(&self, _: &str, _: &str) -> Result<(), AppError> {
        panic!("unexpected activation mail")
    }
    async fn send_password_reset(&self, _: &str, _: &str) -> Result<(), AppError> {
        panic!("unexpected password reset mail")
    }
}

fn assert_uniform(ack: Acknowledgement) {
    assert!(
        serde_json::to_value(ack).unwrap()
            == json!({
                "request_id": "uniform", "message": "若账号可恢复，将发送邮件"
            })
    );
}

#[sqlx::test(migrations = false)]
async fn uniform_response_and_cooldown_for_all_states_only_active_gets_a_link(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let active = seed(&db, NAME, TO, "active").await;
    let old = seed_token(&db, active, "password_reset", false).await;
    let pending = "pending@example.test";
    let disabled = "disabled@example.test";
    let missing = "missing@example.test";
    seed(&db, "Pending", pending, "pending").await;
    seed(&db, "Disabled", disabled, "disabled").await;
    for email in [missing, pending, disabled] {
        assert_uniform(
            request_password_reset_with_mailer(
                &db,
                &cfg,
                recovery(email),
                ip(),
                "uniform",
                &NoMail,
            )
            .await
            .unwrap(),
        );
    }
    let before = counts(&db).await;
    assert_eq!(before, (3, 1, 3));
    let (cfg, wire) = peer(&db, Reply::Accept, "reset-password").await;
    // Mixed-case input must deliver to the stored spelling, not the submitted spelling.
    assert_uniform(
        request_password_reset(&db, &cfg, recovery(&TO.to_uppercase()), ip(), "uniform")
            .await
            .unwrap(),
    );
    let receipt = wire.await.unwrap(); // Checks the envelope, /console/reset-password?token= and 32-byte hex token.
    assert_eq!(receipt.before_ack, before);
    assert_eq!(counts(&db).await, (3, 2, 4));
    let state: (bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM auth_tokens WHERE token_hash=$1 AND invalidated_at IS NOT NULL),
         EXISTS(SELECT 1 FROM auth_tokens WHERE token_hash=$2 AND account_id=$3 AND token_kind='password_reset'
         AND consumed_at IS NULL AND invalidated_at IS NULL AND expires_at-created_at=interval '15 minutes')",
    ).bind(sha256_hex(old.as_bytes())).bind(sha256_hex(receipt.token.as_bytes())).bind(active)
    .fetch_one(&db).await.unwrap();
    assert_eq!(state, (true, true));
    for email in [TO, missing, pending, disabled] {
        error(
            request_password_reset_with_mailer(
                &db,
                &cfg,
                recovery(email),
                ip(),
                "cooldown",
                &NoMail,
            )
            .await,
            429,
            "RATE_LIMITED",
        );
    }
    let charges: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE operation_id='request_password_reset'
         AND details->>'rate_counted'='true' AND length(details->>'email_hash')=64
         AND length(details->>'ip_hash')=64 AND result='succeeded' AND target_public_id IS NULL",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(charges, 4);
    assert_private(
        &db,
        &[missing, pending, disabled, &old, receipt.token.as_str()],
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn unavailable_channel_does_not_write(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let mut maintenance = config(1);
    maintenance.maintenance_mode = true;
    let mut no_channel = config(1);
    no_channel.smtp_host = None;
    for cfg in [maintenance, no_channel] {
        error(
            request_password_reset(&db, &cfg, recovery(TO), ip(), "unavailable").await,
            503,
            "CHANNEL_UNAVAILABLE",
        );
        error(
            request_password_reset_with_mailer(
                &db,
                &cfg,
                recovery(TO),
                ip(),
                "unavailable",
                &NoMail,
            )
            .await,
            503,
            "CHANNEL_UNAVAILABLE",
        );
    }
    assert_eq!(counts(&db).await, (0, 0, 0));
}

async fn smtp_rollback(db: PgPool, reply: Reply) {
    ensure_initial_schema(&db).await.unwrap();
    let id = seed(&db, NAME, TO, "active").await;
    let old = seed_token(&db, id, "password_reset", false).await;
    let (cfg, wire) = peer(&db, reply, "reset-password").await;
    error(
        request_password_reset(&db, &cfg, recovery(TO), ip(), "failed-mail").await,
        503,
        "MAIL_DELIVERY_FAILED",
    );
    let receipt = wire.await.unwrap();
    assert_eq!(receipt.before_ack, (1, 1, 0));
    assert_eq!(counts(&db).await, (1, 1, 1));
    let valid: bool = sqlx::query_scalar(
        "SELECT token_hash=$1 AND consumed_at IS NULL AND invalidated_at IS NULL AND expires_at>now() FROM auth_tokens",
    ).bind(sha256_hex(old.as_bytes())).fetch_one(&db).await.unwrap();
    assert!(valid);
    error(
        confirm_password_reset(&db, reset(&receipt.token, NEW), "discarded").await,
        422,
        "INVALID_TOKEN",
    );
    error(
        request_password_reset_with_mailer(&db, &cfg, recovery(TO), ip(), "retry", &NoMail).await,
        429,
        "RATE_LIMITED",
    );
    assert_private(&db, &[&old, receipt.token.as_str()]).await;
}

#[sqlx::test(migrations = false)]
async fn smtp_rejection_preserves_previous_token(db: PgPool) {
    smtp_rollback(db, Reply::Reject).await;
}

#[sqlx::test(migrations = false)]
async fn lost_smtp_ack_preserves_previous_token(db: PgPool) {
    smtp_rollback(db, Reply::Disconnect).await;
}

async fn sign_in(db: &PgPool, cfg: &AppConfig, password: &str) -> Result<LoginSession, AppError> {
    let body = serde_json::from_value(json!({"username": NAME, "password": password})).unwrap();
    login(db, cfg, body, ip(), "login-fixture").await
}

async fn verified_session(db: &PgPool, login: &LoginSession) -> VerifiedSession {
    let session = lookup_active_session(db, login.cookie_secret())
        .await
        .unwrap()
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert("x-csrf-token", login.view.csrf_token.parse().unwrap());
    verify_csrf_header(&headers, &session).unwrap();
    session
}

async fn assert_transition(db: &PgPool, id: i64, operation: &str, reason: &str) {
    let (version, cleared, sessions, audits): (i64, bool, i64, i64) = sqlx::query_as(
        "SELECT a.version, a.failed_login_count=0 AND a.locked_until IS NULL,
         (SELECT count(*) FROM sessions s WHERE s.account_id=a.id AND s.revoked_at IS NOT NULL AND s.revoke_reason=$2),
         (SELECT count(*) FROM audit_logs l WHERE l.actor_kind='account' AND l.actor_account_id=a.id
          AND l.operation_id=$3 AND l.target_kind='account' AND l.target_public_id=a.public_id
          AND l.result='succeeded' AND l.before_version=1 AND l.after_version=2)
         FROM accounts a WHERE a.id=$1 AND a.status='active'",
    )
    .bind(id).bind(reason).bind(operation).fetch_one(db).await.unwrap();
    assert_eq!((version, cleared, sessions, audits), (2, true, 2, 1));
}

async fn set_lockout(db: &PgPool, id: i64) {
    sqlx::query("UPDATE accounts SET failed_login_count=5, locked_until=now()+interval '15 minutes' WHERE id=$1")
        .bind(id).execute(db).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn concurrent_reset_has_one_winner_revokes_sessions_and_invalidates_siblings(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let id = seed(&db, NAME, TO, "active").await;
    let first = sign_in(&db, &cfg, OLD).await.unwrap();
    let second = sign_in(&db, &cfg, OLD).await.unwrap();
    set_lockout(&db, id).await;
    let raw = seed_token(&db, id, "password_reset", false).await;
    let sibling = seed_token(&db, id, "password_reset", false).await;
    let other = seed(&db, "OtherResearcher", "other@example.test", "active").await;
    let unrelated = seed_token(&db, other, "password_reset", false).await;
    let (left, right) = tokio::join!(
        confirm_password_reset(&db, reset(&raw, NEW), "left"),
        confirm_password_reset(&db, reset(&raw, OTHER), "right"),
    );
    let (ack, loser, winner) = match (left, right) {
        (Ok(ack), Err(e)) => (ack, e, ("left", NEW)),
        (Err(e), Ok(ack)) => (ack, e, ("right", OTHER)),
        _ => panic!("expected exactly one successful reset"),
    };
    assert_eq!(ack.request_id, winner.0);
    error(Err::<(), _>(loser), 409, "TOKEN_USED");
    error(
        confirm_password_reset(&db, reset(&raw, OLD), "replay").await,
        409,
        "TOKEN_USED",
    );
    error(
        confirm_password_reset(&db, reset(&sibling, NEW), "sibling").await,
        409,
        "TOKEN_USED",
    );
    let states: (bool, bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM auth_tokens WHERE token_hash=$1 AND consumed_at IS NOT NULL AND invalidated_at IS NULL),
         EXISTS(SELECT 1 FROM auth_tokens WHERE token_hash=$2 AND consumed_at IS NULL AND invalidated_at IS NOT NULL),
         EXISTS(SELECT 1 FROM auth_tokens WHERE token_hash=$3 AND consumed_at IS NULL AND invalidated_at IS NULL)",
    ).bind(sha256_hex(raw.as_bytes())).bind(sha256_hex(sibling.as_bytes())).bind(sha256_hex(unrelated.as_bytes()))
    .fetch_one(&db).await.unwrap();
    assert_eq!(states, (true, true, true));
    assert_transition(&db, id, "confirm_password_reset", "password_reset").await;
    for session in [&first, &second] {
        assert!(
            lookup_active_session(&db, session.cookie_secret())
                .await
                .unwrap()
                .is_none()
        );
    }
    error(sign_in(&db, &cfg, OLD).await, 401, "UNAUTHENTICATED");
    assert!(sign_in(&db, &cfg, winner.1).await.is_ok());
    assert_private(
        &db,
        &[
            &raw,
            &sibling,
            &unrelated,
            first.cookie_secret(),
            second.cookie_secret(),
        ],
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn invalid_expired_and_inactive_proofs_commit_only_failure_audits(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let id = seed(&db, NAME, TO, "active").await;
    let token = seed_token(&db, id, "password_reset", false).await;
    let expired = seed_token(&db, id, "password_reset", true).await;
    let activation = seed_token(&db, id, "activation", false).await;
    let missing = Uuid::new_v4().to_string();
    for (raw, new, status, code, reason) in [
        (&missing, NEW, 422, "INVALID_TOKEN", "invalid_token"),
        (&activation, NEW, 422, "INVALID_TOKEN", "invalid_token"),
        (&expired, NEW, 410, "TOKEN_EXPIRED", "token_expired"),
        (&token, NAME, 422, "INVALID_INPUT", "invalid_input"),
    ] {
        error(
            confirm_password_reset(&db, reset(raw, new), reason).await,
            status,
            code,
        );
    }
    for state in ["disabled", "pending"] {
        sqlx::query("UPDATE accounts SET status=$2 WHERE id=$1")
            .bind(id)
            .bind(state)
            .execute(&db)
            .await
            .unwrap();
        error(
            confirm_password_reset(&db, reset(&token, NEW), state).await,
            403,
            "FORBIDDEN",
        );
        let intact: bool = sqlx::query_scalar(
            "SELECT a.status=$2 AND a.password_hash=$3 AND a.version=1 AND t.consumed_at IS NULL
             AND t.invalidated_at IS NULL FROM accounts a JOIN auth_tokens t ON a.id=t.account_id
             WHERE a.id=$1 AND t.token_hash=$4",
        )
        .bind(id)
        .bind(state)
        .bind(FIXTURE_PHC.as_str())
        .bind(sha256_hex(token.as_bytes()))
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(intact);
    }
    let reasons: Vec<(String, i64)> = sqlx::query_as(
        "SELECT reason,count(*) FROM audit_logs WHERE operation_id='confirm_password_reset' AND result='failed'
         GROUP BY reason ORDER BY reason",
    ).fetch_all(&db).await.unwrap();
    assert_eq!(
        reasons,
        vec![
            ("account_not_active".to_owned(), 2),
            ("invalid_input".to_owned(), 1),
            ("invalid_token".to_owned(), 2),
            ("token_expired".to_owned(), 1),
        ]
    );
    assert_private(&db, &[&token, &expired, &activation, &missing]).await;
}

async fn idempotency_count(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM idempotency_records")
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn change_releases_failed_attempts_then_replays_only_the_original_success(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let id = seed(&db, NAME, TO, "active").await;
    let a = sign_in(&db, &cfg, OLD).await.unwrap();
    let b = sign_in(&db, &cfg, OLD).await.unwrap();
    let verified = verified_session(&db, &a).await;
    let wrong = "incorrect fixture passphrase";
    for (old, new, status, code) in [
        (wrong, NEW, 401, "UNAUTHENTICATED"),
        (OLD, NAME, 422, "INVALID_INPUT"),
    ] {
        error(
            change_password(&db, &cfg, &verified, KEY, change(old, new), "failed").await,
            status,
            code,
        );
        assert_eq!(idempotency_count(&db).await, 0);
    }
    let failures: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE operation_id='change_password' AND result='failed'
         AND reason='invalid_old_password' AND actor_account_id=$1",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(failures, 1);
    set_lockout(&db, id).await;
    let ack = change_password(&db, &cfg, &verified, KEY, change(OLD, NEW), "original")
        .await
        .unwrap();
    let original = serde_json::to_value(ack).unwrap();
    assert!(original["request_id"] == "original");
    assert_transition(&db, id, "change_password", "password_change").await;
    for session in [&a, &b] {
        assert!(
            lookup_active_session(&db, session.cookie_secret())
                .await
                .unwrap()
                .is_none()
        );
    }
    error(sign_in(&db, &cfg, OLD).await, 401, "UNAUTHENTICATED");
    let fresh = sign_in(&db, &cfg, NEW).await.unwrap();
    let fresh_context = verified_session(&db, &fresh).await;
    let replay = change_password(&db, &cfg, &fresh_context, KEY, change(OLD, NEW), "retry")
        .await
        .unwrap();
    assert!(serde_json::to_value(replay).unwrap() == original);
    for different in [change(OLD, OTHER), change(OTHER, NEW)] {
        error(
            change_password(&db, &cfg, &fresh_context, KEY, different, "conflict").await,
            409,
            "IDEMPOTENCY_KEY_REUSED",
        );
    }
    assert_transition(&db, id, "change_password", "password_change").await;
    assert!(
        lookup_active_session(&db, fresh.cookie_secret())
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(idempotency_count(&db).await, 1);
    let (status, body): (i16, Value) = sqlx::query_as(
        "SELECT response_status,response_body FROM idempotency_records WHERE status='completed'
         AND actor_key=$1 AND operation_id='change_password' AND target_id=$2 AND idempotency_key=$3
         AND request_hash ~ '^[0-9a-f]{64}$'",
    )
    .bind(format!("account:{}", verified.account_public_id.0))
    .bind(verified.account_public_id.0.to_string())
    .bind(KEY)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(status, 200);
    assert!(
        body == original && body.as_object().unwrap().len() == 2 && body["message"].is_string()
    );
    assert_private(
        &db,
        &[
            wrong,
            a.cookie_secret(),
            &a.view.csrf_token,
            fresh.cookie_secret(),
        ],
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn lost_fence_and_failed_audit_roll_back_password_sessions_and_version(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let id = seed(&db, NAME, TO, "active").await;
    let session = sign_in(&db, &cfg, OLD).await.unwrap();
    let verified = verified_session(&db, &session).await;
    // Hold the parent until the DI17 owner is fenced out. No timing assumption about Argon2.
    let mut guard = db.begin().await.unwrap();
    sqlx::query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(id)
        .execute(&mut *guard)
        .await
        .unwrap();
    let remove_owner = async {
        let owner: i64 = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Some(id) = sqlx::query_scalar("SELECT id FROM idempotency_records WHERE status='in_progress' AND idempotency_key=$1")
                    .bind(KEY).fetch_optional(&mut *guard).await.unwrap() {
                    break id;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.expect("DI17 reservation not observed");
        release_idempotency(&db, owner).await.unwrap();
        guard.commit().await.unwrap();
    };
    let (fenced, ()) = tokio::join!(
        change_password(&db, &cfg, &verified, KEY, change(OLD, NEW), "lost-fence"),
        remove_owner,
    );
    error(fenced, 409, "OPERATION_IN_PROGRESS");
    // Force failure after changing the credential and revoking sessions (audit varchar(64)).
    error(
        change_password(&db, &cfg, &verified, KEY, change(OLD, NEW), &"x".repeat(65)).await,
        500,
        "INTERNAL_ERROR",
    );
    assert_eq!(idempotency_count(&db).await, 0);
    let intact: bool = sqlx::query_scalar(
        "SELECT version=1 AND password_hash=$2 AND NOT EXISTS
         (SELECT 1 FROM audit_logs WHERE operation_id='change_password') FROM accounts WHERE id=$1",
    )
    .bind(id)
    .bind(FIXTURE_PHC.as_str())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(intact);
    assert!(
        lookup_active_session(&db, session.cookie_secret())
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        change_password(&db, &cfg, &verified, KEY, change(OLD, OTHER), "new-owner")
            .await
            .is_ok()
    );
    assert_private(&db, &[session.cookie_secret()]).await;
}
