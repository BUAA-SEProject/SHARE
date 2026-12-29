//! 基础设施存储抽象层（00-foundation 冻结底座）。
//! 提供配置检查（DI24 不回显密钥值）、PostgreSQL 连接池与迁移、
//! Outbox 事务扇出、审计写入、24 小时幂等记录与服务端会话查询。

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use share_domain::{AccountId, AuditResult, OutboxConsumer, is_valid_idempotency_key};
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgPoolOptions};
use std::env;
use std::fmt;
use thiserror::Error;
use uuid::Uuid;

pub const INITIAL_MIGRATION_PATH: &str = "infra/postgres/migrations/0001_initial_schema.sql";
pub const INITIAL_MIGRATION_SQL: &str =
    include_str!("../../../../infra/postgres/migrations/0001_initial_schema.sql");

pub type PgTx<'a> = Transaction<'a, Postgres>;

/// 运行时配置（DI24：自定义 `Debug` 对全部密钥与连接串脱敏，严禁将密码或外部凭据写入日志或公开响应）。
#[derive(Clone)]
pub struct AppConfig {
    pub app_env: String,
    pub api_host: String,
    pub api_port: u16,
    pub app_secret: String,
    pub public_base_url: Option<String>,
    pub trust_proxy_headers: bool,
    pub database_url: String,
    pub opensearch_url: String,
    pub opensearch_works_index: String,
    pub opensearch_scholars_index: String,
    pub s3_endpoint: Option<String>,
    pub s3_region: String,
    pub s3_access_key: Option<String>,
    pub s3_secret_key: Option<String>,
    pub s3_bucket_raw_sources: String,
    pub s3_bucket_claim_proofs: String,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<u16>,
    pub smtp_from: Option<String>,
    pub smtp_tls_enabled: bool,
    pub smtp_password: Option<String>,
    pub smtp_secret_configured: bool,
    pub orcid_client_id: Option<String>,
    pub orcid_client_secret: Option<String>,
    pub orcid_configured: bool,
    pub orcid_redirect_uri: Option<String>,
    pub orcid_env: Option<String>,
    pub openalex_api_key: Option<String>,
    pub openalex_configured: bool,
    pub maintenance_mode: bool,
}

impl fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppConfig")
            .field("app_env", &self.app_env)
            .field("api_host", &self.api_host)
            .field("api_port", &self.api_port)
            .field("app_secret", &"[REDACTED]")
            .field("public_base_url", &self.public_base_url)
            .field("trust_proxy_headers", &self.trust_proxy_headers)
            .field("database_url", &"[REDACTED]")
            .field("opensearch_url", &self.opensearch_url)
            .field("opensearch_works_index", &self.opensearch_works_index)
            .field("opensearch_scholars_index", &self.opensearch_scholars_index)
            .field("s3_endpoint", &self.s3_endpoint)
            .field("s3_region", &self.s3_region)
            .field("s3_access_key", &self.s3_access_key.as_ref().map(|_| "[REDACTED]"))
            .field("s3_secret_key", &self.s3_secret_key.as_ref().map(|_| "[REDACTED]"))
            .field("s3_bucket_raw_sources", &self.s3_bucket_raw_sources)
            .field("s3_bucket_claim_proofs", &self.s3_bucket_claim_proofs)
            .field("smtp_host", &self.smtp_host)
            .field("smtp_port", &self.smtp_port)
            .field("smtp_from", &self.smtp_from)
            .field("smtp_tls_enabled", &self.smtp_tls_enabled)
            .field("smtp_password", &self.smtp_password.as_ref().map(|_| "[REDACTED]"))
            .field("smtp_secret_configured", &self.smtp_secret_configured)
            .field("orcid_client_id", &self.orcid_client_id.as_ref().map(|_| "[REDACTED]"))
            .field("orcid_client_secret", &self.orcid_client_secret.as_ref().map(|_| "[REDACTED]"))
            .field("orcid_configured", &self.orcid_configured)
            .field("orcid_redirect_uri", &self.orcid_redirect_uri)
            .field("orcid_env", &self.orcid_env)
            .field("openalex_api_key", &self.openalex_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("openalex_configured", &self.openalex_configured)
            .field("maintenance_mode", &self.maintenance_mode)
            .finish()
    }
}

/// 公开可见的渠道能力快照（不含任何凭据明文或内部密钥状态，严格对齐 `responses.json#Capabilities` 与 DI24 / AC59）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilitiesSnapshot {
    pub registration: bool,
    pub claim_email: bool,
    pub claim_orcid: bool,
    pub claim_manual: bool,
    pub maintenance: bool,
}

