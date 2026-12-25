//! Admission is serialized per pseudonymous IP through a lightweight in-process
//! mutex + short PostgreSQL rate-limit check so NO database connection or advisory
//! lock is ever held across CPU-intensive Argon2id verification.
use crate::account_audit::account_audit;
use crate::rate_limit::{digest, storage_error};
use serde_json::{Value, json};
use share_core::AppError;
use share_storage::record_audit_in_tx;
use sqlx::PgPool;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, LazyLock, Mutex},
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

static IP_GATES: LazyLock<Mutex<HashMap<i64, Arc<AsyncMutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) struct LoginIp {
    key: i64,
    hash: String,
}

pub(super) struct IpPermit {
    _guard: OwnedMutexGuard<()>,
}

impl LoginIp {
    pub(super) fn new(secret: &str, ip: Option<IpAddr>) -> Self {
        // A missing transport address has one fail-closed bucket, not a quota bypass.
        let canonical = ip.map_or_else(|| "unknown".into(), |ip| ip.to_canonical().to_string());
        let hash = digest(secret, b"share/login/v1/ip\0", &canonical);
        Self {
            key: i64::from_be_bytes(hash[..8].try_into().expect("SHA-256 prefix")),
            hash: hex::encode(hash),
        }
    }

    pub(super) fn details(&self, counted: bool) -> Value {
        json!({"rate_bucket":"login_ip", "rate_counted":counted, "ip_hash":self.hash,
               "stage":"credentials"})
    }

    fn ip_mutex(&self) -> Arc<AsyncMutex<()>> {
        let mut map = IP_GATES.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= 4096 {
            map.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        map.entry(self.key)
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    /// Acquire per-IP permit, verify rate limit in a short PG transaction, and
    /// immediately release the PG connection before Argon2id runs.
    pub(super) async fn admit(&self, db: &PgPool, request_id: &str) -> Result<IpPermit, AppError> {
        let guard = self.ip_mutex().lock_owned().await;
        let mut tx = db.begin().await.map_err(storage_error)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(self.key)
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?;
        let seconds: Option<i64> = sqlx::query_scalar(
            "SELECT ceil(extract(epoch FROM created_at + interval '1 minute'
                                            - statement_timestamp()))::bigint FROM audit_logs
             WHERE operation_id='login' AND details->>'rate_bucket'='login_ip'
               AND details->>'rate_counted'='true' AND details->>'ip_hash'=$1
               AND created_at > statement_timestamp() - interval '1 minute'
             ORDER BY created_at DESC OFFSET 19 LIMIT 1",
        )
        .bind(&self.hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_error)?;
        if let Some(seconds) = seconds {
            let audit = account_audit(
                "login",
                request_id,
                Some("rate_limited"),
                self.details(false),
            );
            record_audit_in_tx(&mut tx, audit)
                .await
                .map_err(storage_error)?;
            tx.commit().await.map_err(storage_error)?;
            return Err(AppError::rate_limited(
                "登录请求过于频繁",
                seconds.max(1) as u64,
            ));
        }
        tx.commit().await.map_err(storage_error)?;
        Ok(IpPermit { _guard: guard })
    }
}
