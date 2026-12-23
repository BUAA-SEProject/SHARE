use share_core::AppError;
use share_domain::AccountId;
use share_mod_auth::{AccountView, SetAdminRoleCommand, maintenance::cli, set_admin_role};
use std::process::ExitCode;
use uuid::Uuid;

async fn run(request_id: &mut String) -> Result<AccountView, AppError> {
    let args = cli::parse_options(
        &[
            "--target-account-id",
            "--operator-id",
            "--role",
            "--reason",
            "--idempotency-key",
        ],
        false,
        request_id,
    )?;
    let target = &args["--target-account-id"];
    let target = Uuid::parse_str(target)
        .ok()
        .filter(|id| id.to_string() == *target)
        .ok_or_else(|| cli::invalid("目标账号标识必须为标准小写 UUID"))?;
    let is_admin = match args["--role"].as_str() {
        "admin" => true,
        "researcher" => false,
        _ => return Err(cli::invalid("角色必须为 admin 或 researcher")),
    };
    let command = SetAdminRoleCommand::new(
        AccountId(target),
        &args["--operator-id"],
        is_admin,
        &args["--reason"],
        &args["--idempotency-key"],
    )?;
    let pool = cli::pool().await?;
    set_admin_role(&pool, command, request_id).await
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let mut request_id = Uuid::new_v4().to_string();
    let result = run(&mut request_id).await;
    cli::finish(result, &request_id)
}
