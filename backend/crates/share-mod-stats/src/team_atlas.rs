//! 高频切片与实时查询共用同一个只读切片和聚类引擎。
use std::collections::HashSet;

use chrono::{DateTime, Utc};
use share_core::{AppError, AppState};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::{
    collaboration_store::{
        LocalGraph, OverviewSeeds, cluster_permit, compute_overview_seeds, db_error,
    },
    team_clustering::{Clusters, MAX_TEAMS, TeamAtlasPayload, TeamGranularity, cluster},
};

pub(crate) fn atlas_key(org: Option<Uuid>) -> String {
    org.map_or_else(|| "global:real".into(), |id| format!("org:{id}:real"))
}

const SCALES: [TeamGranularity; 3] = [
    TeamGranularity::Standard,
    TeamGranularity::Coarse,
    TeamGranularity::Fine,
];

pub(crate) fn scale_key(base: &str, scale: TeamGranularity) -> String {
    match scale {
        TeamGranularity::Standard => base.to_owned(),
        TeamGranularity::Coarse => format!("{base}:coarse"),
        TeamGranularity::Fine => format!("{base}:fine"),
    }
}

#[derive(sqlx::FromRow)]
pub(crate) struct Atlas {
    pub graph_version: i64,
    pub eligible_scholars: i64,
    pub generated_at: DateTime<Utc>,
    payload: String,
}

impl Atlas {
    pub async fn decode(self) -> Result<TeamAtlasPayload, AppError> {
        tokio::task::spawn_blocking(move || serde_json::from_str(&self.payload))
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?
            .map_err(|e| AppError::Internal(e.to_string()))
    }
}

impl LocalGraph {
    pub async fn atlas_version(
        &mut self,
        key: &str,
        visibility: i64,
    ) -> Result<Option<i64>, AppError> {
        sqlx::query_scalar(
            "SELECT graph_version FROM coauthor_team_atlas
             WHERE atlas_key=$1 AND visibility_ver=$2",
        )
        .bind(key)
        .bind(visibility)
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(db_error)
    }

    pub async fn atlas(&mut self, key: &str, visibility: i64) -> Result<Option<Atlas>, AppError> {
        sqlx::query_as(
            "SELECT graph_version,eligible_scholars,generated_at,
                    COALESCE(core_payload, payload)::text AS payload
             FROM coauthor_team_atlas
             WHERE atlas_key=$1 AND visibility_ver=$2",
        )
        .bind(key)
        .bind(visibility)
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(db_error)
    }

    pub async fn atlas_overview_seeds(
        &mut self,
        key: &str,
        visibility: i64,
    ) -> Result<Option<OverviewSeeds>, AppError> {
        let raw: Option<Json<OverviewSeeds>> = sqlx::query_scalar(
            "SELECT overview_seeds FROM coauthor_team_atlas
             WHERE atlas_key=$1 AND visibility_ver=$2 AND overview_seeds IS NOT NULL",
        )
        .bind(key)
        .bind(visibility)
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(db_error)?;
        Ok(raw.map(|j| j.0))
    }
}

