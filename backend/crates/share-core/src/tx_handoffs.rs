//! 跨模块同事务交接 trait（00-foundation 冻结契约，解决 ADR01 表独占权与原子事务组合）。
//!
//! 规则：
//! - 每张 PostgreSQL 表仅由其所属模块写入；
//! - 跨模块需要同事务提交时，调用方开启 `PgTx` 并传给表所有者导出的 trait 方法；
//! - 严禁模块直接绕过 trait 写他模块的表。

use async_trait::async_trait;
use share_domain::{AccountId, AchievementId, ReviewCaseId, ScholarId, SourceId, TaskId};
use share_storage::PgTx;
use std::fmt;
use std::sync::Arc;
use uuid::Uuid;

use crate::AppError;

/// 批次进度更新载荷（03-etl-pipeline -> 02-collection-control，ADR02）。
#[derive(Debug, Clone)]
pub struct BatchProgressUpdate {
    pub task_id: TaskId,
    pub expected_execution_version: i64,
    pub lease_token: Uuid,
    pub processed_delta: i64,
    pub new_delta: i64,
    pub updated_delta: i64,
    pub duplicate_delta: i64,
    pub quarantined_delta: i64,
    pub quarantine_reason_counts_delta: serde_json::Value,
    pub auxiliary_entity_counts_delta: serde_json::Value,
    pub next_cursor: Option<serde_json::Value>,
}

/// 采集任务失败/重试终结载荷（03-etl-pipeline -> 02-collection-control，DI08）。
#[derive(Debug, Clone)]
pub struct TaskFailureUpdate {
    pub task_id: TaskId,
    pub expected_execution_version: i64,
    pub lease_token: Uuid,
    pub retryable: bool,
    pub error_code: String,
    pub error_message: String,
}

/// 1. 表所有者：`02-collection-control`；调用方：`03-etl-pipeline`（同事务校验租约、推进游标/计数与终结任务，ADR02）。
#[async_trait]
pub trait CollectionTaskTxWriter: Send + Sync {
    async fn commit_batch_progress(
        &self,
        tx: &mut PgTx<'_>,
        update: BatchProgressUpdate,
    ) -> Result<(), AppError>;

    async fn mark_task_succeeded(
        &self,
        tx: &mut PgTx<'_>,
        task_id: TaskId,
        expected_execution_version: i64,
        lease_token: Uuid,
    ) -> Result<(), AppError>;

    async fn mark_task_failed_or_retrying(
        &self,
        tx: &mut PgTx<'_>,
        update: TaskFailureUpdate,
    ) -> Result<(), AppError>;
}

/// 1b. 表所有者：`02-collection-control`；调用方：`06-governance-taxonomy`（补录批准登记 `manual_public` 来源，DI12）。
#[async_trait]
pub trait ManualSourceTxWriter: Send + Sync {
    async fn ensure_manual_public_source(
        &self,
        tx: &mut PgTx<'_>,
        use_basis: &str,
    ) -> Result<SourceId, AppError>;
}

/// 自动复核单建案载荷（03-etl-pipeline -> 06-governance-taxonomy）。
#[derive(Debug, Clone)]
pub struct AutoReviewCaseInput {
    pub case_type: String,
    pub severity: String,
    pub target_type: Option<String>,
    pub target_public_id: Option<Uuid>,
    pub source_record_ids: Vec<Uuid>,
    pub quarantine_reason: Option<String>,
    pub candidates: serde_json::Value,
}

/// 2. 表所有者：`06-governance-taxonomy`；调用方：`03-etl-pipeline`（冲突/隔离自动入复核队列，DI15）。
#[async_trait]
pub trait ReviewCaseTxWriter: Send + Sync {
    async fn open_auto_case(
        &self,
        tx: &mut PgTx<'_>,
        input: AutoReviewCaseInput,
    ) -> Result<ReviewCaseId, AppError>;
}

/// 3. 表所有者：`05-portal-claim`；调用方：`06-governance-taxonomy`（批准 DI32 `hide_portal` 时同事务撤销 active 绑定）。
#[async_trait]
pub trait BindingTxWriter: Send + Sync {
    async fn revoke_for_privacy_hide(
        &self,
        tx: &mut PgTx<'_>,
        scholar_id: ScholarId,
    ) -> Result<Option<AccountId>, AppError>;
}

