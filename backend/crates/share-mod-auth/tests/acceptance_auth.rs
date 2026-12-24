//! R10 / 5.1–5.4: acceptance scenarios at the auth Router, PostgreSQL and CLI boundaries.
//! M1 only (not exercised here): AC59 `start_orcid` (05-claims-portal); AC02 `edit_portal`
//! and public portal reads (05-claims-portal / 09-web-public); AC36 isolated restore,
//! revocation-audit replay and frozen portal edits (08-audit-ops / 05-claims-portal).
//! SQL fixtures describe preconditions, not successful operations in those other modules.
#[path = "support/binding.rs"]
mod binding;
#[allow(dead_code)] // The shared TCP peer also supports rejection and disconnection tests.
#[path = "support/smtp.rs"]
mod smtp;

use argon2::{Argon2, PasswordHasher, password_hash::SaltString};
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::{HeaderMap, Method, Request, header, request::Builder},
    middleware::from_fn,
};
use serde_json::{Value, json};
use share_core::{
    AppState, HEADER_CSRF_TOKEN, HEADER_IDEMPOTENCY_KEY, HEADER_REQUEST_ID,
    request_id_and_no_store_middleware, tx_handoffs::TxServices,
};
use share_storage::{AppConfig, ensure_initial_schema};
use sqlx::{ConnectOptions, PgPool};
use std::{net::SocketAddr, process::Output, sync::LazyLock, time::Duration};
use tower::ServiceExt;
use uuid::Uuid;

const MEMBER: &str = "Author_01";
const ADMIN: &str = "Manager_01";
const SESSION: &str = "/auth/session";
const OPERATOR: &str = "acceptance-operator";

fn app(db: &PgPool, cfg: AppConfig) -> Router {
    Router::new()
        .nest("/api/v1", share_mod_auth::router())
        .layer(from_fn(request_id_and_no_store_middleware))
        .with_state(AppState::with_tx_services(
            db.clone(),
            cfg,
            TxServices::unimplemented(),
        ))
}

fn request(method: Method, path: &str) -> Builder {
    Request::builder()
        .method(method)
        .uri(format!("/api/v1{path}"))
        .header(HEADER_REQUEST_ID, Uuid::new_v4().to_string())
        .extension(ConnectInfo(SocketAddr::from(([192, 0, 2, 15], 4321))))
}

fn with_json(req: Builder, value: &Value) -> Request<Body> {
    req.header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(value.to_string()))
        .unwrap()
}

fn post(path: &str, value: &Value) -> Request<Body> {
    with_json(request(Method::POST, path), value)
}

// No Debug on replies or sessions; a failing assertion must not dump headers or JSON.
struct Reply {
    status: u16,
    headers: HeaderMap,
    body: Value,
}

impl Reply {
    fn expect(self, status: u16) -> Self {
        assert_eq!(self.status, status);
        self
    }

    fn denied(self, status: u16, code: &str) {
        let reply = self.expect(status);
        assert!(reply.body["code"] == code, "expected {code}");
    }
}

async fn send(app: &Router, req: Request<Body>) -> Reply {
    let (parts, stream) = app.clone().oneshot(req).await.unwrap().into_parts();
    let bytes = to_bytes(stream, 64 * 1024).await.unwrap();
    Reply {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body: serde_json::from_slice(&bytes).expect("expected JSON"),
    }
}

fn id(value: &Value) -> Uuid {
    value
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("expected UUID")
}

fn registration(password: &str) -> Value {
    json!({"username": MEMBER, "display_name": "Author", "email": smtp::TO, "password": password})
}

async fn register(app: &Router, input: &Value) -> Uuid {
    let pending = send(app, post("/auth/register", input)).await.expect(201);
    assert!(pending.body["status"] == "pending");
    id(&pending.body["id"])
}

fn activate(token: &str) -> Request<Body> {
    post("/auth/activate", &json!({"activation_token": token}))
}

fn credentials(name: &str, password: &str) -> Request<Body> {
    post(
        "/auth/login",
        &json!({"username": name, "password": password}),
    )
}

struct Session {
    cookie: String,
    csrf: String,
    id: Uuid,
}

