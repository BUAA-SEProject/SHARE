#[path = "support/binding.rs"]
mod binding;
use binding::seed_binding;

#[path = "support/config.rs"]
mod settings;

use argon2::{Argon2, PasswordHasher, password_hash::SaltString};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use settings::config;
use share_core::AppError;
use share_mod_auth::{LoginSession, auth_inputs::LoginRequest, get_session, login, logout};
use share_storage::{
    AppConfig, derive_csrf_token, ensure_initial_schema, lookup_active_session, sha256_hex,
};
use sqlx::PgPool;
use std::{collections::HashSet, net::IpAddr, sync::Arc};
use tokio::{sync::Barrier, task::JoinSet, time::timeout};
use uuid::Uuid;
use zeroize::Zeroizing;

struct Account {
    id: i64,
    public_id: Uuid,
    username: String,
    email: String,
    password: Zeroizing<String>,
}

impl Account {
    async fn seed(db: &PgPool, name: &str) -> Self {
        let password = Zeroizing::new(Uuid::new_v4().to_string());
        let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).unwrap();
        let phc = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .unwrap()
            .to_string();
        let email = format!("{name}@example.test");
        let (id, public_id) = sqlx::query_as(
            "INSERT INTO accounts (username, username_lower, display_name, email, email_normalized,
                                   password_hash, status, failed_login_count)
             VALUES ($1, lower($1), '研究员', $2, lower($2), $3, 'active', 2) RETURNING id, public_id",
        )
        .bind(name)
        .bind(&email)
        .bind(phc)
        .fetch_one(db)
        .await
        .unwrap_or_else(|_| panic!("account fixture failed"));
        Self {
            id,
            public_id,
            username: name.into(),
            email,
            password,
        }
    }

    async fn sign_in(
        &self,
        db: &PgPool,
        cfg: &AppConfig,
        ip: u8,
        rid: &str,
    ) -> Result<LoginSession, AppError> {
        let req: LoginRequest = serde_json::from_value(json!({
            "username": self.username, "password": self.password.as_str(),
        }))
        .unwrap();
        login(db, cfg, req, Some(IpAddr::from([192, 0, 2, ip])), rid).await
    }
}

fn assert_unauthenticated<T>(result: Result<T, AppError>) {
    let Err(err) = result else {
        panic!("invalid session accepted")
    };
    assert_eq!(err.status_code().as_u16(), 401);
    assert!(matches!(err, AppError::Unauthenticated(_)));
}

fn assert_contract_keys(value: &Value, schema: &Value) {
    let fields = value.as_object().unwrap();
    let properties = schema["properties"].as_object().unwrap();
    let required = schema["required"].as_array().unwrap();
    assert!(fields.keys().all(|k| properties.contains_key(k)));
    assert!(required.iter().all(|k| fields.contains_key(k.as_str().unwrap())));
}

fn schemas() -> Value {
    let mut spec: Value =
        serde_json::from_str(include_str!("../../../../docs/dev/contracts/openapi.json")).unwrap();
    spec["components"]["schemas"].take()
}