impl AppConfig {
    pub fn from_env() -> Result<Self, StorageError> {
        let _ = dotenvy::dotenv();
        let database_url = env::var("DATABASE_URL")
            .map_err(|_| StorageError::MissingConfig("DATABASE_URL"))?;
        let opensearch_url =
            env::var("OPENSEARCH_URL").unwrap_or_else(|_| "http://127.0.0.1:9200".to_string());
        let opensearch_works_index =
            non_empty_env("OPENSEARCH_WORKS_INDEX").unwrap_or_else(|| "share_works".to_string());
        let opensearch_scholars_index = non_empty_env("OPENSEARCH_SCHOLARS_INDEX")
            .unwrap_or_else(|| "share_scholars".to_string());
        let api_host = env::var("API_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
        let api_port = env::var("API_PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8000);
        let app_env = env::var("APP_ENV").unwrap_or_else(|_| "development".to_string());
        let app_secret = match non_empty_env("APP_SECRET") {
            Some(s) => s,
            None if matches!(app_env.as_str(), "development" | "test") => {
                "share-dev-local-only-app-secret-do-not-use-in-prod".to_string()
            }
            None => return Err(StorageError::MissingConfig("APP_SECRET")),
        };
        let public_base_url = non_empty_env("PUBLIC_BASE_URL");
        let trust_proxy_headers = parse_bool_env("TRUST_PROXY_HEADERS");
        let s3_endpoint = non_empty_env("S3_ENDPOINT");
        let s3_region = non_empty_env("S3_REGION").unwrap_or_else(|| "us-east-1".to_string());
        let s3_access_key = non_empty_env("S3_ACCESS_KEY");
        let s3_secret_key = non_empty_env("S3_SECRET_KEY");
        let s3_bucket_raw_sources = non_empty_env("S3_BUCKET_RAW_SOURCES")
            .unwrap_or_else(|| "share-raw-sources".to_string());
        let s3_bucket_claim_proofs = non_empty_env("S3_BUCKET_CLAIM_PROOFS")
            .unwrap_or_else(|| "share-claim-proofs".to_string());
        let smtp_host = non_empty_env("SMTP_HOST");
        let smtp_port = env::var("SMTP_PORT").ok().and_then(|v| v.parse::<u16>().ok());
        let smtp_from = non_empty_env("SMTP_FROM");
        let smtp_tls_enabled = parse_bool_env("SMTP_TLS_ENABLED");
        let smtp_password = non_empty_env("SMTP_PASSWORD");
        let smtp_secret_configured =
            smtp_password.is_some() || non_empty_env("SMTP_SECRET_REF").is_some();
        let orcid_client_id = non_empty_env("ORCID_CLIENT_ID");
        let orcid_client_secret = non_empty_env("ORCID_CLIENT_SECRET");
        let orcid_configured = orcid_client_id.is_some() && orcid_client_secret.is_some();
        let orcid_redirect_uri = non_empty_env("ORCID_REDIRECT_URI");
        let orcid_env = non_empty_env("ORCID_ENV").filter(|v| v == "production" || v == "sandbox");
        let openalex_api_key = non_empty_env("OPENALEX_API_KEY");
        let openalex_configured = openalex_api_key.is_some();
        let maintenance_mode = parse_bool_env("MAINTENANCE_MODE");

        Ok(Self {
            app_env,
            api_host,
            api_port,
            app_secret,
            public_base_url,
            trust_proxy_headers,
            database_url,
            opensearch_url,
            opensearch_works_index,
            opensearch_scholars_index,
            s3_endpoint,
            s3_region,
            s3_access_key,
            s3_secret_key,
            s3_bucket_raw_sources,
            s3_bucket_claim_proofs,
            smtp_host,
            smtp_port,
            smtp_from,
            smtp_tls_enabled,
            smtp_password,
            smtp_secret_configured,
            orcid_client_id,
            orcid_client_secret,
            orcid_configured,
            orcid_redirect_uri,
            orcid_env,
            openalex_api_key,
            openalex_configured,
            maintenance_mode,
        })
    }

    /// 可选独立 SMTP 登录用户名（用于 Resend/SES 等用户名与发件地址分离的服务）；未配置时回退到发件地址。
    pub fn smtp_login_username(&self, fallback_from: &str) -> String {
        non_empty_env("SMTP_USERNAME")
            .filter(|v| !v.contains('\0'))
            .unwrap_or_else(|| fallback_from.to_owned())
    }

    /// DI24 邮箱渠道就绪判定：须配置 SMTP 主机/端口、发件身份与回调域名；非开发/测试环境还须启用 TLS 与秘密引用。
    pub fn email_channel_ready(&self) -> bool {
        let base_ok = self.smtp_host.is_some()
            && self.smtp_port.is_some()
            && self.smtp_from.is_some()
            && self.public_base_url.is_some();
        let is_local_dev = matches!(self.app_env.as_str(), "development" | "test");
        if is_local_dev {
            base_ok
        } else {
            base_ok && self.smtp_tls_enabled && self.smtp_secret_configured
        }
    }

    /// DI24 ORCID 渠道就绪判定：须同时配置 client_id/secret、固定回调 URI 与 production/sandbox 环境标识。
    pub fn orcid_channel_ready(&self) -> bool {
        self.orcid_configured && self.orcid_redirect_uri.is_some() && self.orcid_env.is_some()
    }

    pub fn capabilities(&self) -> CapabilitiesSnapshot {
        let email_ok = self.email_channel_ready();
        let orcid_ok = self.orcid_channel_ready();
        CapabilitiesSnapshot {
            registration: email_ok && !self.maintenance_mode,
            claim_email: email_ok && !self.maintenance_mode,
            claim_orcid: orcid_ok && !self.maintenance_mode,
            claim_manual: !self.maintenance_mode,
            maintenance: self.maintenance_mode,
        }
    }
}

fn parse_bool_env(name: &str) -> bool {
    matches!(
        non_empty_env(name)
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("missing required configuration key: {0}")]
    MissingConfig(&'static str),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("invalid idempotency key format (DI17 requires 16-128 visible ASCII chars)")]
    InvalidIdempotencyKey,
    #[error("idempotency key reused with different request payload")]
    IdempotencyKeyReused,
    #[error("concurrent operation with same idempotency key is still in progress")]
    OperationInProgress,
}

pub async fn connect_pg_pool(database_url: &str, max_connections: u32) -> Result<PgPool, StorageError> {
    connect_pg_pool_with_timeout(database_url, max_connections, None).await
}

pub async fn connect_pg_pool_with_timeout(
    database_url: &str,
    max_connections: u32,
    statement_timeout_ms: Option<u64>,
) -> Result<PgPool, StorageError> {
    let timeout_ms = statement_timeout_ms.filter(|&ms| ms > 0);
    let opts = PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .idle_timeout(std::time::Duration::from_secs(300))
        .after_connect(move |conn, _meta| {
            Box::pin(async move {
                // 关闭会话级 LLVM JIT：避免复杂多分支 CTE（如 statistics.sql）因未执行回退分支的估算高成本
                // 触发 396 函数 LLVM 编译（实测可将冷查询从 1.77s 降至 <6ms）。
                sqlx::query("SET jit = off").execute(&mut *conn).await?;
                if let Some(ms) = timeout_ms {
                    sqlx::query(&format!("SET statement_timeout = '{ms}ms'"))
                        .execute(&mut *conn)
                        .await?;
                }
                Ok(())
            })
        });
    let pool = opts.connect(database_url).await?;
    Ok(pool)
}

/// 空库先创建 Schema v2，在会话级咨询锁内按序补齐迁移。
pub async fn ensure_initial_schema(pool: &PgPool) -> Result<(), StorageError> {
    const TEAM_ATLAS: &str =
        include_str!("../../../../infra/postgres/migrations/0012_coauthor_team_atlas.sql");
    const OVERVIEW_INDEXES: &str = include_str!(
        "../../../../infra/postgres/migrations/0011_coauthor_overview_perf_indexes.sql"
    );
    const PERF_BOOST_INDEXES: &str =
        include_str!("../../../../infra/postgres/migrations/0013_perf_boost_indexes.sql");
    const WAVE0_HOUSEKEEPING: &str =
        include_str!("../../../../infra/postgres/migrations/0014_wave0_autovacuum_and_housekeeping.sql");
    const WAVE1_PERF_CORE: &str =
        include_str!("../../../../infra/postgres/migrations/0015_wave1_perf_core.sql");
    const WAVE2_SCALE_CLEANUP: &str =
        include_str!("../../../../infra/postgres/migrations/0016_wave2_scale_and_cleanup.sql");
    const WAVE3_PERF_POLISH: &str =
        include_str!("../../../../infra/postgres/migrations/0017_wave3_perf_polish.sql");
    const WAVE3_ROUND2_PERF: &str =
        include_str!("../../../../infra/postgres/migrations/0018_wave3_round2_perf.sql");
    const WAVE3_ROUND3_PERF: &str =
        include_str!("../../../../infra/postgres/migrations/0019_wave3_r3_perf.sql");
    const KEYWORD_INSIGHTS_STATS: &str = include_str!(
        "../../../../infra/postgres/migrations/0020_keyword_insights_and_org_topic_stats.sql"
    );
    let mut conn = pool.acquire().await?;
    sqlx::query("SELECT pg_advisory_lock(7391002)")
        .execute(&mut *conn)
        .await?;
    let result: Result<(), StorageError> = async {
        let exists: Option<String> =
            sqlx::query_scalar("SELECT to_regclass('public.accounts')::text")
                .fetch_one(&mut *conn)
                .await?;
        if exists.is_none() {
            sqlx::raw_sql(INITIAL_MIGRATION_SQL)
                .execute(&mut *conn)
                .await?;
        }
        let v4_ready: bool = sqlx::query_scalar(
            "SELECT to_regclass('governance_cases') IS NOT NULL
                AND to_regclass('coauthor_large_paper_authors') IS NOT NULL
                AND to_regclass('organization_relations') IS NOT NULL
                AND to_regclass('contribution_history') IS NOT NULL
                AND EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = current_schema()
                      AND table_name = 'contributions'
                      AND column_name = 'decision_source'
                )",
        )
        .fetch_one(&mut *conn)
        .await?;
        if !v4_ready {
            for migration_sql in [
                include_str!(
                    "../../../../infra/postgres/migrations/0002_scale_and_governance_indexes.sql"
                ),
                include_str!("../../../../infra/postgres/migrations/0003_perf_scale_indexes.sql"),
                include_str!(
                    "../../../../infra/postgres/migrations/0004_coauthor_edge_indexes.sql"
                ),
                include_str!(
                    "../../../../infra/postgres/migrations/0005_disambiguation_and_cleanup.sql"
                ),
                include_str!("../../../../infra/postgres/migrations/0006_ai_governance.sql"),
                include_str!("../../../../infra/postgres/migrations/0007_ai_governance_v4.sql"),
                include_str!("../../../../infra/postgres/migrations/0008_ai_cost_precision.sql"),
                include_str!("../../../../infra/postgres/migrations/0009_ai_governance_v5.sql"),
                include_str!(
                    "../../../../infra/postgres/migrations/0010_collection_estimated_total.sql"
                ),
                OVERVIEW_INDEXES,
                TEAM_ATLAS,
                PERF_BOOST_INDEXES,
                WAVE0_HOUSEKEEPING,
                WAVE1_PERF_CORE,
                WAVE2_SCALE_CLEANUP,
                WAVE3_PERF_POLISH,
                WAVE3_ROUND2_PERF,
                WAVE3_ROUND3_PERF,
                KEYWORD_INSIGHTS_STATS,
            ] {
                sqlx::raw_sql(migration_sql).execute(&mut *conn).await?;
            }
        } else {
            let cost_precision_ready: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = current_schema()
                      AND table_name = 'ai_usage_daily'
                      AND column_name = 'cost_nano_cny'
                )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !cost_precision_ready {
                sqlx::raw_sql(include_str!(
                    "../../../../infra/postgres/migrations/0008_ai_cost_precision.sql"
                ))
                .execute(&mut *conn)
                .await?;
            }
            let v5_ready: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = current_schema()
                      AND table_name = 'contributions'
                      AND column_name = 'canonical_name_key'
                ) AND EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = current_schema()
                      AND table_name = 'governance_dirty_buckets'
                      AND column_name = 'priority_tier'
                )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !v5_ready {
                sqlx::raw_sql(include_str!(
                    "../../../../infra/postgres/migrations/0009_ai_governance_v5.sql"
                ))
                .execute(&mut *conn)
                .await?;
            }
            let estimated_total_ready: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = current_schema()
                      AND table_name = 'collection_tasks'
                      AND column_name = 'estimated_total'
                )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !estimated_total_ready {
                sqlx::raw_sql(include_str!(
                    "../../../../infra/postgres/migrations/0010_collection_estimated_total.sql"
                ))
                .execute(&mut *conn)
                .await?;
            }
            let overview_indexes_ready: bool = sqlx::query_scalar(
                "SELECT count(*) = 4 FROM pg_indexes
                 WHERE schemaname = current_schema() AND indexname IN (
                     'ix_outbox_events_visibility_tighten',
                     'ix_contributions_org_confirmed',
                     'ix_contributions_paper_author_confirmed',
                     'ix_contributions_scholar_author_confirmed'
                 )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !overview_indexes_ready {
                sqlx::raw_sql(OVERVIEW_INDEXES).execute(&mut *conn).await?;
            }
            let atlas_ready: bool = sqlx::query_scalar(
                "SELECT to_regclass('coauthor_team_atlas') IS NOT NULL
                    AND to_regclass('coauthor_team_members') IS NOT NULL
                    AND to_regclass('ix_team_members_scholar') IS NOT NULL",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !atlas_ready {
                sqlx::raw_sql(TEAM_ATLAS).execute(&mut *conn).await?;
            }
            let perf_boost_ready: bool = sqlx::query_scalar(
                "SELECT count(*) = 7 FROM pg_indexes
                 WHERE schemaname = current_schema() AND indexname IN (
                     'ix_scholar_source_mappings_ext_key',
                     'ix_scholar_name_keys_pattern',
                     'ix_gov_dirty_buckets_claim',
                     'ix_gov_dirty_buckets_active_lease',
                     'ix_gov_case_members_public',
                     'ix_disambig_excl_contrib_id',
                     'ix_gov_cases_org_key_active'
                 )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !perf_boost_ready {
                sqlx::raw_sql(PERF_BOOST_INDEXES).execute(&mut *conn).await?;
            }
            let wave0_ready: bool = sqlx::query_scalar(
                "SELECT count(*) = 4 FROM pg_indexes
                 WHERE schemaname = current_schema() AND indexname IN (
                     'ix_idempotency_expires_at',
                     'ix_outbox_deliveries_succeeded_processed',
                     'ix_outbox_events_normal_created',
                     'ix_stat_summary_meta_event_generated'
                 )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !wave0_ready {
                sqlx::raw_sql(WAVE0_HOUSEKEEPING).execute(&mut *conn).await?;
            }
            let wave1_ready: bool = sqlx::query_scalar(
                "SELECT to_regclass('stat_yearly_totals') IS NOT NULL
                    AND to_regclass('coauthor_teams') IS NOT NULL
                    AND to_regclass('achievement_field_owners') IS NOT NULL
                    AND EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = current_schema()
                          AND table_name = 'coauthor_team_atlas'
                          AND column_name = 'core_payload'
                    )
                    AND (SELECT count(*) = 4 FROM pg_indexes
                         WHERE schemaname = current_schema() AND indexname IN (
                             'ix_outbox_events_hard_takedown',
                             'ix_stat_keyword_yearly_topk',
                             'ix_achievement_orgs_confirmed_nonnull',
                             'ix_audit_logs_created_id_desc'
                         ))",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !wave1_ready {
                sqlx::raw_sql(WAVE1_PERF_CORE).execute(&mut *conn).await?;
            }
            let wave2_ready: bool = sqlx::query_scalar(
                "SELECT count(*) = 5 FROM pg_indexes
                 WHERE schemaname = current_schema() AND indexname IN (
                     'ix_disambig_excl_primary_pair',
                     'ix_disambig_excl_secondary_pair',
                     'ix_ownership_disputes_scholar_status',
                     'ix_gov_decisions_filter_id_desc',
                     'ix_gov_decisions_active_id_desc'
                 )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !wave2_ready {
                sqlx::raw_sql(WAVE2_SCALE_CLEANUP).execute(&mut *conn).await?;
            }
            let wave3_ready: bool = sqlx::query_scalar(
                "SELECT count(*) = 2 FROM pg_indexes
                 WHERE schemaname = current_schema() AND indexname IN (
                     'ix_achievements_published_scope_type_year',
                     'ix_scholars_published_real_id'
                 )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !wave3_ready {
                sqlx::raw_sql(WAVE3_PERF_POLISH).execute(&mut *conn).await?;
            }
            let wave3_r2_ready: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = current_schema()
                          AND table_name = 'coauthor_team_atlas'
                          AND column_name = 'overview_seeds'
                    )
                    AND (SELECT count(*) = 7 FROM pg_indexes
                         WHERE schemaname = current_schema() AND indexname IN (
                             'ix_scholars_non_public_real_id',
                             'ix_achievements_non_public_real_paper_id',
                             'ix_claim_apps_pending_created',
                             'ix_submissions_submitted_created',
                             'ix_corrections_submitted_created',
                             'ix_privacy_requests_submitted_created',
                             'ix_ownership_disputes_open_created'
                         ))",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !wave3_r2_ready {
                sqlx::raw_sql(WAVE3_ROUND2_PERF).execute(&mut *conn).await?;
            }
            let wave3_r3_ready: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                     SELECT 1 FROM pg_indexes
                     WHERE schemaname = current_schema()
                       AND indexname = 'ix_governance_decisions_auto_created'
                 )",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !wave3_r3_ready {
                sqlx::raw_sql(WAVE3_ROUND3_PERF).execute(&mut *conn).await?;
            }
            let keyword_insights_ready: bool = sqlx::query_scalar(
                "SELECT to_regclass('stat_keyword_org_yearly') IS NOT NULL
                    AND to_regclass('stat_keyword_topic_yearly') IS NOT NULL
                    AND to_regclass('stat_keyword_dimension_totals') IS NOT NULL
                    AND EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = current_schema()
                          AND table_name = 'coauthor_team_atlas'
                          AND column_name = 'total_edges'
                    )
                    AND (SELECT count(*) = 4 FROM pg_indexes
                         WHERE schemaname = current_schema() AND indexname IN (
                             'ix_stat_keyword_yearly_lookup',
                             'ix_stat_kw_org_yearly_partition',
                             'ix_stat_kw_topic_yearly_partition',
                             'ix_stat_kw_dim_totals_partition'
                         ))",
            )
            .fetch_one(&mut *conn)
            .await?;
            if !keyword_insights_ready {
                sqlx::raw_sql(KEYWORD_INSIGHTS_STATS)
                    .execute(&mut *conn)
                    .await?;
            }
        }
        let public_indexes_ready: bool = sqlx::query_scalar(
            "SELECT count(*) = 5 FROM pg_indexes WHERE schemaname = current_schema()
             AND indexname IN ('ix_contributions_paper_author_affil',
                'ix_contributions_scholar_author_affil', 'ix_org_source_mappings_confirmed_org',
                'ix_organizations_normalized_name_trgm', 'ix_organizations_canonical_name_trgm')",
        )
        .fetch_one(&mut *conn)
        .await?;
        if !public_indexes_ready {
            sqlx::raw_sql(include_str!(
                "../../../../infra/postgres/migrations/0024_public_perf_indexes.sql"
            ))
            .execute(&mut *conn)
            .await?;
        }
        Ok(())
    }
    .await;
    let _ = sqlx::query("SELECT pg_advisory_unlock(7391002)")
        .execute(&mut *conn)
        .await;
    result
}

