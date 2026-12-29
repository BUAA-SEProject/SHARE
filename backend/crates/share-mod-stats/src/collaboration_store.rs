use std::{
    collections::{HashMap, HashSet},
    mem::size_of,
    sync::Arc,
};

use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use share_core::AppError;
use share_domain::{
    DataScope, OutboxConsumer, ScholarId, outbox_events::PRIORITY_VISIBILITY_TIGHTEN,
};
use sqlx::{PgPool, types::Json};
use tokio::sync::{Semaphore, SemaphorePermit};
use uuid::Uuid;

use crate::team_clustering::{
    Clusters, Label, Member, Paper, Scholar, TeamGranularity, TeamSlice, TeamSummary, cluster,
};
use crate::{
    collaboration::{
        MAX_GRAPH_EDGES, MAX_GRAPH_NODES, OVERVIEW_PARTNERS_PER_SEED, OVERVIEW_SEED_CANDIDATES,
        SeedCandidate, range_too_large,
    },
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

#[derive(Deserialize)]
struct LargePaper {
    id: i64,
    is_real: bool,
    authors: Vec<ScholarId>,
}

fn expand_large_papers(
    edges: &mut Vec<GraphEdge>,
    papers: Vec<LargePaper>,
    paper_order: Vec<i64>,
) -> Result<(), AppError> {
    if papers.is_empty() {
        return Ok(());
    }
    // 单篇内作者互异，633 人可直接判定超限。不同论文之间只能按新增的作者对计数。
    for paper in &papers {
        let n = paper.authors.len();
        if n * (n - 1) / 2 > MAX_GRAPH_EDGES {
            return Err(range_too_large());
        }
    }
    let mut positions: HashMap<_, _> = edges
        .iter()
        .enumerate()
        .map(|(i, e)| (e.key(), i))
        .collect();
    for paper in papers {
        for (i, &source_id) in paper.authors.iter().enumerate() {
            for &target_id in &paper.authors[i + 1..] {
                let index = positions
                    .entry(edge_key(source_id, target_id))
                    .or_insert_with(|| edges.len());
                if *index == MAX_GRAPH_EDGES {
                    return Err(range_too_large());
                }
                if *index == edges.len() {
                    edges.push(GraphEdge {
                        source_id,
                        target_id,
                        paper_ids: Vec::new(),
                        real_count: 0,
                        simulated_count: 0,
                    });
                }
                let edge = &mut edges[*index];
                edge.paper_ids.push(paper.id);
                edge.real_count += i64::from(paper.is_real);
                edge.simulated_count += i64::from(!paper.is_real);
            }
        }
    }
    let order: HashMap<_, _> = paper_order
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    for edge in edges {
        edge.paper_ids.sort_unstable_by_key(|id| order[id]);
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct GraphRow {
    nodes: Json<Vec<GraphNode>>,
    edges: Json<Vec<GraphEdge>>,
    large_papers: Json<Vec<LargePaper>>,
    paper_order: Vec<i64>,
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
    expand_large_papers(&mut edges, row.large_papers.0, row.paper_order)?;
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
         WHERE priority = 1 AND priority = $1 AND object_kind IN ('achievement', 'scholar')
           AND event_type <> 'SCHOLAR_MERGED'",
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

pub(crate) fn db_error(error: sqlx::Error) -> AppError {
    AppError::Internal(error.to_string())
}

/// 一次局部查询使用同一个只读快照，保证路径、证据与统计版本一致。
pub(crate) struct LocalGraph {
    pub(crate) tx: sqlx::Transaction<'static, sqlx::Postgres>,
    pub(crate) version: i64,
    years: (Option<i16>, Option<i16>),
    topics: Option<Vec<Uuid>>,
    organizations: Option<Vec<i64>>,
}

#[derive(sqlx::FromRow, Serialize)]
pub(crate) struct Person {
    pub scholar_id: Uuid,
    pub name: String,
    pub affiliation: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(crate) struct Partner {
    pub scholar_id: Uuid,
    pub collaboration_count: i64,
    pub latest_year: Option<i16>,
    pub sample_achievement_ids: Vec<Uuid>,
    pub paper_ids: Vec<i64>,
}

#[derive(sqlx::FromRow, Serialize, Deserialize)]
pub(crate) struct OverviewSeeds {
    pub eligible_scholar_count: i64,
    #[sqlx(json)]
    pub candidates: Vec<SeedCandidate>,
    #[sqlx(json)]
    pub paper_counts: HashMap<Uuid, i64>,
}

pub(crate) struct Visibility {
    pub cutoff_at: DateTime<Utc>,
    pub version: i64,
}

impl Visibility {
    pub fn graph(self, people: &[Person], edges: Vec<GraphEdge>) -> GraphData {
        let real_count = edges
            .iter()
            .flat_map(|e| &e.paper_ids)
            .collect::<HashSet<_>>()
            .len() as i64;
        let nodes = people
            .iter()
            .map(|p| GraphNode {
                id: ScholarId(p.scholar_id),
                name: p.name.clone(),
            })
            .collect();
        GraphData {
            network: Arc::new(Network { nodes, edges }),
            real_count,
            simulated_count: 0,
            visibility_version: self.version,
            cutoff_at: self.cutoff_at,
        }
    }
}

impl LocalGraph {
    pub async fn open(
        pool: &PgPool,
        years: (Option<i16>, Option<i16>),
        topic: Option<Uuid>,
        org: Option<Uuid>,
    ) -> Result<Self, AppError> {
        if !valid_years(years.0, years.1) {
            return Err(invalid("年份范围无效"));
        }
        // 按实际优先级选择 Outbox 部分索引，并在规划时裁掉不适用的机构分支。
        let mut tx = pool
            .begin_with(
                "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
                 SET LOCAL plan_cache_mode = force_custom_plan;
                 SET LOCAL jit = off",
            )
            .await
            .map_err(db_error)?;
        let version = sqlx::query_scalar(
            "SELECT graph_version FROM stat_summary_meta WHERE summary_key = 'stats:real' AND status = 'ready'"
        ).fetch_optional(&mut *tx).await.map_err(db_error)?
            .ok_or_else(|| AppError::Unavailable {
                code: "VIEW_REBUILDING", message: "合著投影尚未就绪".into(), retryable: true,
            })?;
        let topics = if let Some(id) = topic {
            let ids = sqlx::query_scalar(
                "WITH RECURSIVE selected AS (
                    SELECT id, public_id, system, system_version FROM topics WHERE public_id = $1 AND active
                    UNION
                    SELECT t.id, t.public_id, t.system, t.system_version FROM topics t
                    JOIN selected p ON p.id = t.parent_id AND p.system = t.system AND p.system_version = t.system_version
                    WHERE t.active
                 ) SELECT public_id FROM selected",
            ).bind(id).fetch_all(&mut *tx).await.map_err(db_error)?;
            if ids.is_empty() {
                return Err(invalid("领域不存在或已停用"));
            }
            Some(ids)
        } else {
            None
        };
        let organizations = if let Some(id) = org {
            let ids = sqlx::query_scalar(
                "WITH RECURSIVE selected AS (
                    SELECT id, merged_into_id FROM organizations WHERE public_id = $1
                    UNION
                    SELECT o.id, o.merged_into_id FROM organizations o
                    JOIN selected s ON o.id = s.merged_into_id OR o.merged_into_id = s.id
                 ) SELECT id FROM selected",
            )
            .bind(id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_error)?;
            if ids.is_empty() {
                return Err(invalid("机构不存在"));
            }
            Some(ids)
        } else {
            None
        };
        Ok(Self {
            tx,
            version,
            years,
            topics,
            organizations,
        })
    }

    pub async fn finish(self) -> Result<i64, AppError> {
        self.tx.commit().await.map_err(db_error)?;
        Ok(self.version)
    }

    pub async fn people(&mut self, ids: &[Uuid]) -> Result<Vec<Person>, AppError> {
        let rows = sqlx::query_as(
            "WITH wanted AS MATERIALIZED (
                 SELECT s.id, s.public_id AS scholar_id, s.name, w.pos
                 FROM unnest($1::uuid[]) WITH ORDINALITY w(pub_id, pos)
                 JOIN scholars s ON s.public_id = w.pub_id
                 WHERE s.publication_status = 'published' AND s.data_scope = 'real'
             ), aff AS (
                 SELECT DISTINCT ON (w.id) w.id, o.canonical_name
                 FROM wanted w
                 JOIN contributions c
                   ON c.scholar_id = w.id AND c.status = 'confirmed'
                  AND c.role_code = 'author' AND c.affiliation_org_id IS NOT NULL
                 JOIN achievements a
                   ON a.id = c.achievement_id AND a.publication_status = 'published'
                  AND a.type = 'paper' AND a.data_scope = 'real'
                 JOIN organizations o ON o.id = c.affiliation_org_id
                 ORDER BY w.id, a.statistical_year DESC NULLS LAST, a.public_id, o.public_id
             )
             SELECT w.scholar_id, w.name, aff.canonical_name AS affiliation
             FROM wanted w
             LEFT JOIN aff ON aff.id = w.id
             ORDER BY w.pos",
        )
        .bind(ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(db_error)?;
        if rows.len() != ids.len() {
            return Err(AppError::NotFound("学者不存在或未公开".into()));
        }
        Ok(rows)
    }

    async fn edges<T>(
        &mut self,
        sources: &[Uuid],
        targets: Option<&[Uuid]>,
        select: &str,
    ) -> Result<Vec<T>, AppError>
    where
        T: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
    {
        let sql = format!("{} {select}", include_str!("local_edges.sql"));
        sqlx::query_as(&sql)
            .bind(sources)
            .bind(self.years.0)
            .bind(self.years.1)
            .bind(&self.topics)
            .bind(&self.organizations)
            .bind(targets)
            .fetch_all(&mut *self.tx)
            .await
            .map_err(db_error)
    }

    pub async fn partners(&mut self, center: Uuid, limit: u16) -> Result<Vec<Partner>, AppError> {
        self.edges(
            &[center],
            None,
            &format!(
                ", papers AS MATERIALIZED (
                    SELECT DISTINCT target_id, achievement_id, paper_id, statistical_year FROM local_edges
                 ), top_partners AS (
                    SELECT target_id, count(*) AS collaboration_count, max(statistical_year) AS latest_year
                    FROM papers GROUP BY target_id
                    ORDER BY collaboration_count DESC, target_id LIMIT {limit}
                 )
                 SELECT target_id AS scholar_id, collaboration_count, latest_year,
                        (array_agg(achievement_id ORDER BY statistical_year DESC NULLS LAST, achievement_id))[1:3]
                            AS sample_achievement_ids, array_agg(paper_id ORDER BY achievement_id) AS paper_ids
                 FROM top_partners JOIN papers USING (target_id)
                 GROUP BY target_id, collaboration_count, latest_year
                 ORDER BY collaboration_count DESC, target_id"
            ),
        )
        .await
    }

    pub async fn induced_edges(&mut self, ids: &[Uuid]) -> Result<Vec<GraphEdge>, AppError> {
        if ids.len() < 2 {
            return Ok(Vec::new());
        }
        // SQL 按论文聚合返回（已按 paper_uuid 升序、scholars 升序），在 Rust 内存展开边对，
        // 避免 PG 对高产学者间 30 万对共著行做 29 MB 排序。
        let papers: Vec<(i64, Vec<Uuid>)> = sqlx::query_as(include_str!("induced_edges.sql"))
            .bind(ids)
            .bind(self.years.0)
            .bind(self.years.1)
            .bind(&self.topics)
            .fetch_all(&mut *self.tx)
            .await
            .map_err(db_error)?;
        let mut by_pair: HashMap<(Uuid, Uuid), Vec<i64>> = HashMap::new();
        for (paper_id, scholars) in papers {
            for (i, &a) in scholars.iter().enumerate() {
                for &b in &scholars[i + 1..] {
                    by_pair.entry((a, b)).or_default().push(paper_id);
                }
            }
        }
        let mut edges: Vec<GraphEdge> = by_pair
            .into_iter()
            .map(|((a, b), paper_ids)| GraphEdge {
                source_id: ScholarId(a),
                target_id: ScholarId(b),
                real_count: paper_ids.len() as i64,
                simulated_count: 0,
                paper_ids,
            })
            .collect();
        edges.sort_unstable_by_key(GraphEdge::key);
        Ok(edges)
    }

    pub async fn overview_seeds(&mut self) -> Result<OverviewSeeds, AppError> {
        // 拆分为无筛选与有筛选两条独立 SQL，避免 sqlx 预编译泛型计划互相污染。
        if self.years.0.is_none()
            && self.years.1.is_none()
            && self.topics.is_none()
            && self.organizations.is_none()
        {
            sqlx::query("SET LOCAL work_mem = '96MB'")
                .execute(&mut *self.tx)
                .await
                .map_err(db_error)?;
            return sqlx::query_as(include_str!("overview_seeds_unfiltered.sql"))
                .bind(OVERVIEW_SEED_CANDIDATES as i64)
                .bind(OVERVIEW_PARTNERS_PER_SEED as i64)
                .fetch_one(&mut *self.tx)
                .await
                .map_err(db_error);
        }
        sqlx::query_as(include_str!("overview_seeds_filtered.sql"))
            .bind(self.years.0)
            .bind(self.years.1)
            .bind(&self.topics)
            .bind(&self.organizations)
            .bind(OVERVIEW_SEED_CANDIDATES as i64)
            .bind(OVERVIEW_PARTNERS_PER_SEED as i64)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(db_error)
    }

    pub async fn visibility(
        mut self,
        pool: &PgPool,
        selected: Option<&[Uuid]>,
    ) -> Result<(Self, Visibility), AppError> {
        // 与下方的范围检查共用可重复读快照。没有待处理的硬下架时，省去论文和署名查询的规划。
        let (cutoff_at, version, pending): (_, i64, bool) = sqlx::query_as(
            "SELECT CURRENT_TIMESTAMP,
                (SELECT COALESCE(max(id), 0) FROM outbox_events
                 WHERE priority = 1 AND priority = $1 AND object_kind IN ('achievement', 'scholar')
                   AND event_type <> 'SCHOLAR_MERGED'),
                EXISTS (SELECT 1 FROM outbox_events e
                    JOIN outbox_consumer_deliveries d ON d.outbox_event_id = e.id
                    WHERE e.priority = 1 AND e.priority = $1
                      AND e.object_kind IN ('achievement', 'scholar') AND e.event_type <> 'SCHOLAR_MERGED'
                      AND d.consumer_name = 'stats_projector' AND d.consumer_name = $2
                      AND d.status <> 'succeeded')",
        )
        .bind(PRIORITY_VISIBILITY_TIGHTEN)
        .bind(OutboxConsumer::StatsProjector.as_str())
        .fetch_one(&mut *self.tx)
        .await
        .map_err(db_error)?;
        if pending
            && sqlx::query_scalar::<_, bool>(include_str!("local_visibility.sql"))
                .bind(self.years.0)
                .bind(self.years.1)
                .bind(&self.topics)
                .bind(&self.organizations)
                .bind(selected)
                .bind(PRIORITY_VISIBILITY_TIGHTEN)
                .bind(OutboxConsumer::StatsProjector.as_str())
                .fetch_one(&mut *self.tx)
                .await
                .map_err(db_error)?
        {
            self.tx.rollback().await.map_err(db_error)?;
            return Err(view_rebuilding(pool).await);
        }
        Ok((self, Visibility { cutoff_at, version }))
    }

    pub async fn path(
        &mut self,
        from: Uuid,
        to: Uuid,
        max_hops: u8,
    ) -> Result<Vec<Uuid>, AppError> {
        let visible: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM scholars WHERE public_id IN ($1, $2)
             AND publication_status = 'published' AND data_scope = 'real'",
        )
        .bind(from)
        .bind(to)
        .fetch_one(&mut *self.tx)
        .await
        .map_err(db_error)?;
        if visible != if from == to { 1 } else { 2 } {
            return Err(AppError::NotFound("学者不存在或未公开".into()));
        }
        if from == to {
            return Ok(vec![from]);
        }
        let mut search = crate::collaboration::DirectSearch::new(from, to);
        for _ in 0..max_hops {
            let frontier = search.frontier();
            if frontier.is_empty() {
                break;
            }
            let edges = self
                .edges(
                    frontier,
                    None,
                    "SELECT DISTINCT source_id, target_id FROM local_edges",
                )
                .await?;
            if let Some(path) = search.advance(edges) {
                return Ok(path);
            }
        }
        Ok(Vec::new())
    }

    pub async fn evidence(&mut self, path: &[Uuid]) -> Result<Vec<Value>, AppError> {
        if path.len() < 2 {
            return Ok(Vec::new());
        }
        let rows: Vec<(Value,)> = self.edges(&path[..path.len()-1], Some(&path[1..]),
            "SELECT jsonb_build_object('source_id', source_id, 'target_id', target_id,
                 'weight', count(*), 'evidence', jsonb_agg(jsonb_build_object(
                     'achievement_id', achievement_id, 'title', title, 'statistical_year', statistical_year)
                     ORDER BY statistical_year DESC NULLS LAST, achievement_id))
             FROM (SELECT DISTINCT * FROM local_edges) papers
             GROUP BY source_id, target_id ORDER BY array_position($1, source_id)"
        ).await?;
        Ok(rows.into_iter().map(|(value,)| value).collect())
    }
}