/// 分两阶段发现 ≥10,000 名公开真实论文学者的超大机构：
/// 1. 并发按单机构走 `ix_contributions_org_confirmed` 做 O(10k) 行数粗筛（单条 1–20ms），直接淘汰绝大多数小机构；
/// 2. 一次性并行拉取非公开/非真实小集（~55ms / ~38ms），再对候选机构并发按 `scholar_id DESC` 尾部优先早停精确判定
///    （长尾学者平均 1.5 篇/人，较 ASC 头部高产学者少扫 8× 行，单条 SQL < 60ms，全程零 >200ms 慢查）。
async fn find_large_orgs(pool: &PgPool) -> Result<Vec<Uuid>, AppError> {
    let org_groups: Vec<(Uuid, Vec<i64>)> = sqlx::query_as(
        "WITH RECURSIVE roots AS (
             SELECT id, public_id FROM organizations WHERE status = 'active'
             UNION ALL
             SELECT o.id, r.public_id FROM organizations o JOIN roots r ON o.merged_into_id = r.id
         )
         SELECT public_id, array_agg(id) AS ids
         FROM roots
         GROUP BY public_id
         ORDER BY public_id",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;

    if org_groups.is_empty() {
        return Ok(Vec::new());
    }

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
    let mut rough_set = tokio::task::JoinSet::new();
    for (public_id, ids) in org_groups {
        let pool = pool.clone();
        let sem = sem.clone();
        rough_set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
            let maybe_large: bool = if ids.len() == 1 {
                sqlx::query_scalar(
                    "SELECT EXISTS (
                         SELECT 1 FROM contributions c
                         WHERE c.affiliation_org_id = $1
                           AND c.role_code = 'author' AND c.status = 'confirmed'
                         OFFSET 9999 LIMIT 1
                     )",
                )
                .bind(ids[0])
                .fetch_one(&pool)
                .await
                .map_err(db_error)?
            } else {
                sqlx::query_scalar(
                    "SELECT EXISTS (
                         SELECT 1 FROM contributions c
                         WHERE c.affiliation_org_id = ANY($1::bigint[])
                           AND c.role_code = 'author' AND c.status = 'confirmed'
                         OFFSET 9999 LIMIT 1
                     )",
                )
                .bind(&ids)
                .fetch_one(&pool)
                .await
                .map_err(db_error)?
            };
            Ok::<Option<(Uuid, Vec<i64>)>, AppError>(maybe_large.then_some((public_id, ids)))
        });
    }
    let mut candidates = Vec::new();
    while let Some(joined) = rough_set.join_next().await {
        if let Some(item) = joined.map_err(|e| AppError::Internal(e.to_string()))?? {
            candidates.push(item);
        }
    }
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    // 一次性并行读取小集黑名单（走 0018 部分索引），避免在 N 个候选机构中重复扫描 N 次。
    let (excluded_scholars, excluded_papers): (Vec<i64>, Vec<i64>) = tokio::try_join!(
        async {
            sqlx::query_scalar::<_, i64>(
                "SELECT id FROM scholars
                 WHERE NOT (data_scope = 'real' AND publication_status = 'published')",
            )
            .fetch_all(pool)
            .await
            .map_err(db_error)
        },
        async {
            sqlx::query_scalar::<_, i64>(
                "SELECT id FROM achievements
                 WHERE NOT (type = 'paper' AND data_scope = 'real' AND publication_status = 'published')",
            )
            .fetch_all(pool)
            .await
            .map_err(db_error)
        }
    )?;
    let excluded_scholars = std::sync::Arc::new(excluded_scholars);
    let excluded_papers = std::sync::Arc::new(excluded_papers);

    let mut set = tokio::task::JoinSet::new();
    for (public_id, ids) in candidates {
        let pool = pool.clone();
        let sem = sem.clone();
        let ex_scholars = excluded_scholars.clone();
        let ex_papers = excluded_papers.clone();
        set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
            let qualifies: bool = if ids.len() == 1 {
                sqlx::query_scalar(
                    "SELECT EXISTS (
                         SELECT 1 FROM (
                             SELECT DISTINCT c.scholar_id
                             FROM contributions c
                             WHERE c.affiliation_org_id = $1
                               AND c.role_code = 'author' AND c.status = 'confirmed'
                               AND c.scholar_id NOT IN (SELECT unnest($2::bigint[]))
                               AND c.achievement_id NOT IN (SELECT unnest($3::bigint[]))
                             ORDER BY c.scholar_id DESC
                             OFFSET 9999 LIMIT 1
                         ) exact_hit
                     )",
                )
                .bind(ids[0])
                .bind(ex_scholars.as_slice())
                .bind(ex_papers.as_slice())
                .fetch_one(&pool)
                .await
                .map_err(db_error)?
            } else {
                sqlx::query_scalar(
                    "SELECT EXISTS (
                         SELECT 1 FROM (
                             SELECT DISTINCT c.scholar_id
                             FROM contributions c
                             WHERE c.affiliation_org_id = ANY($1::bigint[])
                               AND c.role_code = 'author' AND c.status = 'confirmed'
                               AND c.scholar_id NOT IN (SELECT unnest($2::bigint[]))
                               AND c.achievement_id NOT IN (SELECT unnest($3::bigint[]))
                             OFFSET 9999 LIMIT 1
                         ) exact_hit
                     )",
                )
                .bind(&ids)
                .bind(ex_scholars.as_slice())
                .bind(ex_papers.as_slice())
                .fetch_one(&pool)
                .await
                .map_err(db_error)?
            };
            Ok::<Option<Uuid>, AppError>(qualifies.then_some(public_id))
        });
    }
    let mut orgs = Vec::new();
    while let Some(joined) = set.join_next().await {
        let item = joined.map_err(|e| AppError::Internal(e.to_string()))??;
        if let Some(id) = item {
            orgs.push(id);
        }
    }
    orgs.sort_unstable();
    Ok(orgs)
}

