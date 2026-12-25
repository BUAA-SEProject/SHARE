use std::{
    collections::{HashMap, HashSet, VecDeque},
    mem::size_of,
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::header,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, TimeDelta, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use share_core::{AppError, AppState};
use share_domain::ScholarId;
use uuid::Uuid;

use crate::{
    collaboration::{CollaborationGraph, cap_overview_edges, overview_selection},
    collaboration_store::{
        EdgeKey, GraphData, GraphEdge, GraphFilters, LocalGraph, edge_key, invalid, load_graph,
        public_evidence, recheck_graph,
    },
};

const MAX_DISPLAY_NODES: usize = 200;
const MAX_DISPLAY_EDGES: usize = 800;
const SNAPSHOT_LIFETIME: TimeDelta = TimeDelta::minutes(10);
const OVERVIEW_CACHE_TTL: TimeDelta = TimeDelta::minutes(3);
const OVERVIEW_CAPACITY: usize = 64;
/// Memory for issued snapshots. Beyond it the oldest ones expire early.
const SNAPSHOT_CAPACITY: usize = 256 * 1024 * 1024;
const MAX_BROWSER_INTEGER: u128 = (1 << 53) - 1;
const CURSOR_CONTEXT: &[u8] = b"share:stats:edge-evidence:v1:";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/collaboration/overview", get(collaboration_overview))
        .route("/collaboration/scholars/{scholar_id}", get(scholar_network))
        .route("/collaboration/path-direct", post(direct_path))
        .route("/collaboration/graph", post(collaboration_graph))
        .route("/collaboration/shortest-path", post(shortest_path))
        .route("/collaboration/path", post(shortest_path))
        .route(
            "/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence",
            get(edge_evidence),
        )
        .layer(Extension(Snapshots::default()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NeighborhoodQuery {
    year_from: Option<i16>,
    year_to: Option<i16>,
    topic_id: Option<Uuid>,
    org_id: Option<Uuid>,
    limit: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DirectPathRequest {
    from_scholar_id: Uuid,
    to_scholar_id: Uuid,
    year_from: Option<i16>,
    year_to: Option<i16>,
    topic_id: Option<Uuid>,
    org_id: Option<Uuid>,
    max_hops: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OverviewQuery {
    org_id: Option<Uuid>,
    topic_id: Option<Uuid>,
    year_from: Option<i16>,
    year_to: Option<i16>,
}

#[derive(PartialEq, Eq)]
struct OverviewKey {
    query: OverviewQuery,
    visibility_version: i64,
}

struct CachedOverview {
    snapshot_id: i64,
    cached_at: DateTime<Utc>,
    body: Bytes,
}

type OverviewSlot = Arc<tokio::sync::Mutex<Option<CachedOverview>>>;

impl OverviewQuery {
    fn filters(&self) -> GraphFilters {
        GraphFilters {
            year_from: self.year_from,
            year_to: self.year_to,
            topic_ids: self.topic_id.into_iter().collect(),
            organization_ids: self.org_id.into_iter().collect(),
            data_scope: share_domain::DataScope::Real,
            data_version: None,
        }
    }
}

async fn collaboration_overview(
    State(state): State<AppState>,
    Extension(snapshots): Extension<Snapshots>,
    query: Result<Query<OverviewQuery>, QueryRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Query(q) = query.map_err(|_| invalid("合作概览查询参数无效"))?;
    let graph =
        LocalGraph::open(&state.pool, (q.year_from, q.year_to), q.topic_id, q.org_id).await?;
    let (mut graph, visibility) = graph.visibility(&state.pool, None).await?;
    let slot = snapshots.overview_slot(OverviewKey {
        query: q,
        visibility_version: visibility.version,
    })?;
    // 同一可见性版本和筛选条件在短期缓存内只计算一次，其他查询无需等待；可见性收紧已在上方立即拦截。
    let mut cached = slot.lock().await;
    let headers = [(header::CONTENT_TYPE, "application/json")];
    if let Some(entry) = cached.as_ref()
        && entry.cached_at + OVERVIEW_CACHE_TTL > Utc::now()
        && snapshots.is_live(entry.snapshot_id)?
    {
        let body = entry.body.clone();
        drop(cached);
        graph.finish().await?;
        return Ok((headers, body));
    }
    let seeds = graph.overview_seeds().await?;
    let (mut ids, required) = overview_selection(&seeds.candidates);
    let mut edges = graph.induced_edges(&ids).await?;
    let degree = cap_overview_edges(&mut edges, &required);
    ids.retain(|id| degree.contains_key(id));
    let people = graph.people(&ids).await?;
    graph.finish().await?;

    let nodes: Vec<_> = people
        .iter()
        .map(|p| {
            json!({
                "id":p.scholar_id, "name":p.name, "affiliation":p.affiliation,
                "degree":degree[&p.scholar_id], "paper_count":seeds.paper_counts[&p.scholar_id]
            })
        })
        .collect();
    let snapshot = snapshots.insert(
        SnapshotKind::EvidenceOnly,
        q.filters(),
        visibility.graph(&people, edges),
    )?;
    let mut response = evidence_network(&snapshot, nodes);
    response["selection"] = json!("representative_clusters");
    response["filters"] = json!(q);
    response["eligible_scholar_count"] = json!(seeds.eligible_scholar_count);
    response["displayed_nodes"] = json!(people.len());
    response["displayed_edges"] = json!(snapshot.graph.network.edges.len());
    let body = Bytes::from(serde_json::to_vec(&response).map_err(|_| snapshot_error())?);
    *cached = Some(CachedOverview {
        snapshot_id: snapshot.version,
        cached_at: Utc::now(),
        body: body.clone(),
    });
    Ok((headers, body))
}

fn evidence_network(snapshot: &Snapshot, nodes: Vec<Value>) -> Value {
    let graph = &snapshot.graph;
    let edges: Vec<_> = graph
        .network
        .edges
        .iter()
        .map(|e| {
            json!({
                "source_id":e.source_id, "target_id":e.target_id, "weight":e.paper_ids.len()
            })
        })
        .collect();
    json!({
        "nodes":nodes, "edges":edges, "data_scope":"real",
        "real_count":graph.real_count, "simulated_count":graph.simulated_count,
        "data_version":snapshot.version, "snapshot_id":snapshot.version.to_string(),
        "expires_at":snapshot.expires_at, "generated_at":snapshot.generated_at, "cutoff_at":graph.cutoff_at
    })
}

async fn scholar_network(
    State(state): State<AppState>,
    Extension(snapshots): Extension<Snapshots>,
    path: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<NeighborhoodQuery>, QueryRejection>,
) -> Result<Json<Value>, AppError> {
    let Path(center) = path.map_err(|_| invalid("学者编号无效"))?;
    let Query(q) = query.map_err(|_| invalid("合作者查询参数无效"))?;
    let limit = q.limit.unwrap_or(30);
    if !(1..=100).contains(&limit) {
        return Err(invalid("limit 应在 1 到 100 之间"));
    }
    let mut graph =
        LocalGraph::open(&state.pool, (q.year_from, q.year_to), q.topic_id, q.org_id).await?;
    let partners = graph.partners(center, limit).await?;
    let mut ids = vec![center];
    ids.extend(partners.iter().map(|p| p.scholar_id));
    let people = graph.people(&ids).await?;
    let collaborators: Vec<_> = partners
        .iter()
        .zip(&people[1..])
        .map(|(p, person)| {
            json!({
                "scholar_id":p.scholar_id, "name":person.name, "affiliation":person.affiliation,
                "collaboration_count":p.collaboration_count, "latest_year":p.latest_year,
                "sample_achievement_ids":p.sample_achievement_ids
            })
        })
        .collect();
    let nodes: Vec<_> = people
        .iter()
        .map(|p| json!({"id":p.scholar_id, "name":p.name}))
        .collect();
    let mut edges = graph.induced_edges(&ids).await?;
    if q.org_id.is_some() {
        // 中心边沿用合作者排名时按署名机构筛出的论文。其余边只受入选名单限制。
        for partner in partners {
            let key = edge_key(ScholarId(center), ScholarId(partner.scholar_id));
            if let Ok(index) = edges.binary_search_by_key(&key, GraphEdge::key) {
                edges[index].paper_ids = partner.paper_ids;
                edges[index].real_count = partner.collaboration_count;
            }
        }
    }
    let (graph, visibility) = graph.visibility(&state.pool, Some(&ids)).await?;
    let version = graph.finish().await?;
    let filters = OverviewQuery {
        org_id: q.org_id,
        topic_id: q.topic_id,
        year_from: q.year_from,
        year_to: q.year_to,
    }
    .filters();
    let snapshot = snapshots.insert(
        SnapshotKind::EvidenceOnly,
        filters,
        visibility.graph(&people, edges),
    )?;
    let mut response = evidence_network(&snapshot, nodes);
    response["center_scholar"] = json!(people[0]);
    response["collaborators"] = json!(collaborators);
    response["stats_version"] = json!(version);
    Ok(Json(response))
}

async fn direct_path(
    State(state): State<AppState>,
    input: Result<Json<DirectPathRequest>, JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(q) = input.map_err(|_| invalid("合作路径查询参数无效"))?;
    let max_hops = q.max_hops.unwrap_or(4);
    if !(1..=6).contains(&max_hops) {
        return Err(invalid("max_hops 应在 1 到 6 之间"));
    }
    let mut graph =
        LocalGraph::open(&state.pool, (q.year_from, q.year_to), q.topic_id, q.org_id).await?;
    let path = graph
        .path(q.from_scholar_id, q.to_scholar_id, max_hops)
        .await?;
    let nodes = graph.people(&path).await?;
    let edges = graph.evidence(&path).await?;
    let version = graph.finish().await?;
    Ok(Json(json!({
        "found":!path.is_empty(), "hops":path.len().checked_sub(1),
        "path_nodes":nodes, "path_edges":edges, "stats_version":version,
        "reason":path.is_empty().then_some("no_path_within_max_hops")
    })))
}

/// Equal answers to the same query share one network, so repeating a query does
/// not store the graph again.
#[derive(Clone)]
struct Snapshots(Arc<Mutex<SnapshotStore>>);

struct SnapshotStore {
    by_version: HashMap<i64, Arc<Snapshot>>,
    overviews: VecDeque<(OverviewKey, OverviewSlot)>,
    /// Oldest first, which is also the order in which they expire.
    issued: VecDeque<Arc<Snapshot>>,
    /// The number of snapshots using each network, by its address.
    users: HashMap<usize, usize>,
    bytes: usize,
    capacity: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SnapshotKind {
    FullGraph,
    EvidenceOnly,
}

struct Snapshot {
    kind: SnapshotKind,
    version: i64,
    filters: GraphFilters,
    graph: GraphData,
    generated_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

impl Snapshot {
    fn network_address(&self) -> usize {
        Arc::as_ptr(&self.graph.network) as usize
    }

    /// Memory this snapshot takes besides its network.
    fn own_bytes(&self) -> usize {
        size_of::<Self>()
            + (self.filters.topic_ids.len() + self.filters.organization_ids.len())
                * size_of::<Uuid>()
    }
}

impl SnapshotStore {
    fn push(&mut self, snapshot: Arc<Snapshot>) {
        self.bytes += snapshot.own_bytes();
        let users = self.users.entry(snapshot.network_address()).or_default();
        *users += 1;
        if *users == 1 {
            self.bytes += snapshot.graph.network.bytes();
        }
        self.by_version.insert(snapshot.version, snapshot.clone());
        self.issued.push_back(snapshot);
        while self.bytes > self.capacity && self.issued.len() > 1 {
            self.pop();
        }
    }

    fn pop(&mut self) {
        let Some(snapshot) = self.issued.pop_front() else {
            return;
        };
        self.by_version.remove(&snapshot.version);
        self.bytes -= snapshot.own_bytes();
        let address = snapshot.network_address();
        if let Some(users) = self.users.get_mut(&address) {
            *users -= 1;
            if *users == 0 {
                self.users.remove(&address);
                self.bytes -= snapshot.graph.network.bytes();
            }
        }
    }

    fn expire(&mut self, now: DateTime<Utc>) {
        while self
            .issued
            .front()
            .is_some_and(|snapshot| snapshot.expires_at <= now)
        {
            self.pop();
        }
    }
}

impl Default for Snapshots {
    fn default() -> Self {
        Self::with_capacity(SNAPSHOT_CAPACITY)
    }
}

impl Snapshots {
    fn with_capacity(capacity: usize) -> Self {
        Self(Arc::new(Mutex::new(SnapshotStore {
            by_version: HashMap::new(),
            overviews: VecDeque::new(),
            issued: VecDeque::new(),
            users: HashMap::new(),
            bytes: 0,
            capacity,
        })))
    }

    fn store(&self) -> Result<MutexGuard<'_, SnapshotStore>, AppError> {
        self.0.lock().map_err(|_| snapshot_error())
    }

    fn overview_slot(&self, key: OverviewKey) -> Result<OverviewSlot, AppError> {
        let mut store = self.store()?;
        if let Some((_, slot)) = store.overviews.iter().find(|(k, _)| *k == key) {
            return Ok(slot.clone());
        }
        if store.overviews.len() == OVERVIEW_CAPACITY {
            store.overviews.pop_front();
        }
        let slot = OverviewSlot::default();
        store.overviews.push_back((key, slot.clone()));
        Ok(slot)
    }

    fn is_live(&self, version: i64) -> Result<bool, AppError> {
        let mut store = self.store()?;
        let now = Utc::now();
        store.expire(now);
        Ok(store
            .by_version
            .get(&version)
            .is_some_and(|s| s.expires_at > now + TimeDelta::minutes(2)))
    }

    fn insert(
        &self,
        kind: SnapshotKind,
        filters: GraphFilters,
        mut graph: GraphData,
    ) -> Result<Arc<Snapshot>, AppError> {
        let previous = self
            .store()?
            .issued
            .iter()
            .rev()
            .find(|snapshot| snapshot.kind == kind && snapshot.filters == filters)
            .map(|snapshot| snapshot.graph.network.clone());
        // Large networks take a while to compare, so this happens outside the lock.
        if let Some(previous) = previous.filter(|previous| *previous == graph.network) {
            graph.network = previous;
        }

        let mut store = self.store()?;
        let now = Utc::now();
        store.expire(now);
        let version = loop {
            let version = (Uuid::new_v4().as_u128() & MAX_BROWSER_INTEGER) as i64;
            if version != 0 && !store.by_version.contains_key(&version) {
                break version;
            }
        };
        let snapshot = Arc::new(Snapshot {
            kind,
            version,
            filters,
            graph,
            generated_at: now,
            expires_at: now + SNAPSHOT_LIFETIME,
        });
        store.push(snapshot.clone());
        Ok(snapshot)
    }

    fn full_graph(&self, token: &str, filters: &GraphFilters) -> Result<Arc<Snapshot>, AppError> {
        let snapshot = self.get(token)?;
        if snapshot.kind != SnapshotKind::FullGraph || snapshot.filters != *filters {
            return Err(query_changed());
        }
        Ok(snapshot)
    }

    fn get(&self, token: &str) -> Result<Arc<Snapshot>, AppError> {
        let version = token
            .parse::<i64>()
            .ok()
            .filter(|version| *version > 0 && token == version.to_string())
            .ok_or_else(|| invalid("invalid data_version"))?;
        let mut store = self.store()?;
        store.expire(Utc::now());
        store
            .by_version
            .get(&version)
            .cloned()
            .ok_or_else(|| AppError::Gone {
                code: "CURSOR_EXPIRED",
                message: "collaboration snapshot has expired".into(),
            })
    }
}

fn snapshot_error() -> AppError {
    AppError::Internal("collaboration snapshot store unavailable".into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathRequest {
    source_scholar_id: ScholarId,
    target_scholar_id: ScholarId,
    graph_query: GraphFilters,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphRequest {
    graph_query: GraphFilters,
}

async fn collaboration_graph(
    State(state): State<AppState>,
    Extension(snapshots): Extension<Snapshots>,
    input: Result<Json<GraphRequest>, JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(GraphRequest { mut graph_query }) =
        input.map_err(|_| invalid("invalid collaboration graph request"))?;
    graph_query.normalize()?;
    if let Some(token) = graph_query.data_version.take() {
        let snapshot = snapshots.full_graph(&token, &graph_query)?;
        let graph = recheck_graph(&state.pool, &snapshot.graph).await?;
        return Ok(Json(display_graph(&snapshot, &graph, &[])));
    }

    let graph = load_graph(&state.pool, &graph_query).await?;
    let snapshot = snapshots.insert(SnapshotKind::FullGraph, graph_query, graph)?;
    Ok(Json(display_graph(&snapshot, &snapshot.graph, &[])))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceQuery {
    data_version: String,
    page_size: Option<usize>,
    cursor: Option<String>,
}

async fn shortest_path(
    State(state): State<AppState>,
    Extension(snapshots): Extension<Snapshots>,
    input: Result<Json<PathRequest>, JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(mut input) = input.map_err(|_| invalid("invalid shortest-path request"))?;
    input.graph_query.normalize()?;
    let source = input.source_scholar_id;
    let target = input.target_scholar_id;
    let (snapshot, refreshed, path) = if let Some(token) = input.graph_query.data_version.take() {
        let snapshot = snapshots.full_graph(&token, &input.graph_query)?;
        let graph = recheck_graph(&state.pool, &snapshot.graph).await?;
        let path = solve(&graph, source, target)?;
        (snapshot, Some(graph), path)
    } else {
        let graph = load_graph(&state.pool, &input.graph_query).await?;
        let path = solve(&graph, source, target)?;
        (
            snapshots.insert(SnapshotKind::FullGraph, input.graph_query, graph)?,
            None,
            path,
        )
    };
    let graph = refreshed.as_ref().unwrap_or(&snapshot.graph);
    let found = path.is_some();
    let path = path.unwrap_or_default();
    let hops = path.len().checked_sub(1);
    let path_edges: Vec<_> = path.windows(2).map(|pair| {
        let edge = find_edge(graph, edge_key(pair[0], pair[1]))
            .expect("the solver only traverses edges from this graph");
        json!({"source_id": pair[0], "target_id": pair[1], "evidence_total": edge.paper_ids.len()})
    }).collect();
    let graph_omitted = path.len() > MAX_DISPLAY_NODES;
    let display = (!graph_omitted).then(|| display_graph(&snapshot, graph, &path));
    Ok(Json(json!({
        "found": found, "ordered_scholar_ids": path, "edges": path_edges, "hops": hops,
        "graph_omitted": graph_omitted, "display_graph": display,
        "data_version": snapshot.version, "public_visibility_version": graph.visibility_version,
        "data_scope": snapshot.filters.scope(), "real_count": graph.real_count,
        "simulated_count": graph.simulated_count, "snapshot_id": snapshot.version.to_string(),
        "expires_at": snapshot.expires_at, "generated_at": snapshot.generated_at, "cutoff_at": graph.cutoff_at
    })))
}

fn solve(
    graph: &GraphData,
    source: ScholarId,
    target: ScholarId,
) -> Result<Option<Vec<ScholarId>>, AppError> {
    CollaborationGraph::new(
        graph.network.nodes.iter().map(|node| node.id),
        graph.network.edges.iter().map(GraphEdge::key),
    )?
    .shortest_path(source, target)
}

fn find_edge(graph: &GraphData, key: EdgeKey) -> Option<&GraphEdge> {
    let edges = &graph.network.edges;
    let index = edges.binary_search_by_key(&key, GraphEdge::key).ok()?;
    edges.get(index)
}

fn display_graph(snapshot: &Snapshot, graph: &GraphData, path: &[ScholarId]) -> Value {
    let network = &graph.network;
    let mut degree = HashMap::<ScholarId, usize>::new();
    for edge in &network.edges {
        *degree.entry(edge.source_id).or_default() += 1;
        *degree.entry(edge.target_id).or_default() += 1;
    }
    let path_order: HashMap<_, _> = path
        .iter()
        .copied()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let node_degree = |id| degree.get(&id).copied().unwrap_or_default();
    let mut candidates: Vec<_> = network.nodes.iter().collect();
    candidates.sort_unstable_by_key(|node| {
        (
            path_order.get(&node.id).copied().unwrap_or(usize::MAX),
            std::cmp::Reverse(node_degree(node.id)),
            node.id,
        )
    });
    candidates.truncate(MAX_DISPLAY_NODES);
    let selected: HashSet<_> = candidates.iter().map(|node| node.id).collect();
    let nodes: Vec<_> = candidates
        .into_iter()
        .map(|node| json!({"id": node.id, "name": node.name, "degree": node_degree(node.id)}))
        .collect();
    let mut visible: Vec<_> = network
        .edges
        .iter()
        .filter(|edge| selected.contains(&edge.source_id) && selected.contains(&edge.target_id))
        .collect();
    let truncated = network.nodes.len() > MAX_DISPLAY_NODES || visible.len() > MAX_DISPLAY_EDGES;
    if visible.len() > MAX_DISPLAY_EDGES {
        let required: HashSet<_> = path.windows(2).map(|p| edge_key(p[0], p[1])).collect();
        visible.sort_unstable_by_key(|e| {
            (
                !required.contains(&e.key()),
                std::cmp::Reverse(e.paper_ids.len()),
                e.key(),
            )
        });
        visible.truncate(MAX_DISPLAY_EDGES);
    }
    let edges: Vec<_> = visible
        .into_iter()
        .map(|edge| {
            let (source, target) = edge.key();
            json!({"source_id": source, "target_id": target, "weight": edge.paper_ids.len()})
        })
        .collect();
    json!({
        "nodes": nodes, "edges": edges, "total_nodes": network.nodes.len(),
        "total_edges": network.edges.len(), "display_truncated": truncated,
        "data_version": snapshot.version, "filters": snapshot.filters,
        "data_scope": snapshot.filters.scope(), "real_count": graph.real_count,
        "simulated_count": graph.simulated_count, "snapshot_id": snapshot.version.to_string(),
        "expires_at": snapshot.expires_at, "generated_at": snapshot.generated_at,
        "cutoff_at": graph.cutoff_at, "affected_partitions_rebuilt_at": null
    })
}

async fn edge_evidence(
    State(state): State<AppState>,
    Extension(snapshots): Extension<Snapshots>,
    path: Result<Path<(ScholarId, ScholarId)>, PathRejection>,
    query: Result<Query<EvidenceQuery>, QueryRejection>,
) -> Result<Json<Value>, AppError> {
    let Path((a, b)) = path.map_err(|_| invalid("invalid scholar ID"))?;
    let Query(query) = query.map_err(|_| invalid("invalid evidence query"))?;
    let page_size = query.page_size.unwrap_or(20);
    if !(1..=50).contains(&page_size) {
        return Err(invalid("page_size must be between 1 and 50"));
    }
    let key = edge_key(a, b);
    let signing_key = state.config.app_secret.as_bytes();
    let cursor = query
        .cursor
        .as_deref()
        .map(|token| Cursor::decode(token, signing_key))
        .transpose()?;
    let snapshot = snapshots.get(&query.data_version)?;
    let offset = if let Some(cursor) = cursor {
        if (cursor.version, cursor.edge, cursor.page_size) != (snapshot.version, key, page_size) {
            return Err(query_changed());
        }
        cursor.offset
    } else {
        0
    };
    let edge =
        find_edge(&snapshot.graph, key).ok_or_else(|| invalid("edge is outside the snapshot"))?;
    let total = edge.paper_ids.len();
    let end = offset.saturating_add(page_size).min(total);
    let candidate_ids = edge.paper_ids.get(offset..end).ok_or_else(invalid_cursor)?;
    let items = public_evidence(&state.pool, key, candidate_ids).await?;
    let removed = candidate_ids.len() - items.len();
    let next_cursor = (end < total)
        .then(|| {
            Cursor {
                version: snapshot.version,
                edge: key,
                page_size,
                offset: end,
            }
            .encode(signing_key)
        })
        .transpose()?;
    Ok(Json(json!({
        "items": items, "next_cursor": next_cursor, "page_size": page_size, "total": total,
        "data_scope": snapshot.filters.scope(), "real_count": edge.real_count,
        "simulated_count": edge.simulated_count, "data_version": snapshot.version,
        "generated_at": snapshot.generated_at, "cutoff_at": snapshot.graph.cutoff_at,
        "visibility_adjusted": removed > 0, "removed_in_page": removed
    })))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    version: i64,
    edge: EdgeKey,
    page_size: usize,
    offset: usize,
}

impl Cursor {
    fn encode(&self, key: &[u8]) -> Result<String, AppError> {
        let bytes = serde_json::to_vec(self).map_err(|_| snapshot_error())?;
        let signature = cursor_mac(key, &bytes)?.finalize().into_bytes();
        Ok(format!("{}.{}", hex::encode(bytes), hex::encode(signature)))
    }

    fn decode(token: &str, key: &[u8]) -> Result<Self, AppError> {
        if token.len() > 512 {
            return Err(invalid_cursor());
        }
        let (payload, signature) = token.split_once('.').ok_or_else(invalid_cursor)?;
        let bytes = hex::decode(payload).map_err(|_| invalid_cursor())?;
        let signature = hex::decode(signature).map_err(|_| invalid_cursor())?;
        cursor_mac(key, &bytes)?
            .verify_slice(&signature)
            .map_err(|_| invalid_cursor())?;
        serde_json::from_slice(&bytes).map_err(|_| invalid_cursor())
    }
}

fn cursor_mac(key: &[u8], payload: &[u8]) -> Result<Hmac<Sha256>, AppError> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|_| snapshot_error())?;
    mac.update(CURSOR_CONTEXT);
    mac.update(payload);
    Ok(mac)
}

fn invalid_cursor() -> AppError {
    AppError::BadRequest {
        code: "INVALID_CURSOR",
        message: "invalid evidence cursor".into(),
    }
}

fn query_changed() -> AppError {
    AppError::Conflict {
        code: "QUERY_CHANGED",
        message: "request parameters have changed since this snapshot was issued".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collaboration_store::{GraphNode, Network};

    fn filters(year: i16) -> GraphFilters {
        serde_json::from_value(json!({"year_from": year})).unwrap()
    }

    fn graph(name: &str) -> GraphData {
        let id = serde_json::from_value(json!(Uuid::nil())).unwrap();
        let nodes = vec![GraphNode {
            id,
            name: name.to_owned(),
        }];
        GraphData {
            network: Arc::new(Network {
                nodes,
                edges: Vec::new(),
            }),
            real_count: 1,
            simulated_count: 0,
            visibility_version: 0,
            cutoff_at: Utc::now(),
        }
    }

    #[test]
    fn display_cap_keeps_heaviest_edges_and_required_path() {
        let mut graph = graph("甲");
        let network = Arc::make_mut(&mut graph.network);
        network.nodes = (1..=42)
            .map(|id| GraphNode {
                id: ScholarId(Uuid::from_u128(id)),
                name: id.to_string(),
            })
            .collect();
        for i in 0..42 {
            for j in i + 1..42 {
                network.edges.push(GraphEdge {
                    source_id: network.nodes[i].id,
                    target_id: network.nodes[j].id,
                    paper_ids: vec![1; if j == 41 && i == 40 { 5 } else { 1 }],
                    real_count: 1,
                    simulated_count: 0,
                });
            }
        }
        let snapshot = Snapshots::default()
            .insert(SnapshotKind::FullGraph, filters(2020), graph)
            .unwrap();
        let display = display_graph(&snapshot, &snapshot.graph, &[]);
        assert_eq!(display["total_edges"], 861);
        assert_eq!(display["display_truncated"], true);
        assert_eq!(display["edges"].as_array().unwrap().len(), 800);
        assert_eq!(display["edges"][0]["weight"], 5);
        let path = [
            ScholarId(Uuid::from_u128(40)),
            ScholarId(Uuid::from_u128(41)),
        ];
        let display = display_graph(&snapshot, &snapshot.graph, &path);
        assert_eq!(display["edges"][0]["source_id"], json!(path[0]));
        assert_eq!(display["edges"][0]["target_id"], json!(path[1]));
    }

    #[test]
    fn local_requests_reject_unknown_filters() {
        let mut payload = json!({"from_scholar_id":Uuid::new_v4(), "to_scholar_id":Uuid::new_v4()});
        assert!(serde_json::from_value::<DirectPathRequest>(payload.clone()).is_ok());
        payload["graph_query"] = json!({});
        assert!(serde_json::from_value::<DirectPathRequest>(payload).is_err());
        assert!(serde_json::from_value::<NeighborhoodQuery>(json!({"topic_ids":[]})).is_err());
    }

    #[test]
    fn evidence_versions_are_readable_only_for_evidence() {
        let snapshots = Snapshots::default();
        let snapshot = snapshots
            .insert(SnapshotKind::EvidenceOnly, filters(2020), graph("甲"))
            .unwrap();
        let token = snapshot.version.to_string();
        assert!(Arc::ptr_eq(&snapshot, &snapshots.get(&token).unwrap()));
        assert!(matches!(
            snapshots.full_graph(&token, &filters(2020)),
            Err(AppError::Conflict {
                code: "QUERY_CHANGED",
                ..
            })
        ));
    }

    #[test]
    fn overview_rejects_extra_filters() {
        assert!(serde_json::from_value::<OverviewQuery>(json!({"year_from":2020})).is_ok());
        assert!(serde_json::from_value::<OverviewQuery>(json!({"limit":10})).is_err());
        assert!(serde_json::from_value::<NeighborhoodQuery>(json!({"view":"star"})).is_err());
    }

    #[test]
    fn overview_slots_separate_versions_and_evict_in_order() {
        let snapshots = Snapshots::default();
        let slot = |year_from, visibility_version| {
            snapshots
                .overview_slot(OverviewKey {
                    query: serde_json::from_value(json!({"year_from": year_from})).unwrap(),
                    visibility_version,
                })
                .unwrap()
        };
        let first = slot(2020, 0);
        assert!(Arc::ptr_eq(&first, &slot(2020, 0)));
        let tightened = slot(2020, 1);
        assert!(!Arc::ptr_eq(&first, &tightened));
        for offset in 1..OVERVIEW_CAPACITY as i16 {
            assert!(!Arc::ptr_eq(&first, &slot(2020 + offset, 0)));
        }
        assert_eq!(
            snapshots.store().unwrap().overviews.len(),
            OVERVIEW_CAPACITY
        );
        assert!(Arc::ptr_eq(&tightened, &slot(2020, 1)));
        assert!(!Arc::ptr_eq(&first, &slot(2020, 0)));
    }

    #[test]
    fn repeated_queries_share_one_network() {
        let snapshots = Snapshots::default();
        let first = snapshots
            .insert(SnapshotKind::FullGraph, filters(2020), graph("a"))
            .unwrap();
        let again = snapshots
            .insert(SnapshotKind::FullGraph, filters(2020), graph("a"))
            .unwrap();
        assert_ne!(first.version, again.version);
        assert!(Arc::ptr_eq(&first.graph.network, &again.graph.network));

        let changed = snapshots
            .insert(SnapshotKind::FullGraph, filters(2020), graph("b"))
            .unwrap();
        let other = snapshots
            .insert(SnapshotKind::FullGraph, filters(2021), graph("b"))
            .unwrap();
        assert!(!Arc::ptr_eq(&again.graph.network, &changed.graph.network));
        assert!(!Arc::ptr_eq(&changed.graph.network, &other.graph.network));
        let store = snapshots.store().unwrap();
        let networks = [&first, &changed, &other].map(|s| s.graph.network.bytes());
        let own = [&first, &again, &changed, &other].map(|s| s.own_bytes());
        assert_eq!(
            store.bytes,
            networks.iter().sum::<usize>() + own.iter().sum::<usize>()
        );
    }

    #[test]
    fn the_oldest_snapshots_make_room_for_new_ones() {
        let large = || graph(&"x".repeat(1_000));
        let snapshots = Snapshots::with_capacity(3_000);
        let issued: Vec<_> = (2001..=2005)
            .map(|year| {
                snapshots
                    .insert(SnapshotKind::FullGraph, filters(year), large())
                    .unwrap()
            })
            .collect();
        let readable = |snapshot: &Arc<Snapshot>| snapshots.get(&snapshot.version.to_string());
        let expired = readable(&issued[0]).err().unwrap();
        assert!(matches!(
            expired,
            AppError::Gone {
                code: "CURSOR_EXPIRED",
                ..
            }
        ));
        assert!(readable(&issued[4]).is_ok());
        assert!(!snapshots.is_live(issued[0].version).unwrap());
        assert!(snapshots.is_live(issued[4].version).unwrap());
        assert!(snapshots.store().unwrap().bytes <= 3_000);

        // The answer being returned is kept even when it alone exceeds the limit.
        let huge = graph(&"x".repeat(5_000));
        let huge = snapshots
            .insert(SnapshotKind::FullGraph, filters(2006), huge)
            .unwrap();
        assert!(readable(&huge).is_ok());
        assert_eq!(snapshots.store().unwrap().issued.len(), 1);
    }

    #[test]
    fn expired_snapshots_release_their_memory() {
        let snapshots = Snapshots::default();
        let snapshot = snapshots
            .insert(SnapshotKind::FullGraph, filters(2020), graph("a"))
            .unwrap();
        let mut store = snapshots.store().unwrap();
        store.expire(snapshot.expires_at - TimeDelta::seconds(1));
        assert_eq!(store.by_version.len(), 1);
        store.expire(snapshot.expires_at);
        assert!(store.by_version.is_empty() && store.users.is_empty());
        assert_eq!(store.bytes, 0);
        drop(store);
        assert!(!snapshots.is_live(snapshot.version).unwrap());
    }
}
