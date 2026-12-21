use crate::http_support::{self as http, Cursor, Page};
use axum::{
    Extension, Json,
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use share_core::{AppError, AppState, RequestId, authenticate_request};
use share_storage::StorageError;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeadLetterQuery {
    page_size: Option<u16>,
    cursor: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct DeadLetter {
    id: Uuid,
    event_id: Uuid,
    recipient_id: Uuid,
    channel: String,
    status: String,
    attempt_count: i32,
    last_error_code: Option<String>,
    next_attempt_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

pub(crate) async fn list_dead_letters(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
    query: Result<Query<DeadLetterQuery>, QueryRejection>,
) -> Result<Json<Page<DeadLetter>>, AppError> {
    let request = authenticate_request(&state.pool, &headers, request_id).await?;
    let admin = request.require_admin()?;
    let Query(query) =
        query.map_err(|_| http::invalid_input("invalid dead-letter list parameters"))?;
    let size = http::page_size(query.page_size)?;
    let scope = format!("dead_letters:{}", admin.account_public_id.0);
    let cursor = Cursor::read(query.cursor.as_deref(), &scope)?;
    let mut tx = http::read_snapshot(&state.pool).await?;
    let items = sqlx::query_as(r#"
        SELECT a.public_id AS id, n.event_id, r.public_id AS recipient_id, a.channel,
               a.status, a.attempt_number AS attempt_count,
               CASE WHEN a.last_error_code IN (
                   'SMTP_TIMEOUT','SMTP_UNAVAILABLE','SMTP_REJECTED','RECIPIENT_DISABLED','SMTP_INVALID_ADDRESS'
               ) THEN a.last_error_code END AS last_error_code,
               NULL::timestamptz AS next_attempt_at, a.created_at
        FROM notification_delivery_attempts a
        JOIN notifications n ON n.id = a.notification_id
        JOIN accounts r ON r.id = a.recipient_account_id
        WHERE a.is_latest AND a.status = 'dead'
          AND ($1::timestamptz IS NULL OR a.created_at < $1 OR (a.created_at = $1 AND a.public_id > $2))
        ORDER BY a.created_at DESC, a.public_id ASC LIMIT $3
    "#).bind(cursor.as_ref().map(|c| c.at)).bind(cursor.as_ref().map(|c| c.id))
       .bind(i64::from(size) + 1).fetch_all(&mut *tx).await.map_err(StorageError::Db)?;
    let total = match cursor {
        Some(cursor) => cursor.total,
        None => sqlx::query_scalar(
            "SELECT count(*) FROM notification_delivery_attempts WHERE is_latest AND status = 'dead'",
        ).fetch_one(&mut *tx).await.map_err(StorageError::Db)?,
    };
    tx.commit().await.map_err(StorageError::Db)?;
    http::page(items, size, total, scope, |item: &DeadLetter| {
        (item.created_at, item.id)
    })
}
