use async_trait::async_trait;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
    middleware,
};
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, request_id_and_no_store_middleware,
    tx_handoffs::{
        AchievementLineageTxWriter, AchievementSplitPartition, BindingTxWriter,
        ClassificationTxWriter, ManualSourceTxWriter, NotificationEnqueueInput,
        NotificationTxWriter, TxServices,
    },
};
use share_domain::{AccountId, AchievementId, ScholarId, SourceId};
use share_storage::{AppConfig, INITIAL_MIGRATION_SQL, PgTx, sha256_hex};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

#[derive(Default)]
pub struct Notifications(pub Mutex<Vec<NotificationEnqueueInput>>, AtomicBool);

impl Notifications {
    pub fn fail_next(&self) {
        self.1.store(true, Ordering::Relaxed);
    }
}

#[async_trait]
impl NotificationTxWriter for Notifications {
    async fn enqueue_in_app_and_email(
        &self,
        tx: &mut PgTx<'_>,
        input: NotificationEnqueueInput,
    ) -> Result<Uuid, AppError> {
        let sql = match input.target_kind.as_deref() {
            Some("submission") => {
                "SELECT status IN ('approved','rejected','needs_changes') FROM submissions WHERE public_id=$1"
            }
            Some("correction") => {
                "SELECT status IN ('approved','rejected','needs_changes') FROM corrections WHERE public_id=$1"
            }
            Some("privacy_request") if input.template_code == "privacy_request_submitted" => {
                "SELECT status='submitted' FROM privacy_requests WHERE public_id=$1"
            }
            Some("privacy_request") => {
                "SELECT status IN ('approved','rejected') FROM privacy_requests WHERE public_id=$1"
            }
            _ => "SELECT status='resolved' FROM review_cases WHERE public_id=$1",
        };
        let resolved: bool = sqlx::query_scalar(sql)
            .bind(input.target_public_id)
            .fetch_one(&mut **tx)
            .await
            .unwrap();
        assert!(resolved);
        if self.1.swap(false, Ordering::Relaxed) {
            return Err(AppError::Unavailable {
                code: "CHANNEL_UNAVAILABLE",
                message: "通知写入失败".into(),
                retryable: true,
            });
        }
        self.0.lock().unwrap().push(input);
        Ok(Uuid::new_v4())
    }
}

struct ManualSource;

struct Lineage;

