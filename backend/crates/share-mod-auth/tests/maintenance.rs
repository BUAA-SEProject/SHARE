//! R6: service transactions in isolated PostgreSQL databases, not CLI acceptance tests.
#[allow(dead_code)] // This suite only uses the accepting SMTP peer.
#[path = "support/smtp.rs"]
mod smtp;

use serde_json::{Value, json};
use share_core::{AppError, AppState};
use share_domain::AccountId;
use share_mod_auth::{
    AccountView, PendingCleanupReport, SetAdminRoleCommand, activate_account,
    expire_pending_accounts, mail::register_with_mail, router, set_account_status, set_admin_role,
};
use share_storage::{ensure_initial_schema, lookup_active_session, sha256_hex};
use sqlx::PgPool;
use tokio::sync::Barrier;
use uuid::Uuid;

const KEY: &str = "maintenance-command-01";
const ROLE: &str = "set_admin_role";
const CLEAN: &str = "expire_pending_accounts";
const REASON: &str = "工单已复核";

fn command(id: AccountId, grant: bool, key: &str) -> SetAdminRoleCommand {
    SetAdminRoleCommand::new(id, "on-call", grant, REASON, key).unwrap()
}

fn assert_error<T>(result: Result<T, AppError>, status: u16, code: &str) {
    let Err(error) = result else {
        panic!("expected {code}")
    };
    assert_eq!(error.status_code().as_u16(), status);
    assert_eq!(error.to_response("test").code, code);
}

async fn account(db: &PgPool, name: &str, status: &str, admin: bool, age_hours: i32) -> AccountId {
    AccountId(sqlx::query_scalar(
        "INSERT INTO accounts (username,username_lower,display_name,email,email_normalized,
         password_hash,status,is_admin,created_at) VALUES ($1,lower($1),$1,$1 || '@example.test',
         lower($1) || '@example.test','unused',$2,$3,now()-make_interval(hours => $4)) RETURNING public_id",
    )
    .bind(name).bind(status).bind(admin).bind(age_hours).fetch_one(db).await.unwrap())
}

async fn audit(db: &PgPool, op: &str, rid: &str, id: AccountId) -> Value {
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(a) FROM audit_logs a WHERE operation_id=$1 AND request_id=$2 AND target_public_id=$3",
    )
    .bind(op).bind(rid).bind(id.0).fetch_all(db).await.unwrap();
    assert_eq!(rows.len(), 1);
    rows.into_iter().next().unwrap()
}

async fn active_admins(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM accounts WHERE status='active' AND is_admin")
        .fetch_one(db)
        .await
        .unwrap()
}

#[test]
fn constructor_validates_before_storage_and_counts_unicode_scalars() {
    let id = AccountId::new();
    for operator in [
        "",
        "　",
        "\noperator",
        "op\0erator",
        "a\u{7f}b",
        "a\u{2028}b",
        &"维".repeat(129),
    ] {
        assert_error(
            SetAdminRoleCommand::new(id, operator, true, REASON, KEY),
            422,
            "INVALID_INPUT",
        );
    }
    for reason in ["", " \t", "a\0b", &"理".repeat(1001)] {
        assert_error(
            SetAdminRoleCommand::new(id, "ops", false, reason, KEY),
            422,
            "INVALID_INPUT",
        );
    }
    for key in [
        "short",
        "a key with spaces",
        "非ASCII-nonvisible-key",
        &"x".repeat(129),
    ] {
        assert_error(
            SetAdminRoleCommand::new(id, "ops", false, REASON, key),
            422,
            "INVALID_INPUT",
        );
    }
    let op = "维".repeat(128);
    let reason = "理".repeat(1000);
    let cmd =
        SetAdminRoleCommand::new(id, format!(" {op} "), true, format!(" {reason} "), KEY).unwrap();
    assert_eq!(cmd.operator_id(), op);
    assert_eq!(cmd.reason(), reason);
}

