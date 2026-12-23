//! 管理员来源、导入及采集任务控制。所有写操作在同一事务完成审计与幂等回执。
mod files;
mod network;
mod pages;
mod sources;
mod tasks;
mod worker;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequestParts, Path, rejection::JsonRejection},
    http::{Method, StatusCode, request::Parts},
    routing::{get, post},
};
pub use network::fetch_registered;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, RequestId, authenticate_request, extract_idempotency_key,
    tx_handoffs::{CollectionTaskTxWriter, ManualSourceTxWriter},
    verify_csrf_header,
};
use share_domain::AuditResult;
use share_storage::{
    AppConfig, AuditLogInput, IdempotencyAcquire, IdempotencyScope, PgTx, VerifiedSession,
    acquire_idempotency, complete_idempotency_in_tx, record_audit_in_tx, release_idempotency,
    sha256_hex,
};
use sqlx::{Row, postgres::PgRow};
use std::sync::Arc;
use uuid::Uuid;
pub use worker::run_scheduler_tick;

pub const MODULE_ID: &str = "02-collection-control";
pub fn collection_task_tx_writer() -> Arc<dyn CollectionTaskTxWriter> {
    Arc::new(worker::Writer)
}
pub fn manual_source_tx_writer() -> Arc<dyn ManualSourceTxWriter> {
    Arc::new(worker::Writer)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/sources", get(pages::sources).post(save))
        .route("/admin/sources/{source_id}", get(sources::get_source))
        .route("/admin/sources/{source_id}/status", post(status))
        .route(
            "/admin/import-files",
            post(files::upload).layer(DefaultBodyLimit::max(files::MAX + 65536)),
        )
        .route("/admin/import-previews", post(preview))
        .route("/admin/collection-tasks", get(pages::tasks).post(create))
        .route("/admin/collection-tasks/{task_id}", get(tasks::get_task))
        .route(
            "/admin/collection-tasks/{task_id}/records",
            get(tasks::records),
        )
        .route("/admin/collection-tasks/{task_id}/stop", post(stop))
        .route("/admin/collection-tasks/{task_id}/resume", post(resume))
}
type Result<T> = std::result::Result<T, AppError>;
type Reply = Result<(StatusCode, Json<Value>)>;
fn invalid(m: &str) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: m.into(),
    }
}
fn conflict() -> AppError {
    AppError::Conflict {
        code: "VERSION_OR_STATE_CONFLICT",
        message: "版本、任务状态或预览绑定已改变".into(),
    }
}
fn unavailable() -> AppError {
    AppError::Unavailable {
        code: "CHANNEL_UNAVAILABLE",
        message: "来源或存储服务不可用".into(),
        retryable: true,
    }
}
fn db(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("对象不存在".into()),
        sqlx::Error::Database(e) if e.is_unique_violation() => conflict(),
        sqlx::Error::Database(e) if e.is_check_violation() => invalid("数据不满足约束"),
        _ => AppError::Internal("database failure".into()),
    }
}
fn ensure(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid("参数不符合采集规则"))
    }
}
fn check_version(actual: i64, v: i64) -> Result<()> {
    ensure(v > 0)?;
    if actual != v {
        return Err(conflict());
    }
    Ok(())
}
fn valid(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= n && !s.contains('\0')
}
fn uuid(s: &str) -> Result<Uuid> {
    let u = Uuid::parse_str(s).map_err(|_| invalid("UUID 格式错误"))?;
    ensure(u.to_string() == s)?;
    Ok(u)
}
fn data_scope(s: &str) -> Result<()> {
    ensure(matches!(s, "real" | "simulated"))
}