#[async_trait]
impl AchievementLineageTxWriter for Lineage {
    async fn merge_sources_and_relations(
        &self,
        tx: &mut PgTx<'_>,
        survivor: AchievementId,
        absorbed: &[AchievementId],
    ) -> Result<(), AppError> {
        let ids: Vec<_> = absorbed.iter().map(|id| id.0).collect();
        sqlx::query("UPDATE source_records SET achievement_id=(SELECT id FROM achievements WHERE public_id=$1)
            WHERE achievement_id IN (SELECT id FROM achievements WHERE public_id=ANY($2) AND publication_status='merged')")
            .bind(survivor.0).bind(ids).execute(&mut **tx).await.unwrap();
        Ok(())
    }

    async fn split_sources_and_relations(
        &self,
        tx: &mut PgTx<'_>,
        original: AchievementId,
        partitions: &[AchievementSplitPartition],
    ) -> Result<(), AppError> {
        for group in partitions {
            let changed=sqlx::query("UPDATE source_records SET achievement_id=(SELECT id FROM achievements WHERE public_id=$1)
                WHERE public_id=ANY($2) AND achievement_id=(SELECT id FROM achievements WHERE public_id=$3 AND publication_status='split')")
                .bind(group.replacement_id.0).bind(&group.source_record_ids).bind(original.0).execute(&mut **tx).await.unwrap();
            assert_eq!(
                changed.rows_affected(),
                group.source_record_ids.len() as u64
            );
        }
        Ok(())
    }
}

struct Binding;

#[async_trait]
impl BindingTxWriter for Binding {
    async fn revoke_for_privacy_hide(
        &self,
        tx: &mut PgTx<'_>,
        scholar: ScholarId,
    ) -> Result<Option<AccountId>, AppError> {
        let account=sqlx::query_scalar("UPDATE ownership_bindings b SET status='revoked',revoke_reason='privacy_hidden',revoked_at=now(),version=b.version+1
            FROM scholars s,accounts u WHERE b.scholar_id=s.id AND b.account_id=u.id AND s.public_id=$1 AND b.status='active' RETURNING u.public_id")
            .bind(scholar.0).fetch_optional(&mut **tx).await.unwrap();
        Ok(account.map(AccountId))
    }
}

#[async_trait]
impl ManualSourceTxWriter for ManualSource {
    async fn ensure_manual_public_source(
        &self,
        tx: &mut PgTx<'_>,
        use_basis: &str,
    ) -> Result<SourceId, AppError> {
        assert!(!use_basis.trim().is_empty());
        let id=sqlx::query_scalar("INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,use_basis,mapping_version)
            VALUES('manual_public','补录','manual_public',ARRAY['paper','patent','project','award'],$1,'v1')
            ON CONFLICT(source_code) DO UPDATE SET use_basis=excluded.use_basis RETURNING public_id")
            .bind(use_basis).fetch_one(&mut **tx).await.unwrap();
        Ok(SourceId(id))
    }
}

struct Classification;

#[async_trait]
impl ClassificationTxWriter for Classification {
    async fn apply_reclassification(
        &self,
        tx: &mut PgTx<'_>,
        achievement: Uuid,
        topic: Uuid,
        version: &str,
    ) -> Result<bool, AppError> {
        let changed=sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_version)
            SELECT a.id,t.id,$3 FROM achievements a CROSS JOIN topics t WHERE a.public_id=$1 AND t.public_id=$2
            AND NOT EXISTS(SELECT FROM achievement_classifications c WHERE c.achievement_id=a.id AND c.confirmed_by_human)
            ON CONFLICT(achievement_id,topic_id) DO UPDATE SET mapping_version=excluded.mapping_version")
            .bind(achievement).bind(topic).bind(version).execute(&mut **tx).await.unwrap().rows_affected();
        if changed == 1 {
            sqlx::query("UPDATE achievements SET version=version+1 WHERE public_id=$1")
                .bind(achievement)
                .execute(&mut **tx)
                .await
                .unwrap();
        }
        Ok(changed == 1)
    }
}

pub struct User {
    pub id: i64,
    pub public_id: Uuid,
    session: String,
    csrf: String,
}

impl User {
    pub async fn new(pool: &PgPool, admin: bool) -> Self {
        let name = format!("user{}", &Uuid::new_v4().simple().to_string()[..16]);
        let (id,public_id)=sqlx::query_as("INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash,status,is_admin)
            VALUES($1,$1,$1,$2,$2,'unused','active',$3) RETURNING id,public_id")
            .bind(&name).bind(format!("{name}@example.org")).bind(admin).fetch_one(pool).await.unwrap();
        let session = Uuid::new_v4().to_string();
        let csrf = Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO sessions(account_id,secret_hash,csrf_token_hash,idle_expires_at,absolute_expires_at)
            VALUES($1,$2,$3,now()+interval '30 minutes',now()+interval '1 day')")
            .bind(id).bind(sha256_hex(session.as_bytes())).bind(sha256_hex(csrf.as_bytes())).execute(pool).await.unwrap();
        Self {
            id,
            public_id,
            session,
            csrf,
        }
    }
}

pub struct Fixture {
    pub pool: PgPool,
    pub admin: User,
    pub notifications: Arc<Notifications>,
    pub app: Router,
    schema: String,
}

static SCHEMA_DDL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl Fixture {
    pub async fn new() -> Option<Self> {
        let url = std::env::var("DATABASE_URL")
            .ok()
            .filter(|value| !value.is_empty())?;
        let schema = format!("governance_{}", Uuid::new_v4().simple());
        let set_path = format!("SET search_path TO {schema},public");
        let pool = PgPoolOptions::new()
            .after_connect(move |connection, _| {
                let sql = set_path.clone();
                Box::pin(async move {
                    sqlx::query(&sql).execute(connection).await?;
                    Ok(())
                })
            })
            .connect(&url)
            .await
            .unwrap();
        {
            let _ddl_guard = SCHEMA_DDL_LOCK.lock().await;
            sqlx::query(&format!("CREATE SCHEMA {schema}"))
                .execute(&pool)
                .await
                .unwrap();
            sqlx::raw_sql(INITIAL_MIGRATION_SQL)
                .execute(&pool)
                .await
                .unwrap();
            // 0006 显式引用 public，测试只允许迁移当前用例的隔离模式。
            for migration in [
                include_str!(
                    "../../../../../infra/postgres/migrations/0005_disambiguation_and_cleanup.sql"
                ),
                include_str!("../../../../../infra/postgres/migrations/0006_ai_governance.sql"),
                include_str!("../../../../../infra/postgres/migrations/0007_ai_governance_v4.sql"),
            ] {
                sqlx::raw_sql(&migration.replace("public.", &format!("{schema}.")))
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        }
        let admin = User::new(&pool, true).await;
        let notifications = Arc::new(Notifications::default());
        let mut services = TxServices::unimplemented();
        services.notification = notifications.clone();
        services.manual_source = Arc::new(ManualSource);
        services.classification = Arc::new(Classification);
        services.achievement_lineage = Arc::new(Lineage);
        services.binding = Arc::new(Binding);
        services.review_case = share_mod_governance::review_case_tx_writer();
        let config = AppConfig {
            app_env: "test".into(),
            api_host: String::new(),
            api_port: 0,
            app_secret: Uuid::new_v4().to_string(),
            public_base_url: None,
            trust_proxy_headers: false,
            database_url: url,
            opensearch_url: String::new(),
            opensearch_works_index: String::new(),
            opensearch_scholars_index: String::new(),
            s3_endpoint: None,
            s3_region: String::new(),
            s3_access_key: None,
            s3_secret_key: None,
            s3_bucket_raw_sources: String::new(),
            s3_bucket_claim_proofs: String::new(),
            smtp_host: None,
            smtp_port: None,
            smtp_from: None,
            smtp_tls_enabled: false,
            smtp_password: None,
            smtp_secret_configured: false,
            orcid_client_id: None,
            orcid_client_secret: None,
            orcid_configured: false,
            orcid_redirect_uri: None,
            orcid_env: None,
            openalex_api_key: None,
            openalex_configured: false,
            maintenance_mode: false,
        };
        let state = AppState::with_tx_services(pool.clone(), config, services);
        let app = Router::new()
            .nest("/api/v1", share_mod_governance::router())
            .layer(middleware::from_fn(request_id_and_no_store_middleware))
            .with_state(state);
        Some(Self {
            pool,
            admin,
            notifications,
            app,
            schema,
        })
    }

    pub async fn finish(self) {
        let _ddl_guard = SCHEMA_DDL_LOCK.lock().await;
        sqlx::query(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .execute(&self.pool)
            .await
            .unwrap();
        self.pool.close().await;
    }

    pub async fn request(
        &self,
        user: Option<&User>,
        path: &str,
        body: Option<Value>,
        key: Option<Uuid>,
        csrf: bool,
        expected: u16,
    ) -> Value {
        let mut request = Request::builder()
            .method(if body.is_some() { "POST" } else { "GET" })
            .uri(format!("/api/v1{path}"));
        if let Some(user) = user {
            request = request.header("cookie", format!("share_session={}", user.session));
            if csrf {
                request = request.header("x-csrf-token", &user.csrf);
            }
        }
        if let Some(key) = key {
            request = request.header("idempotency-key", key.to_string());
        }
        let request = request
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let request_id = response.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let value: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(status, expected, "{path}: {value}");
        if expected >= 400 {
            assert_eq!(value["request_id"], request_id);
            assert!(value["code"].is_string());
        }
        value
    }

    pub async fn post(&self, path: &str, body: Value, status: u16) -> Value {
        self.request(
            Some(&self.admin),
            path,
            Some(body),
            Some(Uuid::new_v4()),
            true,
            status,
        )
        .await
    }

    pub async fn get(&self, user: Option<&User>, path: &str, status: u16) -> Value {
        self.request(user, path, None, None, false, status).await
    }

    pub async fn paper(&self, status: &str) -> (i64, Uuid) {
        sqlx::query_as("INSERT INTO achievements(type,title,normalized_title,statistical_year,publication_status,type_details)
            VALUES('paper','论文','论文',2024,$1,'{\"type\":\"paper\"}') RETURNING id,public_id").bind(status).fetch_one(&self.pool).await.unwrap()
    }

    pub async fn source(&self) -> (i64, Uuid) {
        sqlx::query_as("INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,use_basis,mapping_version)
            VALUES('fixture','公开目录','file',ARRAY['paper'],'公开资料','v1') RETURNING id,public_id").fetch_one(&self.pool).await.unwrap()
    }
}

pub fn proof() -> Value {
    json!([{"kind":"public_url","url":"https://example.org/paper","explanation":"核对公开目录"}])
}