#[derive(sqlx::FromRow)]
struct AuthorPapers {
    id: i64,
    public_id: Uuid,
    name: String,
    papers: Vec<i64>,
    org_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct BridgeRow {
    members: Vec<i64>,
    authors: Vec<i64>,
    team_id: Option<Uuid>,
    weight: i64,
}

pub(crate) static CLUSTER_SEMAPHORE: Semaphore = Semaphore::const_new(2);

pub(crate) async fn cluster_permit() -> SemaphorePermit<'static> {
    CLUSTER_SEMAPHORE.acquire().await.expect("聚类信号量常驻")
}

/// 直接从切片已加载的 `(scholars, papers)` 内存图精确计算概览种子，
/// 数学语义与 `overview_seeds_*.sql` 严格等价，避免 `share-projector` 重复扫描全库 6–11s。
pub(crate) fn compute_overview_seeds(scholars: &[Scholar], papers: &[Paper]) -> OverviewSeeds {
    let n = scholars.len();
    let mut paper_count = vec![0i64; n];
    let mut activity = vec![0i64; n];
    for paper in papers {
        let shared = paper.authors.len() > 1;
        for &u in &paper.authors {
            let idx = u as usize;
            paper_count[idx] += 1;
            if shared {
                activity[idx] += 1;
            }
        }
    }
    let mut active: Vec<u32> = (0..n as u32)
        .filter(|&u| activity[u as usize] > 0)
        .collect();
    active.sort_unstable_by(|&a, &b| {
        activity[b as usize]
            .cmp(&activity[a as usize])
            .then_with(|| scholars[a as usize].public_id.cmp(&scholars[b as usize].public_id))
    });
    active.truncate(OVERVIEW_SEED_CANDIDATES);

    let mut seed_pos = vec![u8::MAX; n];
    for (pos, &u) in active.iter().enumerate() {
        seed_pos[u as usize] = pos as u8;
    }
    let mut partner_weights: Vec<HashMap<u32, i64>> = vec![HashMap::new(); active.len()];
    for paper in papers {
        if paper.authors.len() <= 1 {
            continue;
        }
        for &u in &paper.authors {
            let pos = seed_pos[u as usize];
            if pos != u8::MAX {
                let map = &mut partner_weights[pos as usize];
                for &v in &paper.authors {
                    if v != u {
                        *map.entry(v).or_default() += 1;
                    }
                }
            }
        }
    }

    let mut candidates = Vec::with_capacity(active.len());
    let mut paper_counts = HashMap::new();
    for (pos, &seed_u) in active.iter().enumerate() {
        let mut partners: Vec<(u32, i64)> = partner_weights[pos].iter().map(|(&v, &w)| (v, w)).collect();
        if partners.is_empty() {
            continue;
        }
        partners.sort_unstable_by(|&(va, wa), &(vb, wb)| {
            wb.cmp(&wa)
                .then_with(|| scholars[va as usize].public_id.cmp(&scholars[vb as usize].public_id))
        });
        partners.truncate(OVERVIEW_PARTNERS_PER_SEED);
        let seed_uuid = scholars[seed_u as usize].public_id;
        paper_counts.insert(seed_uuid, paper_count[seed_u as usize]);
        let mut partner_uuids = Vec::with_capacity(partners.len());
        for (v, _) in partners {
            let pid = scholars[v as usize].public_id;
            partner_uuids.push(pid);
            paper_counts.insert(pid, paper_count[v as usize]);
        }
        candidates.push((seed_uuid, partner_uuids));
    }
    OverviewSeeds {
        eligible_scholar_count: n as i64,
        candidates,
        paper_counts,
    }
}

