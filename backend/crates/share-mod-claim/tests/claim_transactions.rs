use std::sync::Arc;

use async_trait::async_trait;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
    middleware,
};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, RequestContext,
    tx_handoffs::{NotificationEnqueueInput, NotificationTxWriter, TxServices},
};
use share_domain::{AccountId, ClaimId, ScholarId};
use share_mod_claim::{
    claims::{ClaimView, ClaimWriter, WriteResult, get, list},
    input::{CreateClaim, SupplementClaim, Withdraw},
    run_claim_maintenance_tick,
};
use share_storage::{AppConfig, PgTx, VerifiedSession, ensure_initial_schema};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

#[path = "cases/email.rs"]
mod email;

struct TestNotifications;

#[async_trait]
impl NotificationTxWriter for TestNotifications {
    async fn enqueue_in_app_and_email(
        &self,
        tx: &mut PgTx<'_>,
        input: NotificationEnqueueInput,
    ) -> Result<Uuid, AppError> {
        let notice = sqlx::query_scalar("INSERT INTO notifications(recipient_account_id,event_id,template_code,target_kind,target_public_id,summary) SELECT id,$2,$3,$4,$5,$6 FROM accounts WHERE public_id=$1 RETURNING public_id")
            .bind(input.recipient_account_id.0).bind(input.event_id).bind(&input.template_code)
            .bind(input.target_kind).bind(input.target_public_id).bind(input.summary)
            .fetch_one(&mut **tx).await.unwrap();
        sqlx::query("INSERT INTO fixture_notifications VALUES ($1,$2,$3,$4)")
            .bind(input.event_id)
            .bind(input.recipient_account_id.0)
            .bind(input.template_code)
            .bind(input.enqueue_email)
            .execute(&mut **tx)
            .await
            .expect("fixture notification insert");
        Ok(notice)
    }
}

async fn setup(pool: PgPool) -> AppState {
    ensure_initial_schema(&pool).await.unwrap();
    sqlx::query("CREATE TABLE fixture_notifications(event_id uuid, recipient uuid, template text, email_requested boolean, PRIMARY KEY(recipient,event_id))")
        .execute(&pool).await.unwrap();
    let mut services = TxServices::unimplemented();
    services.binding = share_mod_claim::binding_tx_writer();
    services.notification = Arc::new(TestNotifications);
    AppState::with_tx_services(pool, AppConfig::from_env().unwrap(), services)
}

async fn account(pool: &PgPool, name: &str, admin: bool) -> RequestContext {
    let (account_db_id,public_id):(i64,Uuid)=sqlx::query_as("INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash,status,is_admin) VALUES ($1,$1,$1,$1||'@example.edu',$1||'@example.edu','test-disabled','active',$2) RETURNING id,public_id")
        .bind(name).bind(admin).fetch_one(pool).await.unwrap();
    let expiry = Utc::now() + Duration::hours(1);
    RequestContext {
        request_id: Uuid::new_v4().to_string(),
        session: Some(VerifiedSession {
            account_db_id,
            account_public_id: AccountId(public_id),
            session_public_id: Uuid::new_v4(),
            is_admin: admin,
            csrf_token_hash: String::new(),
            idle_expires_at: expiry,
            absolute_expires_at: expiry,
        }),
    }
}

async fn scholar(pool: &PgPool, status: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO scholars(name,normalized_name,publication_status,data_scope) VALUES ('模拟学者','模拟学者',$1,'simulated') RETURNING public_id").bind(status).fetch_one(pool).await.unwrap()
}

fn material() -> Value {
    json!({"kind":"institution_page","url":"https://example.edu/people","explanation":"公开署名"})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn three_rounds_of_100_concurrent_decisions_and_replay(pool: PgPool) {
    let state = setup(pool).await;
    let reviewer = Browser::login(&state.pool, "reviewer", true).await;
    let app = http_app(state.clone());
    for round in 1..=3i64 {
        let portal = scholar(&state.pool, "published").await;
        let mut tx = state.pool.begin().await.unwrap();
        let claims:Vec<Uuid>=sqlx::query_scalar("WITH actors AS (INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash,status) SELECT name,name,name,name||'@example.edu',name||'@example.edu','fixture','active' FROM (SELECT 'applicant'||$1::text||'_'||num AS name FROM generate_series(1,100) num) names RETURNING id) INSERT INTO claim_applications(scholar_id,applicant_account_id,claim_status,control_channel,control_status,materials) SELECT s.id,actors.id,'pending_review','email','verified',$3 FROM actors,scholars s WHERE s.public_id=$2 RETURNING public_id").bind(round.to_string()).bind(portal).bind(json!([material()])).fetch_all(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verified_at,expires_at) SELECT id,applicant_account_id,evidence_version,'email','{}',now(),now()+interval '7 days' FROM claim_applications WHERE public_id=ANY($1)").bind(&claims).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        let requests: Vec<_> = claims
            .iter()
            .map(|claim| {
                (
                    format!("/api/v1/claims/{claim}/decision"),
                    Uuid::new_v4().to_string(),
                )
            })
            .collect();
        let mut first = std::collections::BTreeMap::new();
        for replay in [false, true] {
            let mut jobs = tokio::task::JoinSet::new();
            let ready = Arc::new(tokio::sync::Barrier::new(100));
            for (path, key) in requests.iter().cloned() {
                let (app, reviewer, ready) = (app.clone(), reviewer.clone(), ready.clone());
                jobs.spawn(async move {ready.wait().await; let (status,mut body)=reviewer.send(&app,&path,Some((&key,json!({"decision":"approve","reason":"证明审核通过","expected_version":1})))).await;
                    if status==409 {assert_eq!(body["code"],"PORTAL_ALREADY_CLAIMED");body.as_object_mut().unwrap().remove("request_id");}else {assert_eq!(status,200,"{body}");}
                    (key,(status,body))});
            }
            let mut results = std::collections::BTreeMap::new();
            while let Some(job) = jobs.join_next().await {
                let (key, result) = job.unwrap();
                results.insert(key, result);
            }
            assert_eq!(results.len(), 100);
            assert_eq!(
                results
                    .values()
                    .filter(|(status, _)| *status == 200)
                    .count(),
                1
            );
            if replay {
                assert_eq!(first, results);
            } else {
                first = results;
            }
            let counts:(i64,i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM ownership_bindings WHERE status='active'),(SELECT count(*) FROM claim_applications WHERE claim_status='approved'),(SELECT count(*) FROM claim_applications WHERE claim_status='pending_review' AND ownership_conflict),(SELECT count(*) FROM audit_logs WHERE operation_id='decide_claim'),(SELECT count(*) FROM notifications WHERE template_code='claim_approved'),(SELECT count(*) FROM outbox_events WHERE event_type='SCHOLAR_UPSERTED')").fetch_one(&state.pool).await.unwrap();
            assert_eq!(
                counts,
                (round, round, 99 * round, 100 * round, round, round)
            );
        }
    }
}

fn request(id: Uuid) -> CreateClaim {
    serde_json::from_value(
        json!({"scholar_id":id,"control_channel":"manual","materials":[material()]}),
    )
    .unwrap()
}

fn applied(result: WriteResult) -> ClaimView {
    match result {
        WriteResult::Applied(view) => *view,
        WriteResult::Conflict { code, .. } => panic!("unexpected {code}"),
    }
}

#[derive(Clone)]
struct Browser {
    cookie: String,
    csrf: String,
}

impl Browser {
    async fn login(pool: &PgPool, name: &str, admin: bool) -> Self {
        let actor = account(pool, name, admin).await;
        let cookie = Uuid::new_v4().to_string();
        let csrf = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO sessions(account_id,secret_hash,csrf_token_hash,idle_expires_at,absolute_expires_at) VALUES($1,$2,$3,now()+interval '1 hour',now()+interval '2 hours')")
            .bind(actor.require_session().unwrap().account_db_id).bind(share_storage::sha256_hex(cookie.as_bytes())).bind(share_storage::sha256_hex(csrf.as_bytes())).execute(pool).await.unwrap();
        Self { cookie, csrf }
    }
    async fn call(
        &self,
        app: &Router,
        path: &str,
        post: Option<(&str, Value)>,
        expected: u16,
    ) -> Value {
        let (status, result) = self.send(app, path, post).await;
        assert_eq!(status, expected, "{result}");
        result
    }

    async fn send(&self, app: &Router, path: &str, post: Option<(&str, Value)>) -> (u16, Value) {
        let mut request = Request::builder()
            .uri(path)
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [127, 0, 0, 1],
                12345,
            ))))
            .header("cookie", format!("share_session={}", self.cookie));
        let body = if let Some((key, data)) = post {
            request = request
                .method(if path.contains("/portal") {
                    "PATCH"
                } else {
                    "POST"
                })
                .header("Idempotency-Key", key)
                .header("content-type", "application/json")
                .header("X-CSRF-Token", &self.csrf);
            Body::from(data.to_string())
        } else {
            Body::empty()
        };
        let response = app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status().as_u16();
        let request_id = response.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let result: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap())
                .unwrap();
        if status >= 400 {
            assert_eq!(result["request_id"], request_id);
        }
        (status, result)
    }
}

