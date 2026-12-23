//! The module is mounted exactly like share-api; no request sends an idempotency key.
#[allow(dead_code)] // The shared single-message SMTP peer also supports failure scenarios.
#[path = "support/smtp.rs"]
mod smtp;

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::{HeaderMap, Method, Request, header, request::Builder},
    middleware::from_fn,
};
use serde_json::{Value, json};
use share_core::{
    AppState, HEADER_CSRF_TOKEN, HEADER_REQUEST_ID, request_id_and_no_store_middleware,
    tx_handoffs::TxServices,
};
use share_mod_auth::router;
use share_storage::{AppConfig, ensure_initial_schema, sha256_hex};
use sqlx::PgPool;
use std::net::SocketAddr;
use tower::ServiceExt;
use uuid::Uuid;

const USER: &str = "HttpAuthor";

fn app(db: &PgPool, cfg: AppConfig) -> Router {
    let state = AppState::with_tx_services(db.clone(), cfg, TxServices::unimplemented());
    Router::new()
        .nest("/api/v1", router())
        .layer(from_fn(request_id_and_no_store_middleware))
        .with_state(state)
}

fn request(method: Method, route: &str) -> Builder {
    Request::builder()
        .method(method)
        .uri(format!("/api/v1/auth/{route}"))
        .header(HEADER_REQUEST_ID, Uuid::new_v4().to_string())
        .extension(ConnectInfo(SocketAddr::from(([192, 0, 2, 15], 4321))))
}

fn post(route: &str, data: Value) -> Request<Body> {
    request(Method::POST, route)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .body(Body::from(data.to_string()))
        .unwrap()
}

fn register(password: &str) -> Value {
    json!({"username": USER, "email": smtp::TO, "password": password, "display_name": "Author"})
}

struct Reply {
    headers: HeaderMap,
    body: Value,
}

async fn call(app: &Router, req: Request<Body>, status: u16) -> Reply {
    let id = req.headers()[HEADER_REQUEST_ID].clone();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status().as_u16(), status);
    let (parts, body) = response.into_parts();
    assert_eq!(parts.headers[HEADER_REQUEST_ID], id);
    assert_eq!(parts.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(parts.headers[header::CONTENT_TYPE], "application/json");
    let bytes = to_bytes(body, 64 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).expect("expected JSON response");
    if status >= 400 || body.get("message").is_some() {
        assert!(body["request_id"].as_str() == Some(id.to_str().unwrap()));
    }
    Reply {
        headers: parts.headers,
        body,
    }
}

fn fields(body: &Value, expected: &[&str]) {
    let obj = body.as_object().expect("expected response object");
    assert_eq!(obj.len(), expected.len());
    assert!(expected.iter().all(|k| obj.contains_key(*k)));
}

fn error(reply: &Reply, code: &str) {
    fields(&reply.body, &["code", "message", "request_id", "retryable"]);
    assert!(reply.body["code"] == code);
    assert!(reply.body["message"].is_string());
    assert!(reply.body["retryable"].is_boolean());
    assert!(!reply.headers.contains_key(header::SET_COOKIE));
    assert!(!reply.headers.contains_key(HEADER_CSRF_TOKEN));
}

