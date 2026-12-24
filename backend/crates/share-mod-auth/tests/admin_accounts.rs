#[path = "support/binding.rs"]
mod binding;
#[path = "support/config.rs"]
mod settings;

use argon2::{Argon2, PasswordHasher, password_hash::SaltString};
use axum::http::{HeaderMap, Uri};
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::AccountId;
use share_mod_auth::{
    AccountView, LoginSession,
    admin_inputs::{AccountCursor, AccountListParams, SetAccountStatusRequest},
    get_session, list_accounts, login, mask_email, set_account_status,
    set_account_status_from_headers,
};
use share_storage::{
    AppConfig, VerifiedSession, ensure_initial_schema, lookup_active_session, sha256_hex,
};
use sqlx::PgPool;
use std::time::Duration;
use tokio::{
    sync::Barrier,
    time::{sleep, timeout},
};
use uuid::Uuid;

const KEY: &str = "r5-account-change-01";
const OP: &str = "set_account_status";
const REASON: &str = "工单已复核";

struct Account {
    id: i64,
    public: AccountId,
}

async fn account(db: &PgPool, name: &str, status: &str, admin: bool) -> Account {
    let (id, public) = sqlx::query_as(
        "INSERT INTO accounts (username, username_lower, display_name, email, email_normalized,
                               password_hash, status, is_admin)
         VALUES ($1, lower($1), $1, $1 || '@example.test', lower($1) || '@example.test',
                 'not-a-login-fixture', $2, $3) RETURNING id, public_id",
    )
    .bind(name)
    .bind(status)
    .bind(admin)
    .fetch_one(db)
    .await
    .unwrap();
    Account {
        id,
        public: AccountId(public),
    }
}

// Issue a fixture session and use the real verifier (including a real CSRF digest).
async fn verified(db: &PgPool, who: &Account) -> (VerifiedSession, String) {
    let secret = Uuid::new_v4().to_string();
    let csrf = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO sessions (account_id, secret_hash, csrf_token_hash, idle_expires_at, absolute_expires_at)
                 VALUES ($1,$2,$3,now()+interval '30 minutes',now()+interval '12 hours')")
        .bind(who.id).bind(sha256_hex(secret.as_bytes())).bind(sha256_hex(csrf.as_bytes()))
        .execute(db).await.unwrap();
    (
        lookup_active_session(db, &secret).await.unwrap().unwrap(),
        csrf,
    )
}

fn params(query: &str) -> AccountListParams {
    AccountListParams::from_uri(&format!("/admin/accounts?{query}").parse::<Uri>().unwrap())
        .unwrap()
}

fn body(version: i64, status: &str, reason: &str) -> SetAccountStatusRequest {
    serde_json::from_value(json!({"expected_version": version, "status": status, "reason": reason}))
        .unwrap()
}

fn disable() -> SetAccountStatusRequest {
    body(1, "disabled", REASON)
}

fn assert_error<T>(result: Result<T, AppError>, status: u16, code: &str) {
    let Err(err) = result else {
        panic!("operation unexpectedly succeeded");
    };
    assert_eq!(err.status_code().as_u16(), status);
    assert_eq!(err.to_response("test").code, code);
}