impl Session {
    async fn login(app: &Router, name: &str, password: &str) -> Self {
        let r = send(app, credentials(name, password)).await.expect(200);
        let cookie = r.headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        assert!(
            cookie
                .strip_prefix("share_session=")
                .is_some_and(|s| !s.is_empty())
        );
        let csrf = r.headers[HEADER_CSRF_TOKEN].to_str().unwrap();
        assert!(!csrf.is_empty() && r.body["csrf_token"].as_str() == Some(csrf));
        Self {
            cookie: cookie.into(),
            csrf: csrf.into(),
            id: id(&r.body["session_id"]),
        }
    }

    fn get(&self, path: &str) -> Request<Body> {
        request(Method::GET, path)
            .header(header::COOKIE, self.cookie.as_str())
            .body(Body::empty())
            .unwrap()
    }

    fn write(&self, path: &str) -> Builder {
        request(Method::POST, path)
            .header(header::COOKIE, self.cookie.as_str())
            .header(HEADER_CSRF_TOKEN, self.csrf.as_str())
    }

    fn status_change(&self, target: Uuid, version: i64, status: &str) -> Request<Body> {
        let req = self
            .write(&format!("/admin/accounts/{target}/status"))
            .header(HEADER_IDEMPOTENCY_KEY, Uuid::new_v4().to_string());
        with_json(
            req,
            &json!({"status": status, "expected_version": version, "reason": "reviewed access"}),
        )
    }

    async fn view(&self, app: &Router) -> Value {
        let view = send(app, self.get(SESSION)).await.expect(200).body;
        assert_eq!(id(&view["session_id"]), self.id);
        view
    }

    async fn rejected(&self, app: &Router) {
        send(app, self.get(SESSION))
            .await
            .denied(401, "UNAUTHENTICATED");
    }
}

// Only seeded accounts use this ephemeral password; HTTP registration hashes its own input.
static FIXTURE: LazyLock<(String, String)> = LazyLock::new(|| {
    let password = Uuid::new_v4().to_string();
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).unwrap();
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .unwrap()
        .to_string();
    (password, hash)
});