#[sqlx::test(migrations = false)]
async fn register_classifies_json_without_echoing_data(db: PgPool) {
    let app = app(&db, smtp::config(1));
    let password = Uuid::new_v4().to_string();
    let valid = register(&password);
    let send = |content_type: Option<&str>, body: Vec<u8>| {
        let mut req = request(Method::POST, "register");
        if let Some(ct) = content_type {
            req = req.header(header::CONTENT_TYPE, ct);
        }
        req.body(Body::from(body)).unwrap()
    };
    let json_type = Some("application/json");
    for (ct, body) in [
        (None, valid.to_string().into_bytes()),
        (Some("text/plain"), valid.to_string().into_bytes()),
        (json_type, br#"{"password":"sensitive""#.to_vec()),
        (json_type, br#"{"unknown":0} trailing-garbage"#.to_vec()),
        (json_type, b"{\"password\":\"\xff\"}".to_vec()),
    ] {
        let r = call(&app, send(ct, body), 400).await;
        error(&r, "INVALID_JSON");
        assert!(r.body["message"] == "Invalid JSON request");
    }
    let r = call(&app, send(json_type, vec![b' '; 64 * 1024 + 1]), 413).await;
    error(&r, "PAYLOAD_TOO_LARGE");

    let mut cases = vec![json!({}).to_string(), "[]".into()];
    for (key, value) in [
        ("private_input_marker", json!("must-not-leak")),
        ("email", json!("not-an-address")),
        ("password", json!("short")),
        ("username", json!(5)),
    ] {
        let mut data = valid.clone();
        data[key] = value;
        cases.push(data.to_string());
    }
    // Two otherwise valid values: converting to Value before the DTO would accept this.
    cases.push(
        valid
            .to_string()
            .replacen('{', r#"{"username":"Alternate", "#, 1),
    );
    for text in cases {
        let r = call(&app, send(json_type, text.into_bytes()), 422).await;
        error(&r, "INVALID_INPUT");
        assert!(r.body["message"] == "Invalid request input");
    }
}

async fn register_over_smtp(db: &PgPool, password: &str) -> (Router, Value, smtp::Receipt) {
    let (cfg, mail) = smtp::peer(db, smtp::Reply::Accept, "activate").await;
    let app = app(db, cfg);
    let pending = call(&app, post("register", register(password)), 201)
        .await
        .body;
    fields(
        &pending,
        &[
            "id",
            "status",
            "activation_expires_at",
            "reservation_expires_at",
        ],
    );
    assert!(Uuid::try_parse(pending["id"].as_str().unwrap()).is_ok());
    assert!(pending["status"] == "pending");
    for key in ["activation_expires_at", "reservation_expires_at"] {
        assert!(chrono::DateTime::parse_from_rfc3339(pending[key].as_str().unwrap()).is_ok());
    }
    (app, pending, mail.await.expect("mock SMTP failed"))
}

fn activate(token: &str) -> Request<Body> {
    post("activate", json!({"activation_token": token}))
}

#[sqlx::test(migrations = false)]
async fn registration_activation_and_replay(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let password = Uuid::new_v4().to_string();
    let (app, pending, mail) = register_over_smtp(&db, &password).await;
    error(
        &call(&app, post("register", register(&password)), 409).await,
        "DUPLICATE",
    );
    let invalid = Uuid::new_v4().to_string();
    let rejected = call(&app, activate(&invalid), 422).await;
    error(&rejected, "INVALID_TOKEN");
    assert!(!rejected.body.to_string().contains(&invalid));

    let active = call(&app, activate(&mail.token), 200).await.body;
    fields(&active, &["id", "status", "username", "display_name"]);
    assert!(active["id"] == pending["id"] && active["status"] == "active");
    assert!(active["username"] == USER && active["display_name"] == "Author");
    let replay = call(&app, activate(&mail.token), 409).await;
    error(&replay, "TOKEN_USED");
    assert!(!replay.body.to_string().contains(mail.token.as_str()));
}

#[sqlx::test(migrations = false)]
async fn registration_requires_configured_mail(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let mut cfg = smtp::config(1);
    cfg.smtp_host = None;
    let r = call(
        &app(&db, cfg),
        post("register", register(&Uuid::new_v4().to_string())),
        503,
    )
    .await;
    error(&r, "CHANNEL_UNAVAILABLE");
    assert_eq!(smtp::counts(&db).await.0, 0);
}

#[sqlx::test(migrations = false)]
async fn resend_uniform_ack_cooldown_and_expiry(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    // Seed a pending account without an earlier counted mail: the first resend is eligible.
    sqlx::query(
        "INSERT INTO accounts(username, username_lower, display_name, email, email_normalized,
                              password_hash)
         VALUES ($1::text, lower($1), 'Author', $2::text, lower($2), 'unused')",
    )
    .bind(USER)
    .bind(smtp::TO)
    .execute(&db)
    .await
    .unwrap();
    let (cfg, mail) = smtp::peer(&db, smtp::Reply::Accept, "activate").await;
    let app = app(&db, cfg);
    let mut messages = Vec::new();
    for email in [smtp::TO, "absent@example.test"] {
        let resend = || post("resend-activation", json!({"email": email}));
        let ack = call(&app, resend(), 200).await.body;
        fields(&ack, &["request_id", "message"]);
        messages.push(ack["message"].as_str().unwrap().to_owned());
        let limited = call(&app, resend(), 429).await;
        error(&limited, "RATE_LIMITED");
        let retry: u32 = limited.headers[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((1..=60).contains(&retry));
    }
    assert!(!messages[0].is_empty() && messages[0] == messages[1]);
    let token = mail.await.unwrap().token;
    let row = sqlx::query(
        "UPDATE auth_tokens SET created_at=now()-interval '1 hour',
         expires_at=now()-interval '1 minute' WHERE token_hash=$1",
    )
    .bind(sha256_hex(token.as_bytes()))
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(row.rows_affected(), 1);
    let expired = call(&app, activate(&token), 410).await;
    error(&expired, "TOKEN_EXPIRED");
    assert!(!expired.body.to_string().contains(token.as_str()));
}

fn credentials(username: &str, password: &str) -> Request<Body> {
    post("login", json!({"username": username, "password": password}))
}

fn session(cookie: Option<&str>) -> Request<Body> {
    let mut req = request(Method::GET, "session");
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    req.body(Body::empty()).unwrap()
}

fn logout(cookie: Option<&str>, csrf: Option<&str>) -> Request<Body> {
    let mut req = request(Method::POST, "logout");
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    if let Some(csrf) = csrf {
        req = req.header(HEADER_CSRF_TOKEN, csrf);
    }
    req.body(Body::empty()).unwrap()
}

fn check_cookie(headers: &HeaderMap, secure: bool, clear: bool) -> &str {
    assert_eq!(headers.get_all(header::SET_COOKIE).iter().count(), 1);
    let mut parts = headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .map(str::trim);
    let cookie = parts.next().unwrap();
    let value = cookie
        .strip_prefix("share_session=")
        .expect("missing session cookie");
    assert!(value.is_empty() == clear);
    let attrs: Vec<_> = parts.collect();
    let age = if clear { "Max-Age=0" } else { "Max-Age=43200" };
    for attr in ["Path=/", "HttpOnly", "SameSite=Lax", age] {
        assert!(attrs.contains(&attr), "missing cookie attribute");
    }
    assert!(attrs.contains(&"Secure") == secure);
    assert_eq!(attrs.len(), if secure { 5 } else { 4 });
    cookie
}

fn check_view(reply: &Reply) -> &str {
    let body = &reply.body;
    fields(
        body,
        &[
            "account",
            "session_id",
            "created_at",
            "idle_expires_at",
            "absolute_expires_at",
            "active_bindings",
            "csrf_token",
        ],
    );
    assert!(body["account"]["username"] == USER && body["account"]["status"] == "active");
    assert!(body["active_bindings"].is_array());
    assert!(Uuid::try_parse(body["session_id"].as_str().unwrap()).is_ok());
    let csrf = reply.headers[HEADER_CSRF_TOKEN].to_str().unwrap();
    assert!(csrf.len() >= 16 && body["csrf_token"].as_str() == Some(csrf));
    csrf
}

struct BrowserSession {
    cookie: String,
    csrf: String,
    id: String,
}

impl BrowserSession {
    async fn login(app: &Router, password: &str, secure: bool) -> Self {
        let reply = call(app, credentials(USER, password), 200).await;
        let cookie = check_cookie(&reply.headers, secure, false);
        let secret = cookie.strip_prefix("share_session=").unwrap();
        assert!(!reply.body.to_string().contains(secret));
        Self {
            cookie: cookie.to_owned(),
            csrf: check_view(&reply).to_owned(),
            id: reply.body["session_id"].as_str().unwrap().to_owned(),
        }
    }

    async fn refresh(&self, app: &Router) {
        let reply = call(app, session(Some(&self.cookie)), 200).await;
        assert!(check_view(&reply) == self.csrf);
        assert!(reply.body["session_id"].as_str() == Some(self.id.as_str()));
    }

    async fn sign_out(&self, app: &Router, secure: bool) {
        let reply = call(app, logout(Some(&self.cookie), Some(&self.csrf)), 200).await;
        fields(&reply.body, &["request_id", "message"]);
        assert!(reply.body["message"].is_string());
        check_cookie(&reply.headers, secure, true);
        error(
            &call(app, session(Some(&self.cookie)), 401).await,
            "UNAUTHENTICATED",
        );
    }
}

#[sqlx::test(migrations = false)]
async fn browser_sessions_csrf_and_scoped_logout(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let password = Uuid::new_v4().to_string();
    let (https, _, mail) = register_over_smtp(&db, &password).await;
    call(&https, activate(&mail.token), 200).await;

    let wrong = Uuid::new_v4().to_string();
    let bad = call(&https, credentials(USER, &wrong), 401).await;
    let absent = call(&https, credentials("AbsentUser", &wrong), 401).await;
    for reply in [&bad, &absent] {
        error(reply, "UNAUTHENTICATED");
        assert!(!reply.body.to_string().contains(&wrong));
    }
    assert!(bad.body["message"] == absent.body["message"]);
    assert!(bad.body["retryable"] == absent.body["retryable"]);

    let first = BrowserSession::login(&https, &password, true).await;
    let mut cfg = smtp::config(1);
    cfg.public_base_url = Some("http://localhost".into());
    let local = app(&db, cfg.clone());
    let other = BrowserSession::login(&local, &password, false).await;
    first.refresh(&https).await;
    first.refresh(&https).await;
    for cookie in [None, Some("share_session=invalid")] {
        error(&call(&https, session(cookie), 401).await, "UNAUTHENTICATED");
    }
    error(
        &call(&https, logout(None, Some(&first.csrf)), 401).await,
        "UNAUTHENTICATED",
    );
    for csrf in [None, Some(other.csrf.as_str())] {
        let denied = call(&https, logout(Some(&first.cookie), csrf), 403).await;
        error(&denied, "FORBIDDEN");
        assert!(!denied.body.to_string().contains(&other.csrf));
    }
    first.sign_out(&https, true).await;
    other.refresh(&local).await;
    other.sign_out(&local, false).await;

    // Production must use Secure even when the configured public URL is HTTP.
    cfg.app_env = "production".into();
    let production = app(&db, cfg);
    let third = BrowserSession::login(&production, &password, true).await;
    third.sign_out(&production, true).await;
}
