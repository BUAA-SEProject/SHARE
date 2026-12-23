use std::{collections::HashSet, mem::size_of, sync::Arc};

use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use share_core::AppError;
use share_domain::{
    DataScope, OutboxConsumer, ScholarId, outbox_events::PRIORITY_VISIBILITY_TIGHTEN,
};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::{
    collaboration::{MAX_GRAPH_EDGES, MAX_GRAPH_NODES, range_too_large},
    projector::view_rebuilding,
};

pub(crate) type EdgeKey = (ScholarId, ScholarId);

pub(crate) fn edge_key(a: ScholarId, b: ScholarId) -> EdgeKey {
    (a.min(b), a.max(b))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GraphFilters {
    #[serde(default, deserialize_with = "present")]
    pub year_from: Option<i16>,
    #[serde(default, deserialize_with = "present")]
    pub year_to: Option<i16>,
    #[serde(default)]
    pub topic_ids: Vec<Uuid>,
    #[serde(default)]
    pub organization_ids: Vec<Uuid>,
    #[serde(default = "real_scope")]
    pub data_scope: DataScope,
    #[serde(default, deserialize_with = "present", skip_serializing)]
    pub data_version: Option<String>,
}

pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    value: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(value).map(Some)
}

pub(crate) fn real_scope() -> DataScope {
    DataScope::Real
}

/// Year filters run from 1000 to next year (08-结构化数据与操作载荷.md).
pub(crate) fn valid_years(from: Option<i16>, to: Option<i16>) -> bool {
    let next_year = Utc::now().year() as i16 + 1;
    [from, to]
        .into_iter()
        .flatten()
        .all(|year| (1000..=next_year).contains(&year))
        && !matches!((from, to), (Some(from), Some(to)) if from > to)
}

impl GraphFilters {
    pub fn scope(&self) -> &'static str {
        scope_name(self.data_scope)
    }

    pub fn normalize(&mut self) -> Result<(), AppError> {
        if !valid_years(self.year_from, self.year_to)
            || self.topic_ids.len() > 20
            || self.organization_ids.len() > 20
        {
            return Err(invalid("invalid collaboration filters"));
        }
        self.topic_ids.sort_unstable();
        self.topic_ids.dedup();
        self.organization_ids.sort_unstable();
        self.organization_ids.dedup();
        Ok(())
    }
}

pub(crate) fn scope_name(scope: DataScope) -> &'static str {
    match scope {
        DataScope::Real => "real",
        DataScope::Simulated => "simulated",
        DataScope::Mixed => "mixed",
    }
}

#[derive(Clone, Deserialize, PartialEq)]
pub(crate) struct GraphNode {
    pub id: ScholarId,
    pub name: String,
}

#[derive(Clone, Deserialize, PartialEq)]
pub(crate) struct GraphEdge {
    pub source_id: ScholarId,
    pub target_id: ScholarId,
    pub paper_ids: Vec<i64>,
    pub real_count: i64,
    pub simulated_count: i64,
}

