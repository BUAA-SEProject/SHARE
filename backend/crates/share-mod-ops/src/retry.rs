use crate::http_support as http;
use axum::{
    Extension, Json,
    extract::{
        Path, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, RequestId, authenticate_request, extract_idempotency_key,
    verify_csrf_header,
};
use share_domain::{
    AuditResult, OutboxConsumer,
    outbox_events::{PRIORITY_NORMAL, event_type, object_kind},
};
use share_storage::{
    AuditLogInput, IdempotencyAcquire, OutboxEventInput, StorageError, publish_outbox_in_tx,
    record_audit_in_tx,
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    delivery_attempt_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    reason: String,
}

#[derive(sqlx::FromRow)]
struct OldAttempt {
    id: i64,
    notification_id: i64,
    notification_public_id: Uuid,
    event_id: Uuid,
    template_code: String,
    recipient_id: i64,
    recipient_public_id: Uuid,
    recipient_status: String,
    is_latest: bool,
    status: String,
    attempt_number: i32,
}

pub(crate) async fn retry(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
    path: Result<Path<Target>, PathRejection>,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Response, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request_id).await?;
    let actor = ctx.require_admin()?;
    verify_csrf_header(&headers, actor)?;
    let key = extract_idempotency_key(&headers)?;
    let Path(target) = path.map_err(|_| http::invalid_input("invalid delivery attempt id"))?;
    let target = http::public_id(&target.delivery_attempt_id)?;
    let Json(body) = body.map_err(|_| http::invalid_input("reason is required"))?;
    let reason = body.reason.trim();
    if reason.is_empty() || body.reason.chars().count() > 1000 {
        return Err(http::invalid_input(
            "reason must contain 1 to 1000 characters",
        ));
    }
    let acquisition = http::begin_write(
        &state.pool,
        actor.account_public_id.0,
        "retry_dead_letter",
        target,
        &key,
        reason.as_bytes(),
    )
    .await?;
    let idempotency_id = match acquisition {
        IdempotencyAcquire::Replayed { status, mut body } => {
            if status == 409 {
                body["request_id"] = json!(ctx.request_id);
            }
            return Ok((
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                Json(body),
            )
                .into_response());
        }
        IdempotencyAcquire::Acquired(id) => id,
    };
    let result = async {
        let mut tx = state.pool.begin().await.map_err(StorageError::Db)?;
        let old: Option<OldAttempt> = sqlx::query_as(r#"
            SELECT a.id, a.notification_id, n.public_id AS notification_public_id, n.event_id, n.template_code,
                   a.recipient_account_id AS recipient_id, r.public_id AS recipient_public_id,
                   r.status AS recipient_status, a.is_latest, a.status, a.attempt_number
            FROM notification_delivery_attempts a
            JOIN notifications n ON n.id = a.notification_id
            JOIN accounts r ON r.id = a.recipient_account_id
            WHERE a.public_id = $1 FOR UPDATE OF a
        "#).bind(target).fetch_optional(&mut *tx).await.map_err(StorageError::Db)?;
        let conflict = || AppError::Conflict { code: "STATE_CONFLICT", message: "attempt is not a retryable latest dead letter".into() };
        let old = old.ok_or_else(conflict)?;
        if !old.is_latest || old.status != "dead" || old.recipient_status == "disabled" {
            record_audit_in_tx(&mut tx, AuditLogInput {
                actor_kind: "account", actor_account_db_id: Some(actor.account_db_id), operator_id: None,
                operation_id: "retry_dead_letter", target_kind: "delivery_attempt", target_public_id: Some(target),
                result: AuditResult::Failed, before_version: Some(i64::from(old.attempt_number)),
                after_version: None, reason: Some("delivery_state_conflict"), request_id: &ctx.request_id,
                details: json!({"actor_role": "admin"}),
            }).await?;
            let error = conflict().to_response(ctx.request_id.clone());
            let body = json!(error);
            share_storage::complete_idempotency_in_tx(&mut tx, idempotency_id, 409, &body).await?;
            tx.commit().await.map_err(StorageError::Db)?;
            return Ok((StatusCode::CONFLICT, body));
        }
        sqlx::query("UPDATE notification_delivery_attempts SET is_latest = false WHERE id = $1")
            .bind(old.id).execute(&mut *tx).await.map_err(StorageError::Db)?;
        let new_number = old.attempt_number.checked_add(1)
            .ok_or_else(|| AppError::Internal("delivery attempt number exhausted".into()))?;
        let (attempt_id, next_at, created): (Uuid, DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(r#"
            INSERT INTO notification_delivery_attempts
                (notification_id, recipient_account_id, attempt_number, previous_attempt_id)
            VALUES ($1, $2, $3, $4) RETURNING public_id, next_retry_at, created_at
        "#).bind(old.notification_id).bind(old.recipient_id).bind(new_number).bind(old.id)
           .fetch_one(&mut *tx).await.map_err(StorageError::Db)?;
        publish_outbox_in_tx(&mut tx, OutboxEventInput {
            object_kind: object_kind::NOTIFICATION, object_public_id: old.notification_public_id,
            object_version: i64::from(new_number), event_type: event_type::NOTIFICATION_CREATED,
            priority: PRIORITY_NORMAL, payload: json!({
                "notification_id": old.notification_public_id, "delivery_attempt_id": attempt_id,
                "template_code": old.template_code,
            }), consumers: &[OutboxConsumer::Notifier],
        }).await?;
        record_audit_in_tx(&mut tx, AuditLogInput {
            actor_kind: "account", actor_account_db_id: Some(actor.account_db_id), operator_id: None,
            operation_id: "retry_dead_letter", target_kind: "delivery_attempt", target_public_id: Some(target),
            result: AuditResult::Succeeded, before_version: Some(i64::from(old.attempt_number)),
            after_version: Some(i64::from(new_number)), reason: Some("manual_retry"), request_id: &ctx.request_id,
            details: json!({"actor_role": "admin", "replacement_id": attempt_id}),
        }).await?;
        let body = json!({
            "id": attempt_id, "event_id": old.event_id, "recipient_id": old.recipient_public_id,
            "channel": "email", "status": "pending", "attempt_count": new_number, "last_error_code": null,
            "next_attempt_at": next_at, "created_at": created,
        });
        http::commit_write(tx, idempotency_id, &body).await?;
        Ok((StatusCode::OK, body))
    }.await;
    if result.is_err() {
        share_storage::release_idempotency(&state.pool, idempotency_id).await?;
    }
    result.map(|(status, body): (StatusCode, Value)| (status, Json(body)).into_response())
}