fn http_app(state: AppState) -> Router {
    Router::new()
        .nest("/api/v1", share_mod_claim::router())
        .layer(middleware::from_fn(
            share_core::request_id_and_no_store_middleware,
        ))
        .with_state(state)
}

async fn pending_claim(state: &AppState, app: &Router, owner: &Browser) -> String {
    let mut input = json!(request(scholar(&state.pool, "published").await));
    input["multi_portal_reason"] = json!("申请另一个公开身份");
    let created = owner
        .call(
            app,
            "/api/v1/claims",
            Some((&Uuid::new_v4().to_string(), input)),
            201,
        )
        .await;
    let id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    seed_evidence(&mut tx, ClaimId(id)).await;
    sqlx::query("UPDATE claim_applications SET claim_status='pending_review',control_status='verified',version=2 WHERE public_id=$1").bind(id).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    format!("/api/v1/claims/{id}")
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn decisions_check_proof_at_write_and_preserve_review_scope(pool: PgPool) {
    let state = setup(pool).await;
    let app = http_app(state.clone());
    let owner = Browser::login(&state.pool, "owner", true).await;
    let reviewer = Browser::login(&state.pool, "reviewer", true).await;
    let approve = json!({"expected_version":2,"decision":"approve","reason":"已核验独立公开身份"});
    let key = Uuid::new_v4().to_string();
    let expired = pending_claim(&state, &app, &owner).await;
    sqlx::query("UPDATE control_proofs SET verified_at=now()-interval '7 days',expires_at=statement_timestamp()").execute(&state.pool).await.unwrap();
    let result = reviewer
        .call(
            &app,
            &format!("{expired}/decision"),
            Some((&key, approve.clone())),
            409,
        )
        .await;
    assert_eq!(result["code"], "CONTROL_NOT_VERIFIED");
    let view = owner.call(&app, &expired, None, 200).await;
    assert_eq!(view["claim_status"], "needs_supplement");
    assert_eq!(view["version"], 3);
    let before_expiry = pending_claim(&state, &app, &owner).await;
    sqlx::query("UPDATE control_proofs SET expires_at=clock_timestamp()+interval '1 hour' WHERE claim_id=(SELECT id FROM claim_applications WHERE public_id=$1)")
        .bind(Uuid::parse_str(before_expiry.trim_start_matches("/api/v1/claims/")).unwrap())
        .execute(&state.pool).await.unwrap();
    reviewer
        .call(
            &app,
            &format!("{before_expiry}/decision"),
            Some((&Uuid::new_v4().to_string(), approve.clone())),
            200,
        )
        .await;
    let at_expiry = pending_claim(&state, &app, &owner).await;
    sqlx::query("UPDATE control_proofs SET expires_at=clock_timestamp() WHERE claim_id=(SELECT id FROM claim_applications WHERE public_id=$1)")
        .bind(Uuid::parse_str(at_expiry.trim_start_matches("/api/v1/claims/")).unwrap())
        .execute(&state.pool).await.unwrap();
    let expired_result = reviewer
        .call(
            &app,
            &format!("{at_expiry}/decision"),
            Some((&Uuid::new_v4().to_string(), approve.clone())),
            409,
        )
        .await;
    assert_eq!(expired_result["code"], "CONTROL_NOT_VERIFIED");
    assert_eq!(
        owner.call(&app, &at_expiry, None, 200).await["claim_status"],
        "needs_supplement"
    );
    let first = pending_claim(&state, &app, &owner).await;
    let path = format!("{first}/decision");
    owner
        .call(&app, &path, Some((&key, approve.clone())), 403)
        .await;
    reviewer
        .call(&app, &path, Some((&key, approve.clone())), 200)
        .await;
    for (decision, status) in [
        ("request_supplement", "needs_supplement"),
        ("reject", "rejected"),
    ] {
        let duplicate = pending_claim(&state, &app, &owner).await;
        let result=reviewer.call(&app,&format!("{duplicate}/decision"),Some((&key,json!({"expected_version":2,"decision":decision,"reason":"经审核系重复学者，转 merge_scholars"}))),200).await;
        assert_eq!(result["claim_status"], status);
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ownership_bindings")
            .fetch_one(&state.pool)
            .await
            .unwrap(),
        2
    );
    let race = pending_claim(&state, &app, &owner).await;
    let decide_path = format!("{race}/decision");
    let withdraw_path = format!("{race}/withdraw");
    let (approved, withdrawn) = tokio::join!(
        reviewer.send(&app, &decide_path, Some((&key, approve.clone()))),
        owner.send(
            &app,
            &withdraw_path,
            Some((&key, json!({"expected_version":2})))
        )
    );
    assert!(matches!((approved.0, withdrawn.0), (200, 409) | (409, 200)));
    let view = owner.call(&app, &race, None, 200).await;
    let bound:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM ownership_bindings b JOIN claim_applications c ON c.id=b.approved_claim_id WHERE c.public_id=$1)").bind(Uuid::parse_str(view["id"].as_str().unwrap()).unwrap()).fetch_one(&state.pool).await.unwrap();
    assert_eq!(bound, approved.0 == 200);
    assert_eq!(bound, view["claim_status"] == "approved");
    sqlx::query("UPDATE accounts SET is_admin=false WHERE username='reviewer'")
        .execute(&state.pool)
        .await
        .unwrap();
    reviewer.call(&app, &path, Some((&key, approve)), 403).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn portal_edit_and_release_revoke_immediately(pool: PgPool) {
    let state = setup(pool).await;
    let app = http_app(state.clone());
    let owner = Browser::login(&state.pool, "owner", false).await;
    let _reviewer = Browser::login(&state.pool, "reviewer", true).await;
    let target = scholar(&state.pool, "published").await;
    let created = owner
        .call(
            &app,
            "/api/v1/claims",
            Some((
                &Uuid::new_v4().to_string(),
                serde_json::to_value(request(target)).unwrap(),
            )),
            201,
        )
        .await;
    let claim = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE claim_applications SET claim_status='approved',control_status='verified',reviewer_account_id=(SELECT id FROM accounts WHERE username='reviewer'),reviewed_at=now() WHERE public_id=$1")
        .bind(claim)
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT s.id,a.id,c.id FROM scholars s,accounts a,claim_applications c WHERE s.public_id=$1 AND a.username='owner' AND c.public_id=$2")
        .bind(target)
        .bind(claim)
        .execute(&state.pool)
        .await
        .unwrap();
    let source: i64 = sqlx::query_scalar("INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,use_basis,mapping_version) VALUES('fixture-portal','Fixture source','manual_public',ARRAY['paper'],'public source','fixture-v1') RETURNING id")
        .fetch_one(&state.pool).await.unwrap();
    let achievement: i64 = sqlx::query_scalar("INSERT INTO achievements(type,title,normalized_title,data_scope,publication_status) VALUES('paper','Fixture paper','fixture paper','simulated','published') RETURNING id")
        .fetch_one(&state.pool).await.unwrap();
    sqlx::query("INSERT INTO source_records(source_id,source_record_key,payload_hash,raw_object_key,source_url,use_basis,data_scope,rule_version,quality_status,achievement_id,fetched_at) VALUES($1,'fixture-record',repeat('a',64),'fixture/raw','https://example.edu/source','public','simulated','fixture-v1','normalized',$2,now())")
        .bind(source).bind(achievement).execute(&state.pool).await.unwrap();
    sqlx::query("INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,status) SELECT $1,id,'Fixture author','author','confirmed' FROM scholars WHERE public_id=$2")
        .bind(achievement).bind(target)
        .bind(target)
        .execute(&state.pool)
        .await
        .unwrap();
    let portal = format!("/api/v1/scholars/{target}/portal");
    sqlx::query("UPDATE accounts SET status='disabled' WHERE username='owner'")
        .execute(&state.pool)
        .await
        .unwrap();
    owner.call(&app, &portal, Some((&Uuid::new_v4().to_string(), json!({"expected_version":1,"biography":"禁用账号不得修改","display_topic_ids":[],"ordered_achievement_ids":[]}))), 401).await;
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT publication_status FROM scholars WHERE public_id=$1"
        )
        .bind(target)
        .fetch_one(&state.pool)
        .await
        .unwrap(),
        "published"
    );
    sqlx::query("UPDATE accounts SET status='active' WHERE username='owner'")
        .execute(&state.pool)
        .await
        .unwrap();
    let edited = owner
        .call(
            &app,
            &portal,
            Some((
                &Uuid::new_v4().to_string(),
                json!({"expected_version":1,"biography":"更新后的公开简介","display_topic_ids":[],"ordered_achievement_ids":[]}),
            )),
            200,
        )
        .await;
    assert_eq!(edited["biography"], "更新后的公开简介");
    assert_eq!(edited["portal_version"], 2);
    assert_eq!(
        edited["source_refs"][0]["public_url"],
        "https://example.edu/source"
    );
    assert_eq!(edited["source_refs"][0]["source_name"], "Fixture source");
    let release = format!("/api/v1/scholars/{target}/binding/release");
    let released = owner
        .call(
            &app,
            &release,
            Some((
                &Uuid::new_v4().to_string(),
                json!({"expected_binding_version":1,"reason":"本人主动解除"}),
            )),
            200,
        )
        .await;
    assert_eq!(released["status"], "revoked");
    assert_eq!(released["revoke_reason"], "released");
    let (created_at, revoked_at): (chrono::DateTime<Utc>, chrono::DateTime<Utc>) =
        sqlx::query_as("SELECT created_at,revoked_at FROM ownership_bindings WHERE public_id=$1")
            .bind(Uuid::parse_str(released["id"].as_str().unwrap()).unwrap())
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(released["created_at"], json!(created_at));
    assert_eq!(released["revoked_at"], json!(revoked_at));
    owner
        .call(
            &app,
            &portal,
            Some((
                &Uuid::new_v4().to_string(),
                json!({"expected_version":2,"biography":"不应写入","display_topic_ids":[],"ordered_achievement_ids":[]}),
            )),
            403,
        )
        .await;
    let next = owner
        .call(
            &app,
            "/api/v1/claims",
            Some((
                &Uuid::new_v4().to_string(),
                serde_json::to_value(request(target)).unwrap(),
            )),
            201,
        )
        .await;
    assert_ne!(next["id"], created["id"]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM ownership_bindings WHERE status='active'"
        )
        .fetch_one(&state.pool)
        .await
        .unwrap(),
        0
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn ownership_dispute_visibility_withdraw_and_revoke(pool: PgPool) {
    let state = setup(pool).await;
    let app = http_app(state.clone());
    let owner = Browser::login(&state.pool, "owner", false).await;
    let claimant = Browser::login(&state.pool, "claimant", false).await;
    let reviewer = Browser::login(&state.pool, "reviewer", true).await;
    let target = scholar(&state.pool, "published").await;
    let created = owner
        .call(
            &app,
            "/api/v1/claims",
            Some((
                &Uuid::new_v4().to_string(),
                serde_json::to_value(request(target)).unwrap(),
            )),
            201,
        )
        .await;
    let claim = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE claim_applications SET claim_status='approved',control_status='verified',reviewer_account_id=(SELECT id FROM accounts WHERE username='reviewer'),reviewed_at=now() WHERE public_id=$1")
        .bind(claim).execute(&state.pool).await.unwrap();
    sqlx::query("INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT s.id,a.id,c.id FROM scholars s,accounts a,claim_applications c WHERE s.public_id=$1 AND a.username='owner' AND c.public_id=$2")
        .bind(target).bind(claim).execute(&state.pool).await.unwrap();
    let body = json!({"scholar_id":target,"expected_binding_version":1,"materials":[material()],"reason":"发现公开身份与绑定不一致"});
    let dispute = claimant
        .call(
            &app,
            "/api/v1/ownership-disputes",
            Some((&Uuid::new_v4().to_string(), body.clone())),
            201,
        )
        .await;
    assert_eq!(dispute["status"], "open");
    let dispute_path = format!(
        "/api/v1/ownership-disputes/{}",
        dispute["id"].as_str().unwrap()
    );
    assert_eq!(
        claimant.call(&app, &dispute_path, None, 200).await["id"],
        dispute["id"]
    );
    owner.call(&app, &dispute_path, None, 404).await;
    assert_eq!(
        owner
            .call(&app, "/api/v1/ownership-disputes", None, 200)
            .await["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let withdrawn = claimant
        .call(
            &app,
            &format!("{dispute_path}/withdraw"),
            Some((&Uuid::new_v4().to_string(), json!({"expected_version":1}))),
            200,
        )
        .await;
    assert_eq!(withdrawn["status"], "withdrawn");
    let dispute = claimant
        .call(
            &app,
            "/api/v1/ownership-disputes",
            Some((&Uuid::new_v4().to_string(), body)),
            201,
        )
        .await;
    let decision_key = Uuid::new_v4().to_string();
    let decide = reviewer
        .call(
            &app,
            &format!(
                "/api/v1/admin/ownership-disputes/{}/decision",
                dispute["id"].as_str().unwrap()
            ),
            Some((
                &decision_key,
                json!({"expected_binding_version":1,"decision":"revoke","reason":"确认绑定错误"}),
            )),
            200,
        )
        .await;
    assert_eq!(decide["status"], "revoked");
    let repeat = reviewer
        .call(
            &app,
            &format!(
                "/api/v1/admin/ownership-disputes/{}/decision",
                dispute["id"].as_str().unwrap()
            ),
            Some((
                &decision_key,
                json!({"expected_binding_version":1,"decision":"revoke","reason":"确认绑定错误"}),
            )),
            200,
        )
        .await;
    assert_eq!(repeat, decide);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM ownership_bindings WHERE status='revoked' AND revoke_reason='dispute'").fetch_one(&state.pool).await.unwrap(),1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM notifications WHERE template_code='ownership_dispute_decided'"
        )
        .fetch_one(&state.pool)
        .await
        .unwrap(),
        2
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn http_claim_lifecycle_and_replay(pool: PgPool) {
    let state = setup(pool).await;
    let app = http_app(state.clone());
    let owner = Browser::login(&state.pool, "owner", false).await;
    let stranger = Browser::login(&state.pool, "stranger", false).await;
    let path = "/api/v1/claims";
    let data = json!(request(scholar(&state.pool, "published").await));
    let key = Uuid::new_v4().to_string();
    let mut invalid_csrf = Browser {
        cookie: owner.cookie.clone(),
        csrf: String::new(),
    };
    invalid_csrf
        .call(&app, path, Some((&key, data.clone())), 403)
        .await;
    invalid_csrf.cookie.clear();
    invalid_csrf.call(&app, path, None, 401).await;
    owner.call(&app, path, Some((&key, json!({}))), 422).await;
    let created = owner
        .call(&app, path, Some((&key, data.clone())), 201)
        .await;
    assert_eq!(
        owner
            .call(&app, path, Some((&key, data.clone())), 201)
            .await,
        created
    );
    let other = json!(request(scholar(&state.pool, "published").await));
    assert_eq!(
        owner
            .call(&app, path, Some((&key, other.clone())), 409)
            .await["code"],
        "IDEMPOTENCY_KEY_REUSED"
    );
    let duplicate = Uuid::new_v4().to_string();
    for _ in 0..2 {
        let conflict = owner
            .call(&app, path, Some((&duplicate, data.clone())), 409)
            .await;
        assert_eq!(conflict["details"]["claim_id"], created["id"]);
    }
    owner
        .call(&app, path, Some((&Uuid::new_v4().to_string(), other)), 201)
        .await;
    let page = owner
        .call(&app, "/api/v1/claims?page_size=1", None, 200)
        .await;
    assert_eq!(page["total"], 2);
    let cursor = page["next_cursor"].as_str().unwrap();
    let next = format!("{path}?page_size=1&cursor={cursor}");
    let page2 = owner.call(&app, &next, None, 200).await;
    assert_eq!(page2["next_cursor"], Value::Null);
    assert_ne!(page2["items"][0]["id"], page["items"][0]["id"]);
    stranger.call(&app, &next, None, 409).await;
    owner
        .call(&app, "/api/v1/claims?cursor=broken", None, 400)
        .await;
    let detail = format!("{path}/{}", created["id"].as_str().unwrap());
    assert_eq!(owner.call(&app, &detail, None, 200).await, created);
    stranger.call(&app, &detail, None, 404).await;
    stranger
        .call(
            &app,
            &format!("{detail}/withdraw"),
            Some((&key, json!({}))),
            404,
        )
        .await;
    let reviewer = Browser::login(&state.pool, "reviewer", true).await;
    let proof = json!({"contact_method":"public_institution_confirmation","public_source_url":"https://example.edu/people","note":"公开机构核实","checked_at":Utc::now()-Duration::minutes(5),"expected_version":1,"evidence_version":1});
    reviewer
        .call(
            &app,
            &format!("{detail}/manual-control-evidence"),
            Some((&key, proof)),
            200,
        )
        .await;
    let mut change =
        json!({"expected_version":2,"control_channel":"manual","materials":[material()]});
    change["materials"][0]["explanation"] = json!("公开作者资料");
    assert_eq!(
        owner
            .call(
                &app,
                &format!("{detail}/evidence"),
                Some((&key, change)),
                200
            )
            .await["version"],
        3
    );
    let withdrawal = json!({"expected_version":3});
    for _ in 0..2 {
        assert_eq!(
            owner
                .call(
                    &app,
                    &format!("{detail}/withdraw"),
                    Some((&key, withdrawal.clone())),
                    200
                )
                .await["claim_status"],
            "withdrawn"
        );
    }
    let counts:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM audit_logs WHERE result='failed'),(SELECT count(*) FROM audit_logs WHERE operation_id='withdraw_claim' AND result='succeeded')").fetch_one(&state.pool).await.unwrap();
    assert_eq!(counts, (1, 1));
    sqlx::query("UPDATE accounts SET status='disabled' WHERE username='owner'")
        .execute(&state.pool)
        .await
        .unwrap();
    owner.call(&app, path, Some((&key, data)), 401).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn manual_proof_http_guards_and_atomic_replay(pool: PgPool) {
    let state = setup(pool).await;
    let app = http_app(state.clone());
    let applicant = Browser::login(&state.pool, "applicant", true).await;
    let reviewer = Browser::login(&state.pool, "reviewer", true).await;
    let stranger = Browser::login(&state.pool, "other", false).await;
    let key = Uuid::new_v4().to_string();
    let created = applicant
        .call(
            &app,
            "/api/v1/claims",
            Some((
                &key,
                json!(request(scholar(&state.pool, "published").await)),
            )),
            201,
        )
        .await;
    let path = format!(
        "/api/v1/claims/{}/manual-control-evidence",
        created["id"].as_str().unwrap()
    );
    let input = json!({"contact_method":"institution_public_phone","public_source_url":"https://example.edu/people","note":"机构公开联系人确认","checked_at":Utc::now()-Duration::hours(1),"expected_version":1,"evidence_version":1});
    applicant
        .call(&app, &path, Some((&key, input.clone())), 403)
        .await;
    stranger
        .call(&app, &path, Some((&key, input.clone())), 403)
        .await;
    let mut stale = input.clone();
    stale["checked_at"] = json!(Utc::now() - Duration::hours(25));
    reviewer.call(&app, &path, Some((&key, stale)), 422).await;
    let mut mismatch = input.clone();
    mismatch["evidence_version"] = json!(2);
    reviewer
        .call(
            &app,
            &path,
            Some((&Uuid::new_v4().to_string(), mismatch)),
            409,
        )
        .await;
    let result = reviewer
        .call(&app, &path, Some((&key, input.clone())), 200)
        .await;
    assert_eq!(result["claim_status"], "pending_review");
    assert_eq!(result["control_status"], "manual_verified");
    assert_eq!(result["version"], 2);
    assert_eq!(result["evidence_version"], 1);
    assert_eq!(
        reviewer
            .call(&app, &path, Some((&key, input.clone())), 200)
            .await,
        result
    );
    let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM control_proofs proof JOIN accounts actor ON actor.id=proof.verifier_account_id WHERE actor.username='reviewer' AND proof.expires_at-proof.verified_at=interval '168 hours'),(SELECT count(*) FROM audit_logs WHERE operation_id='record_manual_proof' AND result='succeeded'),(SELECT count(*) FROM ownership_bindings)").fetch_one(&state.pool).await.unwrap();
    assert_eq!(counts, (1, 1, 0));
    sqlx::query("UPDATE accounts SET is_admin=false WHERE username='reviewer'")
        .execute(&state.pool)
        .await
        .unwrap();
    reviewer.call(&app, &path, Some((&key, input)), 403).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn create_visibility_binding_and_pagination(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let other = account(&state.pool, "other", false).await;
    let admin = account(&state.pool, "reviewer", true).await;
    let first = scholar(&state.pool, "published").await;
    let second = scholar(&state.pool, "published").await;
    let hidden = scholar(&state.pool, "hidden").await;
    let mut tx = state.pool.begin().await.unwrap();
    let writer = ClaimWriter::new(&state, &owner).unwrap();
    assert_eq!(
        writer
            .create(&mut tx, &request(hidden))
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        404
    );
    let mut invalid = request(first);
    invalid.materials.clear();
    assert_eq!(
        writer
            .create(&mut tx, &invalid)
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        422
    );
    let created = applied(writer.create(&mut tx, &request(first)).await.unwrap());
    let contract: Value =
        serde_json::from_str(include_str!("../../../../docs/dev/contracts/openapi.json")).unwrap();
    let required = contract["components"]["schemas"]["Resp_ClaimApplication"]["required"]
        .as_array()
        .unwrap();
    let serialized = json!(&created);
    assert_eq!(serialized.as_object().unwrap().len(), required.len() + 6);
    assert_eq!(serialized["applicant_username"], "owner");
    assert_eq!(serialized["applicant_display_name"], "owner");
    assert_eq!(serialized["applicant_email_masked"], "***@example.edu");
    assert_eq!(
        serialized["verification_channel"],
        serialized["control_channel"]
    );
    assert!(serialized["scholar_name"].is_string());
    assert!(serialized.get("scholar_organization_name").is_some());
    assert!(
        required
            .iter()
            .all(|key| serialized.get(key.as_str().unwrap()).is_some())
    );
    assert_eq!((created.version, created.evidence_version), (1, 1));
    assert_eq!(
        (
            created.claim_status.as_str(),
            created.control_status.as_str()
        ),
        ("submitted", "unverified")
    );
    let WriteResult::Conflict { code, details } =
        writer.create(&mut tx, &request(first)).await.unwrap()
    else {
        panic!("duplicate created")
    };
    assert_eq!(code, "EXISTING_PENDING_CLAIM");
    assert_eq!(details["claim_id"], json!(created.id));
    let role:String=sqlx::query_scalar("SELECT details->>'actor_role' FROM audit_logs WHERE operation_id='create_claim' AND result='succeeded' AND target_public_id=$1").bind(created.id).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(role, "user");
    let private_error = ClaimWriter::new(&state, &other)
        .unwrap()
        .withdraw(
            &mut tx,
            ClaimId(created.id),
            &Withdraw {
                expected_version: 0,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(private_error.status_code().as_u16(), 404);
    assert_eq!(
        get(
            &mut tx,
            other.require_session().unwrap(),
            ClaimId(created.id)
        )
        .await
        .unwrap_err()
        .status_code()
        .as_u16(),
        404
    );
    assert_eq!(
        get(
            &mut tx,
            admin.require_session().unwrap(),
            ClaimId(created.id)
        )
        .await
        .unwrap()
        .id,
        created.id
    );
    sqlx::query("UPDATE claim_applications SET claim_status='approved',reviewer_account_id=$2,reviewed_at=now() WHERE public_id=$1").bind(created.id).bind(admin.require_session().unwrap().account_db_id).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO ownership_bindings (scholar_id,account_id,approved_claim_id) SELECT scholar_id,applicant_account_id,id FROM claim_applications WHERE public_id=$1").bind(created.id).execute(&mut *tx).await.unwrap();
    assert!(matches!(
        ClaimWriter::new(&state, &other)
            .unwrap()
            .create(&mut tx, &request(first))
            .await
            .unwrap(),
        WriteResult::Conflict {
            code: "PORTAL_ALREADY_CLAIMED",
            ..
        }
    ));
    let mut additional = request(second);
    assert_eq!(
        writer
            .create(&mut tx, &additional)
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        422
    );
    additional.multi_portal_reason = Some("两个不同门户".into());
    applied(writer.create(&mut tx, &additional).await.unwrap());
    let page = list(&mut tx, owner.require_session().unwrap(), None, 1, None)
        .await
        .unwrap();
    assert_eq!((page.items.len(), page.total), (1, 2));
    let third = scholar(&state.pool, "published").await;
    let mut later = request(third);
    later.multi_portal_reason = Some("另一公开身份".into());
    let later_id = applied(writer.create(&mut tx, &later).await.unwrap()).id;
    sqlx::query("UPDATE claim_applications SET created_at=clock_timestamp() WHERE public_id=$1")
        .bind(later_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let next = list(
        &mut tx,
        owner.require_session().unwrap(),
        None,
        1,
        page.next,
    )
    .await
    .unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.total, page.total);
    assert_ne!(next.items[0].id, later_id);
    assert_ne!(page.items[0].id, next.items[0].id);
    assert!(next.next.is_none());
    assert_eq!(
        list(&mut tx, other.require_session().unwrap(), None, 20, None)
            .await
            .unwrap()
            .total,
        0
    );
    tx.rollback().await.unwrap();
    for table in ["claim_applications", "fixture_notifications", "audit_logs"] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&state.pool)
                .await
                .unwrap(),
            0
        );
    }
}

async fn seed_evidence(tx: &mut PgTx<'_>, claim: ClaimId) {
    for statement in [
        "INSERT INTO claim_email_challenges(claim_id,account_id,evidence_version,target_email,code_hmac,expires_at) SELECT id,applicant_account_id,evidence_version,'lin@example.edu',repeat('0',64),now()+interval '5 minutes' FROM claim_applications WHERE public_id=$1",
        "INSERT INTO orcid_oauth_states(state_hash,claim_id,account_id,evidence_version,redirect_uri,status,expires_at) SELECT encode(digest(gen_random_uuid()::text,'sha256'),'hex'),id,applicant_account_id,evidence_version,'https://example.edu/callback','exchanging',now()+interval '10 minutes' FROM claim_applications WHERE public_id=$1",
        "INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verified_at,expires_at) SELECT id,applicant_account_id,evidence_version,'email','{}'::jsonb,now(),now()+interval '7 days' FROM claim_applications WHERE public_id=$1",
    ] {
        sqlx::query(statement)
            .bind(claim.0)
            .execute(&mut **tx)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn privacy_revoke_joins_governance_transaction(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let reviewer = account(&state.pool, "reviewer", true).await;
    let target = ScholarId(scholar(&state.pool, "published").await);
    let mut tx = state.pool.begin().await.unwrap();
    let binding = &state.tx_services.binding;
    assert_eq!(
        binding
            .revoke_for_privacy_hide(&mut tx, target)
            .await
            .unwrap(),
        None
    );
    let claim = applied(
        ClaimWriter::new(&state, &owner)
            .unwrap()
            .create(&mut tx, &request(target.0))
            .await
            .unwrap(),
    )
    .id;
    sqlx::query("UPDATE claim_applications SET claim_status='approved',reviewed_at=now(),reviewer_account_id=$2 WHERE public_id=$1").bind(claim).bind(reviewer.require_session().unwrap().account_db_id).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT scholar_id,applicant_account_id,id FROM claim_applications WHERE public_id=$1").bind(claim).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    for commit in [false, true] {
        let mut tx = state.pool.begin().await.unwrap();
        assert_eq!(
            binding
                .revoke_for_privacy_hide(&mut tx, target)
                .await
                .unwrap(),
            Some(owner.require_session().unwrap().account_public_id)
        );
        assert_eq!(
            binding
                .revoke_for_privacy_hide(&mut tx, target)
                .await
                .unwrap(),
            None
        );
        sqlx::query("UPDATE scholars SET publication_status='hidden' WHERE public_id=$1")
            .bind(target.0)
            .execute(&mut *tx)
            .await
            .unwrap();
        if commit {
            tx.commit().await.unwrap();
        } else {
            tx.rollback().await.unwrap();
        }
        let result:(String,String,i64,Option<String>,bool,String)=sqlx::query_as("SELECT scholar.publication_status,binding.status,binding.version,binding.revoke_reason,binding.revoked_at IS NOT NULL,claim.claim_status FROM ownership_bindings binding JOIN scholars scholar ON scholar.id=binding.scholar_id JOIN claim_applications claim ON claim.id=binding.approved_claim_id").fetch_one(&state.pool).await.unwrap();
        let expected = if commit {
            ("hidden", "revoked", 2, Some("privacy_hidden"), true)
        } else {
            ("published", "active", 1, None, false)
        };
        assert_eq!(
            (
                result.0.as_str(),
                result.1.as_str(),
                result.2,
                result.3.as_deref(),
                result.4
            ),
            expected
        );
        assert_eq!(result.5, "approved");
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn maintenance_retries_deduplicates_and_expires(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let admin = account(&state.pool, "reviewer", true).await;
    account(&state.pool, "retired", true).await;
    account(&state.pool, "outsider", false).await;
    let target = scholar(&state.pool, "published").await;
    let mut tx = state.pool.begin().await.unwrap();
    let claim = ClaimId(
        applied(
            ClaimWriter::new(&state, &owner)
                .unwrap()
                .create(&mut tx, &request(target))
                .await
                .unwrap(),
        )
        .id,
    );
    seed_evidence(&mut tx, claim).await;
    sqlx::query(
        "UPDATE claim_applications SET claim_status='pending_review',control_status='verified'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE accounts SET status='disabled' WHERE username IN ('owner','retired')")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(run_claim_maintenance_tick(&state).await.unwrap(), 0);
    let proof: Uuid = sqlx::query_scalar(
        "UPDATE control_proofs SET expires_at=now()+interval '23 hours' RETURNING public_id",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    let mut unavailable = state.clone();
    unavailable.tx_services.notification = TxServices::unimplemented().notification;
    assert!(run_claim_maintenance_tick(&unavailable).await.is_err());
    let (first, second) = tokio::join!(
        run_claim_maintenance_tick(&state),
        run_claim_maintenance_tick(&state)
    );
    assert_eq!(first.unwrap() + second.unwrap(), 2);
    assert_eq!(run_claim_maintenance_tick(&state).await.unwrap(), 0);
    let rows:Vec<(Uuid,bool)> = sqlx::query_as("SELECT f.recipient,f.email_requested FROM fixture_notifications f JOIN notifications n ON n.event_id=f.event_id JOIN accounts a ON a.id=n.recipient_account_id AND a.public_id=f.recipient WHERE n.event_id=$1 AND n.template_code='claim_proof_expiring' AND n.target_kind='claim' AND n.target_public_id=$2 ORDER BY f.email_requested").bind(proof).bind(claim.0).fetch_all(&state.pool).await.unwrap();
    assert_eq!(
        rows,
        vec![
            (owner.require_session().unwrap().account_public_id.0, false),
            (admin.require_session().unwrap().account_public_id.0, true)
        ]
    );
    sqlx::query("UPDATE control_proofs SET verified_at=now()-interval '7 days', expires_at=now()")
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(run_claim_maintenance_tick(&unavailable).await.unwrap(), 1);
    assert_eq!(run_claim_maintenance_tick(&state).await.unwrap(), 0);
    let mut tx = state.pool.begin().await.unwrap();
    let view = get(&mut tx, admin.require_session().unwrap(), claim)
        .await
        .unwrap();
    assert_eq!(
        (
            view.claim_status.as_str(),
            view.control_status.as_str(),
            view.version
        ),
        ("needs_supplement", "expired", 2)
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_logs WHERE operation_id='expire_claim_proof'"
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap(),
        1
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn review_reminder_counts_business_hours_and_holidays(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "review_clock_owner", false).await;
    let reviewer = account(&state.pool, "review_clock_reviewer", true).await;
    let portal = scholar(&state.pool, "published").await;
    let claim: Uuid = sqlx::query_scalar(
        "INSERT INTO claim_applications(scholar_id,applicant_account_id,claim_status,control_channel,control_status,materials)
         SELECT s.id,$2,'pending_review','email','verified','[{\"kind\":\"institution_page\",\"url\":\"https://example.edu/people\",\"explanation\":\"公开署名\"}]'::jsonb
         FROM scholars s WHERE s.public_id=$1 RETURNING public_id",
    )
    .bind(portal)
    .bind(owner.require_session().unwrap().account_db_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verified_at,expires_at,created_at)
         SELECT id,applicant_account_id,evidence_version,'email','{}',timestamptz '2026-12-07 09:00:00+08',timestamptz '2026-12-14 09:00:00+08',timestamptz '2026-12-07 09:00:00+08'
         FROM claim_applications WHERE public_id=$1",
    )
    .bind(claim)
    .execute(&state.pool)
    .await
    .unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('share.claim_review_holidays','',true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let monday_close: Vec<(Uuid, Uuid, Uuid)> =
        sqlx::query_as(include_str!("../src/review_reminders.sql"))
            .bind(
                chrono::DateTime::parse_from_rfc3339("2026-12-07T18:00:00+08:00")
                    .unwrap()
                    .with_timezone(&Utc),
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(
        monday_close,
        vec![(
            reviewer.require_session().unwrap().account_public_id.0,
            claim,
            monday_close[0].2
        )]
    );
    sqlx::query("SELECT set_config('share.claim_review_holidays','2026-12-07',true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let holiday_close: Vec<(Uuid, Uuid, Uuid)> =
        sqlx::query_as(include_str!("../src/review_reminders.sql"))
            .bind(
                chrono::DateTime::parse_from_rfc3339("2026-12-07T18:00:00+08:00")
                    .unwrap()
                    .with_timezone(&Utc),
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert!(holiday_close.is_empty());
    let weekend_later: Vec<(Uuid, Uuid, Uuid)> =
        sqlx::query_as(include_str!("../src/review_reminders.sql"))
            .bind(
                chrono::DateTime::parse_from_rfc3339("2026-12-08T18:00:00+08:00")
                    .unwrap()
                    .with_timezone(&Utc),
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(weekend_later.len(), 1);
    tx.rollback().await.unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn maintenance_notifies_only_active_reviewers_after_business_target(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "overdue_owner", false).await;
    let reviewer = account(&state.pool, "overdue_reviewer", true).await;
    let portal = scholar(&state.pool, "published").await;
    let claim: Uuid = sqlx::query_scalar(
        "INSERT INTO claim_applications(scholar_id,applicant_account_id,claim_status,control_channel,control_status,materials)
         SELECT s.id,$2,'pending_review','email','verified','[{\"kind\":\"institution_page\",\"url\":\"https://example.edu/people\",\"explanation\":\"公开署名\"}]'::jsonb
         FROM scholars s WHERE s.public_id=$1 RETURNING public_id",
    )
    .bind(portal)
    .bind(owner.require_session().unwrap().account_db_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verified_at,expires_at,created_at)
         SELECT id,applicant_account_id,evidence_version,'email','{}',now()-interval '2 days',now()+interval '5 days',now()-interval '2 days'
         FROM claim_applications WHERE public_id=$1",
    )
    .bind(claim)
    .execute(&state.pool)
    .await
    .unwrap();
    assert!(run_claim_maintenance_tick(&state).await.unwrap() > 0);
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM notifications n JOIN control_proofs p ON p.public_id IS NOT NULL WHERE n.template_code='claim_review_overdue' AND n.recipient_account_id=$1 AND n.event_id=md5('claim_review_overdue:' || p.public_id::text)::uuid AND p.claim_id=(SELECT id FROM claim_applications WHERE public_id=$2)")
        .bind(reviewer.require_session().unwrap().account_db_id).bind(claim).fetch_one(&state.pool).await.unwrap(), 1);
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM notifications WHERE template_code='claim_review_overdue' AND recipient_account_id=$1")
        .bind(owner.require_session().unwrap().account_db_id).fetch_one(&state.pool).await.unwrap(), 0);
    assert_eq!(run_claim_maintenance_tick(&state).await.unwrap(), 0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn reads_expire_only_visible_current_proofs_once(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let outsider = account(&state.pool, "outsider", false).await;
    let target = scholar(&state.pool, "published").await;
    let mut tx = state.pool.begin().await.unwrap();
    let id = ClaimId(
        applied(
            ClaimWriter::new(&state, &owner)
                .unwrap()
                .create(&mut tx, &request(target))
                .await
                .unwrap(),
        )
        .id,
    );
    seed_evidence(&mut tx, id).await;
    sqlx::query("UPDATE claim_applications SET claim_status='pending_review',control_status='verified',version=3 WHERE public_id=$1").bind(id.0).execute(&mut *tx).await.unwrap();
    let active = get(&mut tx, owner.require_session().unwrap(), id)
        .await
        .unwrap();
    assert_eq!(
        (active.version, active.control_status.as_str()),
        (3, "verified")
    );
    sqlx::query("UPDATE control_proofs SET verified_at=statement_timestamp()-interval '7 days',expires_at=statement_timestamp()").execute(&mut *tx).await.unwrap();
    assert!(
        get(&mut tx, outsider.require_session().unwrap(), id)
            .await
            .is_err()
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT version FROM claim_applications WHERE public_id=$1")
            .bind(id.0)
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        3
    );
    let page = list(
        &mut tx,
        owner.require_session().unwrap(),
        Some(share_domain::ClaimStatus::NeedsSupplement),
        20,
        None,
    )
    .await
    .unwrap();
    assert_eq!((page.total, page.items.len()), (1, 1));
    for _ in 0..2 {
        let expired = get(&mut tx, owner.require_session().unwrap(), id)
            .await
            .unwrap();
        assert_eq!(
            (
                expired.claim_status.as_str(),
                expired.control_status.as_str(),
                expired.version,
                expired.evidence_version
            ),
            ("needs_supplement", "expired", 4, 1)
        );
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn concurrent_create_and_withdraw_commit_once(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let target = scholar(&state.pool, "published").await;
    let create_once = || async {
        let mut tx = state.pool.begin().await.unwrap();
        let result = ClaimWriter::new(&state, &owner)
            .unwrap()
            .create(&mut tx, &request(target))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        result
    };
    let (first, second) = tokio::join!(create_once(), create_once());
    let id = match (first, second) {
        (
            WriteResult::Applied(view),
            WriteResult::Conflict {
                code: "EXISTING_PENDING_CLAIM",
                details,
            },
        )
        | (
            WriteResult::Conflict {
                code: "EXISTING_PENDING_CLAIM",
                details,
            },
            WriteResult::Applied(view),
        ) => {
            assert_eq!(details["claim_id"], json!(view.id));
            ClaimId(view.id)
        }
        _ => panic!("expected exactly one committed application"),
    };
    let withdraw_once = || async {
        let mut tx = state.pool.begin().await.unwrap();
        let result = ClaimWriter::new(&state, &owner)
            .unwrap()
            .withdraw(
                &mut tx,
                id,
                &Withdraw {
                    expected_version: 1,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        result
    };
    let (first, second) = tokio::join!(withdraw_once(), withdraw_once());
    assert!(matches!(
        (first, second),
        (
            WriteResult::Applied(_),
            WriteResult::Conflict {
                code: "VERSION_CONFLICT",
                ..
            }
        ) | (
            WriteResult::Conflict {
                code: "VERSION_CONFLICT",
                ..
            },
            WriteResult::Applied(_)
        )
    ));
    let counts: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM claim_applications WHERE version=2 AND claim_status='withdrawn'),(SELECT count(*) FROM fixture_notifications),(SELECT count(*) FROM audit_logs WHERE result='failed')").fetch_one(&state.pool).await.unwrap();
    assert_eq!(counts, (1, 2, 2));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn supplement_withdraw_and_invalidate(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let stranger = account(&state.pool, "stranger", false).await;
    let target = scholar(&state.pool, "published").await;
    let writer = ClaimWriter::new(&state, &owner).unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    let created:CreateClaim=serde_json::from_value(json!({"scholar_id":target,"control_channel":"email","email":"lin@example.edu","materials":[material()]})).unwrap();
    let id = ClaimId(applied(writer.create(&mut tx, &created).await.unwrap()).id);
    sqlx::query("UPDATE claim_applications SET claim_status='pending_review',control_status='verified',version=3 WHERE public_id=$1").bind(id.0).execute(&mut *tx).await.unwrap();
    seed_evidence(&mut tx, id).await;
    let mut data = json!({"expected_version":3,"control_channel":"email","email":"Lin@EXAMPLE.EDU","materials":[material()]});
    let same: SupplementClaim = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(
        applied(writer.supplement(&mut tx, id, &same).await.unwrap()).version,
        3
    );
    data["email"] = json!("different@example.edu");
    let changed = serde_json::from_value(data.clone()).unwrap();
    let updated = applied(writer.supplement(&mut tx, id, &changed).await.unwrap());
    assert_eq!((updated.version, updated.evidence_version), (4, 2));
    assert_eq!(
        (
            updated.claim_status.as_str(),
            updated.control_status.as_str()
        ),
        ("verifying", "unverified")
    );
    assert!(updated.proof_expires_at.is_none());
    assert!(matches!(
        writer.supplement(&mut tx, id, &changed).await.unwrap(),
        WriteResult::Conflict {
            code: "VERSION_CONFLICT",
            ..
        }
    ));
    seed_evidence(&mut tx, id).await;
    let withdraw = Withdraw {
        expected_version: 4,
    };
    assert_eq!(
        ClaimWriter::new(&state, &stranger)
            .unwrap()
            .withdraw(&mut tx, id, &withdraw)
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        404
    );
    let withdrawn = applied(writer.withdraw(&mut tx, id, &withdraw).await.unwrap());
    assert_eq!((withdrawn.version, withdrawn.evidence_version), (5, 2));
    assert_eq!(withdrawn.claim_status, "withdrawn");
    for (table, predicate) in [
        ("control_proofs", "invalidated_at IS NOT NULL"),
        ("claim_email_challenges", "invalidated_at IS NOT NULL"),
        ("orcid_oauth_states", "status='failed'"),
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT count(*) FROM {table} WHERE {predicate}"
            ))
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            2
        );
    }
    data["expected_version"] = json!(5);
    assert!(matches!(
        writer
            .supplement(&mut tx, id, &serde_json::from_value(data).unwrap())
            .await
            .unwrap(),
        WriteResult::Conflict {
            code: "STATE_CONFLICT",
            ..
        }
    ));
    tx.commit().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fixture_notifications")
            .fetch_one(&state.pool)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_logs WHERE result='succeeded'")
            .fetch_one(&state.pool)
            .await
            .unwrap(),
        3
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 17 测试库"]
async fn direct_decisions_close_pending_challenges_and_preserve_proof(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let reviewer = account(&state.pool, "reviewer", true).await;
    let applicant = ClaimWriter::new(&state, &owner).unwrap();
    let admin = ClaimWriter::new(&state, &reviewer).unwrap();
    let portal = scholar(&state.pool, "published").await;
    let mut tx = state.pool.begin().await.unwrap();
    for status in [
        "submitted",
        "verifying",
        "pending_review",
        "needs_supplement",
    ] {
        let id = ClaimId(applied(applicant.create(&mut tx, &request(portal)).await.unwrap()).id);
        seed_evidence(&mut tx, id).await;
        sqlx::query("UPDATE claim_applications SET claim_status=$1 WHERE public_id=$2")
            .bind(status)
            .bind(id.0)
            .execute(&mut *tx)
            .await
            .unwrap();
        let decide = |decision: &str, version: i64| {
            serde_json::from_value(json!({"expected_version":version,
            "decision":decision,"reason":"核实申请材料"}))
            .unwrap()
        };
        if status == "verifying" {
            let view = applied(
                admin
                    .decide(&mut tx, id, &decide("request_supplement", 1))
                    .await
                    .unwrap(),
            );
            assert_eq!(view.claim_status, "needs_supplement");
            assert!(view.proof_expires_at.is_some());
            assert!(matches!(
                admin
                    .decide(&mut tx, id, &decide("request_supplement", 2))
                    .await
                    .unwrap(),
                WriteResult::Conflict {
                    code: "STATE_CONFLICT",
                    ..
                }
            ));
        }
        let version = if status == "verifying" { 2 } else { 1 };
        let view = applied(
            admin
                .decide(&mut tx, id, &decide("reject", version))
                .await
                .unwrap(),
        );
        assert_eq!(view.claim_status, "rejected");
        let closed: bool = sqlx::query_scalar(
            "SELECT e.invalidated_at IS NOT NULL AND o.status='failed'
           FROM claim_applications c JOIN claim_email_challenges e ON e.claim_id=c.id
           JOIN orcid_oauth_states o ON o.claim_id=c.id WHERE c.public_id=$1",
        )
        .bind(id.0)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert!(closed);
    }
    tx.rollback().await.unwrap();
}
