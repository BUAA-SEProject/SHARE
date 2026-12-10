use share_core::AppError;
use share_mod_auth::{PendingCleanupReport, expire_pending_accounts, maintenance::cli};
use std::process::ExitCode;
use uuid::Uuid;

async fn run(request_id: &mut String) -> Result<PendingCleanupReport, AppError> {
    let _ = cli::parse_options(&[], true, request_id)?;
    let pool = cli::pool().await?;
    expire_pending_accounts(&pool, request_id).await
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let mut request_id = Uuid::new_v4().to_string();
    let result = run(&mut request_id).await;
    cli::finish(result, &request_id)
}
