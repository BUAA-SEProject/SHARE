//! 检索端口（3.1）：权威库只读 + 搜索索引，可 mock；默认未实现返回 503。
//! 阶段 A：handler 经 `service` 编排完整读路径；真 PG / OpenSearch 客户端见 `pg_authority` / `opensearch_index`（阶段 B 补 SQL/HTTP）。

use async_trait::async_trait;
use serde_json::Value;
use share_core::AppError;
use share_domain::{
    AchievementId, AchievementStatus, DataScope, ScholarId, ScholarStatus,
};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use crate::cursor::SearchCursorPayload;
use crate::error::search_backend_unavailable;
use crate::query::SearchQuery;
use crate::text::ParsedQueryText;

/// 索引侧一页检索结果中的成果命中。
#[derive(Debug, Clone)]
pub struct IndexedAchievementHit {
    pub public_id: Uuid,
    pub bm25: f64,
    pub search_after: Vec<Value>,
    /// 已投影的 `AchievementSummary` 形状（公开字段）；权威侧只做可见性核对。
    pub summary: Value,
}

#[derive(Debug, Clone)]
pub struct IndexedScholarHit {
    pub public_id: Uuid,
    pub bm25: f64,
    pub search_after: Vec<Value>,
    /// 已投影的 `ScholarSummary` 形状（含最多 2 条代表成果）。
    pub summary: Value,
}

/// 与命中列表共用同一个 PIT 的统计量。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SnapshotStats {
    pub simulated_count: u64,
    pub data_version: i64,
    pub cutoff_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone)]
