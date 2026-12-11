use super::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::mpsc,
};

async fn smtp(
    mut receipt: Option<tokio::sync::oneshot::Receiver<()>>,
) -> (u16, mpsc::Receiver<String>) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let (sender, receiver) = mpsc::channel(32);
    tokio::spawn(async move {
        while let Ok((stream, _)) = socket.accept().await {
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let mut data = false;
            write.write_all(b"220 fixture ready\r\n").await.unwrap();
            while let Some(line) = lines.next_line().await.unwrap() {
                if data && line != "." {
                    if let Some(code) = line.strip_prefix("SHARE verification code: ") {
                        sender.send(code.to_owned()).await.unwrap();
                    }
                    continue;
                }
                let reply = match line.as_str() {
                    "DATA" => {
                        data = true;
                        "354 send\r\n"
                    }
                    "." => {
                        if let Some(receipt) = receipt.take() {
                            receipt.await.unwrap();
                        }
                        data = false;
                        "250 accepted\r\n"
                    }
                    "QUIT" => {
                        write.write_all(b"221 bye\r\n").await.unwrap();
                        break;
                    }
                    _ => "250 ok\r\n",
                };
                write.write_all(reply.as_bytes()).await.unwrap();
            }
        }
    });
    (port, receiver)
}

struct Fixture {
    state: AppState,
    app: Router,
    owner: Browser,
    path: String,
    inbox: mpsc::Receiver<String>,
}

impl Fixture {
    async fn new(pool: PgPool) -> Self {
        let mut state = setup(pool).await;
        let (port, inbox) = smtp(None).await;
        let config = Arc::make_mut(&mut state.config);
        config.app_env = "test".into();
        config.maintenance_mode = false;
        config.public_base_url = Some("https://example.test".into());
        config.smtp_host = Some("127.0.0.1".into());
        config.smtp_port = Some(port);
        config.smtp_from = Some("noreply@example.test".into());
        config.smtp_tls_enabled = false;
        config.smtp_password = None;
        let owner = Browser::login(&state.pool, "claimant", false).await;
        let portal = scholar(&state.pool, "published").await;
        sqlx::query("WITH org AS (INSERT INTO organizations(canonical_name,normalized_name) VALUES('fixture','fixture') RETURNING id),
            domain AS (INSERT INTO organization_email_domains(organization_id,domain,public_basis,verified_at) SELECT id,'example.edu','https://example.edu',now() FROM org),
            work AS (INSERT INTO achievements(type,title,normalized_title,data_scope) VALUES('paper','sample','sample','simulated') RETURNING id)
            INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status) SELECT work.id,s.id,'fixture','author',org.id,'confirmed' FROM work,org,scholars s WHERE s.public_id=$1").bind(portal).execute(&state.pool).await.unwrap();
        let app = http_app(state.clone());
        let created=owner.call(&app,"/api/v1/claims",Some(("create-email-fixture",json!({"scholar_id":portal,"control_channel":"email","email":"person@example.edu","materials":[material()]}))),201).await;
        let path = format!("/api/v1/claims/{}", created["id"].as_str().unwrap());
        Self {
            state,
            app,
            owner,
            path,
            inbox,
        }
    }
    async fn send(&self, key: &str, status: u16) -> Value {
        self.owner
            .call(
                &self.app,
                &format!("{}/email-challenges", self.path),
                Some((
                    &format!("email-send-fixture-{key}"),
                    json!({"email":"person@example.edu","evidence_version":1}),
                )),
                status,
            )
            .await
    }
    async fn verify(&self, key: &str, challenge: &Value, code: &str, status: u16) -> Value {
        self.owner.call(&self.app,&format!("{}/email-verifications",self.path),Some((&format!("email-verify-fixture-{key}"),json!({"challenge_id":challenge["challenge_id"],"code":code,"evidence_version":1}))),status).await
    }
    async fn rewind(&self) {
        sqlx::query(
            "UPDATE claim_email_challenges SET created_at=created_at-interval '61 seconds'",
        )
        .execute(&self.state.pool)
        .await
        .unwrap();
    }

