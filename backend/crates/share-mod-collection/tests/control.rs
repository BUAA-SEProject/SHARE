//! 专用空测试库中运行。账号与会话仅作测试前置，业务代码无这些表的写权限。
use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::{Value, json};
use share_core::{
    AppState, request_id_and_no_store_middleware,
    tx_handoffs::{BatchProgressUpdate, TaskFailureUpdate, TxServices},
};
use share_domain::TaskId;
use share_mod_collection::*;
use share_storage::{AppConfig, sha256_hex};
use tower::ServiceExt;
use uuid::Uuid;

struct Api {
    state: AppState,
    app: Router,
    session: String,
    csrf: String,
}
impl Api {
    async fn start() -> Self {
        let mut cfg = AppConfig::from_env().unwrap();
        cfg.openalex_api_key = None;
        cfg.openalex_configured = false;
        let pool = share_storage::connect_pg_pool(&cfg.database_url, 6)
            .await
            .unwrap();
        share_storage::ensure_initial_schema(&pool).await.unwrap();
        let session = Uuid::new_v4().to_string();
        let csrf = Uuid::new_v4().to_string();
        let name = format!("test{}", &session[..8]);
        sqlx::query("WITH a AS (INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash,status,is_admin) VALUES($1,$1,$1,$2,$2,'unused','active',true) RETURNING id) INSERT INTO sessions(account_id,secret_hash,csrf_token_hash,idle_expires_at,absolute_expires_at) SELECT id,$3,$4,now()+interval '15 minutes',now()+interval '1 hour' FROM a")
 .bind(&name).bind(format!("{name}@example.invalid")).bind(sha256_hex(session.as_bytes())).bind(sha256_hex(csrf.as_bytes())).execute(&pool).await.unwrap();
        let mut services = TxServices::unimplemented();
        services.collection_task = collection_task_tx_writer();
        services.manual_source = manual_source_tx_writer();
        let state = AppState::with_tx_services(pool, cfg, services);
        let app = Router::new()
            .nest("/api/v1", router())
            .layer(axum::middleware::from_fn(
                request_id_and_no_store_middleware,
            ))
            .with_state(state.clone());
        Self {
            state,
            app,
            session,
            csrf,
        }
    }
    async fn request(&self, path: &str, data: Option<String>, key: Uuid, expected: u16) -> Value {
        let req = Request::builder()
            .method(if data.is_some() { "POST" } else { "GET" })
            .uri(format!("/api/v1/admin/{path}"))
            .header("cookie", format!("share_session={}", self.session))
            .header("x-csrf-token", &self.csrf)
            .header("idempotency-key", key.to_string())
            .header(
                "content-type",
                if path == "import-files" {
                    "multipart/form-data; boundary=abc"
                } else {
                    "application/json"
                },
            )
            .body(Body::from(data.unwrap_or_default()))
            .unwrap();
        let response = self.app.clone().oneshot(req).await.unwrap();
        let status = response.status().as_u16();
        let value: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(status, expected, "{path}: {}", value["code"]);
        value
    }
    async fn post(&self, path: &str, v: Value, status: u16) -> Value {
        self.request(path, Some(v.to_string()), Uuid::new_v4(), status)
            .await
    }
    async fn get(&self, path: &str) -> Value {
        self.request(path, None, Uuid::new_v4(), 200).await
    }
    async fn source(&self, host: &str) -> String {
        let api = !host.is_empty();
        let v=self.post("sources",json!({"source_spec":{"name":if api{host}else{"offline"},"kind":if api{"api"}else{"file"},
 "allowed_types":["paper"],"entrypoints":if api{vec![format!("https://{host}/works")]}else{vec![]},"allowed_hosts":if api{vec![host]}else{Vec::<&str>::new()},
 "use_basis":"public","credential_ref":null,"mapping_version":"v1","schedule":null,"budget":{"requests_per_minute":10,"daily_requests":100,"timeout_seconds":10}},"reason":"test","expected_version":0}),200).await;
        assert_eq!(v["status"], "disabled");
        v["id"].as_str().unwrap().to_owned()
    }
    async fn enable(&self, id: &str, status: u16) {
        self.post(
            &format!("sources/{id}/status"),
            json!({"source_status":"enabled","reason":"test","expected_version":1}),
            status,
        )
        .await;
    }
    async fn lease(&self, id: Uuid) -> (i64, Uuid) {
        sqlx::query_as("SELECT execution_version,lease_token FROM collection_tasks WHERE public_id=$1 AND status='running'").bind(id).fetch_one(&self.state.pool).await.unwrap()
    }
}
fn task(id: &str) -> Value {
    json!({"source_id":id,"scope":{},"data_scope":"real","mapping_version":"v1","batch_size":100})
}
fn uid(v: &Value) -> Uuid {
    serde_json::from_value(v.clone()).unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL 17 database"]
async fn ac05_07_35_54_control() {
    let api = Api::start().await;
    let alex = api.source("api.openalex.org").await;
    api.enable(&alex, 422).await;
    api.post("collection-tasks", task(&alex), 422).await;
    let source = api.source("api.crossref.org").await;
    api.post("collection-tasks", task(&source), 422).await;
    api.enable(&source, 200).await;
    api.enable(&source, 409).await;
    let page = api.get("sources?page_size=1").await;
    let next = api
        .get(&format!(
            "sources?page_size=1&cursor={}",
            page["next_cursor"].as_str().unwrap()
        ))
        .await;
    assert_ne!(page["items"][0]["id"], next["items"][0]["id"]);
    let mut bad = task(&source);
    bad["scope"] = json!({"url":"https://127.0.0.1/works"});
    api.post("collection-tasks", bad, 422).await;
    let created = api.post("collection-tasks", task(&source), 202).await;
    api.post("collection-tasks", task(&source), 409).await;
    let id = uid(&created["id"]);
    run_scheduler_tick(&api.state).await.unwrap();
    let (version, lease) = api.lease(id).await;
    let svc = &api.state.tx_services;
    let mut tx = api.state.pool.begin().await.unwrap();
    let manual = svc
        .manual_source
        .ensure_manual_public_source(&mut tx, "public")
        .await
        .unwrap();
    assert_eq!(
        manual,
        svc.manual_source
            .ensure_manual_public_source(&mut tx, "public")
            .await
            .unwrap()
    );
    let update = BatchProgressUpdate {
        task_id: TaskId(id),
        expected_execution_version: version,
        lease_token: lease,
        processed_delta: 2,
        new_delta: 1,
        updated_delta: 0,
        duplicate_delta: 0,
        quarantined_delta: 1,
        quarantine_reason_counts_delta: json!({"bad":1}),
        auxiliary_entity_counts_delta: json!({"author":2}),
        next_cursor: Some(json!({"offset":4})),
    };
    for _ in 0..2 {
        svc.collection_task
            .commit_batch_progress(&mut tx, update.clone())
            .await
            .unwrap()
    }
    tx.commit().await.unwrap();
    let path = format!("collection-tasks/{id}");
    let detail = api.get(&path).await;
    assert_eq!(detail["processed_count"], 4);
    assert_eq!(detail["auxiliary_entity_counts"]["author"], 4);
    assert_eq!(detail["quarantine_reason_counts"]["bad"], 2);
    let stopped = api
        .post(
            &format!("{path}/stop"),
            json!({"expected_version":detail["version"],"reason":"stop"}),
            200,
        )
        .await;
    let mut tx = api.state.pool.begin().await.unwrap();
    assert!(
        svc.collection_task
            .commit_batch_progress(&mut tx, update)
            .await
            .is_err()
    );
    assert!(
        svc.collection_task
            .mark_task_succeeded(&mut tx, TaskId(id), version, lease)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    let child = api
        .post(
            &format!("{path}/resume"),
            json!({"expected_version":stopped["version"]}),
            200,
        )
        .await;
    assert_eq!(uid(&child["parent_id"]), id);
    assert_ne!(uid(&child["id"]), id);
    assert_eq!(child["cursor"], "***");
    let cid = uid(&child["id"]);
    run_scheduler_tick(&api.state).await.unwrap();
    sqlx::query("UPDATE collection_tasks SET lease_until=now()-interval '1 hour',cursor_state=$2 WHERE public_id=$1").bind(cid).bind(json!({"expired":true,"record_time":"2025-01-10T00:00:00Z"})).execute(&api.state.pool).await.unwrap();
    run_scheduler_tick(&api.state).await.unwrap();
    let list = api
        .get(&format!("collection-tasks?source_id={source}"))
        .await;
    assert_eq!(list["total"], 3);
    assert_eq!(list["items"][1]["status"], "失败");
    let rid = uid(&list["items"][0]["id"]);
    let cursor: Value =
        sqlx::query_scalar("SELECT cursor_state FROM collection_tasks WHERE public_id=$1")
            .bind(rid)
            .fetch_one(&api.state.pool)
            .await
            .unwrap();
    assert_eq!(cursor["from"], "2025-01-03T00:00:00Z");
    let (ver, token) = api.lease(rid).await;
    let mut tx = api.state.pool.begin().await.unwrap();
    svc.collection_task
        .mark_task_failed_or_retrying(
            &mut tx,
            TaskFailureUpdate {
                task_id: TaskId(rid),
                expected_execution_version: ver,
                lease_token: token,
                retryable: true,
                error_code: "HTTP_503".into(),
                error_message: "retry".into(),
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        api.get(&format!("collection-tasks/{rid}")).await["status"],
        "重试"
    );
    api.post(
        &format!("sources/{source}/status"),
        json!({"source_status":"disabled","reason":"test","expected_version":2}),
        200,
    )
    .await;
    assert_eq!(
        api.get(&format!("collection-tasks/{rid}")).await["status"],
        "已停止"
    );
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL and private test S3 bucket"]
async fn ac32_40_import() {
    let api = Api::start().await;
    let source = api.source("").await;
    api.enable(&source, 200).await;
    let data = "--abc\r\nContent-Disposition: form-data; name=\"declared_format\"\r\n\r\njsonl\r\n--abc\r\nContent-Disposition: form-data; name=\"file_bytes\"; filename=\"x.jsonl\"\r\n\r\n{\"kind\":\"paper\",\"title\":\"hello\"}\nbad\r\n--abc--\r\n";
    let file = api
        .request("import-files", Some(data.into()), Uuid::new_v4(), 201)
        .await;
    let input = json!({"file_ref":file["file_ref"],"source_id":source,"data_scope":"real","mapping_version":"v1"});
    let preview = api.post("import-previews", input.clone(), 200).await;
    assert_eq!(preview["invalid_rows"], 1);
    let mut v = task(&source);
    api.post("collection-tasks", v.clone(), 422).await;
    v["preview_id"] = preview["preview_id"].clone();
    v["scope"]["file_ref"] = json!(Uuid::new_v4());
    api.post("collection-tasks", v.clone(), 409).await;
    v["scope"] = json!({});
    v["mapping_version"] = json!("v2");
    api.post("collection-tasks", v.clone(), 409).await;
    v["mapping_version"] = json!("v1");
    sqlx::query("UPDATE import_previews SET expires_at=now() WHERE public_id=$1")
        .bind(uid(&preview["preview_id"]))
        .execute(&api.state.pool)
        .await
        .unwrap();
    api.post("collection-tasks", v.clone(), 410).await;
    v["preview_id"] = api.post("import-previews", input, 200).await["preview_id"].clone();
    let key = Uuid::new_v4();
    let first = api
        .request("collection-tasks", Some(v.to_string()), key, 202)
        .await;
    assert_eq!(
        first,
        api.request("collection-tasks", Some(v.to_string()), key, 202)
            .await
    );
    api.post("collection-tasks", v, 409).await;
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL 17 database"]
async fn schedule_once_and_complete() {
    let api = Api::start().await;
    let source = api.source("api.crossref.org").await;
    let id = Uuid::parse_str(&source).unwrap();
    sqlx::query("UPDATE data_sources SET schedule=$2,updated_at=now()-interval '2 minutes' WHERE public_id=$1").bind(id).bind(json!({"cron":"* * * * *","timezone":"Asia/Shanghai"})).execute(&api.state.pool).await.unwrap();
    run_scheduler_tick(&api.state).await.unwrap();
    let path = format!("collection-tasks?source_id={source}");
    assert_eq!(api.get(&path).await["total"], 0);
    api.enable(&source, 200).await;
    sqlx::query("UPDATE data_sources SET updated_at=now()-interval '2 minutes' WHERE public_id=$1")
        .bind(id)
        .execute(&api.state.pool)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        run_scheduler_tick(&api.state),
        run_scheduler_tick(&api.state)
    );
    a.unwrap();
    b.unwrap();
    let list = api.get(&path).await;
    assert_eq!(list["total"], 1);
    let tid = uid(&list["items"][0]["id"]);
    let (ver, token) = api.lease(tid).await;
    let mut tx = api.state.pool.begin().await.unwrap();
    let writer = &api.state.tx_services.collection_task;
    assert!(
        writer
            .mark_task_succeeded(&mut tx, TaskId(tid), ver, Uuid::new_v4())
            .await
            .is_err()
    );
    writer
        .mark_task_succeeded(&mut tx, TaskId(tid), ver, token)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(api.get(&path).await["items"][0]["status"], "成功");
    api.post(
        &format!("sources/{source}/status"),
        json!({"source_status":"disabled","reason":"done","expected_version":2}),
        200,
    )
    .await;
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL 17 database"]
async fn administrator_and_input_checks() {
    let mut api = Api::start().await;
    api.post("sources", json!({"extra":true}), 422).await;
    api.request("sources?cursor=invalid", None, Uuid::new_v4(), 400)
        .await;
    api.csrf = Uuid::new_v4().to_string();
    api.post("sources", json!({}), 403).await;
    api.session = Uuid::new_v4().to_string();
    api.request("sources", None, Uuid::new_v4(), 401).await;
}