/// 统一 SHA-256 十六进制摘要（用于请求体哈希、会话/令牌哈希等）。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// RFC 2104 HMAC-SHA256 确定性派生与当前 `share_session` Cookie 绑定的 CSRF Token（ADR08 / DI02）。
/// 数据库 `sessions.csrf_token_hash` 仅存 `sha256_hex(csrf_token.as_bytes())`；
/// `login` 与 `get_session` 均可由服务端 `app_secret` + HttpOnly Cookie 原值无状态重算同一 Token，
/// 既不在数据库留存明文，又支持浏览器刷新与多标签页同时保持有效。
pub fn derive_csrf_token(app_secret: &str, raw_session_secret: &str) -> String {
    const BLOCK_SIZE: usize = 64;
    let key_bytes = app_secret.as_bytes();
    let mut key_block = [0u8; BLOCK_SIZE];
    if key_bytes.len() > BLOCK_SIZE {
        let mut h = Sha256::new();
        h.update(key_bytes);
        let digest = h.finalize();
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key_bytes.len()].copy_from_slice(key_bytes);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(b"share-csrf-v1:");
    inner.update(raw_session_secret.as_bytes());
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    hex::encode(outer.finalize())
}

/// 写入 Outbox 事件并同事务扇出至指定消费者队列（ADR03）。
pub struct OutboxEventInput<'a> {
    pub object_kind: &'a str,
    pub object_public_id: Uuid,
    pub object_version: i64,
    pub event_type: &'a str,
    pub priority: i16,
    pub payload: serde_json::Value,
    pub consumers: &'a [OutboxConsumer],
}