async fn seed(db: &PgPool, name: &str, email: &str, admin: bool) -> (i64, Uuid) {
    sqlx::query_as(
        "INSERT INTO accounts(username, username_lower, display_name, email, email_normalized,
                              password_hash, status, is_admin)
         VALUES ($1::text,lower($1),$1,$2::text,lower($2),$3,'active',$4) RETURNING id, public_id",
    )
    .bind(name)
    .bind(email)
    .bind(&FIXTURE.1)
    .bind(admin)
    .fetch_one(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn ac01_register_activate_login_logout_end_to_end(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let (cfg, mail) = smtp::peer(&db, smtp::Reply::Accept, "activate").await;
    let app = app(&db, cfg);
    let password = Uuid::new_v4().to_string();
    let account = register(&app, &registration(&password)).await;
    send(&app, credentials(MEMBER, &password))
        .await
        .denied(403, "FORBIDDEN");
    let token = mail.await.expect("activation mail not received").token;
    let active = send(&app, activate(&token)).await.expect(200);
    assert!(active.body["status"] == "active" && id(&active.body["id"]) == account);

    let browser = Session::login(&app, MEMBER, &password).await;
    let view = browser.view(&app).await;
    assert!(view["account"]["role"] == "researcher" && id(&view["account"]["id"]) == account);
    send(&app, browser.get("/admin/accounts"))
        .await
        .denied(403, "FORBIDDEN");
    let logout = browser.write("/auth/logout").body(Body::empty()).unwrap();
    send(&app, logout).await.expect(200);
    browser.rejected(&app).await;
}

// M1: start_orcid returning 503 belongs to 05-claims-portal, not this Router.
#[sqlx::test(migrations = false)]
async fn ac59_unconfigured_smtp_and_orcid_capabilities_and_register(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    // The base test config has no ORCID settings, SMTP secret or maintenance mode.
    let cfg = AppConfig {
        smtp_host: None,
        smtp_port: None,
        smtp_from: None,
        ..smtp::config(1)
    };
    let app = app(&db, cfg);
    let get = request(Method::GET, "/capabilities")
        .body(Body::empty())
        .unwrap();
    let snapshot = send(&app, get).await.expect(200);
    let expected = json!({
        "registration": false, "claim_email": false, "claim_orcid": false,
        "claim_manual": true, "maintenance": false
    });
    assert!(snapshot.body == expected);
    send(
        &app,
        post("/auth/register", &registration(&Uuid::new_v4().to_string())),
    )
    .await
    .denied(503, "CHANNEL_UNAVAILABLE");
    let (accounts, tokens, _) = smtp::counts(&db).await;
    assert_eq!((accounts, tokens), (0, 0));
}

// M1: edit_portal and public reads belong to 05-claims-portal / 09-web-public.
#[sqlx::test(migrations = false)]
async fn ac02_disable_revokes_session_keeps_binding_and_restore_requires_relogin(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let app = app(&db, smtp::config(1));
    let (reviewer, _) = seed(&db, ADMIN, "admin@example.test", true).await;
    let (owner, target) = seed(&db, MEMBER, smtp::TO, false).await;
    let admin = Session::login(&app, ADMIN, &FIXTURE.0).await;
    let old = Session::login(&app, MEMBER, &FIXTURE.0).await;
    let (binding, scholar) = binding::seed_binding(&db, owner, reviewer).await;
    let expected =
        json!([{"id": binding, "scholar_id": scholar, "scholar_name":"Scholar","version": 3}]);
    assert!(old.view(&app).await["active_bindings"] == expected);

    let disabled = send(&app, admin.status_change(target, 1, "disabled"))
        .await
        .expect(200);
    assert!(disabled.body["status"] == "disabled");
    old.rejected(&app).await;
    let still_active: bool = sqlx::query_scalar(
        "SELECT status='active' FROM ownership_bindings WHERE public_id=$1 AND account_id=$2",
    )
    .bind(binding)
    .bind(owner)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(still_active);
    let version = disabled.body["version"].as_i64().unwrap();
    let restored = send(&app, admin.status_change(target, version, "active"))
        .await
        .expect(200);
    assert!(restored.body["status"] == "active");
    old.rejected(&app).await;
    let fresh = Session::login(&app, MEMBER, &FIXTURE.0).await;
    assert_ne!(old.id, fresh.id);
    assert!(fresh.view(&app).await["active_bindings"] == expected);
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ownership_bindings WHERE account_id=$1")
            .bind(owner)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(total, 1);
}

// Pass only the SQLx-created database to the real binary, never an ambient DATABASE_URL.
// Capture both streams: even on failure do not print the command, its env or its output.
async fn cli(db: &PgPool, binary: &str, args: &[&str]) -> Output {
    let options = db.connect_options();
    let database = options.get_database().expect("SQLx test database required");
    let url = options.to_url_lossy();
    assert!(!database.is_empty());
    assert!(
        url.as_str()
            .parse::<sqlx::postgres::PgConnectOptions>()
            .is_ok_and(|child| child.get_database() == Some(database))
    );
    let mut cmd = tokio::process::Command::new(binary);
    cmd.current_dir(std::env::temp_dir())
        .env_clear()
        .env("DATABASE_URL", url.as_str())
        .env("APP_ENV", "test")
        .env("APP_SECRET", Uuid::new_v4().to_string())
        .args(args)
        .kill_on_drop(true);
    tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .expect("one-shot CLI timed out")
        .expect("could not start one-shot CLI")
}

fn cli_success(output: &Output) -> Value {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "expected CLI success"
    );
    serde_json::from_slice(&output.stdout).expect("expected CLI receipt")
}

fn cli_forbidden(output: &Output) {
    assert!(output.status.code().is_some_and(|code| code != 0));
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&output.stderr).expect("expected CLI denial");
    assert!(error["code"] == "FORBIDDEN");
}

async fn demote(db: &PgPool, target: Uuid, rid: &str) -> Output {
    let target = target.to_string();
    let key = Uuid::new_v4().to_string();
    let args = [
        "--target-account-id",
        &target,
        "--operator-id",
        OPERATOR,
        "--role",
        "researcher",
        "--reason",
        "reviewed access",
        "--idempotency-key",
        &key,
        "--request-id",
        rid,
    ];
    cli(db, env!("CARGO_BIN_EXE_set-admin-role"), &args).await
}

