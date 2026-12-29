use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Extension, Json,
    body::Bytes,
    extract::{State, rejection::JsonRejection},
    http::header,
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use share_core::{AppError, AppState};
use share_domain::{AchievementType, DataScope, OutboxConsumer, outbox_events};
use sqlx::{PgPool, types::Json as PgJson};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::{
    collaboration_store::{invalid, present, real_scope, scope_name, valid_years},
    projector::view_rebuilding,
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Statistic {
    InstitutionRanking,
    TopicDistribution,
    KeywordTrend,
}

impl Statistic {
    fn name(self) -> &'static str {
        match self {
            Self::InstitutionRanking => "institution_ranking",
            Self::TopicDistribution => "topic_distribution",
            Self::KeywordTrend => "keyword_trend",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Affiliation,
    Applicant,
    Rightsholder,
    Host,
    Implementer,
    CompletingOrganization,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Affiliation => "affiliation",
            Self::Applicant => "applicant",
            Self::Rightsholder => "rightsholder",
            Self::Host => "host",
            Self::Implementer => "implementer",
            Self::CompletingOrganization => "completing_organization",
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
enum System {
    #[default]
    #[serde(rename = "topic")]
    Topic,
    #[serde(rename = "moe-2022")]
    Moe,
}

impl System {
    fn name(self) -> &'static str {
        match self {
            Self::Topic => "topic",
            Self::Moe => "moe-2022",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    statistics_query: Filters,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Filters {
    statistic: Statistic,
    #[serde(rename = "type", default = "paper_type")]
    achievement_type: AchievementType,
    #[serde(default = "real_scope")]
    data_scope: DataScope,
    #[serde(default, deserialize_with = "present")]
    year_from: Option<i16>,
    #[serde(default, deserialize_with = "present")]
    year_to: Option<i16>,
    #[serde(default)]
    topic_ids: Vec<Uuid>,
    #[serde(default)]
    organization_ids: Vec<Uuid>,
    #[serde(default, deserialize_with = "present")]
    institution_role: Option<Role>,
    #[serde(default = "default_top")]
    top_n: i64,
    #[serde(default)]
    system: System,
    #[serde(default, deserialize_with = "present")]
    system_version: Option<String>,
}

pub(crate) fn paper_type() -> AchievementType {
    AchievementType::Paper
}
pub(crate) fn default_top() -> i64 {
    20
}

impl Filters {
    fn normalize(&mut self) -> Result<(&'static str, &'static str), AppError> {
        if !(1..=50).contains(&self.top_n)
            || self.topic_ids.len() > 20
            || self.organization_ids.len() > 20
            || !valid_years(self.year_from, self.year_to)
        {
            return Err(invalid("invalid statistics filters"));
        }
        let (kind, role) = match (self.achievement_type, self.institution_role) {
            (AchievementType::Paper, role @ (None | Some(Role::Affiliation))) => {
                ("paper", role.unwrap_or(Role::Affiliation))
            }
            (
                AchievementType::Patent,
                role @ (None | Some(Role::Rightsholder | Role::Applicant)),
            ) => ("patent", role.unwrap_or(Role::Rightsholder)),
            (AchievementType::Project, role @ (None | Some(Role::Host))) => {
                ("project", role.unwrap_or(Role::Host))
            }
            (AchievementType::Award, role @ (None | Some(Role::CompletingOrganization))) => {
                ("award", role.unwrap_or(Role::CompletingOrganization))
            }
            _ => {
                return Err(invalid(
                    "institution_role is incompatible with the achievement type",
                ));
            }
        };
        self.institution_role = Some(role);
        match self.system_version.as_deref() {
            Some(version) if version.trim().is_empty() || version.chars().count() > 64 => {
                return Err(invalid("invalid system_version"));
            }
            None if matches!(self.system, System::Moe) => {
                return Err(invalid("moe-2022 requires an explicit system_version"));
            }
            None => self.system_version = Some("topic-v1".into()),
            Some(_) => {}
        }
        self.topic_ids.sort_unstable();
        self.topic_ids.dedup();
        self.organization_ids.sort_unstable();
        self.organization_ids.dedup();
        Ok((kind, role.name()))
    }
}

const CACHE_LIMIT: usize = 256;
const CACHE_TTL: Duration = Duration::from_secs(600);
pub(crate) type Generation = (i64, DateTime<Utc>);
type CacheKey = (String, Generation);

struct CachedResponse {
    created_at: Instant,
    last_used: Instant,
    body: Arc<Mutex<Option<Bytes>>>,
    ready: Option<Bytes>,
}

pub(crate) struct StatisticsService {
    limit: usize,
    ttl: Duration,
    cache: RwLock<HashMap<CacheKey, CachedResponse>>,
}

impl Default for StatisticsService {
    fn default() -> Self {
        Self::new(CACHE_LIMIT, CACHE_TTL)
    }
}

impl StatisticsService {
    pub(crate) fn new(limit: usize, ttl: Duration) -> Self {
        Self {
            limit,
            ttl,
            cache: RwLock::default(),
        }
    }

    pub(crate) async fn get_ready(&self, key: &CacheKey) -> Option<Bytes> {
        let cache = self.cache.read().await;
        let entry = cache.get(key)?;
        if Instant::now().duration_since(entry.created_at) < self.ttl {
            entry.ready.clone()
        } else {
            None
        }
    }

    pub(crate) async fn publish_ready(&self, key: &CacheKey, body: Bytes) {
        let mut cache = self.cache.write().await;
        if let Some(entry) = cache.get_mut(key) {
            entry.ready = Some(body);
            entry.last_used = Instant::now();
        }
    }

    pub(crate) async fn entry(&self, key: CacheKey) -> Arc<Mutex<Option<Bytes>>> {
        let mut cache = self.cache.write().await;
        let now = Instant::now();
        if let Some(entry) = cache.get_mut(&key) {
            if now.duration_since(entry.created_at) < self.ttl {
                entry.last_used = now;
                return entry.body.clone();
            }
            cache.remove(&key);
        }
        if cache.len() == self.limit {
            cache.retain(|_, entry| now.duration_since(entry.created_at) < self.ttl);
            if cache.len() == self.limit
                && let Some(oldest) = cache.iter().min_by_key(|(_, entry)| entry.last_used)
            {
                let oldest = oldest.0.clone();
                cache.remove(&oldest);
            }
        }
        let body = Arc::new(Mutex::new(None));
        cache.insert(
            key,
            CachedResponse {
                created_at: now,
                last_used: now,
                body: body.clone(),
                ready: None,
            },
        );
        body
    }
}

pub(crate) async fn generation(
    pool: &PgPool,
    scope: &str,
    kind: &str,
) -> Result<Option<Generation>, AppError> {
    // 普通写入由下一版汇总吸收；下架投递（priority = 1）与绕过 outbox 的裸表修改必须立即失效缓存。
    // 同时用 ix_outbox_events_hard_takedown × ix_outbox_deliveries_stats_unfinished 索引合并与
    // ix_achievements_published_type_updated LIMIT 1 探针，彻底避免积压期间扫描数万普通事件或全表扫 achievements。
    sqlx::query_as(
        "WITH meta AS (
             SELECT data_version, generated_at, cutoff_at
             FROM stat_summary_meta
             WHERE summary_key = 'stats:' || $1 AND status = 'ready'
               AND EXTRACT(YEAR FROM cutoff_at) = EXTRACT(YEAR FROM CURRENT_DATE)
         ), unfinished_takedowns AS MATERIALIZED (
             SELECT e.id AS outbox_event_id
             FROM outbox_events e
             JOIN outbox_consumer_deliveries d ON d.outbox_event_id = e.id
             WHERE e.priority = 1 AND e.priority = $4
               AND e.object_kind IN ('achievement', 'scholar')
               AND e.event_type <> 'SCHOLAR_MERGED'
               AND d.consumer_name = 'stats_projector' AND d.consumer_name = $2
               AND d.status <> 'succeeded'
         )
         SELECT m.data_version, m.generated_at
         FROM meta m
         WHERE NOT EXISTS (
             SELECT 1 FROM unfinished_takedowns u JOIN outbox_events e ON e.id = u.outbox_event_id
             WHERE e.object_kind <> 'scholar'
               AND COALESCE(e.payload->>'change_kind', '') NOT IN ('contribution_link','identity_undo')
               AND NOT EXISTS (
                   SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
               )
         )
         AND (
             EXISTS (
                 SELECT 1 FROM outbox_consumer_deliveries d
                 WHERE d.consumer_name = 'stats_projector' AND d.consumer_name = $2
                   AND d.status <> 'succeeded'
             )
             OR NOT EXISTS (
                 SELECT 1 FROM unnest(
                     CASE WHEN $1 = 'mixed' THEN ARRAY['real','simulated'] ELSE ARRAY[$1] END
                 ) s(scope)
                 WHERE (
                     SELECT a.updated_at FROM achievements a
                     WHERE a.type = $3 AND a.data_scope = s.scope
                       AND a.publication_status = 'published'
                     ORDER BY a.updated_at DESC
                     LIMIT 1
                 ) > m.cutoff_at
             )
         )",
    )
    .bind(scope)
    .bind(OutboxConsumer::StatsProjector.as_str())
    .bind(kind)
    .bind(outbox_events::PRIORITY_VISIBILITY_TIGHTEN)
    .fetch_optional(pool)
    .await
    .map_err(|error| AppError::Internal(error.to_string()))
}

pub(crate) async fn query(
    State(state): State<AppState>,
    Extension(service): Extension<Arc<StatisticsService>>,
    request: Result<Json<Request>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(Request {
        statistics_query: mut filters,
    }) = request.map_err(|_| invalid("invalid statistics request"))?;
    let (kind, role) = filters.normalize()?;
    let scope = scope_name(filters.data_scope);
    let headers = [(header::CONTENT_TYPE, "application/json")];
    let version = generation(&state.pool, scope, kind).await?;
    // 同一版本的相同查询只执行一次聚合，其余请求无锁直读序列化后的响应。
    let (cache_key, slot) = if let Some(version) = version {
        let key = serde_json::to_string(&filters)
            .map_err(|error| AppError::Internal(error.to_string()))?;
        let full_key = (key, version);
        if let Some(body) = service.get_ready(&full_key).await {
            return Ok((headers, body));
        }
        let entry = service.entry(full_key.clone()).await.lock_owned().await;
        if let Some(body) = entry.as_ref() {
            return Ok((headers, body.clone()));
        }
        (Some(full_key), Some(entry))
    } else {
        (None, None)
    };

    let (references_valid, rebuilding, PgJson(mut response)): (bool, bool, PgJson<Value>) =
        // 通用计划无法折叠空筛选分支，会退回成果全表扫描。缓存未命中时按本次参数规划。
        sqlx::query_as(include_str!("statistics.sql"))
            .persistent(false)
            .bind(scope)
            .bind(kind)
            .bind(filters.year_from)
            .bind(filters.year_to)
            .bind(&filters.topic_ids)
            .bind(&filters.organization_ids)
            .bind(role)
            .bind(filters.statistic.name())
            .bind(filters.top_n)
            .bind(filters.system.name())
            .bind(&filters.system_version)
            .bind(outbox_events::PRIORITY_VISIBILITY_TIGHTEN)
            .bind(OutboxConsumer::StatsProjector.as_str())
            .bind(outbox_events::object_kind::ACHIEVEMENT)
            .fetch_one(&state.pool)
            .await
            .map_err(|error| AppError::Internal(error.to_string()))?;
    if !references_valid {
        return Err(invalid("unknown topic or organization"));
    }
    if rebuilding {
        return Err(view_rebuilding(&state.pool).await);
    }
    response["filters"] =
        serde_json::to_value(filters).map_err(|error| AppError::Internal(error.to_string()))?;
    let body = Bytes::from(
        serde_json::to_vec(&response).map_err(|error| AppError::Internal(error.to_string()))?,
    );
    // 聚合过程中可能发生投影更新或收到下架事件，旧版本不能缓存这次结果。
    if let (Some(full_key), Some(mut slot)) = (cache_key, slot)
        && generation(&state.pool, scope, kind).await? == version
    {
        *slot = Some(body.clone());
        drop(slot);
        service.publish_ready(&full_key, body.clone()).await;
    }
    Ok((headers, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn cache_respects_generation_expiration_and_recent_use() {
        let service = StatisticsService::default();
        let generated = Utc::now();
        let key = |n: usize| (n.to_string(), (1, generated));
        let first = service.entry(key(0)).await;
        *first.lock().await = Some(Bytes::from_static(b"{}"));
        for n in 1..CACHE_LIMIT {
            service.entry(key(n)).await;
        }
        assert!(Arc::ptr_eq(&first, &service.entry(key(0)).await));
        service.entry(key(CACHE_LIMIT)).await;
        {
            let mut cache = service.cache.write().await;
            assert_eq!(cache.len(), CACHE_LIMIT);
            assert!(!cache.contains_key(&key(1)));
            cache.get_mut(&key(0)).unwrap().created_at -= CACHE_TTL;
        }
        assert!(service.entry(key(0)).await.lock().await.is_none());
        let current = service.entry(key(0)).await;
        let changed = service.entry(("0".into(), (2, generated))).await;
        assert!(!Arc::ptr_eq(&current, &changed));
        let rebuilt = service
            .entry(("0".into(), (1, generated + CACHE_TTL)))
            .await;
        assert!(!Arc::ptr_eq(&current, &rebuilt));
    }

    #[test]
    fn keeps_statistical_roles_tied_to_achievement_type() {
        let mut patent: Filters = serde_json::from_value(json!({
            "statistic":"institution_ranking","type":"patent"
        }))
        .unwrap();
        assert_eq!(patent.normalize().unwrap(), ("patent", "rightsholder"));
        patent.institution_role = Some(Role::Applicant);
        assert_eq!(patent.normalize().unwrap(), ("patent", "applicant"));
        patent.institution_role = Some(Role::Affiliation);
        assert!(patent.normalize().is_err());

        let mut award: Filters = serde_json::from_value(json!({
            "statistic":"institution_ranking","type":"award"
        }))
        .unwrap();
        assert_eq!(
            award.normalize().unwrap(),
            ("award", "completing_organization")
        );
    }

    #[test]
    fn topic_distribution_respects_top_n_bounds() {
        for (top_n, accepted) in [(0, false), (1, true), (50, true), (51, false)] {
            let mut filters: Filters = serde_json::from_value(json!({
                "statistic":"topic_distribution", "top_n":top_n
            }))
            .unwrap();
            assert_eq!(filters.normalize().is_ok(), accepted);
            assert_eq!(filters.top_n, top_n);
        }
    }

    #[test]
    fn validates_year_bounds_limits_and_topic_system_version() {
        for invalid_filter in [
            json!({"statistic":"keyword_trend","top_n":51}),
            json!({"statistic":"institution_ranking","year_from":2025,"year_to":2024}),
            json!({"statistic":"topic_distribution","system":"moe-2022"}),
            json!({"statistic":"topic_distribution","system_version":"  "}),
        ] {
            let mut filters: Filters = serde_json::from_value(invalid_filter).unwrap();
            assert!(filters.normalize().is_err());
        }
        let mut moe: Filters = serde_json::from_value(json!({
            "statistic":"topic_distribution","system":"moe-2022","system_version":"2022"
        }))
        .unwrap();
        assert!(moe.normalize().is_ok());
        assert_eq!(moe.system.name(), "moe-2022");
    }
}