pub async fn publish_outbox_in_tx(
    tx: &mut PgTx<'_>,
    input: OutboxEventInput<'_>,
) -> Result<Uuid, StorageError> {
    let row = sqlx::query(
        r#"
        INSERT INTO outbox_events (object_kind, object_public_id, object_version, event_type, priority, payload)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (object_kind, object_public_id, object_version, event_type)
        DO UPDATE SET priority = LEAST(outbox_events.priority, EXCLUDED.priority)
        RETURNING id, public_id
        "#,
    )
    .bind(input.object_kind)
    .bind(input.object_public_id)
    .bind(input.object_version)
    .bind(input.event_type)
    .bind(input.priority)
    .bind(&input.payload)
    .fetch_one(&mut **tx)
    .await?;

    let event_db_id: i64 = row.get("id");
    let event_public_id: Uuid = row.get("public_id");

    for consumer in input.consumers {
        sqlx::query(
            r#"
            INSERT INTO outbox_consumer_deliveries (outbox_event_id, consumer_name)
            VALUES ($1, $2)
            ON CONFLICT (outbox_event_id, consumer_name) DO NOTHING
            "#,
        )
        .bind(event_db_id)
        .bind(consumer.as_str())
        .execute(&mut **tx)
        .await?;
    }

    Ok(event_public_id)
}

