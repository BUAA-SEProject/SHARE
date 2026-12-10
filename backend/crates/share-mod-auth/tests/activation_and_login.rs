//! Service-level tests against isolated PostgreSQL databases; no HTTP routes or sessions in R2.
#[path = "support/config.rs"]
mod settings;

use argon2::{Algorithm, Argon2, Params, PasswordHasher, Version, password_hash::SaltString};
use async_trait::async_trait;
use axum::{http::header::RETRY_AFTER, response::IntoResponse};
use serde_json::{Value, json};
use settings::config;
use share_core::AppError;
use share_mod_auth::{
    activation::{
        AccountActive, activate_account, resend_activation, resend_activation_with_mailer,
    },
    auth_inputs::{ActivateAccountRequest, LoginRequest, RecoveryEmailRequest},
    login::{VerifiedLoginAccount, verify_login_credentials},
    mail::AuthMailer,
};
use share_storage::{AppConfig, ensure_initial_schema, sha256_hex};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{net::IpAddr, sync::Mutex};
use tokio::task::JoinSet;
use uuid::Uuid;
use zeroize::Zeroizing;

const EMAIL: &str = "Researcher@example.test";
const IP: &str = "192.0.2.40";

fn error<T>(result: Result<T, AppError>, status: u16, code: &str) -> AppError {
    let Err(err) = result else {
        panic!("expected a business error")
    };
    assert_eq!(err.status_code().as_u16(), status);
    assert!(err.to_response("test").code == code);
    err
}

fn retry<T>(result: Result<T, AppError>) -> i64 {
    let response = error(result, 429, "RATE_LIMITED").into_response();
    let seconds = response.headers()[RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(seconds >= 1);
    seconds
}

async fn seed(db: &PgPool, name: &str, email: &str, status: &str, password: &str) -> i64 {
    // A genuine earlier, cheaper PHC exercises verified parameter upgrades.
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).unwrap();
    let old = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(64, 1, 1, None).unwrap(),
    );
    let phc = old
        .hash_password(password.as_bytes(), &salt)
        .unwrap()
        .to_string();
    sqlx::query_scalar(
        "INSERT INTO accounts (username,username_lower,display_name,email,
        email_normalized,status,password_hash) VALUES ($1,lower($1),'研究员',$2,lower($2),$3,$4)
        RETURNING id",
    )
    .bind(name)
    .bind(email)
    .bind(status)
    .bind(phc)
    .fetch_one(db)
    .await
    .unwrap_or_else(|_| panic!("account fixture failed"))
}

