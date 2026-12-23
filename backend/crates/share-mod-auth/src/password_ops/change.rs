use super::{PasswordOp, invalid_password, replace_password};
use crate::account_audit::account_audit;
use crate::activation::Acknowledgement;
use crate::auth_inputs::ChangePasswordRequest;
use crate::password::{PasswordCheck, hash_password, verify_password};
use crate::rate_limit::storage_error;
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;
use share_core::AppError;
use share_storage::{
    AppConfig, IdempotencyAcquire, IdempotencyScope, PgTx, StorageError, VerifiedSession,
    acquire_idempotency, complete_idempotency_in_tx, record_audit_in_tx, release_idempotency,
};
use sqlx::PgPool;
use zeroize::Zeroizing;

fn fingerprint(config: &AppConfig, request: &ChangePasswordRequest) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(config.app_secret.as_bytes()).expect("HMAC key length");
    mac.update(b"share/change_password/v1\0");
    for field in [
        request.old_password_for_verification(),
        request.new_password_for_fingerprint(),
    ] {
        mac.update(&(field.len() as u64).to_be_bytes());
        mac.update(field.as_bytes());
    }
    hex::encode(mac.finalize().into_bytes())
}

// Keep DI17 business codes, but never send a database detail (possibly including a row) to logs.
fn idempotency_error(error: StorageError) -> AppError {
    match error {
        StorageError::Db(e) => storage_error(e),
        other => other.into(),
    }
}

fn unauthenticated() -> AppError {
    AppError::Unauthenticated("身份验证失败".into())
}

async fn reject_old_password(
    mut tx: PgTx<'_>,
    verified: &VerifiedSession,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    let mut audit = account_audit(
        PasswordOp::Change.operation_id(),
        request_id,
        Some("invalid_old_password"),
        json!({}),
    );
    audit.actor_kind = "account";
    audit.actor_account_db_id = Some(verified.account_db_id);
    audit.target_public_id = Some(verified.account_public_id.0);
    record_audit_in_tx(&mut tx, audit)
        .await
        .map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Err(unauthenticated())
}

async fn change_acquired(
    db: &PgPool,
    verified: &VerifiedSession,
    record_id: i64,
    request: ChangePasswordRequest,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    let account = verified.account_db_id;
    let (username, old_phc): (String, String) = sqlx::query_as(
        "SELECT username,password_hash FROM accounts WHERE id=$1 AND public_id=$2 AND status='active'",
    )
    .bind(account)
    .bind(verified.account_public_id.0)
    .fetch_optional(db)
    .await
    .map_err(storage_error)?
    .ok_or_else(unauthenticated)?;
    let check = verify_password(request.old_password_for_verification(), &old_phc).await?;
    if matches!(check, PasswordCheck::Invalid) {
        let tx = db.begin().await.map_err(storage_error)?;
        return reject_old_password(tx, verified, request_id).await;
    }
    let new_password = request
        .new_password_for(&username)
        .ok_or_else(invalid_password)?;
    let phc = hash_password(Zeroizing::new(new_password.to_owned())).await?;

    let mut tx = db.begin().await.map_err(storage_error)?;
    let current: String = sqlx::query_scalar(
        "SELECT password_hash FROM accounts WHERE id=$1 AND status='active' FOR UPDATE",
    )
    .bind(account)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_error)?
    .ok_or_else(unauthenticated)?;
    if current != old_phc {
        // A concurrent change/reset won while Argon2 ran. Do not overwrite its credential.
        return reject_old_password(tx, verified, request_id).await;
    }
    let live: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE account_id=$1 AND public_id=$2
         AND revoked_at IS NULL AND idle_expires_at > statement_timestamp()
         AND absolute_expires_at > statement_timestamp())",
    )
    .bind(account)
    .bind(verified.session_public_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage_error)?;
    if !live {
        return Err(unauthenticated());
    }
    let ack = replace_password(&mut tx, account, &phc, PasswordOp::Change, request_id).await?;
    let body = serde_json::to_value(&ack).map_err(storage_error)?;
    complete_idempotency_in_tx(&mut tx, record_id, 200, &body)
        .await
        .map_err(idempotency_error)?;
    tx.commit().await.map_err(storage_error)?;
    Ok(ack)
}

/// The caller must authenticate the current session and verify its CSRF header *before* replay.
pub async fn change_password(
    db: &PgPool,
    config: &AppConfig,
    verified: &VerifiedSession,
    idempotency_key: &str,
    request: ChangePasswordRequest,
    request_id: &str,
) -> Result<Acknowledgement, AppError> {
    let target = verified.account_public_id.0.to_string();
    let actor = format!("account:{target}");
    let hash = fingerprint(config, &request);
    let scope = IdempotencyScope {
        actor_key: &actor,
        operation_id: PasswordOp::Change.operation_id(),
        target_id: &target,
        idempotency_key,
        request_hash: &hash,
    };
    let reservation = acquire_idempotency(db, scope)
        .await
        .map_err(idempotency_error)?;
    match reservation {
        IdempotencyAcquire::Replayed { body, .. } => {
            serde_json::from_value(body).map_err(storage_error)
        }
        IdempotencyAcquire::Acquired(id) => {
            // All fallible work is inside change_acquired: even a lost fence/failed commit
            // reaches this single cleanup path, after the business transaction is dropped.
            let outcome = change_acquired(db, verified, id, request, request_id).await;
            if outcome.is_err() {
                release_idempotency(db, id)
                    .await
                    .map_err(idempotency_error)?;
            }
            outcome
        }
    }
}
