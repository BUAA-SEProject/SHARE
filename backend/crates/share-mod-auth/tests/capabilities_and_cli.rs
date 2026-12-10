//! R9: public capabilities through the mounted router; internal commands through their binaries.
#[path = "support/config.rs"]
mod config;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    middleware::from_fn,
};
use serde_json::{Value, json};
use share_core::{AppState, HEADER_REQUEST_ID, request_id_and_no_store_middleware};
use share_mod_auth::{AccountView, router};
use share_storage::{AppConfig, ensure_initial_schema};
use sqlx::{ConnectOptions, PgPool};
use std::{
    process::{Command, Output},
    time::Duration,
};
use tower::ServiceExt;
use uuid::Uuid;

const OPERATOR: &str = "on-call-r9";
const REASON: &str = "reviewed access ticket";
const GRANT: &str = "r9-grant-command-key";
const REVOKE: &str = "r9-revoke-command-key";
const MARKER: &str = "r9-private-fixture-marker";

async fn check_capabilities(db: &PgPool, cfg: AppConfig, case: &str, flags: [bool; 5]) {
    let app = Router::new()
        .nest("/api/v1", router())
        .layer(from_fn(request_id_and_no_store_middleware))
        .with_state(AppState::new(db.clone(), cfg));
    let request = Request::get("/api/v1/capabilities")
        .header(HEADER_REQUEST_ID, "r9-capabilities")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{case}");
    assert_eq!(response.headers()[HEADER_REQUEST_ID], "r9-capabilities");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let bytes = to_bytes(response.into_body(), 2048).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    let [registration, email, orcid, manual, maintenance] = flags;
    // Exact equality also rules out smtp_host, app_secret, orcid_client_secret, ports, etc.
    let expected = json!({"registration": registration, "claim_email": email,
        "claim_orcid": orcid, "claim_manual": manual, "maintenance": maintenance});
    assert!(body == expected, "{case}: wrong public snapshot");
}

#[sqlx::test(migrations = false)]
async fn capabilities_expose_only_the_five_public_booleans(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let full = AppConfig {
        app_env: "production".into(),
        app_secret: MARKER.into(),
        smtp_host: Some("private-mail.example.test".into()),
        smtp_tls_enabled: true,
        smtp_secret_configured: true,
        smtp_password: Some(MARKER.into()),
        orcid_client_id: Some("fixture-client".into()),
        orcid_client_secret: Some(MARKER.into()),
        orcid_configured: true,
        orcid_redirect_uri: Some("https://example.test/callback".into()),
        orcid_env: Some("production".into()),
        ..config::config(587)
    };
    let no_orcid = AppConfig {
        orcid_client_id: None,
        orcid_client_secret: None,
        orcid_configured: false,
        orcid_redirect_uri: None,
        orcid_env: None,
        ..full.clone()
    };
    let no_smtp = |cfg| AppConfig {
        smtp_host: None,
        smtp_port: None,
        smtp_from: None,
        smtp_password: None,
        smtp_secret_configured: false,
        ..cfg
    };
    let no_tls = AppConfig {
        smtp_tls_enabled: false,
        ..full.clone()
    };
    let no_secret = AppConfig {
        smtp_password: None,
        smtp_secret_configured: false,
        ..full.clone()
    };
    let dev = AppConfig {
        app_env: "development".into(),
        smtp_tls_enabled: false,
        ..no_secret.clone()
    };
    let maintenance = AppConfig {
        maintenance_mode: true,
        ..full.clone()
    };
    let ready = [true, true, true, true, false];
    let email_off = [false, false, true, true, false];
    for (name, cfg, expected) in [
        ("fully configured", full.clone(), ready),
        ("SMTP absent", no_smtp(full), email_off),
        (
            "AC59: both absent",
            no_smtp(no_orcid.clone()),
            [false, false, false, true, false],
        ),
        ("ORCID absent", no_orcid, [true, true, false, true, false]),
        ("production without TLS", no_tls, email_off),
        ("production without SMTP secret", no_secret, email_off),
        ("development without TLS or secret", dev, ready),
        (
            "maintenance",
            maintenance,
            [false, false, false, false, true],
        ),
    ] {
        check_capabilities(&db, cfg, name, expected).await;
    }
}

// The SQLx test pool, never an ambient DATABASE_URL, selects the child's database.
fn isolated(db: &PgPool, mut command: Command) -> Command {
    let options = db.connect_options();
    let name = options
        .get_database()
        .expect("SQLx must select a test database");
    let url = options.to_url_lossy();
    assert!(!name.is_empty());
    assert!(
        url.as_str()
            .parse::<sqlx::postgres::PgConnectOptions>()
            .is_ok_and(|child| child.get_database() == Some(name))
    );
    command
        .current_dir(std::env::temp_dir())
        .env_clear()
        .env("DATABASE_URL", url.as_str())
        .env("APP_ENV", "test")
        .env("APP_SECRET", MARKER);
    command
}

fn role_cli(db: &PgPool) -> Command {
    isolated(db, Command::new(env!("CARGO_BIN_EXE_set-admin-role")))
}