pub struct AchievementSearchHits {
    pub total: u64,
    pub stats: SnapshotStats,
    pub snapshot_id: String,
    pub hits: Vec<IndexedAchievementHit>,
    pub next_search_after: Option<Vec<Value>>,
    /// 本快照游标过期时刻（索引侧 PIT / 模块统一 10 分钟）。
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone)]
pub struct ScholarSearchHits {
    pub total: u64,
    pub stats: SnapshotStats,
    pub snapshot_id: String,
    pub hits: Vec<IndexedScholarHit>,
    pub next_search_after: Option<Vec<Value>>,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

/// OpenSearch（或兼容引擎）端口。
#[async_trait]
pub trait SearchIndex: Send + Sync {
    async fn search_achievements(
        &self,
        query: &SearchQuery,
        parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError>;

    async fn search_scholars(
        &self,
        query: &SearchQuery,
        parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<ScholarSearchHits, AppError>;

    async fn list_scholar_achievements(
        &self,
        scholar_id: ScholarId,
        query: &SearchQuery,
        parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError>;
}

/// 权威库读出的成果详情（含状态，供 DI11 详情/重定向与 AC46 裁剪）。
#[derive(Debug, Clone)]
pub struct AuthorityAchievementRecord {
    pub status: AchievementStatus,
    /// 可能含内部字段；响应前必须 `strip_to_public_achievement`。
    pub body: Value,
    pub replacement_ids: Vec<Uuid>,
    pub public_message: Option<String>,
}

/// 权威库读出的学者详情。
#[derive(Debug, Clone)]
pub struct AuthorityScholarRecord {
    pub status: ScholarStatus,
    pub body: Value,
    pub replacement_ids: Vec<Uuid>,
    pub public_message: Option<String>,
}

/// PostgreSQL 权威库只读端口。
#[async_trait]
pub trait AuthorityStore: Send + Sync {
    async fn achievement_statuses(
        &self,
        ids: &[AchievementId],
    ) -> Result<Vec<(AchievementId, AchievementStatus)>, AppError>;

    async fn scholar_statuses(
        &self,
        ids: &[ScholarId],
    ) -> Result<Vec<(ScholarId, ScholarStatus)>, AppError>;

    /// 键为仍有匹配署名的学者，值仅包含快照代表成果中仍符合条件的编号。
    async fn matching_scholar_works(
        &self,
        scholars: &[Uuid],
        representatives: &[Uuid],
        query: &SearchQuery,
    ) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError>;

    async fn get_achievement(
        &self,
        id: AchievementId,
        data_scope: DataScope,
    ) -> Result<AuthorityAchievementRecord, AppError>;

    async fn get_scholar_achievement_context(
        &self,
        id: ScholarId,
        data_scope: DataScope,
    ) -> Result<(ScholarStatus, Vec<Uuid>), AppError>;

    async fn get_scholar(
        &self,
        id: ScholarId,
        data_scope: DataScope,
    ) -> Result<AuthorityScholarRecord, AppError>;
}

/// 模块内装配的双端口。
#[derive(Clone)]
pub struct SearchServices {
    pub index: Arc<dyn SearchIndex>,
    pub authority: Arc<dyn AuthorityStore>,
}

impl SearchServices {
    pub fn new(index: Arc<dyn SearchIndex>, authority: Arc<dyn AuthorityStore>) -> Self {
        Self { index, authority }
    }

    pub fn unimplemented() -> Self {
        Self::new(
            Arc::new(UnimplementedSearchIndex),
            Arc::new(UnimplementedAuthorityStore),
        )
    }

    /// 生产装配：PostgreSQL 权威只读 + OpenSearch 检索。
    pub fn from_app_state(state: &share_core::AppState) -> Self {
        Self::new(
            Arc::new(crate::opensearch_index::OpenSearchIndex::from_config(
                &state.config,
            )),
            Arc::new(crate::pg_authority::PgAuthorityStore::new(
                state.pool.clone(),
            )),
        )
    }
}

pub struct UnimplementedSearchIndex;

#[async_trait]
impl SearchIndex for UnimplementedSearchIndex {
    async fn search_achievements(
        &self,
        _query: &SearchQuery,
        _parsed: &ParsedQueryText,
        _cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError> {
        Err(search_backend_unavailable(
            "search index is not configured yet (Phase B OpenSearch)",
        ))
    }

    async fn search_scholars(
        &self,
        _query: &SearchQuery,
        _parsed: &ParsedQueryText,
        _cursor: Option<&SearchCursorPayload>,
    ) -> Result<ScholarSearchHits, AppError> {
        Err(search_backend_unavailable(
            "search index is not configured yet (Phase B OpenSearch)",
        ))
    }

    async fn list_scholar_achievements(
        &self,
        _scholar_id: ScholarId,
        _query: &SearchQuery,
        _parsed: &ParsedQueryText,
        _cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError> {
        Err(search_backend_unavailable(
            "search index is not configured yet (Phase B OpenSearch)",
        ))
    }
}

pub struct UnimplementedAuthorityStore;

#[async_trait]
impl AuthorityStore for UnimplementedAuthorityStore {
    async fn achievement_statuses(
        &self,
        _ids: &[AchievementId],
    ) -> Result<Vec<(AchievementId, AchievementStatus)>, AppError> {
        Err(search_backend_unavailable(
            "authority store is not configured yet (Phase B PostgreSQL)",
        ))
    }

    async fn scholar_statuses(
        &self,
        _ids: &[ScholarId],
    ) -> Result<Vec<(ScholarId, ScholarStatus)>, AppError> {
        Err(search_backend_unavailable(
            "authority store is not configured yet (Phase B PostgreSQL)",
        ))
    }

    async fn matching_scholar_works(
        &self,
        _scholars: &[Uuid],
        _representatives: &[Uuid],
        _query: &SearchQuery,
    ) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError> {
        Err(search_backend_unavailable("尚未配置权威库"))
    }

    async fn get_achievement(
        &self,
        _id: AchievementId,
        _data_scope: DataScope,
    ) -> Result<AuthorityAchievementRecord, AppError> {
        Err(search_backend_unavailable(
            "authority store is not configured yet (Phase B PostgreSQL)",
        ))
    }

    async fn get_scholar_achievement_context(
        &self,
        _id: ScholarId,
        _data_scope: DataScope,
    ) -> Result<(ScholarStatus, Vec<Uuid>), AppError> {
        Err(search_backend_unavailable("尚未配置权威库"))
    }

    async fn get_scholar(
        &self,
        _id: ScholarId,
        _data_scope: DataScope,
    ) -> Result<AuthorityScholarRecord, AppError> {
        Err(search_backend_unavailable(
            "authority store is not configured yet (Phase B PostgreSQL)",
        ))
    }
}