#[sqlx::test(migrations = false)]
async fn role_changes_audit_and_replay_the_original_masked_snapshot(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    account(&db, "Spare", "active", true, 0).await;
    let id = account(&db, "Member", "active", false, 0).await;
    let op = "维".repeat(128);
    let grant = |reason: &str| SetAdminRoleCommand::new(id, &op, true, reason, KEY).unwrap();
    let first = set_admin_role(&db, grant(" 工单已复核 "), "grant")
        .await
        .unwrap();
    assert_eq!(first.id, id);
    assert_eq!(first.version, 2);
    assert_eq!(first.role, "admin");
    assert_eq!(first.email, "M***@example.test");
    let second = set_admin_role(&db, command(id, false, KEY), "revoke")
        .await
        .unwrap();
    assert_eq!(second.version, 3);
    assert_eq!(second.role, "researcher");
    assert_eq!(second.email, first.email);
    for (rid, operator, from, version) in [
        ("grant", op.as_str(), false, 1),
        ("revoke", "on-call", true, 2),
    ] {
        let row = audit(&db, ROLE, rid, id).await;
        assert_eq!(row["actor_kind"], "operator");
        assert!(row["actor_account_id"].is_null());
        assert_eq!(row["operator_id"], operator);
        assert_eq!(row["target_kind"], "account");
        assert_eq!(row["result"], "succeeded");
        assert_eq!(row["reason"], REASON);
        assert_eq!(row["before_version"], version);
        assert_eq!(row["after_version"], version + 1);
        assert_eq!(
            row["details"],
            json!({"from_is_admin": from, "to_is_admin": !from})
        );
        assert!(!row.to_string().contains("Member@example.test"));
    }
    let original = serde_json::to_value(first).unwrap();
    let replay = set_admin_role(&db, grant(REASON), "replay").await.unwrap();
    assert_eq!(serde_json::to_value(replay).unwrap(), original);
    assert_error(
        set_admin_role(&db, grant("other"), "conflict").await,
        409,
        "IDEMPOTENCY_KEY_REUSED",
    );
    let actor_key = format!("operator:sha256:{}", sha256_hex(op.as_bytes()));
    assert_eq!(actor_key.len(), 80);
    let cached: (i16, Value) = sqlx::query_as(
        "SELECT response_status,response_body FROM idempotency_records WHERE operation_id=$1
         AND actor_key=$2 AND idempotency_key=$3 AND target_id=$4 AND status='completed'",
    )
    .bind(ROLE)
    .bind(actor_key)
    .bind(KEY)
    .bind(id.0.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(cached, (200, original));
    let state: (bool, i64, i64) = sqlx::query_as("SELECT is_admin,version,
        (SELECT count(*) FROM audit_logs WHERE operation_id=$2 AND result='succeeded') FROM accounts WHERE public_id=$1")
        .bind(id.0).bind(ROLE).fetch_one(&db).await.unwrap();
    assert_eq!(state, (false, 3, 2));
}

#[sqlx::test(migrations = false)]
async fn last_admin_denial_is_durable_but_same_key_can_retry(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let id = account(&db, "Sole", "active", true, 0).await;
    account(&db, "Offline", "disabled", true, 24).await;
    assert_error(
        set_admin_role(&db, command(id, false, KEY), "last").await,
        403,
        "FORBIDDEN",
    );
    assert_eq!(active_admins(&db).await, 1);
    let row = audit(&db, ROLE, "last", id).await;
    assert_eq!(row["actor_kind"], "operator");
    assert_eq!(row["operator_id"], "on-call");
    assert_eq!(row["reason"], "last_admin_forbidden");
    assert_eq!(row["result"], "failed");
    assert_eq!(row["before_version"], 1);
    assert!(row["after_version"].is_null());
    assert_eq!(row["details"], json!({}));
    account(&db, "Backup", "active", true, 0).await;
    let retry = set_admin_role(&db, command(id, false, KEY), "retry")
        .await
        .unwrap();
    assert_eq!(retry.version, 2);
    assert_eq!(active_admins(&db).await, 1);
}

#[sqlx::test(migrations = false)]
async fn missing_inactive_and_unchanged_are_distinct_audited_denials(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let pending = account(&db, "Pending", "pending", false, 24).await;
    let disabled = account(&db, "Disabled", "disabled", true, 0).await;
    let member = account(&db, "Member", "active", false, 0).await;
    for (id, grant, status, code, reason) in [
        (
            AccountId::new(),
            true,
            404,
            "NOT_FOUND",
            "account_not_found",
        ),
        (
            pending,
            true,
            409,
            "INVALID_STATE_TRANSITION",
            "account_not_active",
        ),
        (
            disabled,
            true,
            409,
            "INVALID_STATE_TRANSITION",
            "account_not_active",
        ),
        (member, false, 409, "NO_ROLE_CHANGE", "no_role_change"),
    ] {
        assert_error(
            set_admin_role(&db, command(id, grant, KEY), "deny").await,
            status,
            code,
        );
        let row = audit(&db, ROLE, "deny", id).await;
        assert_eq!(row["actor_kind"], "operator");
        assert_eq!(row["result"], "failed");
        assert_eq!(row["reason"], reason);
    }
    let slots: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency_records")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(slots, 0);
}

#[sqlx::test(migrations = false)]
async fn sensitive_free_text_is_not_copied_into_the_operator_audit(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let id = account(&db, "Member", "active", false, 0).await;
    let operator = "maintainer@example.test";
    let leaked_value = Uuid::new_v4().to_string();
    let cmd = SetAdminRoleCommand::new(id, operator, true, format!("password={leaked_value}"), KEY)
        .unwrap();
    set_admin_role(&db, cmd, "Bearer fixture").await.unwrap();
    let row = audit(&db, ROLE, "[redacted]", id).await;
    assert_eq!(
        row["operator_id"],
        format!("operator:sha256:{}", sha256_hex(operator.as_bytes()))
    );
    assert_eq!(row["reason"], "[redacted]");
    let text = row.to_string();
    assert!(!text.contains(operator) && !text.contains(&leaked_value));
}

#[sqlx::test(migrations = false)]
async fn failed_success_audit_rolls_back_update_and_releases_slot(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let member = account(&db, "Member", "active", false, 0).await;
    // Fail after the role UPDATE, not on constructor validation or a business precondition.
    sqlx::query("ALTER TABLE audit_logs ADD CHECK (request_id <> 'fail-this-audit')")
        .execute(&db)
        .await
        .unwrap();
    assert_error(
        set_admin_role(&db, command(member, true, KEY), "fail-this-audit").await,
        500,
        "INTERNAL_ERROR",
    );
    let retry = set_admin_role(&db, command(member, true, KEY), "healthy")
        .await
        .unwrap();
    assert_eq!(retry.version, 2);
}

async fn assert_race(
    db: &PgPool,
    a: Result<AccountView, AppError>,
    b: Result<AccountView, AppError>,
) {
    match (a, b) {
        (Ok(view), Err(error)) | (Err(error), Ok(view)) => {
            assert_eq!(view.version, 2);
            assert_error::<AccountView>(Err(error), 403, "FORBIDDEN");
        }
        _ => panic!("expected exactly one change and one denial"),
    }
    assert_eq!(active_admins(db).await, 1);
}

#[sqlx::test(migrations = false)]
async fn two_concurrent_role_revocations_preserve_one_admin(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let a = account(&db, "AdminA", "active", true, 0).await;
    let b = account(&db, "AdminB", "active", true, 0).await;
    let start = Barrier::new(2);
    let run = async |id, rid| {
        start.wait().await;
        set_admin_role(&db, command(id, false, KEY), rid).await
    };
    let (left, right) = tokio::join!(run(a, "drop-a"), run(b, "drop-b"));
    assert_race(&db, left, right).await;
}

#[sqlx::test(migrations = false)]
async fn role_revocation_and_status_disable_share_one_guard(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let a = account(&db, "AdminA", "active", true, 0).await;
    let b = account(&db, "AdminB", "active", true, 0).await;
    let secret = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO sessions(account_id, secret_hash, csrf_token_hash, idle_expires_at, absolute_expires_at)
        SELECT id,$2,$3,now()+interval '30 minutes',now()+interval '12 hours' FROM accounts WHERE public_id=$1")
        .bind(a.0).bind(sha256_hex(secret.as_bytes())).bind(sha256_hex(Uuid::new_v4().as_bytes()))
        .execute(&db).await.unwrap();
    let actor = lookup_active_session(&db, &secret).await.unwrap().unwrap();
    let disable = serde_json::from_value(
        json!({"expected_version": 1, "status": "disabled", "reason": REASON}),
    )
    .unwrap();
    let start = Barrier::new(2);
    let (left, right) = tokio::join!(
        async {
            start.wait().await;
            set_admin_role(&db, command(a, false, KEY), "drop-a").await
        },
        async {
            start.wait().await;
            set_account_status(&db, &actor, b, KEY, disable, "disable-b").await
        }
    );
    assert_race(&db, left, right).await;
}

async fn registered(db: &PgPool, rid: &str) -> (AccountId, smtp::Receipt) {
    let (cfg, peer) = smtp::peer(db, smtp::Reply::Accept, "activate").await;
    let request = serde_json::from_value(json!({
        "username": "Author_01", "display_name": "Author", "email": smtp::TO,
        "password": Uuid::new_v4().to_string(),
    }))
    .unwrap();
    let pending = register_with_mail(db, &cfg, request, None, rid)
        .await
        .unwrap();
    (pending.id, peer.await.unwrap())
}

async fn add_session(db: &PgPool, id: AccountId, idle: i32, absolute: i32, revoked: bool) {
    sqlx::query(
        "INSERT INTO sessions (account_id,secret_hash,csrf_token_hash,created_at,
        idle_expires_at,absolute_expires_at,revoked_at) SELECT id,$2,$3,now()-interval '2 hours',
        now()+make_interval(mins => $4),now()+make_interval(mins => $5),
        CASE WHEN $6 THEN now() END FROM accounts WHERE public_id=$1",
    )
    .bind(id.0)
    .bind(sha256_hex(Uuid::new_v4().as_bytes()))
    .bind(sha256_hex(Uuid::new_v4().as_bytes()))
    .bind(idle)
    .bind(absolute)
    .bind(revoked)
    .execute(db)
    .await
    .unwrap();
}

fn check_cleanup_audit(row: &Value, reason: Option<&str>) {
    assert_eq!(row["target_kind"], "account");
    assert_eq!(row["actor_kind"], "system");
    for key in [
        "operator_id",
        "actor_account_id",
        "before_version",
        "after_version",
    ] {
        assert!(row[key].is_null());
    }
    assert_eq!(row["reason"], json!(reason));
    if reason.is_some() {
        assert_eq!(row["result"], "failed");
        assert_eq!(row["details"], json!({"anomaly": true}));
    } else {
        assert_eq!(row["result"], "succeeded");
        assert_eq!(row["details"], json!({}));
    }
}

#[sqlx::test(migrations = false)]
async fn cleanup_releases_both_unique_keys_and_invalidates_old_activation(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let (old, receipt) = registered(&db, "first").await;
    // Keep the 30-minute link usable right up to the deletion (as after a recent resend).
    sqlx::query("UPDATE accounts SET created_at=now()-interval '24 hours' WHERE public_id=$1")
        .bind(old.0)
        .execute(&db)
        .await
        .unwrap();
    add_session(&db, old, -1, 60, false).await; // idle-expired
    add_session(&db, old, 20, -1, false).await; // absolute-expired
    add_session(&db, old, 20, 60, true).await; // revoked, otherwise valid
    let report = expire_pending_accounts(&db, "expire").await.unwrap();
    assert_eq!(
        report,
        PendingCleanupReport {
            scanned: 1,
            deleted: 1,
            skipped_associated: 0
        }
    );
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM accounts),
        (SELECT count(*) FROM auth_tokens), (SELECT count(*) FROM sessions)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0));
    let row = audit(&db, CLEAN, "expire", old).await;
    check_cleanup_audit(&row, None);
    let text = row.to_string();
    assert!(
        !text.contains(smtp::TO)
            && !text.contains("Author_01")
            && !text.contains(receipt.token.as_str())
    );
    let (replacement, new_receipt) = registered(&db, "reuse").await;
    assert_ne!(replacement, old);
    // Exercise the old link *after* re-registration: it must not activate the replacement.
    let activate =
        |token: &str| serde_json::from_value(json!({"activation_token": token})).unwrap();
    assert_error(
        activate_account(&db, activate(&receipt.token), "old-link").await,
        422,
        "INVALID_TOKEN",
    );
    let current = activate_account(&db, activate(&new_receipt.token), "new-link")
        .await
        .unwrap();
    assert_eq!(current.id, replacement);
}