fn cleanup_cli(db: &PgPool) -> Command {
    isolated(
        db,
        Command::new(env!("CARGO_BIN_EXE_expire-pending-accounts")),
    )
}

// Bound the wait so a mistakenly introduced daemon cannot hang the test runner.
async fn invoke(mut cmd: Command, args: &[&str]) -> Output {
    cmd.args(args);
    let output = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::from(cmd)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .expect("one-shot CLI timed out")
    .expect("could not start CLI");
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        for private in [
            MARKER,
            "DATABASE_URL",
            "postgres://",
            "postgresql://",
            "password_hash",
            GRANT,
            REVOKE,
        ] {
            assert!(!text.contains(private), "CLI disclosed private data");
        }
    }
    output
}

fn success(output: Output) -> Value {
    assert!(output.status.success(), "CLI failed: {}", output.status);
    assert!(output.stderr.is_empty(), "unexpected diagnostic on success");
    serde_json::from_slice(&output.stdout).expect("expected one JSON result")
}

fn failure(output: Output, code: &str) -> String {
    assert!(output.status.code().is_some_and(|c| c != 0));
    assert!(output.stdout.is_empty());
    let body: Value = serde_json::from_slice(&output.stderr).expect("expected one JSON error");
    assert_eq!(body.as_object().unwrap().len(), 3);
    assert!(body["code"] == code && body["message"].as_str().is_some_and(|s| !s.is_empty()));
    body["request_id"].as_str().unwrap().to_owned()
}

fn role_args<'a>(target: &'a str, role: &'a str, key: &'a str) -> [&'a str; 10] {
    [
        "--target-account-id",
        target,
        "--operator-id",
        OPERATOR,
        "--role",
        role,
        "--reason",
        REASON,
        "--idempotency-key",
        key,
    ]
}

async fn invalid_role(db: &PgPool, args: &[&str]) {
    // Even configuration loading would fail. Validation must win before it or any DB write.
    let mut cmd = role_cli(db);
    cmd.env("APP_ENV", "production").env("APP_SECRET", "");
    cmd.args(["--request-id", "bad-args"]);
    assert!(failure(invoke(cmd, args).await, "INVALID_INPUT") == "bad-args");
}

#[sqlx::test(migrations = false)]
async fn cli_rejects_bad_arguments_before_connecting(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let id = "abcdef01-2345-4789-abcd-ef0123456789";
    let base = role_args(id, "admin", GRANT);
    for pos in (0..base.len()).step_by(2) {
        let mut args = base.to_vec();
        args.drain(pos..pos + 2);
        invalid_role(&db, &args).await;
    }
    for (pos, bad) in [
        (1, MARKER),
        (1, "ABCDEF01-2345-4789-ABCD-EF0123456789"),
        (1, "abcdef0123454789abcdef0123456789"),
        (3, " "),
        (5, "owner"),
        (7, ""),
        (9, "short"),
    ] {
        let mut args = base;
        args[pos] = bad;
        invalid_role(&db, &args).await;
    }
    for extras in [
        &["--unknown", MARKER][..],
        &["--role", "admin"],
        &["--once"],
    ] {
        let mut args = base.to_vec();
        args.extend_from_slice(extras);
        invalid_role(&db, &args).await;
    }
    invalid_role(&db, &base[..base.len() - 1]).await;
    let too_long = "r".repeat(65);
    for args in [
        &["--unknown"][..],
        &["--once", "--once"],
        &["--request-id"],
        &["--request-id", ""],
        &["--request-id", "a b"],
        &["--request-id", "\n"],
        &["--request-id", "中文"],
        &["--request-id", &too_long],
    ] {
        let rid = failure(invoke(cleanup_cli(&db), args).await, "INVALID_INPUT");
        assert_eq!(Uuid::parse_str(&rid).unwrap().get_version_num(), 4);
    }
}

#[sqlx::test(migrations = false)]
async fn configuration_and_connection_errors_do_not_print_inputs(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let mut cmd = role_cli(&db);
    cmd.env("APP_ENV", "production").env("APP_SECRET", "");
    let id = Uuid::new_v4().to_string();
    let args = role_args(&id, "admin", GRANT);
    failure(invoke(cmd, &args).await, "CONFIG_UNAVAILABLE");

    // Deliberately unparseable, not another database. Never use a real credential here.
    let mut cmd = cleanup_cli(&db);
    cmd.env("DATABASE_URL", format!("postgres://fixture:{MARKER}@["));
    let rid = "r".repeat(64);
    let output = invoke(cmd, &["--once", "--request-id", &rid]).await;
    assert!(failure(output, "DATABASE_UNAVAILABLE") == rid);

    let pasted = format!("token={MARKER}");
    let output = invoke(cleanup_cli(&db), &["--unknown", "--request-id", &pasted]).await;
    let safe_id = failure(output, "INVALID_INPUT");
    assert_eq!(Uuid::parse_str(&safe_id).unwrap().get_version_num(), 4);
}

