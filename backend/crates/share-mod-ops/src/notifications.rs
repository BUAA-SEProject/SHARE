use crate::http_support::{self as http, Cursor, Page};
use axum::{
    Extension, Json,
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    http::HeaderMap,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, RequestId, authenticate_request, extract_idempotency_key,
    verify_csrf_header,
};
use share_domain::AuditResult;
use share_storage::{AuditLogInput, IdempotencyAcquire, StorageError, record_audit_in_tx};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filters {
    unread_only: Option<bool>,
    page_size: Option<u16>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    notification_id: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct Notification {
    id: Uuid,
    event_id: Uuid,
    recipient_id: Uuid,
    summary: String,
    target_type: String,
    target_id: Uuid,
    created_at: DateTime<Utc>,
    read_at: Option<DateTime<Utc>>,
}

pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
    query: Result<Query<Filters>, QueryRejection>,
) -> Result<Json<Page<Notification>>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request_id).await?;
    let actor = ctx.require_session()?;
    let Query(query) = query.map_err(|_| http::invalid_input("invalid notification parameters"))?;
    let size = http::page_size(query.page_size)?;
    let unread = query.unread_only.unwrap_or(false);
    let scope = format!("notifications:{}:{unread}", actor.account_public_id.0);
    let cursor = Cursor::read(query.cursor.as_deref(), &scope)?;
    let mut tx = http::read_snapshot(&state.pool).await?;
    let items = sqlx::query_as(
        r#"
        SELECT public_id AS id, event_id, $2 AS recipient_id, summary,
               COALESCE(target_kind, '') AS target_type,
               COALESCE(target_public_id, '00000000-0000-0000-0000-000000000000') AS target_id,
               created_at, read_at
        FROM notifications
        WHERE recipient_account_id = $1 AND (NOT $3 OR read_at IS NULL)
          AND ($4::timestamptz IS NULL OR created_at < $4 OR (created_at = $4 AND public_id > $5))
        ORDER BY created_at DESC, public_id ASC LIMIT $6
    "#,
    )
    .bind(actor.account_db_id)
    .bind(actor.account_public_id.0)
    .bind(unread)
    .bind(cursor.as_ref().map(|c| c.at))
    .bind(cursor.as_ref().map(|c| c.id))
    .bind(i64::from(size) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(StorageError::Db)?;
    let total = match cursor {
        Some(cursor) => cursor.total,
        None => sqlx::query_scalar("SELECT count(*) FROM notifications WHERE recipient_account_id = $1 AND (NOT $2 OR read_at IS NULL)")
            .bind(actor.account_db_id).bind(unread).fetch_one(&mut *tx).await.map_err(StorageError::Db)?,
    };
    tx.commit().await.map_err(StorageError::Db)?;
    http::page(items, size, total, scope, |n: &Notification| {
        (n.created_at, n.id)
    })
}

pub(crate) async fn mark_read(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
    path: Result<Path<Target>, PathRejection>,
) -> Result<Json<Value>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request_id).await?;
    let actor = ctx.require_session()?;
    verify_csrf_header(&headers, actor)?;
    let key = extract_idempotency_key(&headers)?;
    let Path(target) = path.map_err(|_| http::invalid_input("invalid notification id"))?;
    let target = http::public_id(&target.notification_id)?;
    let acquisition = http::begin_write(
        &state.pool,
        actor.account_public_id.0,
        "read_notification",
        target,
        &key,
        b"",
    )
    .await?;
    let id = match acquisition {
        IdempotencyAcquire::Replayed { body, .. } => return Ok(Json(body)),
        IdempotencyAcquire::Acquired(id) => id,
    };
    let result = async {
        let mut tx = state.pool.begin().await.map_err(StorageError::Db)?;
        let already_read: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
            "SELECT read_at FROM notifications WHERE public_id = $1 AND recipient_account_id = $2 FOR UPDATE"
        ).bind(target).bind(actor.account_db_id).fetch_optional(&mut *tx).await.map_err(StorageError::Db)?;
        let already_read = already_read.ok_or_else(|| AppError::NotFound("notification not found".into()))?;
        if already_read.is_none() {
            sqlx::query("UPDATE notifications SET read_at = now() WHERE public_id = $1")
                .bind(target).execute(&mut *tx).await.map_err(StorageError::Db)?;
            record_audit_in_tx(&mut tx, AuditLogInput {
                actor_kind: "account", actor_account_db_id: Some(actor.account_db_id), operator_id: None,
                operation_id: "read_notification", target_kind: "notification", target_public_id: Some(target),
                result: AuditResult::Succeeded, before_version: None, after_version: None, reason: None,
                request_id: &ctx.request_id, details: json!({"actor_role": if actor.is_admin { "admin" } else { "user" }}),
            }).await?;
        }
        let row: Notification = sqlx::query_as(r#"
            SELECT public_id AS id, event_id, $2 AS recipient_id, summary,
                   COALESCE(target_kind, '') AS target_type,
                   COALESCE(target_public_id, '00000000-0000-0000-0000-000000000000') AS target_id,
                   created_at, read_at FROM notifications WHERE public_id = $1
        "#).bind(target).bind(actor.account_public_id.0).fetch_one(&mut *tx).await.map_err(StorageError::Db)?;
        let body = json!(row);
        http::commit_write(tx, id, &body).await?;
        Ok(body)
    }.await;
    http::finish_write(&state.pool, id, result).await
}
