use axum::{
    Json, Router,
    extract::{FromRequest, Path, Query, Request, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use share_core::{AppError, AppState, extract_idempotency_key};
use share_domain::{AccountId, AuditResult, outbox_events::object_kind};
use share_storage::{
    AuditLogInput, IdempotencyAcquire, IdempotencyScope, PgTx, StorageError, acquire_idempotency,
    complete_idempotency_in_tx, record_audit_in_tx, release_idempotency,
};
use uuid::Uuid;

use crate::input::{self, CreateDispute, DecideDispute, DisputeDecision, ListDisputes, Validate};

#[derive(Debug, Serialize, sqlx::FromRow)]
struct DisputeView {
    id: Uuid,
    claimant_id: Uuid,
    scholar_name: String,
    initiator_username: String,
    initiator_display_name: String,
    current_holder_username: String,
    current_holder_display_name: String,
    scholar_id: Uuid,
    binding_id: Uuid,
    expected_binding_version: i64,
    materials: Value,
    status: String,
    decision: Option<String>,
    reason: Option<String>,
    version: i64,
    created_at: DateTime<Utc>,
}
#[derive(sqlx::FromRow)]
struct DisputePageRow {
    #[sqlx(flatten)]
    view: DisputeView,
    total: i64,
}

#[derive(Deserialize, Serialize)]
struct DisputeCursor {
    account: Uuid,
    admin: bool,
    status: Option<String>,
    size: u8,
    expires_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    id: Uuid,
}

fn cursor_tag(state: &AppState, bytes: &[u8]) -> Vec<u8> {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(state.config.app_secret.as_bytes()).expect("HMAC key");
    mac.update(b"claim-disputes-v1\0");
    mac.update(bytes);
    mac.finalize().into_bytes().to_vec()
}
fn encode_cursor(state: &AppState, cursor: &DisputeCursor) -> Result<String, AppError> {
    let bytes =
        serde_json::to_vec(cursor).map_err(|_| AppError::Internal("无法生成游标".into()))?;
    Ok(format!(
        "{}.{}",
        hex::encode(&bytes),
        hex::encode(cursor_tag(state, &bytes))
    ))
}
fn decode_cursor(
    state: &AppState,
    raw: &str,
    actor: &share_storage::VerifiedSession,
    query: &ListDisputes,
) -> Result<Option<(DateTime<Utc>, Uuid)>, AppError> {
    let Some((body, tag)) = raw.split_once('.') else {
        return Err(AppError::BadRequest {
            code: "INVALID_CURSOR",
            message: "分页游标无效".into(),
        });
    };
    let bytes = hex::decode(body).map_err(|_| AppError::BadRequest {
        code: "INVALID_CURSOR",
        message: "分页游标无效".into(),
    })?;
    let given = hex::decode(tag).map_err(|_| AppError::BadRequest {
        code: "INVALID_CURSOR",
        message: "分页游标无效".into(),
    })?;
    if cursor_tag(state, &bytes) != given {
        return Err(AppError::BadRequest {
            code: "INVALID_CURSOR",
            message: "分页游标无效".into(),
        });
    }
    let cursor: DisputeCursor =
        serde_json::from_slice(&bytes).map_err(|_| AppError::BadRequest {
            code: "INVALID_CURSOR",
            message: "分页游标无效".into(),
        })?;
    if cursor.expires_at <= Utc::now() {
        return Err(AppError::Gone {
            code: "CURSOR_EXPIRED",
            message: "分页游标已到期".into(),
        });
    }
    let status = query.status.as_ref().map(|s| {
        serde_json::to_string(s)
            .unwrap()
            .trim_matches('"')
            .to_owned()
    });
    if cursor.account != actor.account_public_id.0
        || cursor.admin != query.review(actor.is_admin)?
        || cursor.status != status
        || cursor.size != query.page_size
    {
        return Err(AppError::Conflict {
            code: "QUERY_CHANGED",
            message: "分页查询范围已变化".into(),
        });
    }
    Ok(Some((cursor.created_at, cursor.id)))
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/ownership-disputes", get(list).post(create))
        .route("/ownership-disputes/{dispute_id}", get(detail))
        .route("/ownership-disputes/{dispute_id}/withdraw", post(withdraw))
        .route(
            "/admin/ownership-disputes/{dispute_id}/decision",
            post(decide),
        )
        .route("/scholars/{scholar_id}/binding-status", get(binding_status))
}

async fn binding_status(
    State(state): State<AppState>,
    context: crate::http::Auth,
    Path(path): Path<String>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let actor = context.0.require_session()?;
    let scholar_id = Uuid::parse_str(&path)
        .ok()
        .filter(|id| id.to_string() == path)
        .ok_or_else(|| AppError::Unprocessable {
            code: "INVALID_INPUT",
            message: "无效的学者标识".into(),
        })?;
    let row: Option<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT b.public_id, b.version, b.account_id
         FROM ownership_bindings b
         JOIN scholars s ON s.id = b.scholar_id
         WHERE s.public_id = $1 AND s.publication_status = 'published' AND b.status = 'active'",
    )
    .bind(scholar_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(StorageError::from)?;
    let body = match row {
        Some((binding_id, version, owner_id)) => json!({
            "scholar_id": scholar_id,
            "has_active_binding": true,
            "binding_id": binding_id,
            "binding_version": version,
            "is_current_account_owner": owner_id == actor.account_db_id,
        }),
        None => json!({
            "scholar_id": scholar_id,
            "has_active_binding": false,
            "binding_id": null,
            "binding_version": null,
            "is_current_account_owner": false,
        }),
    };
    Ok((StatusCode::OK, Json(body)))
}

const DISPUTE_VIEW: &str = "SELECT d.public_id AS id,initiator.public_id AS claimant_id,
    s.public_id AS scholar_id,s.name AS scholar_name,b.public_id AS binding_id,
    initiator.username AS initiator_username,initiator.display_name AS initiator_display_name,
    holder.username AS current_holder_username,holder.display_name AS current_holder_display_name,
    d.target_binding_version AS expected_binding_version,d.evidence AS materials,d.status,
    CASE WHEN d.status='dismissed' THEN 'dismiss' WHEN d.status='revoked' THEN 'revoke' END AS decision,
    COALESCE(d.review_comment,d.reason) AS reason,d.version,d.created_at,
    d.initiator_account_id,b.account_id AS holder_id
    FROM ownership_disputes d JOIN accounts initiator ON initiator.id=d.initiator_account_id
    JOIN scholars s ON s.id=d.scholar_id JOIN ownership_bindings b ON b.id=d.target_binding_id
    JOIN accounts holder ON holder.id=b.account_id";

async fn row(tx: &mut PgTx<'_>, id: Uuid) -> Result<DisputeView, AppError> {
    sqlx::query_as(&format!("{DISPUTE_VIEW} WHERE d.public_id=$1"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(StorageError::from)?
        .ok_or_else(|| AppError::NotFound("争议不可见".into()))
}

async fn visible(
    tx: &mut PgTx<'_>,
    id: Uuid,
    actor: i64,
    admin: bool,
) -> Result<DisputeView, AppError> {
    let view = row(tx, id).await?;
    let allowed:bool=sqlx::query_scalar("SELECT d.initiator_account_id=$1 OR ($2 AND b.account_id<>$1) FROM ownership_disputes d JOIN ownership_bindings b ON b.id=d.target_binding_id WHERE d.public_id=$3").bind(actor).bind(admin).bind(id).fetch_one(&mut **tx).await.map_err(StorageError::from)?;
    if allowed {
        Ok(view)
    } else {
        Err(AppError::NotFound("争议不可见".into()))
    }
}

fn encode(view: DisputeView) -> Value {
    json!(view)
}

async fn create(
    State(state): State<AppState>,
    context: crate::http::Auth,
    request: Request,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let context = context.0;
    let key = extract_idempotency_key(request.headers())?;
    let input =
        input::parse_json(axum::Json::<CreateDispute>::from_request(request, &state).await)?;
    let actor = context.require_session()?;
    let body = json!(&input);
    let hash = share_storage::sha256_hex(body.to_string().as_bytes());
    let acquired = acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor.account_public_id.0.to_string(),
            operation_id: "create_ownership_dispute",
            target_id: "",
            idempotency_key: &key,
            request_hash: &hash,
        },
    )
    .await?;
    if let IdempotencyAcquire::Replayed { status, body } = acquired {
        return Ok((StatusCode::from_u16(status).unwrap(), Json(body)));
    }
    let record = match acquired {
        IdempotencyAcquire::Acquired(id) => id,
        _ => unreachable!(),
    };
    let result = async {
        let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
        input.validate()?;
        let binding: (i64, Uuid, i64, i64) = sqlx::query_as(
            "SELECT b.id,b.public_id,b.version,b.account_id
             FROM ownership_bindings b JOIN scholars s ON s.id=b.scholar_id
             WHERE s.public_id=$1 AND b.status='active' FOR UPDATE",
        )
        .bind(input.scholar_id.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StorageError::from)?
        .ok_or_else(|| AppError::Conflict {
            code: "NO_ACTIVE_BINDING",
            message: "门户没有有效绑定".into(),
        })?;
        if binding.2 != input.expected_binding_version {
            return Err(AppError::Conflict {
                code: "VERSION_CONFLICT",
                message: "绑定版本已变化".into(),
            });
        } else if binding.3 == actor.account_db_id {
            return Err(AppError::Forbidden("当前绑定所有者不能发起自己的归属争议".into()));
        }
        let dispute_id:Uuid=sqlx::query_scalar(
            "INSERT INTO ownership_disputes
             (scholar_id,target_binding_id,target_binding_version,initiator_account_id,evidence,reason)
             SELECT id,$2,$3,$4,$5,$6 FROM scholars WHERE public_id=$1 RETURNING public_id",
        )
        .bind(input.scholar_id.0)
        .bind(binding.0)
        .bind(binding.2)
        .bind(actor.account_db_id)
        .bind(json!(input.materials))
        .bind(&input.reason)
        .fetch_one(&mut *tx)
        .await
        .map_err(StorageError::from)?;
        let view = row(&mut tx, dispute_id).await?;
        record_audit_in_tx(&mut tx, AuditLogInput {
            actor_kind: "account", actor_account_db_id: Some(actor.account_db_id),
            operator_id: None, operation_id: "create_ownership_dispute",
            target_kind: object_kind::DISPUTE, target_public_id: Some(view.id),
            result: AuditResult::Succeeded, before_version: None, after_version: Some(1),
            reason: None, request_id: &context.request_id,
            details: json!({"actor_role":if actor.is_admin {"admin"} else {"user"}}),
        }).await?;
        let response = encode(view);
        complete_idempotency_in_tx(&mut tx, record, 201, &response).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok((StatusCode::CREATED, Json(response)))
    }.await;
    if result.is_err() {
        release_idempotency(&state.pool, record).await?;
    }
    result
}

async fn detail(
    State(state): State<AppState>,
    context: crate::http::Auth,
    Path(path): Path<String>,
) -> Result<Json<Value>, AppError> {
    let id = Uuid::parse_str(&path).map_err(|_| AppError::BadRequest {
        code: "INVALID_ID",
        message: "争议编号无效".into(),
    })?;
    let actor = context.0.require_session()?;
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let value = encode(visible(&mut tx, id, actor.account_db_id, actor.is_admin).await?);
    tx.commit().await.map_err(StorageError::from)?;
    Ok(Json(value))
}

async fn list(
    State(state): State<AppState>,
    context: crate::http::Auth,
    query: Result<Query<ListDisputes>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<Value>, AppError> {
    let query = input::query(query)?;
    let actor = context.0.require_session()?;
    let review = query.review(actor.is_admin)?;
    let status = query.status.as_ref().map(|s| {
        serde_json::to_string(&s)
            .unwrap()
            .trim_matches('"')
            .to_owned()
    });
    let after = query
        .cursor
        .as_deref()
        .map(|raw| decode_cursor(&state, raw, actor, &query))
        .transpose()?
        .flatten();
    let rows:Vec<DisputePageRow>=sqlx::query_as(&format!("SELECT d.*,count(*) over() AS total FROM ({DISPUTE_VIEW}) d
        WHERE ((NOT $1 AND d.initiator_account_id=$2) OR ($1 AND d.initiator_account_id<>$2 AND d.holder_id<>$2))
          AND ($3::text IS NULL OR d.status=$3)
          AND ($4::timestamptz IS NULL OR d.created_at<$4 OR (d.created_at=$4 AND d.id>$5))
        ORDER BY d.created_at DESC,d.id ASC LIMIT $6")).bind(review).bind(actor.account_db_id).bind(status.clone()).bind(after.as_ref().map(|v|v.0)).bind(after.map(|v|v.1)).bind(i64::from(query.page_size)+1).fetch_all(&state.pool).await.map_err(StorageError::from)?;
    let total = rows.first().map(|v| v.total).unwrap_or(0);
    let mut items: Vec<_> = rows.into_iter().map(|v| v.view).collect();
    let next = if items.len() > usize::from(query.page_size) {
        items.pop();
        let last = items.last().unwrap();
        Some(encode_cursor(
            &state,
            &DisputeCursor {
                account: actor.account_public_id.0,
                admin: review,
                status,
                size: query.page_size,
                expires_at: Utc::now() + chrono::Duration::minutes(10),
                created_at: last.created_at,
                id: last.id,
            },
        )?)
    } else {
        None
    };
    Ok(Json(
        json!({"items":items.into_iter().map(encode).collect::<Vec<_>>(),"next_cursor":next,"page_size":query.page_size,"total":total}),
    ))
}

async fn withdraw(
    State(state): State<AppState>,
    context: crate::http::Auth,
    Path(path): Path<String>,
    request: Request,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let id = Uuid::parse_str(&path).map_err(|_| AppError::BadRequest {
        code: "INVALID_ID",
        message: "争议编号无效".into(),
    })?;
    let key = extract_idempotency_key(request.headers())?;
    let input = input::parse_json(
        axum::Json::<crate::input::Withdraw>::from_request(request, &state).await,
    )?;
    input.validate()?;
    let context = context.0;
    let actor = context.require_session()?;
    let actor_key = actor.account_public_id.0.to_string();
    let request_hash = share_storage::sha256_hex(serde_json::to_string(&input).unwrap().as_bytes());
    let acquired = acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor_key,
            operation_id: "withdraw_ownership_dispute",
            target_id: &id.to_string(),
            idempotency_key: &key,
            request_hash: &request_hash,
        },
    )
    .await?;
    if let IdempotencyAcquire::Replayed { status, body } = acquired {
        return Ok((StatusCode::from_u16(status).unwrap(), Json(body)));
    }
    let record = match acquired {
        IdempotencyAcquire::Acquired(id) => id,
        _ => unreachable!(),
    };
    let result = async {
        let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
        let updated = sqlx::query("UPDATE ownership_disputes SET status='withdrawn',version=version+1 WHERE public_id=$1 AND initiator_account_id=$2 AND status='open' AND version=$3")
            .bind(id).bind(actor.account_db_id).bind(input.expected_version).execute(&mut *tx).await.map_err(StorageError::from)?;
        if updated.rows_affected() != 1 { return Err(AppError::Conflict { code: "VERSION_OR_STATE_CONFLICT", message: "争议版本或状态已变化".into() }); }
        let value = encode(row(&mut tx, id).await?);
        complete_idempotency_in_tx(&mut tx, record, 200, &value).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok((StatusCode::OK, Json(value)))
    }.await;
    if result.is_err() {
        release_idempotency(&state.pool, record).await?;
    }
    result
}

async fn decide(
    State(state): State<AppState>,
    context: crate::http::Auth,
    Path(path): Path<String>,
    request: Request,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let id = Uuid::parse_str(&path).map_err(|_| AppError::BadRequest {
        code: "INVALID_ID",
        message: "争议编号无效".into(),
    })?;
    let actor = context.0.require_admin()?;
    let eligible:bool=sqlx::query_scalar("SELECT d.initiator_account_id<>$2 AND b.account_id<>$2 FROM ownership_disputes d JOIN ownership_bindings b ON b.id=d.target_binding_id WHERE d.public_id=$1")
        .bind(id).bind(actor.account_db_id).fetch_optional(&state.pool).await.map_err(StorageError::from)?.ok_or_else(||AppError::NotFound("争议不可见".into()))?;
    if !eligible {
        return Err(AppError::Forbidden("争议相关人员不得审核".into()));
    }
    let key = extract_idempotency_key(request.headers());
    let input =
        input::parse_json(axum::Json::<DecideDispute>::from_request(request, &state).await)?;
    input.validate()?;
    let key = key?;
    let record = match acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor.account_public_id.0.to_string(),
            operation_id: "decide_ownership_dispute",
            target_id: &id.to_string(),
            idempotency_key: &key,
            request_hash: &share_storage::sha256_hex(json!(&input).to_string().as_bytes()),
        },
    )
    .await?
    {
        IdempotencyAcquire::Acquired(record) => record,
        IdempotencyAcquire::Replayed { status, body } => {
            return Ok((
                StatusCode::from_u16(status)
                    .map_err(|_| AppError::Internal("幂等状态码无效".into()))?,
                Json(body),
            ));
        }
    };
    let result=async {
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let (initiator,owner,version,binding_version,scholar):(i64,i64,i64,i64,Uuid)=sqlx::query_as("SELECT d.initiator_account_id,b.account_id,d.version,b.version,s.public_id FROM ownership_disputes d JOIN ownership_bindings b ON b.id=d.target_binding_id JOIN scholars s ON s.id=d.scholar_id WHERE d.public_id=$1 AND d.status='open' FOR UPDATE OF d,b").bind(id).fetch_optional(&mut *tx).await.map_err(StorageError::from)?.ok_or_else(||AppError::NotFound("争议不可见".into()))?;
    if actor.account_db_id == initiator || actor.account_db_id == owner {
        return Err(AppError::Forbidden("争议相关人员不得审核".into()));
    }
    if input.expected_binding_version != binding_version {
        return Err(AppError::Conflict {
            code: "VERSION_CONFLICT",
            message: "绑定版本已变化".into(),
        });
    }
    let status = match input.decision {
        DisputeDecision::Dismiss => "dismissed",
        DisputeDecision::Revoke => {
            let updated=sqlx::query("UPDATE ownership_bindings SET status='revoked',revoke_reason='dispute',revoked_at=statement_timestamp(),version=version+1 WHERE id=(SELECT target_binding_id FROM ownership_disputes WHERE public_id=$1 AND target_binding_version=$2) AND version=$2 AND status='active'").bind(id).bind(binding_version).execute(&mut *tx).await.map_err(StorageError::from)?;
            if updated.rows_affected()!=1 {return Err(AppError::Conflict{code:"VERSION_CONFLICT",message:"目标绑定已变化".into()});}
            crate::claims::publish_unclaimed(&mut tx,share_domain::ScholarId(scholar)).await?;
            "revoked"
        }
    };
    sqlx::query("UPDATE ownership_disputes SET status=$2,reviewer_account_id=$3,review_comment=$4,decided_at=statement_timestamp(),version=version+1 WHERE public_id=$1").bind(id).bind(status).bind(actor.account_db_id).bind(&input.reason).execute(&mut *tx).await.map_err(StorageError::from)?;
    let value = encode(row(&mut tx, id).await?);
    let recipient_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT public_id FROM accounts WHERE id = ANY($1)")
            .bind(vec![owner, initiator])
            .fetch_all(&mut *tx)
            .await
            .map_err(StorageError::from)?;
    for recipient in recipient_ids {
        state
            .tx_services
            .notification
            .enqueue_in_app_and_email(
                &mut tx,
                share_core::tx_handoffs::NotificationEnqueueInput {
                    recipient_account_id: AccountId(recipient),
                    event_id: Uuid::new_v4(),
                    template_code: "ownership_dispute_decided".into(),
                    target_kind: Some(object_kind::DISPUTE.into()),
                    target_public_id: Some(id),
                    summary: "归属争议已有决定".into(),
                    enqueue_email: true,
                },
            )
            .await?;
    }
    record_audit_in_tx(
        &mut tx,
        AuditLogInput {
            actor_kind: "account",
            actor_account_db_id: Some(actor.account_db_id),
            operator_id: None,
            operation_id: "decide_ownership_dispute",
            target_kind: object_kind::DISPUTE,
            target_public_id: Some(id),
            result: AuditResult::Succeeded,
            before_version: Some(version),
            after_version: Some(version + 1),
            reason: None,
            request_id: &context.0.request_id,
            details: json!({"binding_version":binding_version,"scholar_id":scholar}),
        },
    )
    .await?;
    complete_idempotency_in_tx(&mut tx,record,200,&value).await?;
    tx.commit().await.map_err(StorageError::from)?;
    Ok((StatusCode::OK, Json(value)))
    }.await;
    if result.is_err() {
        release_idempotency(&state.pool, record).await?;
    }
    result
}
