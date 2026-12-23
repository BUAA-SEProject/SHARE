//! HTTP 处理器（4.1–4.6）：校验真实；无 Extension 时从 `AppState` 装配真 PG/OS 客户端。

use axum::{
    Extension, Json,
    extract::{Path, Query, State, rejection::QueryRejection},
};
use chrono::Utc;
use serde::Deserialize;
use share_core::{AppError, AppState};
use share_domain::{AchievementId, DataScope, ScholarId};
use std::sync::Arc;
use uuid::Uuid;

use crate::cursor::decode_cursor;
use crate::error::{invalid_argument, map_json_rejection};
use crate::ports::SearchServices;
use crate::query::{SearchMode, SearchQuery, SearchQueryBody};
use crate::service;
use crate::text::parse_query_text;

#[derive(Debug, Deserialize)]
pub struct DataScopeQuery {
    pub data_scope: DataScope,
}

fn resolve_services(
    state: &AppState,
    injected: Option<Extension<Arc<SearchServices>>>,
) -> Arc<SearchServices> {
    if let Some(Extension(services)) = injected {
        services
    } else {
        Arc::new(SearchServices::from_app_state(state))
    }
}

fn prepare_query(
    body: Result<Json<SearchQueryBody>, axum::extract::rejection::JsonRejection>,
    expected: SearchMode,
    scholar_id: Option<ScholarId>,
    app_secret: &str,
) -> Result<(SearchQuery, Option<crate::cursor::SearchCursorPayload>), AppError> {
    let Json(body) = body.map_err(map_json_rejection)?;
    let query = body.search_query;
    query.validate()?;
    query.require_mode(expected)?;

    let cursor = if let Some(token) = query.cursor.as_deref() {
        Some(decode_cursor(
            app_secret,
            token,
            &query.fingerprint_for(scholar_id),
            Utc::now(),
        )?)
    } else {
        None
    };
    Ok((query, cursor))
}

/// `POST /search/achievements`
pub async fn search_achievements(
    State(state): State<AppState>,
    injected: Option<Extension<Arc<SearchServices>>>,
    body: Result<Json<SearchQueryBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, AppError> {
    let services = resolve_services(&state, injected);
    let (query, cursor) = prepare_query(
        body,
        SearchMode::Achievement,
        None,
        &state.config.app_secret,
    )?;
    let parsed = parse_query_text(&query.q);
    let value = service::search_achievements(
        services.as_ref(),
        &query,
        &parsed,
        cursor.as_ref(),
        &state.config.app_secret,
    )
    .await?;
    Ok(Json(value))
}

/// `POST /search/scholars`
pub async fn search_scholars(
    State(state): State<AppState>,
    injected: Option<Extension<Arc<SearchServices>>>,
    body: Result<Json<SearchQueryBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, AppError> {
    let services = resolve_services(&state, injected);
    let (query, cursor) = prepare_query(body, SearchMode::Scholar, None, &state.config.app_secret)?;
    let parsed = parse_query_text(&query.q);
    let value = service::search_scholars(
        services.as_ref(),
        &query,
        &parsed,
        cursor.as_ref(),
        &state.config.app_secret,
    )
    .await?;
    Ok(Json(value))
}

fn parse_data_scope(
    scope: Result<Query<DataScopeQuery>, QueryRejection>,
) -> Result<DataScope, AppError> {
    let Query(scope) = scope.map_err(|e| invalid_argument(e.to_string()))?;
    Ok(scope.data_scope)
}

/// `GET /achievements/{achievement_id}`
pub async fn get_achievement(
    State(state): State<AppState>,
    injected: Option<Extension<Arc<SearchServices>>>,
    Path(achievement_id): Path<Uuid>,
    scope: Result<Query<DataScopeQuery>, QueryRejection>,
) -> Result<Json<serde_json::Value>, AppError> {
    let services = resolve_services(&state, injected);
    let data_scope = parse_data_scope(scope)?;
    let value =
        service::get_achievement(services.as_ref(), AchievementId(achievement_id), data_scope)
            .await?;
    Ok(Json(value))
}

/// `GET /scholars/{scholar_id}`
pub async fn get_scholar(
    State(state): State<AppState>,
    injected: Option<Extension<Arc<SearchServices>>>,
    Path(scholar_id): Path<Uuid>,
    scope: Result<Query<DataScopeQuery>, QueryRejection>,
) -> Result<Json<serde_json::Value>, AppError> {
    let services = resolve_services(&state, injected);
    let data_scope = parse_data_scope(scope)?;
    let value =
        service::get_scholar(services.as_ref(), ScholarId(scholar_id), data_scope).await?;
    Ok(Json(value))
}

/// `POST /scholars/{scholar_id}/achievements/search`
pub async fn list_scholar_achievements(
    State(state): State<AppState>,
    injected: Option<Extension<Arc<SearchServices>>>,
    Path(scholar_id): Path<Uuid>,
    body: Result<Json<SearchQueryBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, AppError> {
    let services = resolve_services(&state, injected);
    let (query, cursor) = prepare_query(
        body,
        SearchMode::Achievement,
        Some(ScholarId(scholar_id)),
        &state.config.app_secret,
    )?;
    let parsed = parse_query_text(&query.q);
    let value = service::list_scholar_achievements(
        services.as_ref(),
        ScholarId(scholar_id),
        &query,
        &parsed,
        cursor.as_ref(),
        &state.config.app_secret,
    )
    .await?;
    Ok(Json(value))
}