async fn token(db: &PgPool, account: i64, kind: &str, expired: bool) -> String {
    let raw = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO auth_tokens (account_id,token_kind,token_hash,created_at,expires_at)
        VALUES ($1,$2,$3,now()-interval '1 hour',
          CASE WHEN $4 THEN now()-interval '1 second' ELSE now()+interval '30 minutes' END)",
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

async fn activate(db: &PgPool, raw: &str, rid: &str) -> Result<AccountActive, AppError> {
    let req: ActivateAccountRequest =
        serde_json::from_value(json!({"activation_token":raw})).unwrap();
    activate_account(db, req, rid).await
}

async fn audits_are_private(db: &PgPool, forbidden: &[&str]) {
    let rows: Vec<String> = sqlx::query_scalar("SELECT to_jsonb(a)::text FROM audit_logs a")
        .fetch_all(db)
        .await
        .unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        let folded = row.to_lowercase();
        assert!(
            forbidden
                .iter()
                .all(|s| !folded.contains(&s.to_lowercase())),
            "audit leaked input"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn activation_classifies_errors_and_commits_exactly_one_transition(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let account = seed(&db, "Author", EMAIL, "pending", &Uuid::new_v4().to_string()).await;
    let live = token(&db, account, "activation", false).await;
    let other = token(&db, account, "activation", false).await;
    let stale = token(&db, account, "activation", true).await;
    let reset = token(&db, account, "password_reset", false).await;
    error(activate(&db, &stale, "expired").await, 410, "TOKEN_EXPIRED");
    error(
        activate(&db, &reset, "wrong-kind").await,
        422,
        "INVALID_TOKEN",
    );
    error(
        activate(&db, &Uuid::new_v4().to_string(), "missing").await,
        422,
        "INVALID_TOKEN",
    );

    let (one, two) = tokio::join!(
        activate(&db, &live, "race-a"),
        activate(&db, &live, "race-b")
    );
    let (view, loser) = match (one, two) {
        (Ok(view), Err(err)) | (Err(err), Ok(view)) => (view, err),
        _ => panic!("exactly one concurrent activation must succeed"),
    };
    error::<()>(Err(loser), 409, "TOKEN_USED");
    let id: Uuid = sqlx::query_scalar(
        "SELECT public_id FROM accounts WHERE id=$1 AND status='active' AND version=2",
    )
    .bind(account)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        serde_json::to_value(view).unwrap(),
        json!({"id":id,"status":"active","username":"Author","display_name":"研究员"})
    );
    error(activate(&db, &live, "replay").await, 409, "TOKEN_USED");
    error(activate(&db, &other, "sibling").await, 409, "TOKEN_USED");
    let outcomes: (i64,i64,i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE consumed_at IS NOT NULL),
        count(*) FILTER (WHERE token_kind='activation' AND invalidated_at IS NOT NULL),
        count(*) FILTER (WHERE token_kind='password_reset' AND consumed_at IS NULL AND invalidated_at IS NULL)
        FROM auth_tokens WHERE account_id=$1").bind(account).fetch_one(&db).await.unwrap();
    assert_eq!(outcomes, (1, 2, 1));
    let audits: (i64,i64,i64,i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE result='succeeded'
        AND actor_kind='account' AND actor_account_id=$1 AND target_public_id=$2 AND before_version=1 AND after_version=2),
        count(*) FILTER (WHERE result='failed' AND reason='invalid_token'),
        count(*) FILTER (WHERE result='failed' AND reason='token_used'),
        count(*) FILTER (WHERE result='failed' AND reason='token_expired')
        FROM audit_logs WHERE operation_id='activate_account' AND target_kind='account'")
        .bind(account).bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(audits, (1, 2, 3, 1));
    audits_are_private(&db, &[EMAIL, &live, &other, &stale, &reset]).await;
}

#[sqlx::test(migrations = false)]
async fn failed_activation_does_not_consume_or_partially_activate(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let id = seed(
        &db,
        "Inactive",
        EMAIL,
        "disabled",
        &Uuid::new_v4().to_string(),
    )
    .await;
    let raw = token(&db, id, "activation", false).await;
    error(
        activate(&db, &raw, "not-pending").await,
        409,
        "ACCOUNT_NOT_PENDING",
    );
    let logged: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM audit_logs WHERE reason='account_not_pending'
        AND result='failed' AND actor_kind='system' AND request_id='not-pending')",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(logged);
    sqlx::query("UPDATE accounts SET status='pending' WHERE id=$1")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    // The success audit cannot fit. Neither account update nor consumption may survive.
    error(
        activate(&db, &raw, &"x".repeat(65)).await,
        500,
        "INTERNAL_ERROR",
    );
    assert!(activate(&db, &raw, "retry").await.is_ok());
}

#[derive(Default)]
struct Mailbox {
    fail: bool,
    tokens: Mutex<Vec<Zeroizing<String>>>,
}

#[async_trait]
impl AuthMailer for Mailbox {
    async fn send_activation(&self, recipient: &str, token: &str) -> Result<(), AppError> {
        assert!(recipient == EMAIL, "not the stored delivery address");
        if self.fail {
            return Err(AppError::Internal("synthetic mail failure".into()));
        }
        self.tokens
            .lock()
            .unwrap()
            .push(Zeroizing::new(token.to_owned()));
        Ok(())
    }
    async fn send_password_reset(&self, _: &str, _: &str) -> Result<(), AppError> {
        panic!("not a password reset")
    }
}

fn recovery(email: &str) -> RecoveryEmailRequest {
    serde_json::from_value(json!({"email": email})).unwrap()
}

#[sqlx::test(migrations = false)]
async fn resend_uniformly_acknowledges_and_charges_only_pending_gets_mail(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let mail = Mailbox::default();
    let pw = Uuid::new_v4().to_string();
    let id = seed(&db, "Author", EMAIL, "pending", &pw).await;
    let old = token(&db, id, "activation", false).await;
    seed(&db, "Active", "active@example.test", "active", &pw).await;
    seed(&db, "Disabled", "disabled@example.test", "disabled", &pw).await;
    let ip = Some(IP.parse().unwrap());
    let mut acks: Vec<Value> = Vec::new();
    for email in [
        "researcher@example.test",
        "missing@example.test",
        "active@example.test",
        "disabled@example.test",
    ] {
        let ack = resend_activation_with_mailer(&db, &cfg, recovery(email), ip, "ack", &mail)
            .await
            .unwrap();
        acks.push(serde_json::to_value(ack).unwrap());
        let wait = retry(
            resend_activation_with_mailer(&db, &cfg, recovery(email), ip, "too-soon", &mail).await,
        );
        assert!(wait <= 60);
    }
    assert_eq!(
        acks[0],
        json!({"request_id":"ack","message":"若该邮箱对应未激活账号，我们将发送激活邮件"})
    );
    assert!(acks.windows(2).all(|pair| pair[0] == pair[1]));
    let fresh = {
        let mut sent = mail.tokens.lock().unwrap();
        assert_eq!(sent.len(), 1);
        sent.pop().unwrap()
    };
    let lifetime: bool = sqlx::query_scalar(
        "SELECT expires_at-created_at=interval '30 minutes'
        FROM auth_tokens WHERE token_hash=$1",
    )
    .bind(sha256_hex(fresh.as_bytes()))
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(lifetime && fresh.len() == 64);
    error(activate(&db, &old, "old").await, 409, "TOKEN_USED");
    assert!(activate(&db, &fresh, "new").await.is_ok());
    let counts: (i64,i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE details->>'rate_counted'='true' AND result='succeeded'),
        count(*) FILTER (WHERE details->>'rate_counted'='false' AND reason='rate_limited')
        FROM audit_logs WHERE operation_id='resend_activation' AND details->>'rate_bucket'='account_mail'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(counts, (4, 4));
    audits_are_private(
        &db,
        &[
            EMAIL,
            "missing@example.test",
            "active@example.test",
            "disabled@example.test",
            IP,
            &old,
            &fresh,
        ],
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn unavailable_channel_is_read_only_and_failed_smtp_restores_old_link(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let id = seed(&db, "Author", EMAIL, "pending", &Uuid::new_v4().to_string()).await;
    let raw = token(&db, id, "activation", false).await;
    let mail = Mailbox {
        fail: true,
        ..Default::default()
    };
    let mut cfg = config(1);
    cfg.maintenance_mode = true;
    error(
        resend_activation(&db, &cfg, recovery(EMAIL), None, "off").await,
        503,
        "CHANNEL_UNAVAILABLE",
    );
    cfg.maintenance_mode = false;
    error(
        resend_activation_with_mailer(&db, &cfg, recovery(EMAIL), None, "smtp", &mail).await,
        503,
        "MAIL_DELIVERY_FAILED",
    );
    let counts: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM auth_tokens),count(*),
        count(*) FILTER (WHERE reason='smtp_delivery_failed' AND details->>'rate_counted'='true') FROM audit_logs")
        .fetch_one(&db).await.unwrap();
    assert_eq!(counts, (1, 1, 1));
    assert!(activate(&db, &raw, "old-still-valid").await.is_ok());
}

async fn login(
    db: &PgPool,
    cfg: &AppConfig,
    name: &str,
    password: &str,
    ip: IpAddr,
) -> Result<VerifiedLoginAccount, AppError> {
    let req: LoginRequest =
        serde_json::from_value(json!({"username":name,"password":password})).unwrap();
    verify_login_credentials(db, cfg, req, Some(ip), "verify").await
}

fn unauthorized<T>(result: Result<T, AppError>) -> Value {
    let body = error(result, 401, "UNAUTHENTICATED").to_response("same-id");
    assert!(body.message == "账号或密码错误");
    serde_json::to_value(body).unwrap()
}

async fn restart(db: &PgPool) -> PgPool {
    let options = db.connect_options().as_ref().clone();
    db.close().await;
    PgPoolOptions::new().connect_with(options).await.unwrap()
}

#[sqlx::test(migrations = false)]
async fn only_verified_passwords_reveal_pending_or_disabled_status(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let ip = IP.parse().unwrap();
    let correct = Uuid::new_v4().to_string();
    let wrong = Uuid::new_v4().to_string();
    let unknown = unauthorized(login(&db, &cfg, "Missing", &wrong, ip).await);
    for (name, email, status, expected) in [
        (
            "Pending",
            EMAIL,
            "pending",
            "账号尚未激活，请先完成邮箱激活",
        ),
        (
            "Disabled",
            "Disabled@example.test",
            "disabled",
            "账号已被禁用",
        ),
    ] {
        seed(&db, name, email, status, &correct).await;
        assert!(unknown == unauthorized(login(&db, &cfg, name, &wrong, ip).await));
        let body =
            error(login(&db, &cfg, name, &correct, ip).await, 403, "FORBIDDEN").to_response("r");
        assert!(body.message == expected);
    }
    let reasons: (i64, i64, i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE reason='invalid_credentials'),
        count(*) FILTER (WHERE reason='account_pending'), count(*) FILTER (WHERE reason='account_disabled')
        FROM audit_logs WHERE operation_id='login' AND result='failed' AND details->>'rate_counted'='true'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(reasons, (3, 1, 1));
    audits_are_private(&db, &[IP, EMAIL, "Disabled@example.test", &wrong, &correct]).await;
}

#[sqlx::test(migrations = false)]
async fn five_failures_persist_then_expired_lock_and_weak_phc_are_cleared(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let correct = Uuid::new_v4().to_string();
    let wrong = Uuid::new_v4().to_string();
    let id = seed(&db, "Researcher", EMAIL, "active", &correct).await;
    let ip = IP.parse().unwrap();
    let mut before_fifth = None;
    for expected in 1..=5_i16 {
        if expected == 5 {
            before_fifth = Some(
                sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>("SELECT clock_timestamp()")
                    .fetch_one(&db)
                    .await
                    .unwrap(),
            );
        }
        unauthorized(login(&db, &cfg, "rEsEaRcHeR", &wrong, ip).await);
        let state: (i16, bool) = sqlx::query_as(
            "SELECT failed_login_count,locked_until IS NOT NULL
            FROM accounts WHERE id=$1",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(state, (expected, expected == 5));
    }
    let duration_ok: bool = sqlx::query_scalar(
        "SELECT locked_until BETWEEN $2::timestamptz + interval '15 minutes'
        AND clock_timestamp() + interval '15 minutes' FROM accounts WHERE id=$1",
    )
    .bind(id)
    .bind(before_fifth.unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(duration_ok);
    let db = restart(&db).await;
    let cfg = config(1);
    let upper: i64 = sqlx::query_scalar(
        "SELECT ceil(extract(epoch FROM locked_until-clock_timestamp()))::bigint
        FROM accounts WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    let wait = retry(login(&db, &cfg, "Researcher", &correct, ip).await);
    let (failures, remaining): (i16, i64) = sqlx::query_as(
        "SELECT failed_login_count,
        ceil(extract(epoch FROM locked_until-clock_timestamp()))::bigint FROM accounts WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(failures, 5);
    assert!(wait <= 900 && (remaining.max(1)..=upper).contains(&wait));

    sqlx::query("UPDATE accounts SET locked_until=now()-interval '1 second' WHERE id=$1")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let view = login(&db, &cfg, "RESEARCHER", &correct, ip).await.unwrap();
    assert!(view.account_db_id == id && view.email == EMAIL && view.username == "Researcher");
    let cleared: bool = sqlx::query_scalar(
        "SELECT failed_login_count=0 AND locked_until IS NULL
        AND password_hash LIKE '$argon2id$v=19$m=19456,t=2,p=1$%' FROM accounts WHERE public_id=$1",
    )
    .bind(view.public_id.0)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(cleared);
    assert!(login(&db, &cfg, "Researcher", &correct, ip).await.is_ok());
    // An expired penalty starts a new failure streak at one, not at five/six.
    sqlx::query("UPDATE accounts SET failed_login_count=5,locked_until=now()-interval '1 second' WHERE id=$1")
        .bind(id).execute(&db).await.unwrap();
    unauthorized(login(&db, &cfg, "Researcher", &wrong, ip).await);
    let first: bool = sqlx::query_scalar(
        "SELECT failed_login_count=1 AND locked_until IS NULL FROM accounts WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(first);
    let reasons: (i64,i64,i64,i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE reason='invalid_credentials'),
        count(*) FILTER (WHERE reason='account_locked'),count(*) FILTER (WHERE result='succeeded'),
        (SELECT count(*) FROM sessions) FROM audit_logs WHERE operation_id='login' AND details->>'rate_counted'='true'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(reasons, (6, 1, 2, 0));
    audits_are_private(&db, &[IP, EMAIL, &wrong, &correct]).await;
}

#[sqlx::test(migrations = false)]
async fn ip_last_slot_is_atomic_across_pools_and_canonical_addresses(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let pw = Uuid::new_v4().to_string();
    let id = seed(&db, "Author", EMAIL, "active", &pw).await;
    // Locked requests skip CPU work but are still counted. Leave the final contender
    // unlocked so its quota lock must also span the out-of-transaction verification.
    sqlx::query("UPDATE accounts SET failed_login_count=5, locked_until=now()+interval '15 minutes' WHERE id=$1")
        .bind(id).execute(&db).await.unwrap();
    let ip: IpAddr = IP.parse().unwrap();
    for _ in 0..19 {
        assert!(retry(login(&db, &cfg, "Author", &pw, ip).await) > 60);
    }
    sqlx::query("UPDATE accounts SET locked_until=NULL,failed_login_count=0 WHERE id=$1")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let second = PgPoolOptions::new()
        .connect_with(db.connect_options().as_ref().clone())
        .await
        .unwrap();
    let mapped = "::ffff:192.0.2.40".parse().unwrap();
    let mut racers = JoinSet::new();
    for i in 0..8 {
        let db = if i % 2 == 0 {
            db.clone()
        } else {
            second.clone()
        };
        let addr = if i % 2 == 0 { ip } else { mapped };
        let pw = pw.clone();
        racers.spawn(async move { login(&db, &config(1), "Author", &pw, addr).await });
    }
    let mut admitted = 0;
    while let Some(result) = racers.join_next().await {
        match result.unwrap() {
            Ok(_) => admitted += 1,
            Err(err) => assert!(retry::<()>(Err(err)) <= 60),
        }
    }
    assert_eq!(admitted, 1);
    second.close().await;
    let db = restart(&db).await;
    let upper: i64 = sqlx::query_scalar("SELECT ceil(extract(epoch FROM min(created_at) + interval '1 minute'
        - statement_timestamp()))::bigint FROM audit_logs WHERE operation_id='login' AND details->>'rate_counted'='true'")
        .fetch_one(&db).await.unwrap();
    let wait = retry(login(&db, &config(1), "Author", &pw, mapped).await);
    let counts: (i64,i64,i64,i64) = sqlx::query_as("SELECT
        count(*) FILTER (WHERE details->>'rate_counted'='true'),
        count(*) FILTER (WHERE details->>'rate_counted'='false' AND reason='rate_limited' AND result='failed'),
        count(DISTINCT details->>'ip_hash'),
        ceil(extract(epoch FROM min(created_at) FILTER (WHERE details->>'rate_counted'='true')
                                + interval '1 minute' - statement_timestamp()))::bigint
        FROM audit_logs WHERE operation_id='login' AND details->>'rate_bucket'='login_ip'
            AND details->>'ip_hash' ~ '^[0-9a-f]{64}$'")
        .fetch_one(&db).await.unwrap();
    assert_eq!((counts.0, counts.1, counts.2), (20, 8, 1));
    assert!((counts.3.max(1)..=upper).contains(&wait));
    assert!(
        login(&db, &cfg, "Author", &pw, "192.0.2.41".parse().unwrap())
            .await
            .is_ok()
    );
    audits_are_private(&db, &[IP, "::ffff:192.0.2.40", "192.0.2.41", EMAIL, &pw]).await;
}