struct Admin {
    state: AppState,
    user: VerifiedSession,
    request: String,
    key: String,
}
impl FromRequestParts<AppState> for Admin {
    type Rejection = AppError;
    async fn from_request_parts(p: &mut Parts, state: &AppState) -> Result<Self> {
        let request = p
            .extensions
            .get::<RequestId>()
            .map(|v| v.0.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let ctx = authenticate_request(&state.pool, &p.headers, request.clone()).await?;
        let user = ctx.require_admin()?.clone();
        let key = if p.method == Method::POST {
            verify_csrf_header(&p.headers, &user)?;
            extract_idempotency_key(&p.headers)?
        } else {
            String::new()
        };
        if p.uri.query().is_some()
            && (p.method == Method::POST
                || p.uri.path().contains("/collection-tasks/")
                || p.uri.path().contains("/sources/"))
        {
            return Err(invalid("不支持查询参数"));
        }
        Ok(Self {
            state: state.clone(),
            user,
            request,
            key,
        })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Version {
    expected_version: i64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    expected_version: i64,
    reason: String,
}
type Body<T> = std::result::Result<Json<T>, JsonRejection>;
fn body<T>(b: Body<T>) -> Result<T> {
    b.map(|v| v.0)
        .map_err(|_| invalid("请求字段、类型或格式错误"))
}
enum Change {
    Save(Box<sources::Save>),
    Status(Uuid, sources::Status),
    Upload(files::Upload),
    Preview(files::Preview),
    Create(tasks::Create),
    Stop(Uuid, Stop),
    Resume(Uuid, Version),
}
async fn save(a: Admin, v: Body<sources::Save>) -> Reply {
    a.write(Change::Save(Box::new(body(v)?))).await
}
async fn status(a: Admin, Path(id): Path<String>, v: Body<sources::Status>) -> Reply {
    a.write(Change::Status(uuid(&id)?, body(v)?)).await
}
async fn preview(a: Admin, v: Body<files::Preview>) -> Reply {
    a.write(Change::Preview(body(v)?)).await
}
async fn create(a: Admin, v: Body<tasks::Create>) -> Reply {
    a.write(Change::Create(body(v)?)).await
}
async fn stop(a: Admin, Path(id): Path<String>, v: Body<Stop>) -> Reply {
    a.write(Change::Stop(uuid(&id)?, body(v)?)).await
}
async fn resume(a: Admin, Path(id): Path<String>, v: Body<Version>) -> Reply {
    a.write(Change::Resume(uuid(&id)?, body(v)?)).await
}

impl Admin {
    async fn write(self, c: Change) -> Reply {
        use Change::*;
        let (op, kind, target, status, payload) = match &c {
            Save(v) => (
                "save_source",
                "data_source",
                v.source_id.as_deref().map(uuid).transpose()?,
                200,
                json!(v),
            ),
            Status(id, v) => ("set_source_status", "data_source", Some(*id), 200, json!(v)),
            Upload(v) => (
                "upload_import_file",
                "stored_import_file",
                None,
                201,
                json!([v.format, v.hash]),
            ),
            Preview(v) => (
                "preview_import",
                "import_preview",
                Some(uuid(&v.source_id)?),
                200,
                json!(v),
            ),
            Create(v) => (
                "create_collection_task",
                "collection_task",
                Some(uuid(&v.source_id)?),
                202,
                json!(v),
            ),
            Stop(id, v) => (
                "stop_collection_task",
                "collection_task",
                Some(*id),
                200,
                json!(v),
            ),
            Resume(id, v) => (
                "resume_collection_task",
                "collection_task",
                Some(*id),
                200,
                json!(v),
            ),
        };
        let pool = &self.state.pool;
        let record = match acquire_idempotency(
            pool,
            IdempotencyScope {
                actor_key: &self.user.account_public_id.0.to_string(),
                operation_id: op,
                target_id: &target
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| "new".into()),
                idempotency_key: &self.key,
                request_hash: &sha256_hex(payload.to_string().as_bytes()),
            },
        )
        .await?
        {
            IdempotencyAcquire::Replayed { status, body } => {
                return Ok((
                    StatusCode::from_u16(status).map_err(|_| conflict())?,
                    Json(body),
                ));
            }
            IdempotencyAcquire::Acquired(id) => id,
        };
        let outcome = async {
            let mut tx = pool.begin().await.map_err(db)?;
            let value = match c {
                Save(v) => sources::save(&mut tx, &self.state.config, *v).await?,
                Status(id, v) => sources::status(&mut tx, &self.state.config, id, v).await?,
                Upload(v) => files::store(&mut tx, &self, v).await?,
                Preview(v) => files::preview(&mut tx, &self, v).await?,
                Create(v) => tasks::create(&mut tx, &self, v).await?,
                Stop(id, v) => tasks::stop(&mut tx, id, v).await?,
                Resume(id, v) => tasks::resume(&mut tx, &self, id, v.expected_version).await?,
            };
            let public = ["id", "file_ref", "preview_id"]
                .iter()
                .find_map(|k| value[*k].as_str())
                .map(uuid)
                .transpose()?;
            record_audit_in_tx(
                &mut tx,
                AuditLogInput {
                    actor_kind: "account",
                    actor_account_db_id: Some(self.user.account_db_id),
                    operator_id: None,
                    operation_id: op,
                    target_kind: kind,
                    target_public_id: public,
                    result: AuditResult::Succeeded,
                    before_version: payload["expected_version"].as_i64(),
                    after_version: value["version"].as_i64(),
                    reason: payload["reason"].as_str().map(redact),
                    request_id: &self.request,
                    details: json!({"status":value["status"],"parent_id":value["parent_id"]}),
                },
            )
            .await?;
            complete_idempotency_in_tx(&mut tx, record, status, &value).await?;
            tx.commit().await.map_err(db)?;
            Ok((
                StatusCode::from_u16(status).map_err(|_| conflict())?,
                Json(value),
            ))
        }
        .await;
        if outcome.is_err() {
            release_idempotency(pool, record).await?
        }
        outcome
    }
}
fn redact(s: &str) -> &str {
    if sensitive(s) || s.contains(['@', '=', '?']) {
        "[REDACTED]"
    } else {
        s
    }
}
fn sensitive(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "api_key",
        "apikey",
        "api-key",
        "authorization",
        "cookie",
        "credential",
        "bearer",
        "密钥",
        "密码",
    ]
    .iter()
    .any(|k| s.contains(k))
}