#[derive(Serialize)]
struct BatchedEvent<'a> {
    object_kind: &'a str,
    object_public_id: Uuid,
    object_version: i64,
    event_type: &'a str,
    payload: &'a serde_json::Value,
    priority: i16,
    consumers: Vec<&'static str>,
    position: usize,
}

fn group_events<'a>(inputs: &'a [OutboxEventInput<'_>]) -> Vec<BatchedEvent<'a>> {
    let mut positions = std::collections::HashMap::new();
    let mut events = Vec::new();
    for input in inputs {
        let key = (
            input.object_kind,
            input.object_public_id,
            input.object_version,
            input.event_type,
        );
        let position = *positions.entry(key).or_insert_with(|| {
            let position = events.len();
            events.push(BatchedEvent {
                object_kind: input.object_kind,
                object_public_id: input.object_public_id,
                object_version: input.object_version,
                event_type: input.event_type,
                payload: &input.payload,
                priority: input.priority,
                consumers: Vec::new(),
                position,
            });
            position
        });
        let event = &mut events[position];
        event.priority = event.priority.min(input.priority);
        for consumer in input.consumers {
            if !event.consumers.contains(&consumer.as_str()) {
                event.consumers.push(consumer.as_str());
            }
        }
    }
    events
}

/// 同一事件保留首份载荷、最高优先级和全部消费者。返回不同事件键的数量。
pub async fn publish_outbox_batch_in_tx(
    tx: &mut PgTx<'_>,
    inputs: &[OutboxEventInput<'_>],
) -> Result<usize, StorageError> {
    let events = group_events(inputs);
    if events.is_empty() {
        return Ok(0);
    }
    sqlx::query(
        "WITH input AS MATERIALIZED (
            SELECT * FROM jsonb_to_recordset($1) AS x(object_kind text, object_public_id uuid,
                object_version bigint, event_type text, priority smallint, payload jsonb,
                consumers text[], position bigint)
         ), saved AS (
            INSERT INTO outbox_events(object_kind,object_public_id,object_version,event_type,priority,payload)
            SELECT object_kind,object_public_id,object_version,event_type,priority,payload
            FROM input ORDER BY position
            ON CONFLICT (object_kind,object_public_id,object_version,event_type)
            DO UPDATE SET priority=LEAST(outbox_events.priority, EXCLUDED.priority)
            RETURNING id,object_kind,object_public_id,object_version,event_type
         )
         INSERT INTO outbox_consumer_deliveries(outbox_event_id,consumer_name)
         SELECT s.id,c.consumer FROM saved s JOIN input i
         USING(object_kind,object_public_id,object_version,event_type)
         CROSS JOIN LATERAL unnest(i.consumers) WITH ORDINALITY AS c(consumer,ord)
         ORDER BY i.position,c.ord
         ON CONFLICT (outbox_event_id,consumer_name) DO NOTHING",
    )
    .bind(sqlx::types::Json(&events))
    .execute(&mut **tx)
    .await?;
    Ok(events.len())
}

#[test]
fn repeated_event_retains_first_payload_and_all_consumers() {
    let first = OutboxEventInput {
        object_kind: "achievement",
        object_public_id: Uuid::nil(),
        object_version: 2,
        event_type: "ACHIEVEMENT_UPSERTED",
        priority: 10,
        payload: serde_json::json!({"year":2020}),
        consumers: &[OutboxConsumer::SearchProjector],
    };
    let second = OutboxEventInput {
        priority: 1,
        payload: serde_json::json!({}),
        consumers: &[
            OutboxConsumer::SearchProjector,
            OutboxConsumer::StatsProjector,
        ],
        ..first
    };
    let inputs = [first, second];
    let grouped = group_events(&inputs);
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].priority, 1);
    assert_eq!(grouped[0].payload, &inputs[0].payload);
    assert_eq!(
        grouped[0].consumers,
        ["search_projector", "stats_projector"]
    );
}

