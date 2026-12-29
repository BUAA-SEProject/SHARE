//! 阶段 A 内存端口：驱动 HTTP 读路径与 AC09/AC11/AC13/AC46 自动化测，不依赖 Docker。

use crate::cursor::CURSOR_TTL;
use crate::ports::SnapshotStats;
use async_trait::async_trait;
use chrono::Utc;
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::{
    AchievementId, AchievementStatus, DataScope, ScholarId, ScholarStatus,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

use crate::cursor::SearchCursorPayload;
use crate::error::{not_found, search_backend_unavailable};
use crate::ports::{
    AchievementSearchHits, AuthorityAchievementRecord, AuthorityScholarRecord, AuthorityStore,
    IndexedAchievementHit, IndexedScholarHit, ScholarSearchHits, SearchIndex, SearchServices,
};
use crate::query::SearchQuery;
use crate::text::ParsedQueryText;

#[derive(Debug, Clone)]
pub struct MockAchievementDoc {
    pub public_id: Uuid,
    pub title: String,
    pub year: Option<i32>,
    pub organization_ids: Vec<Uuid>,
    pub confirmed_scholar_ids: Vec<Uuid>,
    pub status: AchievementStatus,
    pub data_scope: DataScope,
    pub summary: Value,
    /// 可含内部字段，供 AC46 裁剪验证。
    pub detail_body: Value,
    pub replacement_ids: Vec<Uuid>,
    pub public_message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MockScholarDoc {
    pub public_id: Uuid,
    pub name: String,
    pub organization_ids: Vec<Uuid>,
    pub years: Vec<i32>,
    pub status: ScholarStatus,
    pub data_scope: DataScope,
    pub summary: Value,
    pub detail_body: Value,
    pub replacement_ids: Vec<Uuid>,
    pub public_message: Option<String>,
    /// 消歧确认后才写入的合作/合并边标记（AC09：确认前不得因同名建边）。
    pub confirmed_link_edges: Vec<Uuid>,
}

#[derive(Debug, Default)]
struct MockState {
    achievements: Vec<MockAchievementDoc>,
    scholars: Vec<MockScholarDoc>,
    /// snapshot_id → 冻结的成果 public_id 序列与 total
    achievement_snapshots: HashMap<String, (Vec<Uuid>, SnapshotStats)>,
    scholar_snapshots: HashMap<String, (Vec<Uuid>, SnapshotStats)>,
}

#[derive(Clone, Default)]
pub struct InMemorySearchBackend {
    inner: Arc<Mutex<MockState>>,
}

impl InMemorySearchBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn services(self) -> SearchServices {
        let index: Arc<dyn SearchIndex> = Arc::new(self.clone());
        let authority: Arc<dyn AuthorityStore> = Arc::new(self);
        SearchServices::new(index, authority)
    }

    pub fn upsert_achievement(&self, doc: MockAchievementDoc) {
        let mut g = self.inner.lock().expect("mock lock");
        if let Some(pos) = g.achievements.iter().position(|d| d.public_id == doc.public_id) {
            g.achievements[pos] = doc;
        } else {
            g.achievements.push(doc);
        }
    }

    pub fn upsert_scholar(&self, doc: MockScholarDoc) {
        let mut g = self.inner.lock().expect("mock lock");
        if let Some(pos) = g.scholars.iter().position(|d| d.public_id == doc.public_id) {
            g.scholars[pos] = doc;
        } else {
            g.scholars.push(doc);
        }
    }

    fn match_achievement(doc: &MockAchievementDoc, query: &SearchQuery) -> bool {
        if doc.data_scope != query.data_scope
            && query.data_scope != DataScope::Mixed
        {
            return false;
        }
        if let Some(from) = query.year_from
            && doc.year.map(|y| y < from).unwrap_or(true)
        {
            return false;
        }
        if let Some(to) = query.year_to
            && doc.year.map(|y| y > to).unwrap_or(true)
        {
            return false;
        }
        if !query.organization_ids.is_empty()
            && !query
                .organization_ids
                .iter()
                .any(|oid| doc.organization_ids.contains(oid))
        {
            return false;
        }
        if !query.q.is_empty() {
            let q = query.q.to_ascii_lowercase();
            if !doc.title.to_ascii_lowercase().contains(&q) {
                return false;
            }
        }
        true
    }

    fn match_scholar(doc: &MockScholarDoc, query: &SearchQuery) -> bool {
        if doc.data_scope != query.data_scope && query.data_scope != DataScope::Mixed {
            return false;
        }
        if !query.organization_ids.is_empty()
            && !query
                .organization_ids
                .iter()
                .any(|oid| doc.organization_ids.contains(oid))
        {
            return false;
        }
        if let Some(from) = query.year_from
            && !doc.years.iter().any(|y| *y >= from)
        {
            return false;
        }
        if let Some(to) = query.year_to
            && !doc.years.iter().any(|y| *y <= to)
        {
            return false;
        }
        if !query.q.is_empty() {
            let q = query.q.to_ascii_lowercase();
            if !doc.name.to_ascii_lowercase().contains(&q) {
                return false;
            }
        }
        true
    }
}

#[async_trait]
impl SearchIndex for InMemorySearchBackend {
    async fn search_achievements(
        &self,
        query: &SearchQuery,
        _parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError> {
        let mut g = self.inner.lock().expect("mock lock");
        let page_size = query.page_size as usize;
        let expires_at = cursor.map_or_else(|| Utc::now() + CURSOR_TTL, |c| c.expires_at);

        let (snapshot_id, ordered, stats) = if let Some(c) = cursor {
            let Some((ids, stats)) = g.achievement_snapshots.get(&c.snapshot_id).cloned() else {
                return Err(search_backend_unavailable(
                    "snapshot no longer available in mock index",
                ));
            };
            (c.snapshot_id.clone(), ids, stats)
        } else {
            let mut matched: Vec<&MockAchievementDoc> = g
                .achievements
                .iter()
                .filter(|d| Self::match_achievement(d, query))
                .collect();
            matched.sort_by(|a, b| {
                b.year
                    .cmp(&a.year)
                    .then_with(|| a.public_id.to_string().cmp(&b.public_id.to_string()))
            });
            let ordered: Vec<Uuid> = matched.iter().map(|d| d.public_id).collect();
            let stats = SnapshotStats {
                simulated_count: matched
                    .iter()
                    .filter(|d| d.data_scope == DataScope::Simulated)
                    .count() as u64,
                data_version: matched.len() as i64,
                cutoff_at: expires_at - CURSOR_TTL,
            };
            let snapshot_id = format!("mock-ach-{}", Uuid::new_v4());
            g.achievement_snapshots
                .insert(snapshot_id.clone(), (ordered.clone(), stats));
            (snapshot_id, ordered, stats)
        };

        let start = cursor
            .and_then(|c| c.search_after.first())
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(0);
        let end = (start + page_size).min(ordered.len());
        let page_ids = &ordered[start..end];
        let by_id: HashMap<Uuid, MockAchievementDoc> = g
            .achievements
            .iter()
            .cloned()
            .map(|d| (d.public_id, d))
            .collect();

        let mut hits = Vec::new();
        for (offset, id) in page_ids.iter().enumerate() {
            let doc = by_id.get(id).cloned().ok_or_else(|| {
                search_backend_unavailable("snapshot references missing achievement")
            })?;
            let pos = start + offset;
            hits.push(IndexedAchievementHit {
                public_id: doc.public_id,
                bm25: 1.0,
                search_after: vec![json!(pos + 1)],
                summary: doc.summary,
            });
        }
        let next_search_after = if end < ordered.len() {
            Some(vec![json!(end)])
        } else {
            None
        };

        Ok(AchievementSearchHits {
            total: ordered.len() as u64,
            stats,
            snapshot_id,
            hits,
            next_search_after,
            expires_at,
        })
    }

    async fn search_scholars(
        &self,
        query: &SearchQuery,
        _parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<ScholarSearchHits, AppError> {
        let mut g = self.inner.lock().expect("mock lock");
        let page_size = query.page_size as usize;
        let expires_at = cursor.map_or_else(|| Utc::now() + CURSOR_TTL, |c| c.expires_at);

        let (snapshot_id, ordered, stats) = if let Some(c) = cursor {
            let Some((ids, stats)) = g.scholar_snapshots.get(&c.snapshot_id).cloned() else {
                return Err(search_backend_unavailable(
                    "snapshot no longer available in mock index",
                ));
            };
            (c.snapshot_id.clone(), ids, stats)
        } else {
            let mut matched: Vec<&MockScholarDoc> = g
                .scholars
                .iter()
                .filter(|d| Self::match_scholar(d, query))
                .collect();
            matched.sort_by_key(|a| a.public_id.to_string());
            let ordered: Vec<Uuid> = matched.iter().map(|d| d.public_id).collect();
            let stats = SnapshotStats {
                simulated_count: matched
                    .iter()
                    .filter(|d| d.data_scope == DataScope::Simulated)
                    .count() as u64,
                data_version: matched.len() as i64,
                cutoff_at: expires_at - CURSOR_TTL,
            };
            let snapshot_id = format!("mock-sch-{}", Uuid::new_v4());
            g.scholar_snapshots
                .insert(snapshot_id.clone(), (ordered.clone(), stats));
            (snapshot_id, ordered, stats)
        };

        let start = cursor
            .and_then(|c| c.search_after.first())
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(0);
        let end = (start + page_size).min(ordered.len());
        let page_ids = &ordered[start..end];
        let by_id: HashMap<Uuid, MockScholarDoc> = g
            .scholars
            .iter()
            .cloned()
            .map(|d| (d.public_id, d))
            .collect();

        let mut hits = Vec::new();
        for (offset, id) in page_ids.iter().enumerate() {
            let doc = by_id.get(id).cloned().ok_or_else(|| {
                search_backend_unavailable("snapshot references missing scholar")
            })?;
            let pos = start + offset;
            hits.push(IndexedScholarHit {
                public_id: doc.public_id,
                bm25: 1.0,
                search_after: vec![json!(pos + 1)],
                summary: doc.summary,
            });
        }
        let next_search_after = if end < ordered.len() {
            Some(vec![json!(end)])
        } else {
            None
        };

        Ok(ScholarSearchHits {
            total: ordered.len() as u64,
            stats,
            snapshot_id,
            hits,
            next_search_after,
            expires_at,
        })
    }

    async fn list_scholar_achievements(
        &self,
        scholar_id: ScholarId,
        query: &SearchQuery,
        _parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError> {
        let mut g = self.inner.lock().expect("mock lock");
        let page_size = query.page_size as usize;
        let expires_at = cursor.map_or_else(|| Utc::now() + CURSOR_TTL, |c| c.expires_at);
        let snap_key = format!("scholar-ach:{}", scholar_id.0);

        let (snapshot_id, ordered, stats) = if let Some(c) = cursor {
            let key = format!("{snap_key}:{}", c.snapshot_id);
            let Some((ids, stats)) = g.achievement_snapshots.get(&key).cloned() else {
                return Err(search_backend_unavailable(
                    "snapshot no longer available in mock index",
                ));
            };
            (c.snapshot_id.clone(), ids, stats)
        } else {
            let mut matched: Vec<&MockAchievementDoc> = g
                .achievements
                .iter()
                .filter(|d| {
                    Self::match_achievement(d, query)
                        && d.confirmed_scholar_ids.contains(&scholar_id.0)
                })
                .collect();
            matched.sort_by_key(|doc| {
                let rank = query.portal_order.iter().position(|id| *id == doc.public_id);
                (rank.unwrap_or(usize::MAX), std::cmp::Reverse(doc.year), doc.public_id)
            });
            let ordered: Vec<Uuid> = matched.iter().map(|d| d.public_id).collect();
            let stats = SnapshotStats {
                simulated_count: matched
                    .iter()
                    .filter(|d| d.data_scope == DataScope::Simulated)
                    .count() as u64,
                data_version: matched.len() as i64,
                cutoff_at: expires_at - CURSOR_TTL,
            };
            let snapshot_id = format!("mock-list-{}", Uuid::new_v4());
            g.achievement_snapshots.insert(
                format!("{snap_key}:{snapshot_id}"),
                (ordered.clone(), stats),
            );
            (snapshot_id, ordered, stats)
        };

        let start = cursor
            .and_then(|c| c.search_after.first())
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(0);
        let end = (start + page_size).min(ordered.len());
        let page_ids = &ordered[start..end];
        let by_id: HashMap<Uuid, MockAchievementDoc> = g
            .achievements
            .iter()
            .cloned()
            .map(|d| (d.public_id, d))
            .collect();

        let mut hits = Vec::new();
        for (offset, id) in page_ids.iter().enumerate() {
            let doc = by_id.get(id).cloned().ok_or_else(|| {
                search_backend_unavailable("snapshot references missing achievement")
            })?;
            let pos = start + offset;
            hits.push(IndexedAchievementHit {
                public_id: doc.public_id,
                bm25: 1.0,
                search_after: vec![json!(pos + 1)],
                summary: doc.summary,
            });
        }
        let next_search_after = if end < ordered.len() {
            Some(vec![json!(end)])
        } else {
            None
        };

        Ok(AchievementSearchHits {
            total: ordered.len() as u64,
            stats,
            snapshot_id,
            hits,
            next_search_after,
            expires_at,
        })
    }
}

#[async_trait]
impl AuthorityStore for InMemorySearchBackend {
    async fn achievement_statuses(
        &self,
        ids: &[AchievementId],
    ) -> Result<Vec<(AchievementId, AchievementStatus)>, AppError> {
        let g = self.inner.lock().expect("mock lock");
        Ok(ids
            .iter()
            .map(|id| {
                let st = g
                    .achievements
                    .iter()
                    .find(|d| d.public_id == id.0)
                    .map(|d| d.status.clone())
                    .unwrap_or(AchievementStatus::Hidden);
                (*id, st)
            })
            .collect())
    }

    async fn scholar_statuses(
        &self,
        ids: &[ScholarId],
    ) -> Result<Vec<(ScholarId, ScholarStatus)>, AppError> {
        let g = self.inner.lock().expect("mock lock");
        Ok(ids
            .iter()
            .map(|id| {
                let st = g
                    .scholars
                    .iter()
                    .find(|d| d.public_id == id.0)
                    .map(|d| d.status.clone())
                    .unwrap_or(ScholarStatus::Hidden);
                (*id, st)
            })
            .collect())
    }

    async fn matching_scholar_works(
        &self,
        scholars: &[Uuid],
        representatives: &[Uuid],
        query: &SearchQuery,
    ) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError> {
        let g = self.inner.lock().expect("mock lock");
        let mut matches = HashMap::<Uuid, Vec<Uuid>>::new();
        for work in &g.achievements {
            if work.status != AchievementStatus::Published
                || query
                    .year_from
                    .is_some_and(|y| work.year.is_none_or(|v| v < y))
                || query
                    .year_to
                    .is_some_and(|y| work.year.is_none_or(|v| v > y))
                || (!query.organization_ids.is_empty()
                    && !query
                        .organization_ids
                        .iter()
                        .any(|id| work.organization_ids.contains(id)))
                || (!query.types.is_empty()
                    && !query
                        .types
                        .iter()
                        .any(|ty| work.summary["type"] == json!(ty)))
                || (!query.topic_ids.is_empty()
                    && !query.topic_ids.iter().any(|id| {
                        work.summary["topic_ids"]
                            .as_array()
                            .is_some_and(|topics| topics.contains(&json!(id)))
                    }))
            {
                continue;
            }
            for &scholar in &work.confirmed_scholar_ids {
                if scholars.contains(&scholar) {
                    let reps = matches.entry(scholar).or_default();
                    if representatives.contains(&work.public_id) {
                        reps.push(work.public_id);
                    }
                }
            }
        }
        Ok(matches)
    }

    async fn get_achievement(
        &self,
        id: AchievementId,
        data_scope: DataScope,
    ) -> Result<AuthorityAchievementRecord, AppError> {
        let g = self.inner.lock().expect("mock lock");
        let doc = g
            .achievements
            .iter()
            .find(|d| d.public_id == id.0 && (d.data_scope == data_scope || data_scope == DataScope::Mixed))
            .cloned()
            .ok_or_else(|| not_found("achievement hidden or missing"))?;
        Ok(AuthorityAchievementRecord {
            status: doc.status,
            body: doc.detail_body,
            replacement_ids: doc.replacement_ids,
            public_message: doc.public_message,
        })
    }

    async fn get_scholar_achievement_context(
        &self,
        id: ScholarId,
        data_scope: DataScope,
    ) -> Result<(ScholarStatus, Vec<Uuid>), AppError> {
        let record = self.get_scholar(id, data_scope).await?;
        let ids = record.body["ordered_achievement_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str()?.parse().ok())
            .collect();
        Ok((record.status, ids))
    }

    async fn get_scholar(
        &self,
        id: ScholarId,
        data_scope: DataScope,
    ) -> Result<AuthorityScholarRecord, AppError> {
        let g = self.inner.lock().expect("mock lock");
        let doc = g
            .scholars
            .iter()
            .find(|d| d.public_id == id.0 && (d.data_scope == data_scope || data_scope == DataScope::Mixed))
            .cloned()
            .ok_or_else(|| not_found("scholar hidden or missing"))?;
        Ok(AuthorityScholarRecord {
            status: doc.status,
            body: doc.detail_body,
            replacement_ids: doc.replacement_ids,
            public_message: doc.public_message,
        })
    }
}