#[sqlx::test(migrations = false)]
async fn only_due_pending_accounts_are_scanned(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    account(&db, "Young", "pending", false, 23).await;
    account(&db, "Active", "active", false, 24).await;
    account(&db, "Disabled", "disabled", false, 25).await;
    let report = expire_pending_accounts(&db, "no-due").await.unwrap();
    assert_eq!(
        report,
        PendingCleanupReport {
            scanned: 0,
            deleted: 0,
            skipped_associated: 0
        }
    );
    assert_eq!(smtp::counts(&db).await, (3, 0, 0));
}

async fn check_mixed_batch(db: &PgPool, session: bool) {
    let kept = account(db, "Keep", "pending", false, 26).await;
    let removed = account(db, "Remove", "pending", false, 25).await;
    // A failed deletion must not partially cascade the kept account's token or sessions.
    sqlx::query(
        "INSERT INTO auth_tokens(account_id,token_kind,token_hash,expires_at)
        SELECT id,'activation',$2,now()+interval '30 minutes' FROM accounts WHERE public_id=$1",
    )
    .bind(kept.0)
    .bind(sha256_hex(Uuid::new_v4().as_bytes()))
    .execute(db)
    .await
    .unwrap();
    add_session(db, kept, if session { 20 } else { -1 }, 60, false).await;
    if !session {
        sqlx::query(
            "INSERT INTO notifications(recipient_account_id,event_id,template_code,summary)
            SELECT id,gen_random_uuid(),'fixture','test' FROM accounts WHERE public_id=$1",
        )
        .bind(kept.0)
        .execute(db)
        .await
        .unwrap();
    }
    let report = expire_pending_accounts(db, "mixed").await.unwrap();
    assert_eq!(
        report,
        PendingCleanupReport {
            scanned: 2,
            deleted: 1,
            skipped_associated: 1
        }
    );
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.public_id FROM accounts a JOIN auth_tokens t
        ON t.account_id=a.id JOIN sessions s ON s.account_id=a.id WHERE status='pending'",
    )
    .fetch_all(db)
    .await
    .unwrap();
    assert_eq!(ids, vec![kept.0]);
    assert_eq!(smtp::counts(db).await, (1, 1, 2));
    let reason = if session {
        "active_session"
    } else {
        "business_association"
    };
    check_cleanup_audit(&audit(db, CLEAN, "mixed", kept).await, Some(reason));
    check_cleanup_audit(&audit(db, CLEAN, "mixed", removed).await, None);
}