async fn active_admins(db: &PgPool) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT public_id FROM accounts WHERE is_admin AND status='active'")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn ac04_last_active_admin_protected_across_http_and_cli(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let app = app(&db, smtp::config(1));
    let (actor, a) = seed(&db, ADMIN, "admin@example.test", true).await;
    let admin = Session::login(&app, ADMIN, &FIXTURE.0).await;
    let req = admin.status_change(a, 1, "disabled");
    let http_id = req.headers()[HEADER_REQUEST_ID]
        .to_str()
        .unwrap()
        .to_owned();
    send(&app, req).await.denied(403, "FORBIDDEN");
    assert_eq!(active_admins(&db).await, [a]);
    cli_forbidden(&demote(&db, a, "ac04-sole-cli").await);
    assert_eq!(active_admins(&db).await, [a]);
    let denials: (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE operation_id='set_account_status' AND request_id=$1
                     AND actor_kind='account' AND actor_account_id=$2),
                count(*) FILTER (WHERE operation_id='set_admin_role' AND request_id='ac04-sole-cli'
                     AND actor_kind='operator' AND operator_id=$3 AND reason='last_admin_forbidden')
         FROM audit_logs WHERE target_kind='account' AND target_public_id=$4 AND result='failed'",
    )
    .bind(http_id)
    .bind(actor)
    .bind(OPERATOR)
    .bind(a)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(denials, (1, 1));

    // A disables B over HTTP while the operator demotes A over CLI. Both are legal alone.
    // Hold account writes (not reads), and release only after BOTH clients are actually
    // blocked in this test DB. Merely joining futures could serialize them during CLI startup.
    let (_, b) = seed(&db, "PeerAdmin", "peer@example.test", true).await;
    let mut gate = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE accounts IN SHARE MODE")
        .execute(&mut *gate)
        .await
        .unwrap();
    let release =
        async move {
            tokio::time::timeout(Duration::from_secs(20), async {
                loop {
                    let blocked: i64 = sqlx::query_scalar(
                    "SELECT count(DISTINCT w.pid) FROM pg_locks w JOIN pg_locks l ON l.pid=w.pid
                     WHERE NOT w.granted AND l.database=
                           (SELECT oid FROM pg_database WHERE datname=current_database())",
                ).fetch_one(&mut *gate).await.unwrap();
                    if blocked >= 2 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("both admin writes must overlap");
            gate.commit().await.unwrap();
        };
    let (http, cli, ()) = tokio::join!(
        send(&app, admin.status_change(b, 1, "disabled")),
        demote(&db, a, "ac04-race-cli"),
        release,
    );
    let survivor = if cli.status.success() {
        assert!(cli_success(&cli)["role"] == "researcher");
        http.denied(403, "FORBIDDEN");
        b
    } else {
        cli_forbidden(&cli);
        assert!(http.expect(200).body["status"] == "disabled");
        a
    };
    assert_eq!(active_admins(&db).await, [survivor]);
}

#[sqlx::test(migrations = false)]
async fn ac03_password_reset_replay_rejected_and_old_sessions_revoked(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    seed(&db, MEMBER, smtp::TO, false).await;
    // Establish two live browsers before starting the single-message SMTP peer's deadline.
    let browsers = app(&db, smtp::config(1));
    let first = Session::login(&browsers, MEMBER, &FIXTURE.0).await;
    let second = Session::login(&browsers, MEMBER, &FIXTURE.0).await;
    assert_ne!(first.id, second.id);
    let (cfg, mail) = smtp::peer(&db, smtp::Reply::Accept, "reset-password").await;
    let app = app(&db, cfg);
    first.view(&app).await;
    second.view(&app).await;
    let reset = post("/auth/password/reset-request", &json!({"email": smtp::TO}));
    send(&app, reset).await.expect(200);
    let token = mail.await.expect("reset mail not received").token;
    let new_password = Uuid::new_v4().to_string();
    let input = json!({"reset_token": token.as_str(), "new_password": new_password});
    let confirm = || post("/auth/password/reset-confirm", &input);
    send(&app, confirm()).await.expect(200);
    send(&app, confirm()).await.denied(409, "TOKEN_USED");
    first.rejected(&app).await;
    second.rejected(&app).await;
    send(&app, credentials(MEMBER, &FIXTURE.0))
        .await
        .denied(401, "UNAUTHENTICATED");
    Session::login(&app, MEMBER, &new_password)
        .await
        .view(&app)
        .await;
}

#[sqlx::test(migrations = false)]
async fn ac47_expire_pending_releases_uniqueness_and_invalidates_old_token(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let input = registration(&Uuid::new_v4().to_string());
    let (cfg, mail) = smtp::peer(&db, smtp::Reply::Accept, "activate").await;
    let first = app(&db, cfg);
    let old = register(&first, &input).await;
    let old_token = mail
        .await
        .expect("original activation mail not received")
        .token;
    // Age only the reservation. The freshly mailed token would not expire on its own yet.
    let aged = sqlx::query(
        "UPDATE accounts SET created_at=now()-interval '25 hours' WHERE public_id=$1 AND status='pending'",
    ).bind(old).execute(&db).await.unwrap();
    assert_eq!(aged.rows_affected(), 1);
    let cleanup = cli(
        &db,
        env!("CARGO_BIN_EXE_expire-pending-accounts"),
        &["--once", "--request-id", "ac47-cleanup"],
    )
    .await;
    assert!(cli_success(&cleanup) == json!({"scanned": 1, "deleted": 1, "skipped_associated": 0}));
    send(&first, activate(&old_token))
        .await
        .denied(422, "INVALID_TOKEN");

    // Check every free-text/identity field by whitelist; never dump an audit row on failure.
    let (rows, minimal): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE target_kind='account' AND target_public_id=$1
                 AND actor_kind='system' AND actor_account_id IS NULL AND operator_id IS NULL
                 AND result='succeeded' AND reason IS NULL AND details='{}'::jsonb
                 AND before_version IS NULL AND after_version IS NULL)
         FROM audit_logs WHERE operation_id='expire_pending_accounts' AND request_id='ac47-cleanup'",
    ).bind(old).fetch_one(&db).await.unwrap();
    assert_eq!((rows, minimal), (1, 1));
    let (cfg, mail) = smtp::peer(&db, smtp::Reply::Accept, "activate").await;
    let next = app(&db, cfg);
    let replacement = register(&next, &input).await;
    assert_ne!(replacement, old);
    let new_token = mail
        .await
        .expect("replacement activation mail not received")
        .token;
    send(&next, activate(&old_token))
        .await
        .denied(422, "INVALID_TOKEN");
    let active = send(&next, activate(&new_token)).await.expect(200);
    assert!(active.body["status"] == "active" && id(&active.body["id"]) == replacement);
}

