use crate::scholar_tx::Result;
use share_core::AppState;

pub async fn run_ai_governance_worker_tick(state: &AppState) -> Result<usize> {
    super::runner::tick(&state.pool).await
}