/// 写入追加式审计日志（FR15 / DI27）。
pub struct AuditLogInput<'a> {
    pub actor_kind: &'a str,
    pub actor_account_db_id: Option<i64>,
    pub operator_id: Option<&'a str>,
    pub operation_id: &'a str,
    pub target_kind: &'a str,
    pub target_public_id: Option<Uuid>,
    pub result: AuditResult,
    pub before_version: Option<i64>,
    pub after_version: Option<i64>,
    pub reason: Option<&'a str>,
    pub request_id: &'a str,
    pub details: serde_json::Value,
}

pub async fn record_audit_in_tx(
    tx: &mut PgTx<'_>,
    input: AuditLogInput<'_>,
) -> Result<Uuid, StorageError> {
    let public_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO audit_logs (
            actor_kind, actor_account_id, operator_id, operation_id,
            target_kind, target_public_id, result, before_version, after_version,
            reason, request_id, details
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        RETURNING public_id
        "#,
    )
    .bind(input.actor_kind)
    .bind(input.actor_account_db_id)
    .bind(input.operator_id)
    .bind(input.operation_id)
    .bind(input.target_kind)
    .bind(input.target_public_id)
    .bind(input.result.as_str())
    .bind(input.before_version)
    .bind(input.after_version)
    .bind(input.reason)
    .bind(input.request_id)
    .bind(&input.details)
    .fetch_one(&mut **tx)
    .await?;

    Ok(public_id)
}

/// 24 小时幂等抢占结果（DI17）。
#[derive(Debug, Clone)]
pub enum IdempotencyAcquire {
    /// 首次执行：获得本次幂等记录数据库 ID，业务完成后须调用 `complete_idempotency`。
    Acquired(i64),
    /// 同键同载荷重放：直接返回首次已提交的 `(HTTP 状态码, JSON 响应体)`。
    Replayed {
        status: u16,
        body: serde_json::Value,
    },
}

#[derive(Debug, Clone)]
pub struct IdempotencyScope<'a> {
    pub actor_key: &'a str,
    pub operation_id: &'a str,
    pub target_id: &'a str,
    pub idempotency_key: &'a str,
    pub request_hash: &'a str,
}