async fn audit(db: &PgPool, rid: &str) -> Value {
    sqlx::query_scalar(
        "SELECT to_jsonb(a) FROM audit_logs a WHERE operation_id=$1 AND request_id=$2",
    )
    .bind(OP)
    .bind(rid)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn records(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM idempotency_records WHERE operation_id=$1")
        .bind(OP)
        .fetch_one(db)
        .await
        .unwrap()
}

fn assert_shape(value: &Value, schema: &Value) {
    let fields = value.as_object().unwrap();
    let properties = schema["properties"].as_object().unwrap();
    let required = schema["required"].as_array().unwrap();
    assert!(fields.keys().all(|k| properties.contains_key(k)));
    assert!(required.iter().all(|k| fields.contains_key(k.as_str().unwrap())));
}

#[test]
fn masking_keeps_only_the_domain_and_at_most_one_unicode_character() {
    assert_eq!(mask_email("a@example.test"), "*@example.test");
    assert_eq!(mask_email("研究@example.test"), "研***@example.test");
    for local in ["*", "x***"] {
        let addr = format!("{local}@example.test");
        assert_ne!(mask_email(&addr), addr);
    }
    assert_eq!(mask_email("malformed"), "[redacted]");
}

#[sqlx::test(migrations = false)]
async fn both_operations_recheck_current_authority_even_for_a_completed_key(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let admin = account(&db, "Manager", "active", true).await;
    let user = account(&db, "Member", "active", false).await;
    let (normal, _) = verified(&db, &user).await;
    let (actor, _) = verified(&db, &admin).await;
    let denied = async |actor: &VerifiedSession, status: u16, code: &str| {
        assert_error(list_accounts(&db, actor, params("")).await, status, code);
        let write = set_account_status(&db, actor, user.public, KEY, disable(), "denied").await;
        assert_error(write, status, code);
    };
    denied(&normal, 403, "FORBIDDEN").await;
    set_account_status(&db, &actor, user.public, KEY, disable(), "before-demotion")
        .await
        .unwrap();
    sqlx::query("UPDATE accounts SET is_admin=false WHERE id=$1")
        .bind(admin.id)
        .execute(&db)
        .await
        .unwrap();
    denied(&actor, 403, "FORBIDDEN").await;
    sqlx::query("UPDATE accounts SET status='disabled' WHERE id=$1")
        .bind(admin.id)
        .execute(&db)
        .await
        .unwrap();
    denied(&actor, 401, "UNAUTHENTICATED").await;
    assert_eq!(records(&db).await, 1);
}

#[sqlx::test(migrations = false)]
async fn literal_search_uses_only_names_and_combines_status(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let admin = account(&db, "Manager", "active", true).await;
    let (actor, _) = verified(&db, &admin).await;
    let wanted = account(&db, "Find_Me", "active", false).await;
    let pending = account(&db, "Waiting", "pending", false).await;
    let decoy = account(&db, "FindXMe", "disabled", false).await;
    for (id, name) in [
        (wanted.id, r"Ab%_\Tag"),
        (pending.id, r"AB%_\TAG"),
        (decoy.id, "AbXyTag"),
    ] {
        sqlx::query("UPDATE accounts SET display_name=$2 WHERE id=$1")
            .bind(id)
            .bind(name)
            .execute(&db)
            .await
            .unwrap();
    }
    for (query, ids) in [
        ("q=++aB%25_%5CtaG++&status=active", vec![wanted.public]),
        ("q=ab%25_%5CTAG&status=pending", vec![pending.public]),
        ("q=fInD_mE", vec![wanted.public]),
        ("q=%25&status=disabled", vec![]),
        ("q=%5C&status=disabled", vec![]),
        ("q=%40example.test", vec![]),
        ("q=+++&status=disabled", vec![decoy.public]),
    ] {
        let page = list_accounts(&db, &actor, params(query)).await.unwrap();
        assert_eq!(page.total, ids.len() as i64);
        assert_eq!(page.items.iter().map(|a| a.id).collect::<Vec<_>>(), ids);
        assert!(page.next_cursor.is_none());
    }
}

#[sqlx::test(migrations = false)]
async fn tied_timestamps_page_by_uuid_with_full_filtered_count_and_safe_projection(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let admin = account(&db, "Manager", "active", true).await;
    let (actor, _) = verified(&db, &admin).await;
    let mut ties = Vec::new();
    for name in ["Alpha", "Beta", "Gamma"] {
        ties.push(account(&db, name, "active", false).await.public);
    }
    let tail = account(&db, "Omega", "active", false).await;
    account(&db, "Excluded", "pending", false).await;
    sqlx::query("UPDATE accounts SET created_at = '2025-01-02T00:00:00.123456Z'::timestamptz
                 + CASE WHEN id=$1 THEN interval '1 day' WHEN id=$2 THEN interval '-1 day' ELSE interval '0' END")
        .bind(admin.id).bind(tail.id).execute(&db).await.unwrap();
    ties.sort();
    let expected: Vec<_> = [admin.public]
        .into_iter()
        .chain(ties)
        .chain([tail.public])
        .collect();
    let openapi: Value =
        serde_json::from_str(include_str!("../../../../docs/dev/contracts/openapi.json")).unwrap();
    let schemas = &openapi["components"]["schemas"];
    let mut query = "status=active&page_size=2".to_owned();
    let mut seen = Vec::new();
    for size in [2, 2, 1] {
        let page = list_accounts(&db, &actor, params(&query)).await.unwrap();
        let json = serde_json::to_value(&page).unwrap();
        assert_shape(&json, &schemas["Resp_AccountPage"]);
        assert_eq!((page.page_size, page.total, page.items.len()), (2, 5, size));
        for (item, encoded) in page.items.iter().zip(json["items"].as_array().unwrap()) {
            let mut account = encoded.clone();
            assert_eq!(
                account.as_object_mut().unwrap().remove("active_bindings"),
                Some(json!([]))
            );
            assert_shape(&account, &schemas["Resp_AccountView"]);
            if item.id == admin.public {
                assert_eq!(item.email, "Manager@example.test");
            } else {
                assert_eq!(
                    item.email,
                    mask_email(&format!("{}@example.test", item.username))
                );
            }
            seen.push(item.id);
        }
        assert!(!json.to_string().contains("not-a-login-fixture"));
        let last = page.items.last().unwrap();
        let encoded = AccountCursor {
            created_at: last.created_at,
            id: last.id,
        }
        .encode();
        assert_eq!(
            page.next_cursor.as_deref(),
            (size == 2).then_some(encoded.as_str())
        );
        query = format!("status=active&page_size=2&cursor={encoded}");
    }
    assert_eq!(seen, expected);
    let empty = list_accounts(&db, &actor, params(&query)).await.unwrap();
    assert!(empty.items.is_empty() && empty.next_cursor.is_none());
    assert_eq!(empty.total, 5);
}

async fn login_member(
    db: &PgPool,
    cfg: &AppConfig,
    password: &str,
) -> Result<LoginSession, AppError> {
    let input = serde_json::from_value(json!({"username":"Member", "password":password})).unwrap();
    login(db, cfg, input, None, "member-login").await
}

#[sqlx::test(migrations = false)]
async fn disable_revokes_all_sessions_and_restore_reuses_binding_only_after_login(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let admin = account(&db, "Manager", "active", true).await;
    let member = account(&db, "Member", "active", false).await;
    let (actor, _) = verified(&db, &admin).await;
    let (binding, scholar) = binding::seed_binding(&db, member.id, admin.id).await;
    let password = Uuid::new_v4().to_string();
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).unwrap();
    let phc = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .unwrap()
        .to_string();
    sqlx::query("UPDATE accounts SET password_hash=$2 WHERE id=$1")
        .bind(member.id)
        .bind(phc)
        .execute(&db)
        .await
        .unwrap();
    let cfg = settings::config(1);
    let first = login_member(&db, &cfg, &password).await.unwrap();
    let second = login_member(&db, &cfg, &password).await.unwrap();
    let v = set_account_status(&db, &actor, member.public, KEY, disable(), "disable-member")
        .await
        .unwrap();
    assert_eq!(
        (v.id, v.version, v.status.as_str(), v.email.as_str()),
        (member.public, 2, "disabled", "M***@example.test")
    );
    let a = audit(&db, "disable-member").await;
    assert_eq!(a["result"], "succeeded");
    assert_eq!(a["actor_kind"], "account");
    assert_eq!(a["actor_account_id"], admin.id);
    assert_eq!(a["target_kind"], "account");
    assert_eq!(a["target_public_id"], member.public.0.to_string());
    assert_eq!(a["before_version"], 1);
    assert_eq!(a["after_version"], 2);
    assert_eq!(a["reason"], REASON);
    assert_eq!(
        a["details"],
        json!({"from_status":"active","to_status":"disabled"})
    );
    let revoked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sessions WHERE account_id=$1
        AND revoked_at IS NOT NULL AND revoke_reason='account_disabled'",
    )
    .bind(member.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(revoked, 2);
    for session in [&first, &second] {
        assert_error(
            get_session(&db, &cfg, session.cookie_secret()).await,
            401,
            "UNAUTHENTICATED",
        );
    }
    assert_error(login_member(&db, &cfg, &password).await, 403, "FORBIDDEN");
    let binding_unchanged: bool = sqlx::query_scalar(
        "SELECT status='active' AND version=3 AND account_id=$2
        FROM ownership_bindings WHERE public_id=$1",
    )
    .bind(binding)
    .bind(member.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(binding_unchanged);
    let v = set_account_status(
        &db,
        &actor,
        member.public,
        "r5-account-restore-02",
        body(2, "active", REASON),
        "restore-member",
    )
    .await
    .unwrap();
    assert_eq!((v.version, v.status.as_str()), (3, "active"));
    for session in [&first, &second] {
        assert_error(
            get_session(&db, &cfg, session.cookie_secret()).await,
            401,
            "UNAUTHENTICATED",
        );
    }
    let fresh = login_member(&db, &cfg, &password).await.unwrap();
    let view = get_session(&db, &cfg, fresh.cookie_secret()).await.unwrap();
    let [active] = view.active_bindings.as_slice() else {
        panic!("expected the original binding only")
    };
    assert_eq!(
        (active.id, active.scholar_id, active.version),
        (binding, scholar, 3)
    );
    assert_eq!(active.scholar_name.as_deref(), Some("Scholar"));
}

#[sqlx::test(migrations = false)]
async fn csrf_is_required_before_first_write_and_replay_and_replay_is_the_original_body(
    db: PgPool,
) {
    ensure_initial_schema(&db).await.unwrap();
    let admin = account(&db, "Manager", "active", true).await;
    let user = account(&db, "Member", "active", false).await;
    let (actor, csrf) = verified(&db, &admin).await;
    let make = || body(1, "disabled", "请复核 Member@example.test");
    let mut headers = HeaderMap::new();
    headers.insert("idempotency-key", KEY.parse().unwrap());
    assert_error(
        set_account_status_from_headers(&db, &actor, user.public, &headers, make(), "no-csrf")
            .await,
        403,
        "FORBIDDEN",
    );
    assert_eq!(records(&db).await, 0);
    headers.insert("x-csrf-token", csrf.parse().unwrap());
    let original =
        set_account_status_from_headers(&db, &actor, user.public, &headers, make(), "first")
            .await
            .unwrap();
    let original = serde_json::to_value(original).unwrap();
    let stored: (i16, Value) = sqlx::query_as("SELECT response_status, response_body FROM idempotency_records
        WHERE actor_key=$1 AND operation_id=$2 AND target_id=$3 AND idempotency_key=$4 AND status='completed'")
        .bind(format!("account:{}", admin.public.0)).bind(OP).bind(user.public.0.to_string()).bind(KEY)
        .fetch_one(&db).await.unwrap();
    assert_eq!(stored, (200, original.clone()));
    let a = audit(&db, "first").await;
    for value in [&original, &a] {
        let text = value.to_string();
        for secret in [
            "Member@example.test",
            "password_hash",
            "secret_hash",
            "not-a-login-fixture",
        ] {
            assert!(
                !text.contains(secret),
                "sensitive data in administrative output"
            );
        }
    }
    assert_eq!(a["reason"], "[redacted]");
    // Change the live object to distinguish replay from a fresh read/update.
    set_account_status(
        &db,
        &actor,
        user.public,
        "r5-another-mutation",
        body(2, "active", REASON),
        "restore",
    )
    .await
    .unwrap();
    headers.insert("x-csrf-token", "incorrect".parse().unwrap());
    assert_error(
        set_account_status_from_headers(&db, &actor, user.public, &headers, make(), "bad-replay")
            .await,
        403,
        "FORBIDDEN",
    );
    headers.insert("x-csrf-token", csrf.parse().unwrap());
    let replay =
        set_account_status_from_headers(&db, &actor, user.public, &headers, make(), "replay")
            .await
            .unwrap();
    assert_eq!(serde_json::to_value(replay).unwrap(), original);
    for changed in [
        disable(),
        body(2, "disabled", "请复核 Member@example.test"),
        body(1, "active", "请复核 Member@example.test"),
    ] {
        assert_error(
            set_account_status(&db, &actor, user.public, KEY, changed, "reuse").await,
            409,
            "IDEMPOTENCY_KEY_REUSED",
        );
    }
    let state: (i64, String) = sqlx::query_as("SELECT version, status FROM accounts WHERE id=$1")
        .bind(user.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(state, (3, "active".into()));
    let successes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE operation_id=$1 AND result='succeeded'",
    )
    .bind(OP)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(successes, 2);
}

#[sqlx::test(migrations = false)]
async fn rejections_preserve_state_audit_stable_reasons_and_release_the_key(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let admin = account(&db, "Manager", "active", true).await;
    let (actor, _) = verified(&db, &admin).await;
    let member = account(&db, "Member", "active", false).await;
    let pending = account(&db, "Pending", "pending", false).await;
    for (id, request, status, code, why) in [
        (
            AccountId::new(),
            disable(),
            404,
            "NOT_FOUND",
            "account_not_found",
        ),
        (
            member.public,
            body(2, "disabled", "member@example.test"),
            409,
            "VERSION_CONFLICT",
            "version_conflict",
        ),
        (
            pending.public,
            body(1, "active", REASON),
            409,
            "INVALID_STATE_TRANSITION",
            "invalid_state_transition",
        ),
        (
            pending.public,
            disable(),
            409,
            "INVALID_STATE_TRANSITION",
            "invalid_state_transition",
        ),
        // With just one active admin, disabling the last admin is necessarily a self-disable.
        // Self-disable has the specified precedence, even for a stale expected_version.
        (
            admin.public,
            body(3, "disabled", REASON),
            403,
            "FORBIDDEN",
            "self_disable_forbidden",
        ),
    ] {
        let rid = Uuid::new_v4().to_string();
        assert_error(
            set_account_status(&db, &actor, id, KEY, request, &rid).await,
            status,
            code,
        );
        let a = audit(&db, &rid).await;
        assert_eq!(a["result"], "failed");
        assert_eq!(a["reason"], why);
        assert_eq!(a["actor_account_id"], admin.id);
        assert_eq!(a["target_public_id"], id.0.to_string());
        assert!(a["after_version"].is_null());
        assert_eq!(a["details"], json!({}));
        assert!(!a.to_string().contains("member@example.test"));
        assert_eq!(records(&db).await, 0);
    }
    // Self-disable must also fail when there is a spare administrator.
    account(&db, "OtherAdmin", "active", true).await;
    assert_error(
        set_account_status(&db, &actor, admin.public, KEY, disable(), "self-with-spare").await,
        403,
        "FORBIDDEN",
    );
    assert_eq!(
        audit(&db, "self-with-spare").await["reason"],
        "self_disable_forbidden"
    );
    let unchanged: bool = sqlx::query_scalar(
        "SELECT bool_and(version=1) AND count(*) FILTER (WHERE status='pending')=1
        AND count(*) FILTER (WHERE status='active' AND is_admin)=2 FROM accounts",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(unchanged);
    let v = set_account_status(
        &db,
        &actor,
        member.public,
        KEY,
        disable(),
        "correct-version",
    )
    .await
    .unwrap();
    assert_eq!(v.version, 2);
}

#[sqlx::test(migrations = false)]
async fn audit_failure_rolls_back_change_revocation_and_reservation(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let admin = account(&db, "Manager", "active", true).await;
    let member = account(&db, "Member", "active", false).await;
    let (actor, _) = verified(&db, &admin).await;
    let (session, _) = verified(&db, &member).await;
    // audit_logs.request_id is varchar(64); force an error *after* both business writes.
    assert_error(
        set_account_status(&db, &actor, member.public, KEY, disable(), &"x".repeat(65)).await,
        500,
        "INTERNAL_ERROR",
    );
    let unchanged: bool = sqlx::query_scalar(
        "SELECT a.status='active' AND a.version=1 AND s.revoked_at IS NULL
        FROM accounts a JOIN sessions s ON s.account_id=a.id WHERE s.public_id=$1",
    )
    .bind(session.session_public_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(unchanged);
    assert_eq!(records(&db).await, 0);
    let v = set_account_status(&db, &actor, member.public, KEY, disable(), "valid-retry")
        .await
        .unwrap();
    assert_eq!(v.version, 2);
}

#[sqlx::test(migrations = false)]
async fn admitted_admins_disabling_each_other_have_one_winner_and_one_forbidden(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let a = account(&db, "AdminOne", "active", true).await;
    let b = account(&db, "AdminTwo", "active", true).await;
    let (one, _) = verified(&db, &a).await;
    let (two, _) = verified(&db, &b).await;
    let start = Barrier::new(2);
    // Hold only the session-write stage; both requests must have passed entry authorization
    // and acquired their distinct DI17 records before either can commit the status change.
    let mut hold = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE sessions IN SHARE MODE")
        .execute(&mut *hold)
        .await
        .unwrap();
    let run = async |actor: &VerifiedSession, target: AccountId, rid: &str| {
        start.wait().await;
        set_account_status(&db, actor, target, KEY, disable(), rid).await
    };
    let release = async move {
        loop {
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency_records WHERE operation_id=$1 AND status='in_progress'")
                .bind(OP).fetch_one(&mut *hold).await.unwrap();
            if n == 2 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        hold.commit().await.unwrap();
    };
    let (first, second, ()) = timeout(Duration::from_secs(15), async {
        tokio::join!(
            run(&one, b.public, "one"),
            run(&two, a.public, "two"),
            release
        )
    })
    .await
    .expect("concurrent account changes did not finish");
    let (winner, loser, rid): (AccountView, AppError, &str) = match (first, second) {
        (Ok(view), Err(error)) => (view, error, "two"),
        (Err(error), Ok(view)) => (view, error, "one"),
        _ => panic!("exactly one administrator must win"),
    };
    assert_eq!((winner.status.as_str(), winner.version), ("disabled", 2));
    assert!(matches!(loser, AppError::Forbidden(_)));
    let a = audit(&db, rid).await;
    assert_eq!(a["result"], "failed");
    assert_eq!(a["reason"], "admin_authority_lost");
    let admins: i64 =
        sqlx::query_scalar("SELECT count(*) FROM accounts WHERE status='active' AND is_admin")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(admins, 1);
    assert_eq!(records(&db).await, 1);
}