// M1: these SQL changes represent already-revoked state. Isolated restore, independent
// revocation-audit replay and frozen portal edits belong to 08-audit-ops / 05-claims-portal.
#[sqlx::test(migrations = false)]
async fn ac36_revoked_session_and_binding_rejected_by_get_session(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let app = app(&db, smtp::config(1));
    let (reviewer, _) = seed(&db, ADMIN, "admin@example.test", true).await;
    let (owner, _) = seed(&db, MEMBER, smtp::TO, false).await;
    let (binding, scholar) = binding::seed_binding(&db, owner, reviewer).await;
    let browser = Session::login(&app, MEMBER, &FIXTURE.0).await;
    let before = browser.view(&app).await;
    assert!(
        before["active_bindings"]
            == json!([{"id": binding, "scholar_id": scholar, "scholar_name":"Scholar","version": 3}])
    );
    let change = sqlx::query(
        "UPDATE ownership_bindings SET status='revoked', revoked_at=now(), revoke_reason='released',
                version=version+1 WHERE public_id=$1 AND status='active'",
    ).bind(binding).execute(&db).await.unwrap();
    assert_eq!(change.rows_affected(), 1);
    assert!(browser.view(&app).await["active_bindings"] == json!([]));

    let other = Session::login(&app, MEMBER, &FIXTURE.0).await;
    let revoke = sqlx::query(
        "UPDATE sessions SET revoked_at=now(), revoke_reason='released'
         WHERE public_id=$1 AND revoked_at IS NULL",
    )
    .bind(browser.id)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(revoke.rows_affected(), 1);
    browser.rejected(&app).await;
    other.view(&app).await;
    // Keep this session unrevoked: rejecting it must depend on the disabled account alone.
    let disable =
        sqlx::query("UPDATE accounts SET status='disabled' WHERE id=$1 AND status='active'")
            .bind(owner)
            .execute(&db)
            .await
            .unwrap();
    assert_eq!(disable.rows_affected(), 1);
    let unrevoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NULL FROM sessions WHERE public_id=$1")
            .bind(other.id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(unrevoked);
    other.rejected(&app).await;
}
