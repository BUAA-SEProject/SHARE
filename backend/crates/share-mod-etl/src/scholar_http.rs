use axum::{
    Json,
    extract::{Extension, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, RequestId, authenticate_request, extract_idempotency_key,
    verify_csrf_header,
};
use share_domain::{
    AccountId, AuditResult, OutboxConsumer,
    outbox_events::{PRIORITY_NORMAL, event_type, object_kind},
};
use share_storage::{
    AuditLogInput, IdempotencyAcquire, IdempotencyScope, OutboxEventInput, PgTx, StorageError,
    acquire_idempotency, complete_idempotency_in_tx, publish_outbox_in_tx, record_audit_in_tx,
    release_idempotency, sha256_hex,
};
use sqlx::{Acquire, PgPool};

use crate::scholar_input::{CreateScholarInput, invalid_input};
use crate::scholar_store::{CreatedScholar, insert_scholar};

const OPERATION: &str = "create_scholar";
type Reply = (StatusCode, Value);

pub(crate) async fn create_scholar(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<CreateScholarInput>, JsonRejection>,
) -> Result<Response, AppError> {
    let context = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = context.require_session()?;
    let actor = Actor {
        account_id: session.account_db_id,
        is_admin: session.is_admin,
        request_id: &context.request_id,
    };
    if let Err(denied) = context.require_admin() {
        let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
        audit(&mut tx, &actor, None, "admin_required").await?;
        tx.commit().await.map_err(StorageError::from)?;
        return Err(denied);
    }
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    input.validate()?;
    let key = extract_idempotency_key(&headers)?;
    let (status, mut body) = create_idempotently(
        &state.pool,
        session.account_public_id,
        &key,
        &input,
        async |tx, input| create_in_tx(tx, input, &actor).await,
    )
    .await?;
    if status.is_client_error() {
        // Cached conflicts carry the original trace, never replay it to another request.
        body["request_id"] = Value::String(context.request_id);
    }
    Ok((status, Json(body)).into_response())
}

async fn create_idempotently(
    pool: &PgPool,
    actor: AccountId,
    key: &str,
    input: &CreateScholarInput,
    create: impl AsyncFnOnce(&mut PgTx<'_>, &CreateScholarInput) -> Result<Reply, AppError>,
) -> Result<Reply, AppError> {
    // Struct serialization fixes object field order without sorting arrays or
    // replacing the original source_author_key with its shorter storage value.
    let bytes = serde_json::to_vec(input)
        .map_err(|_| AppError::Internal("cannot encode scholar request".into()))?;
    let actor_key = format!("acc:{}", actor.into_inner());
    let hash = sha256_hex(&bytes);
    let scope = IdempotencyScope {
        actor_key: &actor_key,
        operation_id: OPERATION,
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
        let (status, body) = create(&mut tx, input).await?;
        complete_idempotency_in_tx(&mut tx, record_id, status.as_u16(), &body).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok((status, body))
    }
    .await;
    if result.is_err() {
        release_idempotency(pool, record_id).await?;
    }
    result
}

async fn create_in_tx(
    tx: &mut PgTx<'_>,
    input: &CreateScholarInput,
    actor: &Actor<'_>,
) -> Result<Reply, AppError> {
    // A mapping conflict can follow a successful scholar INSERT. Roll back
    // these changes before recording and caching the failed business decision.
    let mut changes = tx.begin().await.map_err(StorageError::from)?;
    let created = match insert_scholar(&mut changes, input).await {
        Ok(created) => {
            changes.commit().await.map_err(StorageError::from)?;
            created
        }
        Err(err @ AppError::Conflict { .. }) => {
            changes.rollback().await.map_err(StorageError::from)?;
            audit(tx, actor, None, "version_or_state_conflict").await?;
            let body = serde_json::to_value(err.to_response(actor.request_id))
                .map_err(|_| AppError::Internal("cannot encode conflict".into()))?;
            return Ok((StatusCode::CONFLICT, body));
        }
        Err(err) => return Err(err),
    };

    let body = created.response(tx, input).await?;
    let published = created.status == "published";
    audit(
        tx,
        actor,
        Some(&created),
        if published {
            "institution_page_confirmed"
        } else {
            "source_author_candidate"
        },
    )
    .await?;
    if published {
        publish_outbox_in_tx(
            tx,
            OutboxEventInput {
                object_kind: object_kind::SCHOLAR,
                object_public_id: created.id.into_inner(),
                object_version: created.version,
                event_type: event_type::SCHOLAR_UPSERTED,
                priority: PRIORITY_NORMAL,
                payload: json!({"data_scope":created.data_scope, "claim_state":"unclaimed"}),
                consumers: &[
                    OutboxConsumer::SearchProjector,
                    OutboxConsumer::StatsProjector,
                ],
            },
        )
        .await?;
    }
    Ok((StatusCode::CREATED, body))
}

struct Actor<'a> {
    account_id: i64,
    is_admin: bool,
    request_id: &'a str,
}

async fn audit(
    tx: &mut PgTx<'_>,
    actor: &Actor<'_>,
    created: Option<&CreatedScholar>,
    reason: &'static str,
) -> Result<(), AppError> {
    record_audit_in_tx(
        tx,
        AuditLogInput {
            actor_kind: "account",
            actor_account_db_id: Some(actor.account_id),
            operator_id: None,
            operation_id: OPERATION,
            target_kind: object_kind::SCHOLAR,
            target_public_id: created.map(|s| s.id.into_inner()),
            result: if created.is_some() {
                AuditResult::Succeeded
            } else {
                AuditResult::Failed
            },
            before_version: None,
            after_version: created.map(|s| s.version),
            reason: Some(reason),
            request_id: actor.request_id,
            details: json!({"role": if actor.is_admin { "admin" } else { "researcher" }}),
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
#[path = "scholar_tests.rs"]
mod tests;

fn map_json_rejection(rejection: JsonRejection) -> AppError {
    if matches!(rejection, JsonRejection::JsonSyntaxError(_)) {
        return AppError::BadRequest {
            code: "INVALID_JSON",
            message: "malformed JSON body".into(),
        };
    }
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return AppError::PayloadTooLarge("scholar request body is too large".to_string());
    }
    invalid_input("expected a JSON body matching the scholar creation contract")
}
