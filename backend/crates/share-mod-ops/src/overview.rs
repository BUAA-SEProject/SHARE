use axum::{Extension, Json, extract::State, http::HeaderMap};
use serde_json::Value;
use share_core::{AppError, AppState, RequestId, authenticate_request};
use share_storage::StorageError;

pub(crate) async fn get(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Json<Value>, AppError> {
    let context = authenticate_request(&state.pool, &headers, request_id).await?;
    context.require_admin()?;
    sqlx::query_scalar(include_str!("overview.sql"))
        .fetch_one(&state.pool)
        .await
        .map(Json)
        .map_err(|error| StorageError::Db(error).into())
}