/// 按 DI17 执行 24 小时作用域幂等检查与并发等待（最多等待 5 秒后返 `OperationInProgress`）。
pub async fn acquire_idempotency(
    pool: &PgPool,
    scope: IdempotencyScope<'_>,
) -> Result<IdempotencyAcquire, StorageError> {
    if !is_valid_idempotency_key(scope.idempotency_key) {
        return Err(StorageError::InvalidIdempotencyKey);
    }

    let now = Utc::now();
    let expires_at = now + Duration::hours(24);

    // 清理该键已过期条目，以及超过 2 分钟仍停留在 in_progress 的孤儿占位（防止进程崩溃导致 24h 锁死）
    let stale_in_progress_cutoff = now - Duration::minutes(2);
    sqlx::query(
        r#"
        DELETE FROM idempotency_records
        WHERE actor_key = $1 AND operation_id = $2 AND target_id = $3 AND idempotency_key = $4
          AND (expires_at <= $5 OR (status = 'in_progress' AND created_at <= $6))
        "#,
    )
    .bind(scope.actor_key)
    .bind(scope.operation_id)
    .bind(scope.target_id)
    .bind(scope.idempotency_key)
    .bind(now)
    .bind(stale_in_progress_cutoff)
    .execute(pool)
    .await?;

    let inserted: Option<i64> = sqlx::query_scalar(
        r#"
        INSERT INTO idempotency_records (
            actor_key, operation_id, target_id, idempotency_key, request_hash, status, expires_at
        )
        VALUES ($1, $2, $3, $4, $5, 'in_progress', $6)
        ON CONFLICT (actor_key, operation_id, target_id, idempotency_key) DO NOTHING
        RETURNING id
        "#,
    )
    .bind(scope.actor_key)
    .bind(scope.operation_id)
    .bind(scope.target_id)
    .bind(scope.idempotency_key)
    .bind(scope.request_hash)
    .bind(expires_at)
    .fetch_optional(pool)
    .await?;

    if let Some(record_id) = inserted {
        return Ok(IdempotencyAcquire::Acquired(record_id));
    }

    // 已存在未过期记录：检查哈希并在 in_progress 时最多轮询等待 5 秒（DI17）
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let existing = sqlx::query(
            r#"
            SELECT request_hash, status, response_status, response_body
            FROM idempotency_records
            WHERE actor_key = $1 AND operation_id = $2 AND target_id = $3 AND idempotency_key = $4
              AND expires_at > now()
            "#,
        )
        .bind(scope.actor_key)
        .bind(scope.operation_id)
        .bind(scope.target_id)
        .bind(scope.idempotency_key)
        .fetch_optional(pool)
        .await?;

        let Some(row) = existing else {
            // 若并发占位方因业务回滚已释放 `in_progress` 锁，则立即重试抢占一次
            let retried: Option<i64> = sqlx::query_scalar(
                r#"
                INSERT INTO idempotency_records (
                    actor_key, operation_id, target_id, idempotency_key, request_hash, status, expires_at
                )
                VALUES ($1, $2, $3, $4, $5, 'in_progress', $6)
                ON CONFLICT (actor_key, operation_id, target_id, idempotency_key) DO NOTHING
                RETURNING id
                "#,
            )
            .bind(scope.actor_key)
            .bind(scope.operation_id)
            .bind(scope.target_id)
            .bind(scope.idempotency_key)
            .bind(scope.request_hash)
            .bind(expires_at)
            .fetch_optional(pool)
            .await?;
            if let Some(record_id) = retried {
                return Ok(IdempotencyAcquire::Acquired(record_id));
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(StorageError::OperationInProgress);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            continue;
        };

        let existing_hash: String = row.get("request_hash");
        if existing_hash != scope.request_hash {
            return Err(StorageError::IdempotencyKeyReused);
        }

        let status: String = row.get("status");
        if status == "completed" {
            let code: i16 = row.get("response_status");
            let body: serde_json::Value = row.get("response_body");
            return Ok(IdempotencyAcquire::Replayed {
                status: code as u16,
                body,
            });
        }

        if tokio::time::Instant::now() >= deadline {
            return Err(StorageError::OperationInProgress);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// 业务事务失败或回滚时释放未提交的 `in_progress` 幂等占位（仅删除 `status = 'in_progress'` 行），
/// 避免同键在 24 小时内持续返回 409 `OPERATION_IN_PROGRESS`。
pub async fn release_idempotency(pool: &PgPool, record_id: i64) -> Result<(), StorageError> {
    sqlx::query(
        r#"
        DELETE FROM idempotency_records
        WHERE id = $1 AND status = 'in_progress'
        "#,
    )
    .bind(record_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 在业务事务内原子标记幂等记录为 `completed`；带严格 fencing 检查：
/// 仅当 `id = $1 AND status = 'in_progress'` 恰好命中 1 行时才成功，
/// 若该占位已被超时回收或被其他执行者接管（影响 0 行），则返回 `StorageError::OperationInProgress`
/// 迫使当前业务事务整体回滚，杜绝双提交。
pub async fn complete_idempotency_in_tx(
    tx: &mut PgTx<'_>,
    record_id: i64,
    status: u16,
    body: &serde_json::Value,
) -> Result<(), StorageError> {
    let result = sqlx::query(
        r#"
        UPDATE idempotency_records
        SET status = 'completed', response_status = $2, response_body = $3
        WHERE id = $1 AND status = 'in_progress'
        "#,
    )
    .bind(record_id)
    .bind(status as i16)
    .bind(body)
    .execute(&mut **tx)
    .await?;
    if result.rows_affected() != 1 {
        return Err(StorageError::OperationInProgress);
    }
    Ok(())
}

/// 服务端已验证会话快照（从 PostgreSQL 实时核验账号状态与双时限，DI02 / DI04）。
#[derive(Debug, Clone)]
pub struct VerifiedSession {
    pub session_public_id: Uuid,
    pub account_db_id: i64,
    pub account_public_id: AccountId,
    pub is_admin: bool,
    pub csrf_token_hash: String,
    pub idle_expires_at: DateTime<Utc>,
    pub absolute_expires_at: DateTime<Utc>,
}

/// 核验服务端会话并按 5 分钟节流窗口刷新 `last_seen_at` 与 30 分钟空闲滑窗（不超过 `absolute_expires_at`）。
/// 距离上次刷新未满 5 分钟时走零写锁只读路径，避免轮询与并发读放大 `sessions` 行锁。
pub async fn lookup_active_session(
    pool: &PgPool,
    raw_cookie_secret: &str,
) -> Result<Option<VerifiedSession>, StorageError> {
    let secret_hash = sha256_hex(raw_cookie_secret.as_bytes());
    let row = sqlx::query(
        r#"
        SELECT s.public_id AS session_public_id,
               s.account_id AS account_db_id,
               a.public_id AS account_public_id,
               a.is_admin,
               s.csrf_token_hash,
               s.idle_expires_at,
               s.absolute_expires_at,
               (s.idle_expires_at < LEAST(now() + INTERVAL '25 minutes', s.absolute_expires_at)) AS needs_slide
        FROM sessions AS s
        JOIN accounts AS a ON s.account_id = a.id
        WHERE s.secret_hash = $1
          AND s.revoked_at IS NULL
          AND s.idle_expires_at > now()
          AND s.absolute_expires_at > now()
          AND a.status = 'active'
        "#,
    )
    .bind(&secret_hash)
    .fetch_optional(pool)
    .await?;

    let Some(r) = row else {
        return Ok(None);
    };

    let needs_slide: bool = r.get("needs_slide");
    if !needs_slide {
        return Ok(Some(VerifiedSession {
            session_public_id: r.get("session_public_id"),
            account_db_id: r.get("account_db_id"),
            account_public_id: AccountId(r.get("account_public_id")),
            is_admin: r.get("is_admin"),
            csrf_token_hash: r.get("csrf_token_hash"),
            idle_expires_at: r.get("idle_expires_at"),
            absolute_expires_at: r.get("absolute_expires_at"),
        }));
    }

    let updated = sqlx::query(
        r#"
        UPDATE sessions AS s
        SET last_seen_at = now(),
            idle_expires_at = LEAST(now() + INTERVAL '30 minutes', s.absolute_expires_at)
        FROM accounts AS a
        WHERE s.account_id = a.id
          AND s.secret_hash = $1
          AND s.revoked_at IS NULL
          AND s.idle_expires_at > now()
          AND s.absolute_expires_at > now()
          AND a.status = 'active'
        RETURNING s.public_id AS session_public_id,
                  s.account_id AS account_db_id,
                  a.public_id AS account_public_id,
                  a.is_admin,
                  s.csrf_token_hash,
                  s.idle_expires_at,
                  s.absolute_expires_at
        "#,
    )
    .bind(&secret_hash)
    .fetch_optional(pool)
    .await?;

    Ok(updated.map(|u| VerifiedSession {
        session_public_id: u.get("session_public_id"),
        account_db_id: u.get("account_db_id"),
        account_public_id: AccountId(u.get("account_public_id")),
        is_admin: u.get("is_admin"),
        csrf_token_hash: u.get("csrf_token_hash"),
        idle_expires_at: u.get("idle_expires_at"),
        absolute_expires_at: u.get("absolute_expires_at"),
    }))
}

/// 定期小批清理过期会话、令牌、幂等占位、历史已完成 Outbox 投递与事件回执，防止无界表持续膨胀。
/// 永不删除 `priority = 1` 下架事件，确保 `visibility_version` 单调不回退。
pub async fn run_housekeeping_tick(pool: &PgPool) -> Result<usize, StorageError> {
    const BATCH: i64 = 5_000;
    let mut removed = 0usize;
    let statements = [
        "WITH victim AS (
            SELECT id FROM sessions
            WHERE idle_expires_at < now() - INTERVAL '1 day'
               OR absolute_expires_at < now() - INTERVAL '1 day'
               OR (revoked_at IS NOT NULL AND revoked_at < now() - INTERVAL '7 days')
            LIMIT $1
         ) DELETE FROM sessions WHERE id IN (SELECT id FROM victim)",
        "WITH victim AS (
            SELECT id FROM auth_tokens
            WHERE expires_at < now() - INTERVAL '7 days'
            LIMIT $1
         ) DELETE FROM auth_tokens WHERE id IN (SELECT id FROM victim)",
        "WITH victim AS (
            SELECT id FROM orcid_oauth_states
            WHERE expires_at < now() - INTERVAL '1 day'
            LIMIT $1
         ) DELETE FROM orcid_oauth_states WHERE id IN (SELECT id FROM victim)",
        "WITH victim AS (
            SELECT id FROM claim_email_challenges
            WHERE expires_at < now() - INTERVAL '7 days'
            LIMIT $1
         ) DELETE FROM claim_email_challenges WHERE id IN (SELECT id FROM victim)",
        "WITH victim AS (
            SELECT id FROM idempotency_records
            WHERE expires_at < now()
            LIMIT $1
         ) DELETE FROM idempotency_records WHERE id IN (SELECT id FROM victim)",
        "WITH victim AS (
            SELECT id FROM outbox_consumer_deliveries
            WHERE status = 'succeeded' AND processed_at < now() - INTERVAL '3 days'
            LIMIT $1
         ) DELETE FROM outbox_consumer_deliveries WHERE id IN (SELECT id FROM victim)",
        "WITH victim AS (
            SELECT e.id FROM outbox_events e
            WHERE e.priority > 1
              AND e.created_at < now() - INTERVAL '7 days'
              AND NOT EXISTS (
                  SELECT 1 FROM outbox_consumer_deliveries d
                  WHERE d.outbox_event_id = e.id AND d.status <> 'succeeded'
              )
            LIMIT $1
         ) DELETE FROM outbox_events WHERE id IN (SELECT id FROM victim)",
        "WITH victim AS (
            SELECT summary_key FROM stat_summary_meta
            WHERE summary_key LIKE 'stats:event:%'
              AND generated_at < now() - INTERVAL '7 days'
            LIMIT $1
         ) DELETE FROM stat_summary_meta WHERE summary_key IN (SELECT summary_key FROM victim)",
    ];
    for sql in statements {
        let done = sqlx::query(sql).bind(BATCH).execute(pool).await?;
        removed += done.rows_affected() as usize;
    }
    Ok(removed)
}
