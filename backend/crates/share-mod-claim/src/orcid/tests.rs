use super::*;
use axum::{Form, Json, body::Body, http::Request, routing::post};
use share_core::authenticate_request;
use share_storage::{AppConfig, ensure_initial_schema};
use sqlx::PgPool;
use std::collections::HashMap;
use tower::ServiceExt;

struct Fixture {
    state: AppState,
    claim: Uuid,
    cookie: String,
    ctx: RequestContext,
}

impl Fixture {
    async fn new(pool: PgPool) -> Self {
        ensure_initial_schema(&pool).await.unwrap();
        let mut config = AppConfig::from_env().unwrap();
        config.maintenance_mode = false;
        config.orcid_configured = true;
        config.orcid_env = Some("sandbox".into());
        config.orcid_redirect_uri =
            Some("https://example.test/api/v1/identity/orcid/callback".into());
        config.orcid_client_id = Some(Uuid::new_v4().to_string());
        config.orcid_client_secret = Some(Uuid::new_v4().to_string());
        config.public_base_url = Some("https://example.test".into());
        let actor: i64 = sqlx::query_scalar("INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash,status) VALUES('fixture','fixture','Fixture','fixture@example.test','fixture@example.test','disabled','active') RETURNING id").fetch_one(&pool).await.unwrap();
        let cookie = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO sessions(account_id,secret_hash,csrf_token_hash,idle_expires_at,absolute_expires_at) VALUES($1,$2,$3,now()+interval '30 minutes',now()+interval '1 hour')").bind(actor).bind(sha256_hex(cookie.as_bytes())).bind(sha256_hex(Uuid::new_v4().as_bytes())).execute(&pool).await.unwrap();
        let claim = sqlx::query_scalar("WITH scholar AS (INSERT INTO scholars(name,normalized_name,data_scope,publication_status) VALUES('test','test','simulated','published') RETURNING id) INSERT INTO claim_applications(scholar_id,applicant_account_id,control_channel,materials) SELECT id,$1,'orcid','[{}]' FROM scholar RETURNING public_id").bind(actor).fetch_one(&pool).await.unwrap();
        let cookie = format!("share_session={cookie}");
        let request = Request::builder()
            .header(header::COOKIE, &cookie)
            .body(())
            .unwrap();
        let ctx = authenticate_request(&pool, request.headers(), Uuid::new_v4().to_string())
            .await
            .unwrap();
        Self {
            state: AppState::new(pool, config),
            claim,
            cookie,
            ctx,
        }
    }

