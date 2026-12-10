//! Admission is serialized per pseudonymous IP through the committed outcome audit.
use crate::account_audit::account_audit;
use crate::rate_limit::{digest, storage_error};
use serde_json::{Value, json};
use share_core::AppError;
use share_storage::record_audit_in_tx;
use sqlx::{Connection, PgConnection, PgPool, Postgres, pool::PoolConnection};
use std::net::IpAddr;

pub(super) struct LoginIp {
    key: i64,
    hash: String,
}

// If cancelled (including while awaiting the lock/unlock acknowledgement), never
// return a PostgreSQL session that might still own an advisory lock to the pool.
pub(super) struct GateConnection {
    conn: PoolConnection<Postgres>,
    session_lock_possible: bool,
}

impl Drop for GateConnection {
    fn drop(&mut self) {
        if self.session_lock_possible {
            self.conn.close_on_drop();
        }
    }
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

    pub(super) async fn admit(
        &self,
        db: &PgPool,
        request_id: &str,
    ) -> Result<GateConnection, AppError> {
        let mut gate = GateConnection {
            conn: db.acquire().await.map_err(storage_error)?,
            session_lock_possible: false,
        };
        let mut tx = gate.conn.begin().await.map_err(storage_error)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(self.key)
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?;
        // Fresh READ COMMITTED snapshot and statement time *after* waiting for the key.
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
        // Bridge the transaction-free Argon2 interval on this same connection. No
        // second checkout, speculative charge, or window between decision and charge.
        gate.session_lock_possible = true;
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(self.key)
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        Ok(gate)
    }
}

impl GateConnection {
    pub(super) fn connection(&mut self) -> &mut PgConnection {
        &mut self.conn
    }

    pub(super) async fn release(mut self, bucket: &LoginIp) -> Result<(), AppError> {
        let released: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(bucket.key)
            .fetch_one(&mut *self.conn)
            .await
            .map_err(storage_error)?;
        if !released {
            return Err(AppError::Internal("无法释放登录限流锁".into()));
        }
        self.session_lock_possible = false;
        Ok(())
    }
}