/// 站内通知与异步邮件入队载荷（05/06 -> 08-audit-ops，DI19）。
#[derive(Debug, Clone)]
pub struct NotificationEnqueueInput {
    pub recipient_account_id: AccountId,
    pub event_id: Uuid,
    pub template_code: String,
    pub target_kind: Option<String>,
    pub target_public_id: Option<Uuid>,
    pub summary: String,
    pub enqueue_email: bool,
}

/// 4. 表所有者：`08-audit-ops`；调用方：`05-portal-claim`、`06-governance-taxonomy`。
#[async_trait]
pub trait NotificationTxWriter: Send + Sync {
    async fn enqueue_in_app_and_email(
        &self,
        tx: &mut PgTx<'_>,
        input: NotificationEnqueueInput,
    ) -> Result<Uuid, AppError>;
}

/// 5. 表所有者：`03-etl-pipeline`；调用方：`06-governance-taxonomy`（批准映射后显式存量重分类，DI15）。
#[async_trait]
pub trait ClassificationTxWriter: Send + Sync {
    async fn apply_reclassification(
        &self,
        tx: &mut PgTx<'_>,
        achievement_public_id: Uuid,
        target_topic_public_id: Uuid,
        mapping_version: &str,
    ) -> Result<bool, AppError>;

    /// 按显式 `mapping_public_id` 重分类（支持多来源映射到同一目标主题）；默认回退到 `apply_reclassification`。
    async fn apply_reclassification_for_mapping(
        &self,
        tx: &mut PgTx<'_>,
        achievement_public_id: Uuid,
        _mapping_public_id: Uuid,
        target_topic_public_id: Uuid,
        mapping_version: &str,
    ) -> Result<bool, AppError> {
        self.apply_reclassification(
            tx,
            achievement_public_id,
            target_topic_public_id,
            mapping_version,
        )
        .await
    }
}

/// 成果拆分分组载荷（06-governance-taxonomy -> 03-etl-pipeline，DI14 / AC22）。
#[derive(Debug, Clone)]
pub struct AchievementSplitPartition {
    pub replacement_id: AchievementId,
    pub source_record_ids: Vec<Uuid>,
}

/// 6. 表所有者：`03-etl-pipeline`；调用方：`06-governance-taxonomy`（成果合并/拆分同事务迁移
/// `source_records` 并重建 `achievement_organizations` 与附属来源关联，DI14 / AC21 / AC22）。
#[async_trait]
pub trait AchievementLineageTxWriter: Send + Sync {
    async fn merge_sources_and_relations(
        &self,
        tx: &mut PgTx<'_>,
        survivor_id: AchievementId,
        absorbed_ids: &[AchievementId],
    ) -> Result<(), AppError>;

    async fn split_sources_and_relations(
        &self,
        tx: &mut PgTx<'_>,
        original_id: AchievementId,
        partitions: &[AchievementSplitPartition],
    ) -> Result<(), AppError>;
}

/// 跨模块同事务交接服务注册表：由 `apps/share-api`、`apps/share-collector`、`apps/share-projector`
/// 一次性装配各业务 crate 的真实实现并注入 `AppState`，彻底消除业务 crate 之间的 Cargo 循环依赖。
#[derive(Clone)]
pub struct TxServices {
    pub collection_task: Arc<dyn CollectionTaskTxWriter>,
    pub manual_source: Arc<dyn ManualSourceTxWriter>,
    pub review_case: Arc<dyn ReviewCaseTxWriter>,
    pub binding: Arc<dyn BindingTxWriter>,
    pub notification: Arc<dyn NotificationTxWriter>,
    pub classification: Arc<dyn ClassificationTxWriter>,
    pub achievement_lineage: Arc<dyn AchievementLineageTxWriter>,
}

impl fmt::Debug for TxServices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TxServices").finish_non_exhaustive()
    }
}

