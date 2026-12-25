//! 高频切片与实时查询共用同一个只读切片和聚类引擎。
use chrono::{DateTime, Utc};
use share_core::{AppError, AppState};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::{
    collaboration_store::{LocalGraph, cluster_permit, db_error},
    team_clustering::{Clusters, TeamAtlasPayload, TeamGranularity},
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
            "SELECT graph_version,eligible_scholars,generated_at,payload::text AS payload FROM coauthor_team_atlas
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
         )
         SELECT o.public_id FROM roots o
         JOIN contributions c ON c.affiliation_org_id=o.id AND c.role_code='author' AND c.status='confirmed'
         JOIN scholars s ON s.id=c.scholar_id AND s.data_scope='real' AND s.publication_status='published'
         JOIN achievements a ON a.id=c.achievement_id AND a.type='paper'
            AND a.data_scope='real' AND a.publication_status='published'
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
    tx.commit().await.map_err(db_error)?;
    let mut updated = 0;
    for org in std::iter::once(None).chain(orgs.into_iter().map(Some)) {
        let key = atlas_key(org);
        let permit = cluster_permit().await;
        let graph = LocalGraph::open(pool, (None, None), None, org).await?;
        let (mut graph, visibility) = graph.visibility(pool, None).await?;
        let current: Option<(i64, i64)> = sqlx::query_as(
            "SELECT graph_version, visibility_ver FROM coauthor_team_atlas WHERE atlas_key=$1",
        )
        .bind(&key)
        .fetch_optional(&mut *graph.tx)
        .await
        .map_err(db_error)?;
        if current
            .is_some_and(|v| v.1 == visibility.version && v >= (graph.version, visibility.version))
        {
            graph.finish().await?;
            continue;
        }
        let version = graph.version;
        let clusters = graph
            .cluster_teams(TeamGranularity::Standard, permit)
            .await?;
        updated += usize::from(save(pool, &key, version, visibility.version, clusters).await?);
    }
    Ok(updated)
}

async fn save(
    pool: &PgPool,
    key: &str,
    version: i64,
    visibility: i64,
    clusters: Clusters,
) -> Result<bool, AppError> {
    let mut tx = pool.begin().await.map_err(db_error)?;
    let result = sqlx::query(
        "INSERT INTO coauthor_team_atlas(atlas_key,graph_version,visibility_ver,eligible_scholars,total_teams,payload)
         VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT(atlas_key) DO UPDATE SET
         graph_version=excluded.graph_version,visibility_ver=excluded.visibility_ver,
         eligible_scholars=excluded.eligible_scholars,total_teams=excluded.total_teams,
         payload=excluded.payload,generated_at=excluded.generated_at
         WHERE (coauthor_team_atlas.graph_version, coauthor_team_atlas.visibility_ver) < (excluded.graph_version, excluded.visibility_ver)",
    )
    .bind(key)
    .bind(version)
    .bind(visibility)
    .bind(clusters.eligible)
    .bind(clusters.payload.teams.len() as i32)
    .bind(Json(&clusters.payload))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if result.rows_affected() == 0 {
        tx.rollback().await.map_err(db_error)?;
        return Ok(false);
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
