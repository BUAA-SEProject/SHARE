use axum::{
    Json,
    extract::{Extension, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use share_core::{
    AppError, AppState, RequestId, authenticate_request, extract_idempotency_key,
    verify_csrf_header,
};
use share_domain::AccountId;
use share_storage::{
    IdempotencyAcquire, IdempotencyScope, PgTx, StorageError, acquire_idempotency,
    complete_idempotency_in_tx, release_idempotency, sha256_hex,
};
use sqlx::PgPool;

use crate::scholar_input::{CreateScholarInput, invalid_input};

pub(crate) async fn create_scholar(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<CreateScholarInput>, JsonRejection>,
) -> Result<Response, AppError> {
    let context = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = context.require_admin()?;
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    input.validate()?;
    let key = extract_idempotency_key(&headers)?;
    let (status, body) = create_idempotently(
        &state.pool,
        session.account_public_id,
        &key,
        &input,
        create_in_tx,
    )
    .await?;
    Ok((status, Json(body)).into_response())
}

async fn create_idempotently(
    pool: &PgPool,
    actor: AccountId,
    key: &str,
    input: &CreateScholarInput,
    create: impl AsyncFnOnce(&mut PgTx<'_>, &CreateScholarInput) -> Result<Value, AppError>,
) -> Result<(StatusCode, Value), AppError> {
    // Struct serialization fixes object field order without sorting arrays or
    // replacing the original source_author_key with its shorter storage value.
    let bytes = serde_json::to_vec(input)
        .map_err(|_| AppError::Internal("cannot encode scholar request".into()))?;
    let actor_key = format!("acc:{}", actor.into_inner());
    let hash = sha256_hex(&bytes);
    let scope = IdempotencyScope {
        actor_key: &actor_key,
        operation_id: "create_scholar",
        target_id: "",
        idempotency_key: key,
        request_hash: &hash,
    };
    let record_id = match acquire_idempotency(pool, scope).await? {
        IdempotencyAcquire::Replayed { status, body } => {
            let status = StatusCode::from_u16(status)
                .map_err(|_| AppError::Internal("invalid stored response status".into()))?;
            return Ok((status, body));
        }
        IdempotencyAcquire::Acquired(id) => id,
    };

    // Drop the transaction (including on a failed begin/commit) before asking
    // the pool for a connection to release the in-progress reservation.
    let result = async {
        let mut tx = pool.begin().await.map_err(StorageError::from)?;
        let body = create(&mut tx, input).await?;
        complete_idempotency_in_tx(&mut tx, record_id, StatusCode::CREATED.as_u16(), &body).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok((StatusCode::CREATED, body))
    }
    .await;
    if result.is_err() {
        release_idempotency(pool, record_id).await?;
    }
    result
}

async fn create_in_tx(tx: &mut PgTx<'_>, input: &CreateScholarInput) -> Result<Value, AppError> {
    let _scholar = crate::scholar_store::insert_scholar(tx, input).await?;
    // H7 must publish and audit in this transaction before it may commit.
    Err(unavailable())
}

fn unavailable() -> AppError {
    AppError::Unavailable {
        code: "SCHOLAR_CREATE_UNAVAILABLE",
        message: "Scholar creation is unavailable".to_string(),
        retryable: false,
    }
}

#[cfg(test)]
#[path = "scholar_tests.rs"]
mod tests;

fn map_json_rejection(rejection: JsonRejection) -> AppError {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return AppError::PayloadTooLarge("scholar request body is too large".to_string());
    }
    invalid_input("expected a JSON body matching the scholar creation contract")
}
