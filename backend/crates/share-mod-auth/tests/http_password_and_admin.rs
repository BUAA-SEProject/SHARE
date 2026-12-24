//! R8 HTTP contracts. Sessions come from real logins; only SMTP is replaced by a local TCP peer.
#[allow(dead_code)]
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
use share_mod_auth::router;
use share_storage::{AppConfig, ensure_initial_schema};
use sqlx::PgPool;
use std::{net::SocketAddr, sync::LazyLock};
use tower::ServiceExt;
use uuid::Uuid;

const RESET: &str = "/auth/password/reset-request";
const CONFIRM: &str = "/auth/password/reset-confirm";
const CHANGE: &str = "/auth/password/change";
const LIST: &str = "/admin/accounts";
const KEY: &str = "r8-idempotency-key-0001";
const SESSION: &str = "/auth/session";
const AUTHOR: &str = "GroupMember";
const ADMIN: &str = "GroupAdmin";
const ADMIN_EMAIL: &str = "Manager@example.test";

// Ephemeral fixture, shared only to avoid one Argon2 hash per seeded list row.
static FIXTURE: LazyLock<(String, String)> = LazyLock::new(|| {
    let password = Uuid::new_v4().to_string();
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).unwrap();
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .unwrap()
        .to_string();
    (password, hash)
});

async fn seed(db: &PgPool, name: &str, email: &str, status: &str, admin: bool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO accounts(username, username_lower, display_name, email, email_normalized,
                              status, is_admin, password_hash)
         VALUES ($1::text, lower($1), $1, $2::text, lower($2), $3, $4, $5) RETURNING public_id",
    )
    .bind(name)
    .bind(email)
    .bind(status)
    .bind(admin)
    .bind(&FIXTURE.1)
    .fetch_one(db)
    .await
    .expect("could not seed account")
}