async fn valid_count(db: &PgPool, account: i64) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM sessions WHERE account_id=$1 AND revoked_at IS NULL
        AND idle_expires_at > now() AND absolute_expires_at > now()",
    )
    .bind(account)
    .fetch_one(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn login_matches_contract_and_persists_only_digests_and_one_counted_audit(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let a = Account::seed(&db, "Author").await;
    let session = a.sign_in(&db, &cfg, 1, "first").await.unwrap();
    let v = &session.view;
    let cookie = session.cookie_secret();
    assert_eq!(cookie.len(), 64);
    assert!(
        cookie
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    assert!(v.session_id.to_string() != cookie);
    assert!(
        v.csrf_token == derive_csrf_token(&cfg.app_secret, cookie),
        "wrong CSRF derivation"
    );
    assert_eq!(v.idle_expires_at - v.created_at, Duration::minutes(30));
    assert_eq!(v.absolute_expires_at - v.created_at, Duration::hours(12));
    assert!(v.active_bindings.is_empty());
    let schemas = schemas();
    let body = serde_json::to_value(v).unwrap();
    assert_contract_keys(&body, &schemas["Resp_SessionView"]);
    assert_contract_keys(&body["account"], &schemas["Resp_AccountView"]);
    assert_eq!(v.account.id.0, a.public_id);
    assert_eq!(v.account.email, a.email);
    assert_eq!(v.account.username, a.username);
    assert_eq!(v.account.role, "researcher");
    assert_eq!(v.account.status, "active");
    assert!(!body.to_string().contains(cookie), "Cookie leaked in view");

    let stored: Value = sqlx::query_scalar(
        "SELECT to_jsonb(s) FROM sessions s WHERE public_id=$1 AND account_id=$2",
    )
    .bind(v.session_id)
    .bind(a.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(
        stored["secret_hash"] == sha256_hex(cookie.as_bytes()),
        "wrong Cookie digest"
    );
    assert!(
        stored["csrf_token_hash"] == sha256_hex(v.csrf_token.as_bytes()),
        "wrong CSRF digest"
    );
    let audits: Vec<Value> =
        sqlx::query_scalar("SELECT to_jsonb(a) FROM audit_logs a WHERE operation_id='login'")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(audits.len(), 1);
    let audit = &audits[0];
    assert!(audit["request_id"] == "first" && audit["result"] == "succeeded");
    assert!(audit["actor_kind"] == "account" && audit["actor_account_id"] == a.id);
    assert!(
        audit["target_kind"] == "session" && audit["target_public_id"] == v.session_id.to_string()
    );
    assert!(
        audit["details"]["rate_bucket"] == "login_ip"
            && audit["details"]["rate_counted"].as_bool() == Some(true)
    );
    let ip_hash = audit["details"]["ip_hash"].as_str().unwrap();
    assert_eq!(ip_hash.len(), 64);
    assert!(ip_hash.bytes().all(|b| b.is_ascii_hexdigit()));
    for text in [stored.to_string(), audit.to_string()] {
        for secret in [
            cookie,
            v.csrf_token.as_str(),
            a.password.as_str(),
            "192.0.2.1",
        ] {
            assert!(
                !text.contains(secret),
                "session or audit contains sensitive input"
            );
        }
    }
    let cleared: bool = sqlx::query_scalar(
        "SELECT failed_login_count=0 AND locked_until IS NULL FROM accounts WHERE id=$1",
    )
    .bind(a.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(cleared);
}

#[sqlx::test(migrations = false)]
async fn sixth_login_replaces_the_oldest_not_the_least_recently_seen(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let a = Account::seed(&db, "Author").await;
    let mut issued = Vec::new();
    for _ in 0..5 {
        issued.push(a.sign_in(&db, &cfg, 1, "before-limit").await.unwrap());
    }
    get_session(&db, &cfg, issued[0].cookie_secret())
        .await
        .unwrap();
    issued.push(a.sign_in(&db, &cfg, 1, "sixth").await.unwrap());
    let revoked: Vec<Uuid> = sqlx::query_scalar(
        "SELECT public_id FROM sessions WHERE account_id=$1
        AND revoked_at IS NOT NULL AND revoke_reason='session_limit'",
    )
    .bind(a.id)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(revoked, vec![issued[0].view.session_id]);
    assert_unauthenticated(get_session(&db, &cfg, issued[0].cookie_secret()).await);
    for session in &issued[1..] {
        assert!(
            get_session(&db, &cfg, session.cookie_secret())
                .await
                .is_ok()
        );
    }
    assert_eq!(valid_count(&db, a.id).await, 5);
}

#[sqlx::test(migrations = false)]
async fn eight_concurrent_logins_from_distinct_ip_buckets_leave_five(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let a = Arc::new(Account::seed(&db, "Author").await);
    let barrier = Arc::new(Barrier::new(8));
    let mut tasks = JoinSet::new();
    for ip in 1..=8 {
        let (db, a, barrier) = (db.clone(), Arc::clone(&a), Arc::clone(&barrier));
        tasks.spawn(async move {
            barrier.wait().await;
            a.sign_in(&db, &config(1), ip, "parallel")
                .await
                .map(|s| s.view.session_id)
        });
    }
    let mut ids = HashSet::new();
    timeout(std::time::Duration::from_secs(90), async {
        while let Some(joined) = tasks.join_next().await {
            assert!(ids.insert(joined.unwrap().unwrap()));
        }
    })
    .await
    .expect("concurrent logins stalled");
    assert_eq!(ids.len(), 8);
    assert_eq!(valid_count(&db, a.id).await, 5);
    let states: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT public_id, revoke_reason FROM sessions WHERE account_id=$1 ORDER BY created_at, id",
    )
    .bind(a.id)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(states.len(), 8);
    for (i, (id, reason)) in states.iter().enumerate() {
        assert!(ids.contains(id));
        assert_eq!(reason.as_deref(), (i < 3).then_some("session_limit"));
    }
}

#[sqlx::test(migrations = false)]
async fn refresh_slides_idle_deadline_caps_at_absolute_and_keeps_csrf(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let a = Account::seed(&db, "Author").await;
    let issued = a.sign_in(&db, &cfg, 1, "refresh").await.unwrap();
    let id = issued.view.session_id;
    let old_deadline: DateTime<Utc> = sqlx::query_scalar(
        "UPDATE sessions SET created_at=now()-interval '1 hour',
        last_seen_at=now()-interval '25 minutes', idle_expires_at=now()+interval '5 minutes'
        WHERE public_id=$1 RETURNING idle_expires_at",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    let refreshed = get_session(&db, &cfg, issued.cookie_secret())
        .await
        .unwrap();
    let seen: DateTime<Utc> =
        sqlx::query_scalar("SELECT last_seen_at FROM sessions WHERE public_id=$1")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(refreshed.idle_expires_at > old_deadline);
    assert_eq!(refreshed.idle_expires_at, seen + Duration::minutes(30));
    assert_eq!(
        refreshed.absolute_expires_at,
        issued.view.absolute_expires_at
    );
    assert!(
        refreshed.csrf_token == issued.view.csrf_token,
        "refresh rotated CSRF"
    );
    let cap: DateTime<Utc> = sqlx::query_scalar(
        "UPDATE sessions SET absolute_expires_at=now()+interval '2 minutes',
        idle_expires_at=now()+interval '1 minute' WHERE public_id=$1 RETURNING absolute_expires_at",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    let capped = get_session(&db, &cfg, issued.cookie_secret())
        .await
        .unwrap();
    assert_eq!(capped.idle_expires_at, cap);
    assert_eq!(capped.absolute_expires_at, cap);
    assert!(
        capped.csrf_token == issued.view.csrf_token,
        "refresh rotated CSRF"
    );
}

#[sqlx::test(migrations = false)]
async fn active_bindings_and_current_role_are_read_for_each_view(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let a = Account::seed(&db, "Owner").await;
    let other = Account::seed(&db, "Other").await;
    let reviewer = Account::seed(&db, "Reviewer").await;
    sqlx::query("UPDATE accounts SET is_admin=true WHERE id=$1")
        .bind(reviewer.id)
        .execute(&db)
        .await
        .unwrap();
    let first = a.sign_in(&db, &cfg, 1, "before-binding").await.unwrap();
    assert!(first.view.active_bindings.is_empty());
    let (binding, scholar) = seed_binding(&db, a.id, reviewer.id).await;
    seed_binding(&db, other.id, reviewer.id).await;
    sqlx::query("UPDATE accounts SET is_admin=true, version=version+1 WHERE id=$1")
        .bind(a.id)
        .execute(&db)
        .await
        .unwrap();
    let fresh = a.sign_in(&db, &cfg, 1, "after-binding").await.unwrap();
    let refreshed = get_session(&db, &cfg, first.cookie_secret()).await.unwrap();
    let schemas = schemas();
    for view in [&fresh.view, &refreshed] {
        assert_eq!(view.account.role, "admin");
        assert_eq!(view.account.version, 2);
        assert_eq!(view.account.email, a.email);
        assert_eq!(view.active_bindings.len(), 1);
        let entry = &view.active_bindings[0];
        let mut payload = serde_json::to_value(entry).unwrap();
        assert_eq!(
            payload.as_object_mut().unwrap().remove("scholar_name"),
            Some(json!("Scholar"))
        );
        assert_contract_keys(
            &payload,
            &schemas["Resp_SessionView"]["properties"]["active_bindings"]["items"],
        );
        assert_eq!(
            payload,
            json!({"id":binding.to_string(), "scholar_id":scholar.to_string(), "version":3})
        );
    }
    sqlx::query("UPDATE ownership_bindings SET status='revoked', revoked_at=now(), revoke_reason='released',
        version=version+1 WHERE public_id=$1").bind(binding).execute(&db).await.unwrap();
    assert!(
        get_session(&db, &cfg, first.cookie_secret())
            .await
            .unwrap()
            .active_bindings
            .is_empty()
    );
}

#[sqlx::test(migrations = false)]
async fn disabled_expired_revoked_unknown_or_wrong_csrf_digest_is_unauthenticated(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let a = Account::seed(&db, "Author").await;
    let s = a.sign_in(&db, &cfg, 1, "invalid").await.unwrap();
    assert_unauthenticated(get_session(&db, &cfg, &s.view.session_id.to_string()).await);
    sqlx::query("UPDATE accounts SET status='disabled' WHERE id=$1")
        .bind(a.id)
        .execute(&db)
        .await
        .unwrap();
    assert_unauthenticated(get_session(&db, &cfg, s.cookie_secret()).await);
    assert!(matches!(
        a.sign_in(&db, &cfg, 1, "disabled").await,
        Err(AppError::Forbidden(_))
    ));
    let failed: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE request_id='disabled'
        AND operation_id='login' AND reason='account_disabled' AND result='failed' AND details->>'rate_counted'='true'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(failed, 1);
    sqlx::query("UPDATE accounts SET status='active' WHERE id=$1")
        .bind(a.id)
        .execute(&db)
        .await
        .unwrap();
    // Move creation back too, so each expiry is independently invalid within Schema v2.
    for sql in [
        "UPDATE sessions SET created_at=now()-interval '1 day', idle_expires_at=now()-interval '1 minute' WHERE public_id=$1",
        "UPDATE sessions SET idle_expires_at=now()+interval '1 hour', absolute_expires_at=now()-interval '1 minute' WHERE public_id=$1",
        "UPDATE sessions SET absolute_expires_at=now()+interval '2 hours', revoked_at=now(), revoke_reason='logout' WHERE public_id=$1",
        "UPDATE sessions SET revoked_at=NULL, revoke_reason=NULL, csrf_token_hash=repeat('0',64) WHERE public_id=$1",
    ] {
        sqlx::query(sql)
            .bind(s.view.session_id)
            .execute(&db)
            .await
            .unwrap();
        assert_unauthenticated(get_session(&db, &cfg, s.cookie_secret()).await);
    }
}

#[sqlx::test(migrations = false)]
async fn logout_revokes_only_its_session_and_audits_the_transition_once(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let a = Account::seed(&db, "Author").await;
    let one = a.sign_in(&db, &cfg, 1, "one").await.unwrap();
    let two = a.sign_in(&db, &cfg, 1, "two").await.unwrap();
    let verified = lookup_active_session(&db, one.cookie_secret())
        .await
        .unwrap()
        .unwrap();
    let ack = logout(&db, &verified, "exit").await.unwrap();
    assert_eq!(ack.request_id, "exit");
    assert!(!ack.message.is_empty());
    assert_contract_keys(
        &serde_json::to_value(ack).unwrap(),
        &schemas()["Resp_Acknowledgement"],
    );
    assert_unauthenticated(get_session(&db, &cfg, one.cookie_secret()).await);
    assert_unauthenticated(logout(&db, &verified, "repeat").await);
    assert!(get_session(&db, &cfg, two.cookie_secret()).await.is_ok());
    let reason: String = sqlx::query_scalar(
        "SELECT revoke_reason FROM sessions WHERE public_id=$1 AND revoked_at IS NOT NULL",
    )
    .bind(one.view.session_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(reason, "logout");
    let audits: Vec<Value> =
        sqlx::query_scalar("SELECT to_jsonb(a) FROM audit_logs a WHERE operation_id='logout'")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(audits.len(), 1);
    let audit = &audits[0];
    assert!(audit["request_id"] == "exit" && audit["result"] == "succeeded");
    assert!(audit["actor_kind"] == "account" && audit["actor_account_id"] == a.id);
    assert!(
        audit["target_kind"] == "session"
            && audit["target_public_id"] == one.view.session_id.to_string()
    );
    let text = audit.to_string();
    for secret in [
        one.cookie_secret(),
        one.view.csrf_token.as_str(),
        a.password.as_str(),
    ] {
        assert!(!text.contains(secret), "logout audit leaked input");
    }
}

#[sqlx::test(migrations = false)]
async fn audit_failure_rolls_back_issuance_eviction_and_logout(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let cfg = config(1);
    let a = Account::seed(&db, "Author").await;
    let first = a.sign_in(&db, &cfg, 1, "first").await.unwrap();
    for _ in 1..5 {
        a.sign_in(&db, &cfg, 1, "fill").await.unwrap();
    }
    // The shared audit table rejects request ids over 64 characters.
    let invalid_id = "x".repeat(65);
    assert!(matches!(
        a.sign_in(&db, &cfg, 1, &invalid_id).await,
        Err(AppError::Internal(_))
    ));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE account_id=$1")
        .bind(a.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(rows, 5);
    let verified = lookup_active_session(&db, first.cookie_secret())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        logout(&db, &verified, &invalid_id).await,
        Err(AppError::Internal(_))
    ));
    assert_eq!(valid_count(&db, a.id).await, 5);
}
