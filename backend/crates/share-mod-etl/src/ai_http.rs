use axum::{
    Json,
    extract::{
        Extension, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::{HeaderMap, StatusCode},
};
use serde_json::Value;
use share_core::{AppError, AppState, RequestId, authenticate_request, verify_csrf_header};

use crate::{
    ai::{
        awards::ExtractAwardsRequest,
        candidates::{self, CandidateQuery},
        dismiss::DismissCandidateRequest,
        profiles::DisambiguateRequest,
    },
    scholar_input::invalid_input,
};

type Reply = Result<(StatusCode, Json<Value>), AppError>;

pub(crate) fn map_json_rejection(rejection: JsonRejection) -> AppError {
    if matches!(rejection, JsonRejection::JsonSyntaxError(_)) {
        return AppError::BadRequest {
            code: "INVALID_JSON",
            message: "JSON 格式错误".into(),
        };
    }
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return AppError::PayloadTooLarge("请求正文过大".into());
    }
    invalid_input("请求字段缺失、类型错误或包含未知字段")
}

pub(crate) async fn extract_awards(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<ExtractAwardsRequest>, JsonRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = ctx.require_admin()?;
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    Ok((StatusCode::OK, Json(input.extract().await?)))
}

pub(crate) async fn scholar_candidates(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    params: Result<Query<CandidateQuery>, QueryRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    ctx.require_admin()?;
    let Query(query) = params.map_err(|_| invalid_input("机构编号或候选数量无效"))?;
    Ok((
        StatusCode::OK,
        Json(candidates::list(&state.pool, query).await?),
    ))
}

pub(crate) async fn disambiguate_scholars(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<DisambiguateRequest>, JsonRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = ctx.require_admin()?;
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    Ok((StatusCode::OK, Json(input.disambiguate(&state.pool).await?)))
}

pub(crate) async fn dismiss_candidate(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<DismissCandidateRequest>, JsonRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = ctx.require_admin()?;
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(share_storage::StorageError::from)?;
    input
        .record(&mut tx, session.account_db_id, &ctx.request_id)
        .await?;
    tx.commit()
        .await
        .map_err(share_storage::StorageError::from)?;
    Ok((StatusCode::OK, Json(serde_json::json!({"dismissed":true}))))
}