/// 按切片独立提交。统计投影可以在构建期间继续推进版本。
pub async fn refresh_team_atlases(state: &AppState) -> Result<usize, AppError> {
    let pool = &state.pool;
    let orgs = find_large_orgs(pool).await?;
    let keys: Vec<_> = orgs
        .iter()
        .flat_map(|&id| {
            let base = atlas_key(Some(id));
            SCALES.map(|scale| scale_key(&base, scale))
        })
        .collect();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("DELETE FROM coauthor_team_atlas WHERE atlas_key LIKE 'org:%' AND atlas_key <> ALL($1::text[])")
        .bind(&keys).execute(&mut *tx).await.map_err(db_error)?;
    sqlx::query("DELETE FROM coauthor_team_members WHERE atlas_key LIKE 'org:%' AND atlas_key <> ALL($1::text[])")
        .bind(&keys).execute(&mut *tx).await.map_err(db_error)?;
    sqlx::query("DELETE FROM coauthor_teams WHERE atlas_key LIKE 'org:%' AND atlas_key <> ALL($1::text[])")
        .bind(&keys).execute(&mut *tx).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    let mut updated = 0;
    for org in std::iter::once(None).chain(orgs.into_iter().map(Some)) {
        let key = atlas_key(org);
        match refresh_single_slice(pool, org, &key).await {
            Ok(changed) => updated += usize::from(changed),
            Err(err) => {
                tracing::error!(atlas_key = %key, error = %err, "团队星图切片刷新失败，跳过继续");
            }
        }
    }
    Ok(updated)
}

async fn refresh_single_slice(
    pool: &PgPool,
    org: Option<Uuid>,
    key: &str,
) -> Result<bool, AppError> {
    let permit = cluster_permit().await;
    let graph = LocalGraph::open(pool, (None, None), None, org).await?;
    let (mut graph, visibility) = graph.visibility(pool, None).await?;
    let version = graph.version;
    let keys = SCALES.map(|scale| scale_key(key, scale));
    let current: Vec<String> = sqlx::query_scalar(
        "SELECT atlas_key FROM coauthor_team_atlas
         WHERE atlas_key = ANY($1) AND graph_version >= $2 AND visibility_ver = $3
           AND core_payload IS NOT NULL AND (atlas_key <> $4 OR overview_seeds IS NOT NULL)",
    )
    .bind(&keys[..])
    .bind(version)
    .bind(visibility.version)
    .bind(key)
    .fetch_all(&mut *graph.tx)
    .await
    .map_err(db_error)?;
    if current.len() == keys.len() {
        graph.finish().await?;
        return Ok(false);
    }
    // 三档共用同一份署名和邻接表。逐档写回后释放成员表，避免同时保留三份聚类结果。
    let mut loaded = graph.load_team_slice(permit).await?;
    let mut changed = false;
    for (scale, key) in SCALES.into_iter().zip(keys) {
        if current.contains(&key) {
            continue;
        }
        let (slice, clusters, seeds) = tokio::task::spawn_blocking(move || {
            let seeds = (scale == TeamGranularity::Standard)
                .then(|| compute_overview_seeds(&loaded.0.scholars, &loaded.0.papers));
            let clusters = cluster(&loaded.0, scale);
            (loaded, clusters, seeds)
        })
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
        loaded = slice;
        changed |= save(pool, &key, version, visibility.version, clusters, seeds).await?;
    }
    Ok(changed)
}

fn build_core_payload(full: &TeamAtlasPayload) -> TeamAtlasPayload {
    let core_teams: Vec<_> = full.teams.iter().take(MAX_TEAMS).cloned().collect();
    let shown: HashSet<Uuid> = core_teams.iter().map(|t| t.team_id).collect();
    let core_edges: Vec<_> = full
        .edges
        .iter()
        .filter(|e| shown.contains(&e.source_team_id) && shown.contains(&e.target_team_id))
        .cloned()
        .collect();
    TeamAtlasPayload {
        teams: core_teams,
        edges: core_edges,
        total_edges: full.total_edges,
        covered_scholar_count: full.covered_scholar_count,
        real_count: full.real_count,
        size_histogram: full.size_histogram.clone(),
        total_teams: Some(full.teams.len()),
    }
}

