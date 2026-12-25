//! 高频切片与实时查询共用同一个只读切片和聚类引擎。
use std::collections::HashSet;

use chrono::{DateTime, Utc};
use share_core::{AppError, AppState};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::{
    collaboration_store::{LocalGraph, cluster_permit, db_error},
    team_clustering::{Clusters, MAX_TEAMS, TeamAtlasPayload, TeamGranularity},
};

pub(crate) fn atlas_key(org: Option<Uuid>) -> String {
    org.map_or_else(|| "global:real".into(), |id| format!("org:{id}:real"))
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
}

/// 按切片独立提交。统计投影可以在构建期间继续推进版本。
pub async fn refresh_team_atlases(state: &AppState) -> Result<usize, AppError> {
    let pool = &state.pool;
    let orgs: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE roots AS (
             SELECT id, public_id FROM organizations WHERE status='active'
             UNION ALL
             SELECT o.id, r.public_id FROM organizations o JOIN roots r ON o.merged_into_id=r.id
         ), published_scholars AS MATERIALIZED (
             SELECT id FROM scholars WHERE data_scope='real' AND publication_status='published'
         ), real_papers AS MATERIALIZED (
             SELECT id FROM achievements WHERE type='paper' AND data_scope='real' AND publication_status='published'
         )
         SELECT o.public_id FROM roots o
         JOIN contributions c ON c.affiliation_org_id=o.id AND c.role_code='author' AND c.status='confirmed'
         JOIN published_scholars s ON s.id=c.scholar_id
         JOIN real_papers a ON a.id=c.achievement_id
         GROUP BY o.public_id HAVING count(DISTINCT s.id) >= 10000 ORDER BY o.public_id",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let keys: Vec<_> = orgs.iter().map(|&id| atlas_key(Some(id))).collect();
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
    let current: Option<(i64, i64, bool)> = sqlx::query_as(
        "SELECT graph_version, visibility_ver, core_payload IS NOT NULL
         FROM coauthor_team_atlas WHERE atlas_key=$1",
    )
    .bind(key)
    .fetch_optional(&mut *graph.tx)
    .await
    .map_err(db_error)?;
    if current.is_some_and(|v| {
        v.2 && v.1 == visibility.version && (v.0, v.1) >= (graph.version, visibility.version)
    }) {
        graph.finish().await?;
        return Ok(false);
    }
    let version = graph.version;
    let clusters = graph
        .cluster_teams(TeamGranularity::Standard, permit)
        .await?;
    save(pool, key, version, visibility.version, clusters).await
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
) -> Result<bool, AppError> {
    let core = build_core_payload(&clusters.payload);
    let mut tx = pool.begin().await.map_err(db_error)?;
    let result = sqlx::query(
        "INSERT INTO coauthor_team_atlas(atlas_key,graph_version,visibility_ver,eligible_scholars,total_teams,payload,core_payload)
         VALUES ($1,$2,$3,$4,$5,$6,$6) ON CONFLICT(atlas_key) DO UPDATE SET
         graph_version=excluded.graph_version,visibility_ver=excluded.visibility_ver,
         eligible_scholars=excluded.eligible_scholars,total_teams=excluded.total_teams,
         payload=excluded.payload,core_payload=excluded.core_payload,generated_at=excluded.generated_at
         WHERE (coauthor_team_atlas.graph_version, coauthor_team_atlas.visibility_ver) < (excluded.graph_version, excluded.visibility_ver)
            OR coauthor_team_atlas.core_payload IS NULL",
    )
    .bind(key)
    .bind(version)
    .bind(visibility)
    .bind(clusters.eligible)
    .bind(clusters.payload.teams.len() as i32)
    .bind(Json(&core))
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