    async fn request(&self, path: &str, login: bool) -> Response {
        let mut req = Request::builder().uri(path);
        if login {
            req = req.header(header::COOKIE, &self.cookie);
        }
        crate::router()
            .with_state(self.state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    async fn start(&self) -> String {
        let response = self
            .request(
                &format!("/claims/{}/orcid/start?evidence_version=1", self.claim),
                true,
            )
            .await;
        assert_eq!(response.status(), StatusCode::FOUND);
        let url = Url::parse(response.headers()[header::LOCATION].to_str().unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("sandbox.orcid.org"));
        assert_eq!(url.path(), "/oauth/authorize");
        let params: HashMap<_, _> = url.query_pairs().collect();
        assert!(params["scope"] == "/authenticate" && params["response_type"] == "code");
        let nonce = params["state"].to_string();
        assert!(sqlx::query_scalar::<_,bool>("SELECT expires_at-created_at BETWEEN interval '599 seconds' AND interval '601 seconds' FROM orcid_oauth_states WHERE state_hash=$1").bind(sha256_hex(nonce.as_bytes())).fetch_one(&self.state.pool).await.unwrap());
        nonce
    }

    async fn complete(&self, nonce: &str, endpoint: &str) -> Result<Response, AppError> {
        complete(
            &self.state,
            &self.ctx,
            Channel::configured(&self.state)?,
            OrcidCallback {
                state: nonce.into(),
                code: Uuid::new_v4().to_string(),
            },
            endpoint,
        )
        .await
    }
}

async fn mock_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/oauth/token", socket.local_addr().unwrap());
    (
        endpoint,
        tokio::spawn(async move {
            axum::serve(socket, app).await.unwrap();
        }),
    )
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn orcid_success_and_one_time_exchange(pool: PgPool) {
    let fixture = Fixture::new(pool).await;
    let nonce = fixture.start().await;
    let app = Router::new().route(
        "/oauth/token",
        post(|Form(form): Form<HashMap<String, String>>| async move {
            assert!(
                form.len() == 5
                    && form["grant_type"] == "authorization_code"
                    && form["redirect_uri"]
                        == "https://example.test/api/v1/identity/orcid/callback"
            );
            assert!(
                ["client_id", "client_secret", "code"]
                    .iter()
                    .all(|name| !form[*name].is_empty())
            );
            Json(json!({"orcid":"0000-0002-1825-0097","access_token":Uuid::new_v4()}))
        }),
    );
    let (endpoint, server) = mock_server(app).await;
    let response = fixture.complete(&nonce, &endpoint).await.unwrap();
    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(
        response.headers()[header::LOCATION],
        format!(
            "https://example.test/console/claims/{}?orcid=completed",
            fixture.claim
        )
    );
    server.abort();
    assert!(matches!(
        fixture.complete(&nonce, &endpoint).await,
        Err(AppError::Conflict {
            code: "STATE_ALREADY_USED",
            ..
        })
    ));
    let valid:bool=sqlx::query_scalar("SELECT c.claim_status='pending_review' AND c.version=3 AND p.evidence_version=c.evidence_version AND p.expires_at-p.verified_at=interval '168 hours' AND p.summary=$1 AND s.status='consumed' FROM control_proofs p JOIN claim_applications c ON c.id=p.claim_id JOIN orcid_oauth_states s ON s.claim_id=c.id").bind(json!({"source":"orcid","orcid":"0000-0002-1825-0097"})).fetch_one(&fixture.state.pool).await.unwrap();
    assert!(valid);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn orcid_callback_guards_and_upstream_failure(pool: PgPool) {
    let mut fixture = Fixture::new(pool).await;
    let route = "/identity/orcid/callback";
    assert_eq!(
        fixture.request(route, false).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        fixture.request(route, true).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let nonce = fixture.start().await;
    let mut other = fixture.ctx.clone();
    other.session.as_mut().unwrap().account_db_id += 1;
    let channel = Channel::configured(&fixture.state).unwrap();
    assert!(matches!(
        reserve(
            &fixture.state,
            &other,
            &sha256_hex(nonce.as_bytes()),
            &channel
        )
        .await,
        Err(AppError::Forbidden(_))
    ));
    sqlx::query("UPDATE orcid_oauth_states SET expires_at=now()")
        .execute(&fixture.state.pool)
        .await
        .unwrap();
    let url = format!("{route}?code=fixture&state={nonce}");
    assert_eq!(fixture.request(&url, true).await.status(), StatusCode::GONE);
    let nonce = fixture.start().await;
    let (endpoint, server) = mock_server(
        Router::new().route("/oauth/token", post(|| async { StatusCode::BAD_GATEWAY })),
    )
    .await;
    assert!(matches!(
        fixture.complete(&nonce, &endpoint).await,
        Err(AppError::Unavailable {
            code: "UPSTREAM_UNAVAILABLE",
            retryable: false,
            ..
        })
    ));
    server.abort();
    assert!(matches!(
        fixture.complete(&nonce, &endpoint).await,
        Err(AppError::Conflict {
            code: "STATE_ALREADY_USED",
            ..
        })
    ));
    let proofs: i64 = sqlx::query_scalar("SELECT count(*) FROM control_proofs")
        .fetch_one(&fixture.state.pool)
        .await
        .unwrap();
    assert_eq!(proofs, 0);
    std::sync::Arc::make_mut(&mut fixture.state.config).orcid_configured = false;
    assert_eq!(
        fixture.request(&url, true).await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        fixture
            .request(
                &format!("/claims/{}/orcid/start?evidence_version=1", fixture.claim),
                true
            )
            .await
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn orcid_rechecks_after_remote_exchange(pool: PgPool) {
    let fixture = Fixture::new(pool).await;
    for (change, status) in [
        (
            "UPDATE orcid_oauth_states SET expires_at=now()",
            StatusCode::GONE,
        ),
        (
            "UPDATE claim_applications SET evidence_version=evidence_version+1",
            StatusCode::CONFLICT,
        ),
        (
            "UPDATE sessions SET revoked_at=now()",
            StatusCode::UNAUTHORIZED,
        ),
        (
            "UPDATE claim_applications SET claim_status='withdrawn'",
            StatusCode::CONFLICT,
        ),
    ] {
        let nonce = fixture.start().await;
        let database = fixture.state.pool.clone();
        let upstream = Router::new().route(
            "/oauth/token",
            post(move || async move {
                let reserved: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT FROM orcid_oauth_states WHERE status='exchanging')",
                )
                .fetch_one(&database)
                .await
                .unwrap();
                assert!(reserved);
                sqlx::query(change).execute(&database).await.unwrap();
                Json(json!({"orcid":"0000-0002-1825-0097"}))
            }),
        );
        let (endpoint, server) = mock_server(upstream).await;
        let result = fixture.complete(&nonce, &endpoint).await.unwrap_err();
        assert_eq!(result.into_response().status(), status);
        server.abort();
        sqlx::query("UPDATE sessions SET revoked_at=NULL")
            .execute(&fixture.state.pool)
            .await
            .unwrap();
        sqlx::query("UPDATE claim_applications SET evidence_version=1")
            .execute(&fixture.state.pool)
            .await
            .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM control_proofs")
                .fetch_one(&fixture.state.pool)
                .await
                .unwrap(),
            0
        );
    }
}