async fn save(
    pool: &PgPool,
    key: &str,
    version: i64,
    visibility: i64,
    clusters: Clusters,
    seeds: Option<OverviewSeeds>,
) -> Result<bool, AppError> {
    let core = build_core_payload(&clusters.payload);
    let mut tx = pool.begin().await.map_err(db_error)?;
    let result = sqlx::query(
        "INSERT INTO coauthor_team_atlas(atlas_key,graph_version,visibility_ver,eligible_scholars,total_teams,payload,core_payload,overview_seeds,total_edges)
         VALUES ($1,$2,$3,$4,$5,$6,$6,$7,$8) ON CONFLICT(atlas_key) DO UPDATE SET
         graph_version=excluded.graph_version,visibility_ver=excluded.visibility_ver,
         eligible_scholars=excluded.eligible_scholars,total_teams=excluded.total_teams,total_edges=excluded.total_edges,
         payload=excluded.payload,core_payload=excluded.core_payload,
         overview_seeds=excluded.overview_seeds,generated_at=excluded.generated_at
         WHERE (coauthor_team_atlas.graph_version, coauthor_team_atlas.visibility_ver) < (excluded.graph_version, excluded.visibility_ver)
            OR ((coauthor_team_atlas.graph_version, coauthor_team_atlas.visibility_ver) = (excluded.graph_version, excluded.visibility_ver)
                AND (coauthor_team_atlas.core_payload IS NULL
                     OR (coauthor_team_atlas.overview_seeds IS NULL AND excluded.overview_seeds IS NOT NULL)))",
    )
    .bind(key)
    .bind(version)
    .bind(visibility)
    .bind(clusters.eligible)
    .bind(clusters.payload.teams.len() as i32)
    .bind(Json(&core))
    .bind(seeds.as_ref().map(Json))
    .bind(core.total_edges as i64)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if result.rows_affected() == 0 {
        tx.rollback().await.map_err(db_error)?;
        return Ok(false);
    }
    sqlx::query("DELETE FROM coauthor_teams WHERE atlas_key=$1")
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let all_teams = clusters.payload.teams;
    for (offset, chunk) in all_teams.chunks(2_000).enumerate() {
        let base = (offset * 2_000) as i32;
        let ids: Vec<Uuid> = chunk.iter().map(|t| t.team_id).collect();
        let ranks: Vec<i32> = (0..chunk.len()).map(|i| base + i as i32).collect();
        let titles: Vec<&str> = chunk.iter().map(|t| t.title.as_str()).collect();
        let topics: Vec<Option<&str>> = chunk
            .iter()
            .map(|t| t.primary_topic.as_ref().map(|l| l.name.as_str()))
            .collect();
        let orgs: Vec<Option<&str>> = chunk
            .iter()
            .map(|t| t.primary_org.as_ref().map(|l| l.name.as_str()))
            .collect();
        let cards: Vec<serde_json::Value> = chunk
            .iter()
            .map(|t| serde_json::to_value(t).unwrap_or_default())
            .collect();
        sqlx::query(
            "INSERT INTO coauthor_teams
                (atlas_key,team_id,rank_pos,title,primary_topic_name,primary_org_name,card)
             SELECT $1,* FROM unnest($2::uuid[],$3::integer[],$4::text[],$5::text[],$6::text[],$7::jsonb[])",
        )
        .bind(key)
        .bind(&ids)
        .bind(&ranks)
        .bind(&titles)
        .bind(&topics)
        .bind(&orgs)
        .bind(&cards)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    sqlx::query("DELETE FROM coauthor_team_members WHERE atlas_key=$1")
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let mut rows = clusters
        .members
        .into_iter()
        .flat_map(|(team, members)| members.into_iter().map(move |m| (team, m)));
    loop {
        let chunk: Vec<_> = rows.by_ref().take(10000).collect();
        if chunk.is_empty() {
            break;
        }
        sqlx::query(
            "INSERT INTO coauthor_team_members
                (atlas_key,team_id,scholar_id,is_leader,internal_degree,paper_count)
             SELECT $1,* FROM unnest($2::uuid[],$3::bigint[],$4::boolean[],$5::integer[],$6::integer[])",
        )
            .bind(key).bind(chunk.iter().map(|r|r.0).collect::<Vec<_>>())
            .bind(chunk.iter().map(|r|r.1.scholar_id).collect::<Vec<_>>())
            .bind(chunk.iter().map(|r|r.1.is_leader).collect::<Vec<_>>())
            .bind(chunk.iter().map(|r|r.1.internal_degree).collect::<Vec<_>>())
            .bind(chunk.iter().map(|r|r.1.paper_count).collect::<Vec<_>>())
            .execute(&mut *tx).await.map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    Ok(true)
}