    async fn switch_applicant(&mut self, number: usize) {
        self.owner = Browser::login(&self.state.pool, &format!("claimant{number}"), false).await;
        let portal: Uuid = sqlx::query_scalar("SELECT public_id FROM scholars")
            .fetch_one(&self.state.pool)
            .await
            .unwrap();
        let body = json!({"scholar_id":portal,"control_channel":"email","email":"person@example.edu","materials":[material()]});
        let claim = self
            .owner
            .call(
                &self.app,
                "/api/v1/claims",
                Some(("another-email-claimant", body)),
                201,
            )
            .await;
        self.path = format!("/api/v1/claims/{}", claim["id"].as_str().unwrap());
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn hourly_limits_across_accounts(pool: PgPool) {
    let mut fixture = Fixture::new(pool).await;
    for applicant in 0..4 {
        if applicant > 0 {
            fixture.switch_applicant(applicant).await;
        }
        for number in 0..5 {
            fixture.send(&format!("send-{number}"), 200).await;
            fixture.inbox.recv().await.unwrap();
            fixture.rewind().await;
        }
        fixture.send("hourly-account-limit", 429).await;
    }
    fixture.switch_applicant(4).await;
    fixture.send("same-source-limit", 429).await;
    assert!(fixture.inbox.try_recv().is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM claim_email_challenges")
            .fetch_one(&fixture.state.pool)
            .await
            .unwrap(),
        20
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn withdrawal_during_delivery_leaves_late_code_inactive(pool: PgPool) {
    let mut fixture = Fixture::new(pool).await;
    let (ack, gate) = tokio::sync::oneshot::channel();
    let (port, mut inbox) = smtp(Some(gate)).await;
    Arc::make_mut(&mut fixture.state.config).smtp_port = Some(port);
    fixture.app = http_app(fixture.state.clone());
    let withdraw = async {
        let code = tokio::time::timeout(std::time::Duration::from_secs(4), inbox.recv())
            .await
            .unwrap()
            .unwrap();
        let challenge: Uuid = sqlx::query_scalar("SELECT public_id FROM claim_email_challenges")
            .fetch_one(&fixture.state.pool)
            .await
            .unwrap();
        fixture
            .verify(
                "pending-delivery",
                &json!({"challenge_id":challenge}),
                &code,
                409,
            )
            .await;
        fixture
            .owner
            .call(
                &fixture.app,
                &format!("{}/withdraw", fixture.path),
                Some(("withdraw-during-smtp", json!({"expected_version":1}))),
                200,
            )
            .await;
        ack.send(()).unwrap();
    };
    tokio::join!(fixture.send("late-delivery", 409), withdraw);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM claim_email_challenges WHERE invalidated_at IS NULL"
        )
        .fetch_one(&fixture.state.pool)
        .await
        .unwrap(),
        0
    );
    assert_eq!(
        fixture
            .owner
            .call(&fixture.app, &fixture.path, None, 200)
            .await["claim_status"],
        "withdrawn"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn smtp_unavailable_leaves_no_usable_code(pool: PgPool) {
    let mut fixture = Fixture::new(pool).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    Arc::make_mut(&mut fixture.state.config).smtp_port =
        Some(listener.local_addr().unwrap().port());
    let reject = tokio::spawn(async move {
        let (mut client, _) = listener.accept().await.unwrap();
        client.write_all(b"421 unavailable\r\n").await.unwrap();
    });
    fixture.app = http_app(fixture.state.clone());
    assert_eq!(
        fixture.send("smtp-rejected", 503).await["code"],
        "UPSTREAM_UNAVAILABLE"
    );
    reject.await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM claim_email_challenges WHERE invalidated_at IS NULL"
        )
        .fetch_one(&fixture.state.pool)
        .await
        .unwrap(),
        0
    );
    assert_eq!(
        fixture
            .owner
            .call(&fixture.app, &fixture.path, None, 200)
            .await["version"],
        1
    );
    Arc::make_mut(&mut fixture.state.config).smtp_host = None;
    fixture.app = http_app(fixture.state.clone());
    assert_eq!(
        fixture.send("disabled", 503).await["code"],
        "CHANNEL_UNAVAILABLE"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn email_delivery_resend_consumption_and_idempotency(pool: PgPool) {
    let mut fixture = Fixture::new(pool).await;
    let reviewer = account(&fixture.state.pool, "emailreviewer", true).await;
    let challenge = fixture.send("initial", 200).await;
    let code = fixture.inbox.recv().await.unwrap();
    assert!(code.len() == 6 && code.bytes().all(|digit| digit.is_ascii_digit()));
    assert_eq!(challenge.as_object().unwrap().len(), 3);
    assert_eq!(challenge["retry_after_seconds"], 60);
    assert_eq!(fixture.send("initial", 200).await, challenge);
    assert!(fixture.inbox.try_recv().is_err());
    assert_eq!(fixture.send("too-soon", 429).await["code"], "RATE_LIMITED");
    fixture.rewind().await;
    let fresh = fixture.send("resend", 200).await;
    let fresh_code = fixture.inbox.recv().await.unwrap();
    fixture.verify("stale", &challenge, &code, 409).await;
    let verified = fixture.verify("valid", &fresh, &fresh_code, 200).await;
    assert_eq!(verified["version"], 3);
    assert_eq!(verified["claim_status"], "pending_review");
    assert_eq!(verified["control_status"], "verified");
    assert_eq!(
        fixture.verify("valid", &fresh, &fresh_code, 200).await,
        verified
    );
    fixture.verify("used", &fresh, &fresh_code, 409).await;
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM control_proofs WHERE channel='email' AND expires_at-verified_at=interval '168 hours'").fetch_one(&fixture.state.pool).await.unwrap();
    assert_eq!(count, 1);
    let notices:i64=sqlx::query_scalar("SELECT count(*) FROM fixture_notifications WHERE recipient=$1 AND template='claim_pending_review'").bind(reviewer.require_session().unwrap().account_public_id.0).fetch_one(&fixture.state.pool).await.unwrap();
    assert_eq!(notices, 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn email_attempts_expiry_and_exact_institution_domain(pool: PgPool) {
    let mut fixture = Fixture::new(pool).await;
    for address in ["person@sub.example.edu", "person@badexample.edu"] {
        let response = fixture
            .owner
            .call(
                &fixture.app,
                &format!("{}/email-challenges", fixture.path),
                Some((
                    "unknown-domain-fixture",
                    json!({"email":address,"evidence_version":1}),
                )),
                422,
            )
            .await;
        assert_eq!(response["code"], "DOMAIN_NOT_ALLOWED");
    }
    let first = fixture.send("attempts", 200).await;
    let code = fixture.inbox.recv().await.unwrap();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    for index in [1, 1, 2, 3, 4, 5] {
        fixture
            .verify(&format!("attempt-{index}"), &first, wrong, 422)
            .await;
    }
    fixture.verify("exhausted", &first, &code, 409).await;
    fixture.rewind().await;
    let second = fixture.send("next", 200).await;
    let code = fixture.inbox.recv().await.unwrap();
    sqlx::query("UPDATE claim_email_challenges SET created_at=now()-interval '6 minutes',expires_at=now() WHERE public_id=$1").bind(Uuid::parse_str(second["challenge_id"].as_str().unwrap()).unwrap()).execute(&fixture.state.pool).await.unwrap();
    fixture.verify("expired", &second, &code, 410).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM control_proofs")
        .fetch_one(&fixture.state.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}
