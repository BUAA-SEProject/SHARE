use crate::scholar_tx::Result;
use share_core::AppState;
use sqlx::PgPool;

pub async fn run_ai_governance_worker_tick(state: &AppState) -> Result<usize> {
    super::runner::tick(&state.pool).await
}

pub fn request_ai_governance_shutdown() {
    super::runner::request_shutdown();
}

pub async fn release_owned_ai_governance_leases(pool: &PgPool) -> Result<u64> {
    super::runner::release_owned_leases(pool).await
}