#[sqlx::test(migrations = false)]
async fn active_session_does_not_block_the_rest_of_the_batch(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    check_mixed_batch(&db, true).await;
}

#[sqlx::test(migrations = false)]
async fn restrictive_fk_rolls_back_only_the_candidate_delete(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    check_mixed_batch(&db, false).await;
}

#[sqlx::test(migrations = false)]
async fn maintenance_operations_are_not_http_routes(db: PgPool) {
    use axum::Router;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    ensure_initial_schema(&db).await.unwrap();
    let app = Router::new()
        .nest("/api/v1", router())
        .with_state(AppState::new(db, smtp::config(1)));
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let status = async |method: &str, path: &str| {
        let mut tcp = TcpStream::connect(addr).await.unwrap();
        let request = format!(
            "{method} /api/v1{path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        );
        tcp.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        tcp.read_to_string(&mut response).await.unwrap();
        response
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap()
    };
    assert_eq!(status("GET", "/capabilities").await, 200);
    for name in [ROLE, CLEAN, "set-admin-role", "expire-pending-accounts"] {
        for prefix in ["", "/internal", "/admin", "/maintenance"] {
            let path = format!("{prefix}/{name}");
            assert_eq!(status("POST", &path).await, 404, "{path}");
        }
    }
    assert_eq!(
        status("PATCH", &format!("/admin/accounts/{}/role", Uuid::new_v4())).await,
        404
    );
    server.abort();
}
