//! DI03 / DI17 credential transitions. Authentication and CSRF belong to the HTTP caller.
mod change;
mod reset;

pub use change::change_password;
pub use reset::{
    confirm_password_reset, request_password_reset, request_password_reset_with_mailer,
};

use crate::{Acknowledgement, account_audit::account_audit, rate_limit::storage_error};
use serde_json::json;
use share_core::AppError;
use share_storage::{PgTx, record_audit_in_tx};
use uuid::Uuid;

#[derive(Clone, Copy)]
enum PasswordOp {
    Reset,
    Change,
}

impl PasswordOp {
    fn operation_id(self) -> &'static str {
        match self {
            Self::Reset => "confirm_password_reset",
            Self::Change => "change_password",
        }
    }
}

fn invalid_password() -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: "新密码不符合要求".into(),
    }
}

/// Both callers already hold the active account row lock. Never commit here: token consumption
/// or DI17 completion must have exactly the same fate as the credential change and audit.
async fn replace_password(
    tx: &mut PgTx<'_>,
    account: i64,
    phc: &str,
    op: PasswordOp,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    let (public_id, version): (Uuid, i64) = sqlx::query_as(
        "UPDATE accounts SET password_hash=$2, failed_login_count=0, locked_until=NULL,
         version=version+1, updated_at=now() WHERE id=$1 AND status='active'
         RETURNING public_id, version",
    )
    .bind(account)
    .bind(phc)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage_error)?;
    let reason = match op {
        PasswordOp::Reset => "password_reset",
        PasswordOp::Change => "password_change",
    };
    sqlx::query(
        "UPDATE sessions SET revoked_at=now(), revoke_reason=$2
         WHERE account_id=$1 AND revoked_at IS NULL",
    )
    .bind(account)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(storage_error)?;
    let mut audit = account_audit(op.operation_id(), request_id, None, json!({}));
    audit.actor_kind = "account";
    audit.actor_account_db_id = Some(account);
    audit.target_public_id = Some(public_id);
    audit.before_version = Some(version - 1);
    audit.after_version = Some(version);
    record_audit_in_tx(tx, audit).await.map_err(storage_error)?;
    Ok(Acknowledgement {
        request_id: request_id.to_owned(),
        message: "密码已更新，请重新登录".into(),
    })
}