async fn account(db: &PgPool, name: &str, status: &str, admin: bool, hours: i32) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO accounts (username,username_lower,display_name,email,email_normalized,
         password_hash,status,is_admin,created_at) VALUES ($1,lower($1),$1,$1 || '@example.test',
         lower($1) || '@example.test',$2,$3,$4,now()-make_interval(hours => $5)) RETURNING public_id",
    )
    .bind(name)
    .bind(MARKER)
    .bind(status)
    .bind(admin)
    .bind(hours)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn role_version(db: &PgPool, target: Uuid) -> (bool, i64) {
    sqlx::query_as("SELECT is_admin,version FROM accounts WHERE public_id=$1")
        .bind(target)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn role_audit(db: &PgPool, target: Uuid, rid: &str, result: &str, reason: &str) {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE operation_id='set_admin_role'
         AND target_public_id=$1 AND request_id=$2 AND result=$3 AND reason=$4
         AND actor_kind='operator' AND operator_id=$5 AND actor_account_id IS NULL",
    )
    .bind(target)
    .bind(rid)
    .bind(result)
    .bind(reason)
    .bind(OPERATOR)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(count, 1);
}

async fn change(db: &PgPool, id: &str, role: &str, key: &str, rid: &str) -> Value {
    let mut cmd = role_cli(db);
    cmd.args(["--request-id", rid]);
    success(invoke(cmd, &role_args(id, role, key)).await)
}

fn check_view(body: &Value, id: Uuid, role: &str, version: i64) {
    // AccountView itself denies unknown fields, including storage/internal-only columns.
    let view: AccountView = serde_json::from_value(body.clone()).expect("expected AccountView");
    assert_eq!(view.id.0, id);
    assert!(view.role == role && view.version == version);
    assert!(view.email == "M***@example.test");
}

#[sqlx::test(migrations = false)]
async fn role_cli_changes_role_and_replays_original_view_without_a_second_write(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    account(&db, "Spare", "active", true, 1).await;
    let id = account(&db, "Member", "active", false, 1).await;
    let target = id.to_string();
    let granted = change(&db, &target, "admin", GRANT, "grant").await;
    check_view(&granted, id, "admin", 2);
    assert_eq!(role_version(&db, id).await, (true, 2));
    role_audit(&db, id, "grant", "succeeded", REASON).await;

    let revoked = change(&db, &target, "researcher", REVOKE, "revoke").await;
    check_view(&revoked, id, "researcher", 3);
    assert_eq!(role_version(&db, id).await, (false, 3));
    role_audit(&db, id, "revoke", "succeeded", REASON).await;

    // Replay after an intervening revoke: old snapshot, not today's role or a fresh grant.
    let replay = change(&db, &target, "admin", GRANT, "replay").await;
    assert!(replay == granted);
    assert_eq!(role_version(&db, id).await, (false, 3));
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE operation_id='set_admin_role' AND target_public_id=$1",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(audits, 2);
}

#[sqlx::test(migrations = false)]
async fn role_cli_refuses_last_active_admin_and_audits_with_generated_id(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let id = account(&db, "LastAdmin", "active", true, 1).await;
    account(&db, "DisabledAdmin", "disabled", true, 1).await;
    let target = id.to_string();
    let args = role_args(&target, "researcher", REVOKE);
    let rid = failure(invoke(role_cli(&db), &args).await, "FORBIDDEN");
    assert_eq!(Uuid::parse_str(&rid).unwrap().get_version_num(), 4);
    assert_eq!(role_version(&db, id).await, (true, 1));
    role_audit(&db, id, &rid, "failed", "last_admin_forbidden").await;
}

#[sqlx::test(migrations = false)]
async fn cleanup_cli_runs_one_pass_per_external_invocation(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let expired = account(&db, "Expired", "pending", false, 24).await;
    let young = account(&db, "Young", "pending", false, 23).await;
    let linked = account(&db, "Linked", "pending", false, 25).await;
    sqlx::query(
        "INSERT INTO notifications(recipient_account_id,event_id,template_code,summary)
         SELECT id,gen_random_uuid(),'fixture','test' FROM accounts WHERE public_id=$1",
    )
    .bind(linked)
    .execute(&db)
    .await
    .unwrap();

    let report = success(invoke(cleanup_cli(&db), &["--request-id", "first-pass"]).await);
    assert!(report == json!({"scanned": 2, "deleted": 1, "skipped_associated": 1}));
    let remaining: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM accounts ORDER BY id")
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(!remaining.contains(&expired));
    assert_eq!(remaining, [young, linked]);

    // Simulate the next due account. Only the next external invocation performs another pass.
    sqlx::query("UPDATE accounts SET created_at=now()-interval '24 hours' WHERE public_id=$1")
        .bind(young)
        .execute(&db)
        .await
        .unwrap();
    let report = success(invoke(cleanup_cli(&db), &["--once", "--request-id", "next-pass"]).await);
    assert!(report == json!({"scanned": 2, "deleted": 1, "skipped_associated": 1}));
    let remaining: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM accounts")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(remaining, [linked]);
    let passes: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT request_id) FROM audit_logs WHERE operation_id='expire_pending_accounts'
         AND target_public_id=$1 AND reason='business_association' AND request_id IN ('first-pass','next-pass')",
    )
    .bind(linked)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(passes, 2);
}