impl GraphEdge {
    pub fn key(&self) -> EdgeKey {
        edge_key(self.source_id, self.target_id)
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Network {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

impl Network {
    /// Roughly what this network occupies in memory.
    pub fn bytes(&self) -> usize {
        let names: usize = self.nodes.iter().map(|node| node.name.capacity()).sum();
        let papers: usize = self
            .edges
            .iter()
            .map(|edge| edge.paper_ids.capacity())
            .sum();
        self.nodes.capacity() * size_of::<GraphNode>()
            + self.edges.capacity() * size_of::<GraphEdge>()
            + names
            + papers * size_of::<i64>()
    }
}

#[derive(Clone)]
pub(crate) struct GraphData {
    pub network: Arc<Network>,
    pub real_count: i64,
    pub simulated_count: i64,
    pub visibility_version: i64,
    pub cutoff_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct GraphRow {
    nodes: Json<Vec<GraphNode>>,
    edges: Json<Vec<GraphEdge>>,
    real_count: i64,
    simulated_count: i64,
    /// An edge of this graph changed visibility and is not projected yet.
    rebuilding: bool,
    visibility_version: i64,
    cutoff_at: DateTime<Utc>,
}

pub(crate) async fn load_graph(
    pool: &PgPool,
    filters: &GraphFilters,
) -> Result<GraphData, AppError> {
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let (topics, organizations): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM topics WHERE public_id = ANY($1)),
                (SELECT count(*) FROM organizations WHERE public_id = ANY($2))",
    )
    .bind(&filters.topic_ids)
    .bind(&filters.organization_ids)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    if topics != filters.topic_ids.len() as i64
        || organizations != filters.organization_ids.len() as i64
    {
        return Err(invalid("unknown topic or organization"));
    }
    let row: GraphRow = sqlx::query_as(include_str!("load_collaboration.sql"))
        .bind(filters.scope())
        .bind(filters.year_from)
        .bind(filters.year_to)
        .bind(&filters.topic_ids)
        .bind(&filters.organization_ids)
        .bind((MAX_GRAPH_NODES + 1) as i64)
        .bind((MAX_GRAPH_EDGES + 1) as i64)
        .bind(PRIORITY_VISIBILITY_TIGHTEN)
        .bind(OutboxConsumer::StatsProjector.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    let (Json(nodes), Json(mut edges)) = (row.nodes, row.edges);
    if nodes.len() > MAX_GRAPH_NODES || edges.len() > MAX_GRAPH_EDGES {
        return Err(range_too_large());
    }
    if row.rebuilding {
        return Err(view_rebuilding(pool).await);
    }
    edges.sort_unstable_by_key(GraphEdge::key);
    Ok(GraphData {
        network: Arc::new(Network { nodes, edges }),
        real_count: row.real_count,
        simulated_count: row.simulated_count,
        visibility_version: row.visibility_version,
        cutoff_at: row.cutoff_at,
    })
}

pub(crate) async fn recheck_graph(pool: &PgPool, graph: &GraphData) -> Result<GraphData, AppError> {
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let ids: Vec<_> = graph.network.nodes.iter().map(|node| node.id.0).collect();
    let live_nodes: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT public_id FROM scholars WHERE public_id = ANY($1) AND publication_status = 'published'",
    )
    .bind(ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?
    .into_iter()
    .collect();
    let (mut sources, mut targets, mut papers) = (Vec::new(), Vec::new(), Vec::new());
    for edge in &graph.network.edges {
        for &paper in &edge.paper_ids {
            sources.push(edge.source_id.0);
            targets.push(edge.target_id.0);
            papers.push(paper);
        }
    }
    let live_edges: HashSet<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT wanted.source, wanted.target, a.id
         FROM unnest($1::uuid[], $2::uuid[], $3::bigint[]) wanted(source, target, paper)
         JOIN achievements a ON a.id = wanted.paper AND a.type = 'paper' AND a.publication_status = 'published'
         JOIN scholars sa ON sa.public_id = wanted.source AND sa.publication_status = 'published'
         JOIN scholars sb ON sb.public_id = wanted.target AND sb.publication_status = 'published'
         WHERE EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = a.id
                       AND c.scholar_id = sa.id AND c.role_code = 'author' AND c.status = 'confirmed')
           AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = a.id
                       AND c.scholar_id = sb.id AND c.role_code = 'author' AND c.status = 'confirmed')",
    )
    .bind(sources).bind(targets).bind(papers)
    .fetch_all(&mut *tx).await.map_err(db_error)?.into_iter().collect();
    let visibility_version = sqlx::query_scalar(
        "SELECT COALESCE(max(id), 0) FROM outbox_events
         WHERE priority = $1 AND object_kind IN ('achievement', 'scholar')",
    )
    .bind(PRIORITY_VISIBILITY_TIGHTEN)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;

    let mut network = Network::clone(&graph.network);
    network.nodes.retain(|node| live_nodes.contains(&node.id.0));
    for edge in &mut network.edges {
        edge.paper_ids
            .retain(|paper| live_edges.contains(&(edge.source_id.0, edge.target_id.0, *paper)));
    }
    network.edges.retain(|edge| !edge.paper_ids.is_empty());
    Ok(GraphData {
        network: Arc::new(network),
        visibility_version,
        ..graph.clone()
    })
}

pub(crate) async fn public_evidence(
    pool: &PgPool,
    (a, b): EdgeKey,
    papers: &[i64],
) -> Result<Vec<Value>, AppError> {
    sqlx::query_scalar::<_, Json<Value>>(include_str!("edge_evidence.sql"))
        .bind(papers)
        .bind(a.0)
        .bind(b.0)
        .fetch_all(pool)
        .await
        .map(|rows| rows.into_iter().map(|row| row.0).collect())
        .map_err(db_error)
}

pub(crate) fn invalid(message: &str) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: message.into(),
    }
}

fn db_error(error: sqlx::Error) -> AppError {
    AppError::Internal(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn graph_years_end_with_next_year() {
        let next_year = Utc::now().year() + 1;
        for (from, to, accepted) in [
            (1000, next_year, true),
            (999, next_year, false),
            (1000, next_year + 1, false),
            (2025, 2024, false),
        ] {
            let mut filters: GraphFilters =
                serde_json::from_value(json!({"year_from": from, "year_to": to})).unwrap();
            assert_eq!(filters.normalize().is_ok(), accepted, "{from}-{to}");
        }
    }
}