impl LocalGraph {
    pub async fn cluster_teams(
        self,
        granularity: TeamGranularity,
        permit: SemaphorePermit<'static>,
    ) -> Result<Clusters, AppError> {
        let (slice, permit) = self.load_team_slice(permit).await?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            cluster(&slice, granularity)
        })
        .await
        .map_err(|e| AppError::Internal(e.to_string()))
    }

    pub async fn load_team_slice(
        mut self,
        permit: SemaphorePermit<'static>,
    ) -> Result<(TeamSlice, SemaphorePermit<'static>), AppError> {
        sqlx::query(if self.organizations.is_none() {
            "SET LOCAL work_mem = '64MB'"
        } else {
            "SET LOCAL work_mem = '32MB'"
        })
        .execute(&mut *self.tx)
        .await
        .map_err(db_error)?;
        let rows: Vec<AuthorPapers> = sqlx::query_as(include_str!("team_slice.sql"))
            .bind(self.years.0)
            .bind(self.years.1)
            .bind(&self.topics)
            .bind(&self.organizations)
            .fetch_all(&mut *self.tx)
            .await
            .map_err(db_error)?;
        let ids: Vec<_> = rows
            .iter()
            .flat_map(|r| r.papers.iter().copied())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let papers: Vec<(i64, Uuid, Option<i64>)> = sqlx::query_as(include_str!("team_topics.sql"))
            .bind(&ids)
            .fetch_all(&mut *self.tx)
            .await
            .map_err(db_error)?;
        let topics: Vec<(i64, Uuid, String)> = sqlx::query_as(
            "SELECT id, public_id, name FROM topics
             WHERE parent_id IS NULL AND active AND system_version='topic-v1'",
        )
        .fetch_all(&mut *self.tx)
        .await
        .map_err(db_error)?;
        let orgs: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT public_id, canonical_name FROM organizations WHERE status='active' AND public_id=ANY($1)"
        ).bind(rows.iter().filter_map(|r| r.org_id).collect::<HashSet<_>>().into_iter().collect::<Vec<_>>())
        .fetch_all(&mut *self.tx).await.map_err(db_error)?;
        self.finish().await?;
        tokio::task::spawn_blocking(move || {
            // 即使请求取消，正在运行的阻塞任务仍占用许可。
            let topics: HashMap<_, _> = topics
                .into_iter()
                .map(|(key, id, name)| (key, Label { id, name }))
                .collect();
            let orgs: HashMap<_, _> = orgs.into_iter().collect();
            let mut authors = HashMap::<i64, Vec<u32>>::with_capacity(papers.len());
            let mut scholars = Vec::with_capacity(rows.len());
            for row in rows {
                let index = scholars.len() as u32;
                for paper in row.papers {
                    let list = authors.entry(paper).or_default();
                    if list.last() != Some(&index) {
                        list.push(index);
                    }
                }
                let affiliation = row.org_id.and_then(|id| orgs.get(&id).cloned());
                scholars.push(Scholar {
                    scholar_id: row.id,
                    public_id: row.public_id,
                    name: row.name,
                    primary_org: row
                        .org_id
                        .zip(affiliation.clone())
                        .map(|(id, name)| Label { id, name }),
                    affiliation,
                });
            }
            let papers: Vec<Paper> = papers
                .into_iter()
                .map(|(id, public_id, topic)| Paper {
                    id,
                    public_id,
                    authors: authors.remove(&id).unwrap(),
                    topic: topic.and_then(|key| topics.get(&key).cloned()),
                })
                .collect();
            drop(authors);
            (TeamSlice::new(scholars, papers), permit)
        })
        .await
        .map_err(|e| AppError::Internal(e.to_string()))
    }

    pub async fn matching_teams(&mut self, key: &str, q: &str) -> Result<HashSet<Uuid>, AppError> {
        let escaped = q
            .to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        sqlx::query_scalar(
            "SELECT DISTINCT m.team_id FROM coauthor_team_members m
             JOIN scholars s ON s.id=m.scholar_id
             WHERE m.atlas_key=$1
               AND s.publication_status='published' AND s.data_scope='real'
               AND lower(s.name) LIKE $2 ESCAPE '\\'
             UNION
             SELECT t.team_id FROM coauthor_teams t
             WHERE t.atlas_key=$1
               AND (lower(t.title) LIKE $2 ESCAPE '\\'
                    OR lower(COALESCE(t.primary_topic_name,'')) LIKE $2 ESCAPE '\\'
                    OR lower(COALESCE(t.primary_org_name,'')) LIKE $2 ESCAPE '\\')",
        )
        .bind(key)
        .bind(&pattern)
        .fetch_all(&mut *self.tx)
        .await
        .map(|v| v.into_iter().collect())
        .map_err(db_error)
    }

    pub async fn team_cards(
        &mut self,
        key: &str,
        ids: &[Uuid],
        limit: i64,
    ) -> Result<Vec<TeamSummary>, AppError> {
        if ids.is_empty() || limit <= 0 {
            return Ok(Vec::new());
        }
        let rows: Vec<(Json<TeamSummary>,)> = sqlx::query_as(
            "SELECT card FROM coauthor_teams
             WHERE atlas_key=$1 AND team_id=ANY($2)
             ORDER BY rank_pos LIMIT $3",
        )
        .bind(key)
        .bind(ids)
        .bind(limit)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(db_error)?;
        Ok(rows.into_iter().map(|(Json(card),)| card).collect())
    }

    pub async fn team_titles(
        &mut self,
        key: &str,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, String>, AppError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT team_id, title FROM coauthor_teams
             WHERE atlas_key=$1 AND team_id=ANY($2)",
        )
        .bind(key)
        .bind(ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(db_error)?;
        Ok(rows.into_iter().collect())
    }

    pub async fn team_members(
        &mut self,
        key: &str,
        team: Uuid,
        limit: u16,
    ) -> Result<Vec<Member>, AppError> {
        sqlx::query_as(
            "SELECT m.scholar_id,s.public_id,s.name,m.internal_degree,m.paper_count,m.is_leader
            FROM coauthor_team_members m JOIN scholars s ON s.id=m.scholar_id
            WHERE m.atlas_key=$1 AND m.team_id=$2
              AND s.publication_status='published' AND s.data_scope='real'
            ORDER BY m.is_leader DESC,m.internal_degree DESC,m.paper_count DESC,s.public_id LIMIT $3",
        )
            .bind(key).bind(team).bind(i64::from(limit)).fetch_all(&mut *self.tx).await.map_err(db_error)
    }

    pub async fn team_author_ids(&mut self, key: &str, team: Uuid) -> Result<Vec<i64>, AppError> {
        sqlx::query_scalar(
            "SELECT scholar_id FROM coauthor_team_members WHERE atlas_key=$1 AND team_id=$2",
        )
        .bind(key)
        .bind(team)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(db_error)
    }

    pub async fn bridges(
        &mut self,
        ids: &[i64],
        team: Uuid,
        key: Option<&str>,
        owners: Option<&HashMap<i64, Uuid>>,
    ) -> Result<HashMap<i64, Vec<(Uuid, usize)>>, AppError> {
        let rows = sqlx::query_as::<_, BridgeRow>(include_str!("team_bridges.sql"))
            .bind(ids)
            .bind(self.years.0)
            .bind(self.years.1)
            .bind(&self.topics)
            .bind(key)
            .bind(team)
            .fetch_all(&mut *self.tx)
            .await
            .map_err(db_error)?;
        let mut weights = HashMap::<_, usize>::new();
        for row in rows {
            if let Some(partner) = row.team_id {
                weights.insert((row.members[0], partner), row.weight as usize);
            } else if let Some(owners) = owners {
                let partners: HashSet<_> = row
                    .authors
                    .iter()
                    .filter_map(|id| owners.get(id).copied())
                    .filter(|&id| id != team)
                    .collect();
                for author in row.members {
                    for &partner in &partners {
                        *weights.entry((author, partner)).or_default() += 1;
                    }
                }
            }
        }
        let mut partners = HashMap::<_, Vec<_>>::new();
        for ((author, partner), weight) in weights {
            partners.entry(author).or_default().push((partner, weight));
        }
        for list in partners.values_mut() {
            list.sort_unstable_by_key(|&(id, count)| (std::cmp::Reverse(count), id));
            list.truncate(5);
        }
        Ok(partners)
    }

    pub async fn team_evidence(
        &mut self,
        papers: &[i64],
        a: &[i64],
        b: &[i64],
    ) -> Result<Vec<Value>, AppError> {
        sqlx::query_scalar::<_, Json<Value>>(include_str!("team_edge_evidence.sql"))
            .bind(papers)
            .bind(a)
            .bind(b)
            .bind(self.years.0)
            .bind(self.years.1)
            .bind(&self.topics)
            .bind(&self.organizations)
            .fetch_all(&mut *self.tx)
            .await
            .map(|rows| rows.into_iter().map(|r| r.0).collect())
            .map_err(db_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn paper(id: i64, first: u128, last: u128) -> LargePaper {
        LargePaper {
            id,
            is_real: true,
            authors: (first..=last)
                .map(|v| ScholarId(Uuid::from_u128(v)))
                .collect(),
        }
    }

    #[test]
    fn oversized_clique_is_rejected_before_allocating_edges() {
        let mut edges = Vec::new();
        let result = expand_large_papers(&mut edges, vec![paper(1, 1, 633)], vec![1]);
        assert!(matches!(
            result,
            Err(AppError::Unprocessable {
                code: "RANGE_TOO_LARGE",
                ..
            })
        ));
        assert_eq!(edges.capacity(), 0);
    }

    #[test]
    fn overlapping_papers_share_edges_and_keep_evidence_order() {
        let mut edges = vec![GraphEdge {
            source_id: ScholarId(Uuid::from_u128(2)),
            target_id: ScholarId(Uuid::from_u128(1)),
            paper_ids: vec![2],
            real_count: 0,
            simulated_count: 1,
        }];
        expand_large_papers(
            &mut edges,
            vec![paper(1, 1, 51), paper(3, 1, 51)],
            vec![3, 2, 1],
        )
        .unwrap();
        assert_eq!(edges.len(), 1275);
        assert_eq!(edges[0].paper_ids, [3, 2, 1]);
        assert_eq!((edges[0].real_count, edges[0].simulated_count), (2, 1));
    }

    #[test]
    fn cumulative_limit_counts_distinct_pairs_only() {
        let mut edges = Vec::new();
        let result = expand_large_papers(
            &mut edges,
            vec![paper(1, 1, 450), paper(2, 1, 450), paper(3, 451, 900)],
            vec![1, 2, 3],
        );
        assert!(matches!(
            result,
            Err(AppError::Unprocessable {
                code: "RANGE_TOO_LARGE",
                ..
            })
        ));
        assert_eq!(edges.len(), MAX_GRAPH_EDGES);
        assert_eq!(edges[0].paper_ids, [1, 2]);
    }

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
