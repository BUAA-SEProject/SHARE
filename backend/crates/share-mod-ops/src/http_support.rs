use axum::{Json, http::StatusCode};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use share_core::AppError;
use share_storage::{
    IdempotencyAcquire, IdempotencyScope, PgTx, StorageError, acquire_idempotency,
    complete_idempotency_in_tx, release_idempotency, sha256_hex,
};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cursor {
    pub at: DateTime<Utc>,
    pub id: Uuid,
    pub total: i64,
    pub scope: String,
}

impl Cursor {
    pub fn read(encoded: Option<&str>, scope: &str) -> Result<Option<Self>, AppError> {
        encoded
            .map(|text| {
                let invalid = || invalid_input("invalid cursor");
                if text.len() > 1024 {
                    return Err(invalid());
                }
                let bytes = hex::decode(text).map_err(|_| invalid())?;
                let cursor: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                if cursor.scope != scope || cursor.total < 0 {
                    return Err(invalid());
                }
                Ok(cursor)
            })
            .transpose()
    }
}

#[derive(Serialize)]
pub(crate) struct Page<T> {
    items: Vec<T>,
    next_cursor: Option<String>,
    page_size: u16,
    total: i64,
}

pub(crate) fn page<T>(
    mut items: Vec<T>,
    page_size: u16,
    total: i64,
    scope: String,
    position: impl FnOnce(&T) -> (DateTime<Utc>, Uuid),
) -> Result<Json<Page<T>>, AppError> {
    let next_cursor = if items.len() > usize::from(page_size) {
        items.pop();
        let (at, id) = position(items.last().expect("nonzero page size"));
        Some(hex::encode(
            serde_json::to_vec(&Cursor {
                at,
                id,
                total,
                scope,
            })
            .map_err(|_| AppError::Internal("cursor serialization failed".into()))?,
        ))
    } else {
        None
    };
    Ok(Json(Page {
        items,
        next_cursor,
        page_size,
        total,
    }))
}

pub(crate) fn page_size(value: Option<u16>) -> Result<u16, AppError> {
    let size = value.unwrap_or(20);
    if (1..=50).contains(&size) {
        Ok(size)
    } else {
        Err(invalid_input("page_size must be between 1 and 50"))
    }
}

pub(crate) async fn read_snapshot(pool: &PgPool) -> Result<PgTx<'_>, AppError> {
    let mut tx = pool.begin().await.map_err(StorageError::Db)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(StorageError::Db)?;
    Ok(tx)
}

pub(crate) fn invalid_input(message: &str) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: message.into(),
    }
}

pub(crate) fn public_id(value: &str) -> Result<Uuid, AppError> {
    value
        .parse::<Uuid>()
        .ok()
        .filter(|id| id.to_string() == value)
        .ok_or_else(|| invalid_input("expected a lowercase UUID"))
}

pub(crate) async fn begin_write(
    pool: &PgPool,
    actor: Uuid,
    operation: &str,
    target: Uuid,
    key: &str,
    payload: &[u8],
) -> Result<IdempotencyAcquire, AppError> {
    Ok(acquire_idempotency(
        pool,
        IdempotencyScope {
            actor_key: &actor.to_string(),
            operation_id: operation,
            target_id: &target.to_string(),
            idempotency_key: key,
            request_hash: &sha256_hex(payload),
        },
    )
    .await?)
}

pub(crate) async fn finish_write(
    pool: &PgPool,
    id: i64,
    result: Result<Value, AppError>,
) -> Result<Json<Value>, AppError> {
    if result.is_err() {
        release_idempotency(pool, id).await?;
    }
    result.map(Json)
}

pub(crate) async fn commit_write(mut tx: PgTx<'_>, id: i64, body: &Value) -> Result<(), AppError> {
    complete_idempotency_in_tx(&mut tx, id, StatusCode::OK.as_u16(), body).await?;
    tx.commit().await.map_err(StorageError::Db)?;
    Ok(())
}
