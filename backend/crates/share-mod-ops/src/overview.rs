use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{Extension, Json, extract::State, http::HeaderMap};
use serde_json::Value;
use share_core::{AppError, AppState, RequestId, authenticate_request};
use share_storage::StorageError;

const OVERVIEW_CACHE_TTL: Duration = Duration::from_secs(20);
const OVERVIEW_STALE_MAX: Duration = Duration::from_secs(300);
const OVERVIEW_SWR_THRESHOLD: Duration = Duration::from_millis(80);

struct OverviewCacheEntry {
    updated_at: Instant,
    compute_time: Duration,
    value: Value,
    refreshing: bool,
}

static OVERVIEW_CACHE: OnceLock<Mutex<Option<OverviewCacheEntry>>> = OnceLock::new();
static OVERVIEW_SINGLEFLIGHT: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn overview_cache() -> &'static Mutex<Option<OverviewCacheEntry>> {
    OVERVIEW_CACHE.get_or_init(|| Mutex::new(None))
}

fn overview_singleflight() -> &'static tokio::sync::Mutex<()> {
    OVERVIEW_SINGLEFLIGHT.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn compute_overview(pool: &sqlx::PgPool) -> Result<Value, AppError> {
    let started = Instant::now();
    let value: Value = sqlx::query_scalar(include_str!("overview.sql"))
        .fetch_one(pool)
        .await
        .map_err(StorageError::Db)?;
    let elapsed = started.elapsed();
    if let Ok(mut guard) = overview_cache().lock() {
        *guard = Some(OverviewCacheEntry {
            updated_at: Instant::now(),
            compute_time: elapsed,
            value: value.clone(),
            refreshing: false,
        });
    }
    Ok(value)
}

pub async fn warmup_cache(pool: &sqlx::PgPool) -> Result<(), AppError> {
    let _guard = overview_singleflight().lock().await;
    compute_overview(pool).await.map(|_| ())
}

pub(crate) async fn get(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Json<Value>, AppError> {
    let context = authenticate_request(&state.pool, &headers, request_id).await?;
    context.require_admin()?;

    let stale = {
        let mut guard = overview_cache()
            .lock()
            .map_err(|_| AppError::Internal("admin overview cache poisoned".into()))?;
        if let Some(entry) = guard.as_mut() {
            let age = entry.updated_at.elapsed();
            if age < OVERVIEW_CACHE_TTL {
                return Ok(Json(entry.value.clone()));
            }
            if age < OVERVIEW_STALE_MAX && entry.compute_time >= OVERVIEW_SWR_THRESHOLD {
                let value = entry.value.clone();
                let should_spawn = !entry.refreshing;
                if should_spawn {
                    entry.refreshing = true;
                }
                Some((value, should_spawn))
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some((value, should_spawn)) = stale {
        if should_spawn {
            let pool = state.pool.clone();
            tokio::spawn(async move {
                let _guard = overview_singleflight().lock().await;
                if let Err(err) = compute_overview(&pool).await {
                    eprintln!("admin overview background refresh failed: {err}");
                    if let Ok(mut guard) = overview_cache().lock()
                        && let Some(entry) = guard.as_mut()
                    {
                        entry.refreshing = false;
                    }
                }
            });
        }
        return Ok(Json(value));
    }

    let _guard = overview_singleflight().lock().await;
    if let Ok(guard) = overview_cache().lock()
        && let Some(entry) = guard.as_ref()
        && entry.updated_at.elapsed() < OVERVIEW_CACHE_TTL
    {
        return Ok(Json(entry.value.clone()));
    }
    compute_overview(&state.pool).await.map(Json)
}