fn app(db: &PgPool, cfg: AppConfig) -> Router {
    Router::new()
        .nest("/api/v1", router())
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

fn post(path: &str) -> Builder {
    request(Method::POST, path).header(header::CONTENT_TYPE, "application/json")
}

fn body(builder: Builder, value: &Value) -> Request<Body> {
    builder.body(Body::from(value.to_string())).unwrap()
}

struct Reply {
    headers: HeaderMap,
    body: Value,
}

async fn call(app: &Router, req: Request<Body>, status: u16) -> Reply {
    let id = req.headers()[HEADER_REQUEST_ID].clone();
    let (parts, stream) = app.clone().oneshot(req).await.unwrap().into_parts();
    assert_eq!(parts.status.as_u16(), status);
    assert_eq!(parts.headers[HEADER_REQUEST_ID], id);
    assert_eq!(parts.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(parts.headers[header::CONTENT_TYPE], "application/json");
    let bytes = to_bytes(stream, 64 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    if status >= 400 {
        assert!(body["request_id"].as_str() == Some(id.to_str().unwrap()));
        assert!(!parts.headers.contains_key(header::SET_COOKIE));
    }
    Reply {
        headers: parts.headers,
        body,
    }
}

fn fields(body: &Value, names: &[&str]) {
    let obj = body.as_object().expect("expected response object");
    assert_eq!(obj.len(), names.len());
    assert!(names.iter().all(|k| obj.contains_key(*k)));
}

fn ack(reply: &Reply) {
    fields(&reply.body, &["request_id", "message"]);
    assert!(reply.body["message"].is_string());
    assert!(reply.body["request_id"].as_str() == reply.headers[HEADER_REQUEST_ID].to_str().ok());
}

async fn denied(app: &Router, req: Request<Body>, status: u16, code: &str) -> Value {
    let reply = call(app, req, status).await;
    assert!(reply.body["code"] == code, "expected {code}");
    reply.body
}

struct Session {
    cookie: String,
    csrf: String,
}

impl Session {
    async fn login(app: &Router, name: &str, password: &str) -> Self {
        let req = body(
            post("/auth/login"),
            &json!({"username":name, "password":password}),
        );
        let reply = call(app, req, 200).await;
        let cookie = reply.headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        assert!(cookie.starts_with("share_session="));
        Self {
            cookie: cookie.to_owned(),
            csrf: reply.headers[HEADER_CSRF_TOKEN]
                .to_str()
                .unwrap()
                .to_owned(),
        }
    }

    fn get(&self, path: &str) -> Request<Body> {
        request(Method::GET, path)
            .header(header::COOKIE, self.cookie.as_str())
            .body(Body::empty())
            .unwrap()
    }

    fn write(&self, path: &str) -> Builder {
        post(path)
            .header(header::COOKIE, self.cookie.as_str())
            .header(HEADER_CSRF_TOKEN, self.csrf.as_str())
            .header(HEADER_IDEMPOTENCY_KEY, KEY)
    }
}

// Exercise each gate with otherwise valid inputs, including a valid key when testing CSRF.
async fn write_guards(app: &Router, actor: &Session, path: &str, data: &Value) {
    denied(app, body(post(path), data), 401, "UNAUTHENTICATED").await;
    for (csrf, key, status, code) in [
        (None, Some(KEY), 403, "FORBIDDEN"),
        (Some("wrong-csrf"), Some(KEY), 403, "FORBIDDEN"),
        (
            Some(actor.csrf.as_str()),
            None,
            422,
            "MISSING_IDEMPOTENCY_KEY",
        ),
        (
            Some(actor.csrf.as_str()),
            Some("short"),
            422,
            "INVALID_IDEMPOTENCY_KEY",
        ),
    ] {
        let mut req = post(path).header(header::COOKIE, actor.cookie.as_str());
        if let Some(csrf) = csrf {
            req = req.header(HEADER_CSRF_TOKEN, csrf);
        }
        if let Some(key) = key {
            req = req.header(HEADER_IDEMPOTENCY_KEY, key);
        }
        denied(app, body(req, data), status, code).await;
    }
}

async fn strict_json(app: &Router, build: impl Fn() -> Builder, valid: &Value) {
    let malformed = build().body(Body::from("{\"incomplete\":")).unwrap();
    denied(app, malformed, 400, "INVALID_JSON").await;
    let mut extra = valid.clone();
    extra["unexpected_field"] = json!(true);
    denied(app, body(build(), &extra), 422, "INVALID_INPUT").await;
}

#[sqlx::test(migrations = false)]
async fn public_reset_via_mail_is_single_use_and_revokes_the_old_session(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    seed(&db, AUTHOR, smtp::TO, "active", false).await;
    let (cfg, mail) = smtp::peer(&db, smtp::Reply::Accept, "reset-password").await;
    let app = app(&db, cfg);
    let old = Session::login(&app, AUTHOR, &FIXTURE.0).await;
    let email = json!({"email":smtp::TO});
    strict_json(&app, || post(RESET), &email).await;
    ack(&call(&app, body(post(RESET), &email), 200).await);
    let token = mail.await.expect("local SMTP receipt").token;
    let new = Uuid::new_v4().to_string();
    let reset = json!({"reset_token":token.as_str(), "new_password":new});
    strict_json(&app, || post(CONFIRM), &reset).await;
    ack(&call(&app, body(post(CONFIRM), &reset), 200).await);
    denied(&app, body(post(CONFIRM), &reset), 409, "TOKEN_USED").await;
    denied(&app, old.get(SESSION), 401, "UNAUTHENTICATED").await;
    Session::login(&app, AUTHOR, &new).await;
}

#[sqlx::test(migrations = false)]
async fn password_change_checks_live_authority_before_replay(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    seed(&db, AUTHOR, smtp::TO, "active", false).await;
    let app = app(&db, smtp::config(1));
    let first = Session::login(&app, AUTHOR, &FIXTURE.0).await;
    let second = Session::login(&app, AUTHOR, &FIXTURE.0).await;
    let new = Uuid::new_v4().to_string();
    let data = json!({"old_password":FIXTURE.0, "new_password":new});
    write_guards(&app, &first, CHANGE, &data).await;
    strict_json(&app, || first.write(CHANGE), &data).await;
    let changed = call(&app, body(first.write(CHANGE), &data), 200).await;
    ack(&changed);
    let mut cookie = changed.headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split("; ");
    assert!(cookie.next() == Some("share_session="));
    let attrs: Vec<_> = cookie.collect();
    for attr in ["Max-Age=0", "Path=/", "Secure", "HttpOnly", "SameSite=Lax"] {
        assert!(attrs.contains(&attr));
    }
    for session in [&first, &second] {
        denied(&app, session.get(SESSION), 401, "UNAUTHENTICATED").await;
        denied(
            &app,
            body(session.write(CHANGE), &data),
            401,
            "UNAUTHENTICATED",
        )
        .await;
    }
    let fresh = Session::login(&app, AUTHOR, &new).await;
    let replay = call(&app, body(fresh.write(CHANGE), &data), 200).await;
    // Cached acknowledgement is original; the middleware still traces this HTTP attempt separately.
    assert!(replay.body == changed.body);
    assert_ne!(
        replay.headers[HEADER_REQUEST_ID],
        changed.headers[HEADER_REQUEST_ID]
    );
    let changed_payload = json!({"old_password":new, "new_password":Uuid::new_v4().to_string()});
    let conflict = body(fresh.write(CHANGE), &changed_payload);
    denied(&app, conflict, 409, "IDEMPOTENCY_KEY_REUSED").await;
    // Replaying must not revoke the newly established session.
    call(&app, fresh.get(SESSION), 200).await;
}

// Exact field sets catch credential leaks as well as accidental use of the unmasked self view.
fn account_view(
    view: &Value,
    id: Uuid,
    name: &str,
    email: &str,
    role: &str,
    status: &str,
    version: i64,
) {
    fields(
        view,
        &[
            "id",
            "username",
            "display_name",
            "email",
            "role",
            "status",
            "version",
            "created_at",
        ],
    );
    assert!(view["id"] == id.to_string());
    assert!(view["username"] == name && view["display_name"] == name);
    assert!(view["role"] == role && view["status"] == status);
    assert!(view["email"] == email && view["version"] == version);
    assert!(chrono::DateTime::parse_from_rfc3339(view["created_at"].as_str().unwrap()).is_ok());
}

#[sqlx::test(migrations = false)]
async fn list_requires_admin_and_pages_only_matching_public_views(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let manager = seed(&db, ADMIN, ADMIN_EMAIL, "active", true).await;
    let author = seed(&db, AUTHOR, smtp::TO, "active", false).await;
    seed(&db, "GroupInactive", "off@example.test", "disabled", false).await;
    seed(&db, "Unrelated", "else@example.test", "active", false).await;
    let app = app(&db, smtp::config(1));
    let admin = Session::login(&app, ADMIN, &FIXTURE.0).await;
    let member = Session::login(&app, AUTHOR, &FIXTURE.0).await;
    let anon = request(Method::GET, LIST).body(Body::empty()).unwrap();
    denied(&app, anon, 401, "UNAUTHENTICATED").await;
    denied(&app, member.get(LIST), 403, "FORBIDDEN").await;
    for (query, status, code) in [
        ("cursor=broken", 400, "INVALID_CURSOR"),
        ("page_size=0", 422, "INVALID_INPUT"),
        ("status=unknown", 422, "INVALID_INPUT"),
    ] {
        denied(&app, admin.get(&format!("{LIST}?{query}")), status, code).await;
    }
    let path = format!("{LIST}?q=group&status=active&page_size=1");
    let first = call(&app, admin.get(&path), 200).await.body;
    let cursor = first["next_cursor"].as_str().expect("expected second page");
    let next = call(&app, admin.get(&format!("{path}&cursor={cursor}")), 200)
        .await
        .body;
    assert!(next["next_cursor"].is_null());
    assert!(first["items"][0]["id"] != next["items"][0]["id"]);
    for page in [&first, &next] {
        fields(page, &["items", "next_cursor", "page_size", "total"]);
        assert!(page["total"] == 2 && page["page_size"] == 1);
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        let mut account = page["items"][0].clone();
        assert_eq!(
            account.as_object_mut().unwrap().remove("active_bindings"),
            Some(json!([]))
        );
        let row = &account;
        if row["username"] == ADMIN {
            account_view(row, manager, ADMIN, ADMIN_EMAIL, "admin", "active", 1);
        } else {
            account_view(
                row,
                author,
                AUTHOR,
                "A***@example.test",
                "researcher",
                "active",
                1,
            );
        }
    }
}

#[sqlx::test(migrations = false)]
async fn status_requires_admin_version_and_key_and_replays_the_masked_view(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let manager = seed(&db, ADMIN, ADMIN_EMAIL, "active", true).await;
    let author = seed(&db, AUTHOR, smtp::TO, "active", false).await;
    let app = app(&db, smtp::config(1));
    let admin = Session::login(&app, ADMIN, &FIXTURE.0).await;
    let member = Session::login(&app, AUTHOR, &FIXTURE.0).await;
    let path = format!("{LIST}/{author}/status");
    let disable = json!({"expected_version":1, "status":"disabled", "reason":"reviewed"});
    write_guards(&app, &admin, &path, &disable).await;
    denied(&app, body(member.write(&path), &disable), 403, "FORBIDDEN").await;
    strict_json(&app, || admin.write(&path), &disable).await;
    for invalid in [
        "AAAAAAAA-0000-4000-8000-111111111111",
        "invalid-account-private-marker",
    ] {
        let req = body(admin.write(&format!("{LIST}/{invalid}/status")), &disable);
        let err = denied(&app, req, 422, "INVALID_INPUT").await;
        assert!(!err.to_string().contains(invalid));
    }
    let self_path = format!("{LIST}/{manager}/status");
    // With one active admin, disabling the last admin necessarily targets oneself.
    denied(
        &app,
        body(admin.write(&self_path), &disable),
        403,
        "FORBIDDEN",
    )
    .await;
    seed(&db, "PeerAdmin", "peer@example.test", "active", true).await;
    denied(
        &app,
        body(admin.write(&self_path), &disable),
        403,
        "FORBIDDEN",
    )
    .await;
    let mut stale = disable.clone();
    stale["expected_version"] = json!(2);
    denied(
        &app,
        body(admin.write(&path), &stale),
        409,
        "VERSION_CONFLICT",
    )
    .await;
    call(&app, member.get(SESSION), 200).await;
    let changed = call(&app, body(admin.write(&path), &disable), 200)
        .await
        .body;
    account_view(
        &changed,
        author,
        AUTHOR,
        "A***@example.test",
        "researcher",
        "disabled",
        2,
    );
    denied(&app, member.get(SESSION), 401, "UNAUTHENTICATED").await;
    let replay = call(&app, body(admin.write(&path), &disable), 200)
        .await
        .body;
    assert!(changed == replay);
    let mut different = disable.clone();
    different["reason"] = json!("another review");
    denied(
        &app,
        body(admin.write(&path), &different),
        409,
        "IDEMPOTENCY_KEY_REUSED",
    )
    .await;
    // A fresh read must agree with the receipt, without a second version increment on replay.
    let page = call(&app, admin.get(&format!("{LIST}?q={AUTHOR}")), 200)
        .await
        .body;
    let mut expected = changed;
    expected["active_bindings"] = json!([]);
    assert_eq!(page["items"], json!([expected]));
}

#[sqlx::test(migrations = false)]
async fn role_change_requires_admin_and_revokes_target_sessions(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let manager = seed(&db, ADMIN, ADMIN_EMAIL, "active", true).await;
    let author = seed(&db, AUTHOR, smtp::TO, "active", false).await;
    let app = app(&db, smtp::config(1));
    let admin = Session::login(&app, ADMIN, &FIXTURE.0).await;
    let member = Session::login(&app, AUTHOR, &FIXTURE.0).await;
    let path = format!("{LIST}/{author}/role");
    let grant = json!({"role":"admin","expected_version":1,"reason":"接手审核"});
    write_guards(&app, &admin, &path, &grant).await;
    denied(&app, body(member.write(&path), &grant), 403, "FORBIDDEN").await;
    let own = format!("{LIST}/{manager}/role");
    denied(
        &app,
        body(
            admin.write(&own),
            &json!({"role":"user","expected_version":1,"reason":"交接"}),
        ),
        403,
        "FORBIDDEN",
    )
    .await;
    let stale = json!({"role":"admin","expected_version":2,"reason":"接手审核"});
    denied(
        &app,
        body(admin.write(&path), &stale),
        409,
        "VERSION_CONFLICT",
    )
    .await;
    let changed = call(&app, body(admin.write(&path), &grant), 200).await.body;
    assert_eq!(changed["role"], "admin");
    assert_eq!(changed["version"], 2);
    assert_eq!(
        changed,
        call(&app, body(admin.write(&path), &grant), 200).await.body
    );
    denied(&app, member.get(SESSION), 401, "UNAUTHENTICATED").await;
    let page = call(&app, admin.get(&format!("{LIST}?role=admin")), 200)
        .await
        .body;
    assert_eq!(page["total"], 2);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM audit_logs WHERE target_public_id=$1 AND operation_id='set_account_role' AND result='succeeded'").bind(author).fetch_one(&db).await.unwrap(),1);
}
