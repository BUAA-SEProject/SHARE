use std::collections::HashSet;

use chrono::{DateTime, Utc};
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

impl GraphFilters {
    pub fn scope(&self) -> &'static str {
        scope_name(self.data_scope)
    }

    pub fn normalize(&mut self) -> Result<(), AppError> {
        if [self.year_from, self.year_to]
            .into_iter()
            .flatten()
            .any(|year| !(1000..=9999).contains(&year))
            || matches!((self.year_from, self.year_to), (Some(from), Some(to)) if from > to)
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

#[derive(Clone, Deserialize)]
pub(crate) struct GraphNode {
    pub id: ScholarId,
    pub name: String,
}

#[derive(Clone, Deserialize)]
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

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct GraphData {
    pub nodes: Json<Vec<GraphNode>>,
    pub edges: Json<Vec<GraphEdge>>,
    pub real_count: i64,
    pub simulated_count: i64,
    /// An edge of this graph changed visibility and is not projected yet.
    pub rebuilding: bool,
    pub visibility_version: i64,
    pub cutoff_at: DateTime<Utc>,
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
    let mut graph: GraphData = sqlx::query_as(include_str!("load_collaboration.sql"))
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
    if graph.nodes.len() > MAX_GRAPH_NODES || graph.edges.len() > MAX_GRAPH_EDGES {
        return Err(range_too_large());
    }
    if graph.rebuilding {
        return Err(view_rebuilding(pool).await);
    }
    graph.edges.sort_unstable_by_key(GraphEdge::key);
    Ok(graph)
}

pub(crate) async fn recheck_graph(pool: &PgPool, graph: &GraphData) -> Result<GraphData, AppError> {
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let ids: Vec<_> = graph.nodes.iter().map(|node| node.id.0).collect();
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
    for edge in graph.edges.iter() {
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

    let mut result = graph.clone();
    result.nodes.retain(|node| live_nodes.contains(&node.id.0));
    for edge in result.edges.iter_mut() {
        edge.paper_ids
            .retain(|paper| live_edges.contains(&(edge.source_id.0, edge.target_id.0, *paper)));
    }
    result.edges.retain(|edge| !edge.paper_ids.is_empty());
    result.visibility_version = visibility_version;
    Ok(result)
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