impl TxServices {
    /// 用于单模块隔离单测的默认占位实现（调用未实现的跨模块方法时返回 503）。
    pub fn unimplemented() -> Self {
        let stub = Arc::new(UnimplementedTxWriter);
        Self {
            collection_task: stub.clone(),
            manual_source: stub.clone(),
            review_case: stub.clone(),
            binding: stub.clone(),
            notification: stub.clone(),
            classification: stub.clone(),
            achievement_lineage: stub,
        }
    }
}

#[derive(Debug, Default)]
pub struct UnimplementedTxWriter;

fn not_implemented(owner: &'static str, op: &'static str) -> AppError {
    AppError::Unavailable {
        code: "TX_HANDOFF_NOT_IMPLEMENTED",
        message: format!("cross-module tx handoff `{op}` owned by `{owner}` is not implemented yet"),
        retryable: false,
    }
}

#[async_trait]
impl CollectionTaskTxWriter for UnimplementedTxWriter {
    async fn commit_batch_progress(
        &self,
        _tx: &mut PgTx<'_>,
        _update: BatchProgressUpdate,
    ) -> Result<(), AppError> {
        Err(not_implemented("02-collection-control", "commit_batch_progress"))
    }

    async fn mark_task_succeeded(
        &self,
        _tx: &mut PgTx<'_>,
        _task_id: TaskId,
        _expected_execution_version: i64,
        _lease_token: Uuid,
    ) -> Result<(), AppError> {
        Err(not_implemented("02-collection-control", "mark_task_succeeded"))
    }

    async fn mark_task_failed_or_retrying(
        &self,
        _tx: &mut PgTx<'_>,
        _update: TaskFailureUpdate,
    ) -> Result<(), AppError> {
        Err(not_implemented("02-collection-control", "mark_task_failed_or_retrying"))
    }
}

#[async_trait]
impl ManualSourceTxWriter for UnimplementedTxWriter {
    async fn ensure_manual_public_source(
        &self,
        _tx: &mut PgTx<'_>,
        _use_basis: &str,
    ) -> Result<SourceId, AppError> {
        Err(not_implemented("02-collection-control", "ensure_manual_public_source"))
    }
}

#[async_trait]
impl ReviewCaseTxWriter for UnimplementedTxWriter {
    async fn open_auto_case(
        &self,
        _tx: &mut PgTx<'_>,
        _input: AutoReviewCaseInput,
    ) -> Result<ReviewCaseId, AppError> {
        Err(not_implemented("06-governance-taxonomy", "open_auto_case"))
    }
}

#[async_trait]
impl BindingTxWriter for UnimplementedTxWriter {
    async fn revoke_for_privacy_hide(
        &self,
        _tx: &mut PgTx<'_>,
        _scholar_id: ScholarId,
    ) -> Result<Option<AccountId>, AppError> {
        Err(not_implemented("05-portal-claim", "revoke_for_privacy_hide"))
    }
}

#[async_trait]
impl NotificationTxWriter for UnimplementedTxWriter {
    async fn enqueue_in_app_and_email(
        &self,
        _tx: &mut PgTx<'_>,
        _input: NotificationEnqueueInput,
    ) -> Result<Uuid, AppError> {
        Err(not_implemented("08-audit-ops", "enqueue_in_app_and_email"))
    }
}

#[async_trait]
impl ClassificationTxWriter for UnimplementedTxWriter {
    async fn apply_reclassification(
        &self,
        _tx: &mut PgTx<'_>,
        _achievement_public_id: Uuid,
        _target_topic_public_id: Uuid,
        _mapping_version: &str,
    ) -> Result<bool, AppError> {
        Err(not_implemented("03-etl-pipeline", "apply_reclassification"))
    }
}

#[async_trait]
impl AchievementLineageTxWriter for UnimplementedTxWriter {
    async fn merge_sources_and_relations(
        &self,
        _tx: &mut PgTx<'_>,
        _survivor_id: AchievementId,
        _absorbed_ids: &[AchievementId],
    ) -> Result<(), AppError> {
        Err(not_implemented("03-etl-pipeline", "merge_sources_and_relations"))
    }

    async fn split_sources_and_relations(
        &self,
        _tx: &mut PgTx<'_>,
        _original_id: AchievementId,
        _partitions: &[AchievementSplitPartition],
    ) -> Result<(), AppError> {
        Err(not_implemented("03-etl-pipeline", "split_sources_and_relations"))
    }
}
