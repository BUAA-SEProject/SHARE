use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    sync::{Arc, Mutex},
};

use axum::{
    Extension, Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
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
    collaboration::CollaborationGraph,
    collaboration_store::{
        EdgeKey, GraphData, GraphEdge, GraphFilters, edge_key, invalid, load_graph,
        public_evidence, recheck_graph,
    },
};

const MAX_DISPLAY_NODES: usize = 200;
const SNAPSHOT_LIFETIME: TimeDelta = TimeDelta::minutes(10);
const MAX_BROWSER_INTEGER: u128 = (1 << 53) - 1;
const CURSOR_CONTEXT: &[u8] = b"share:stats:edge-evidence:v1:";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/collaboration/graph", post(collaboration_graph))
        .route("/collaboration/shortest-path", post(shortest_path))
        .route(
            "/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence",
            get(edge_evidence),
        )
        .layer(Extension(Snapshots::default()))
}

#[derive(Clone, Default)]
struct Snapshots(Arc<Mutex<HashMap<i64, Arc<Snapshot>>>>);

struct Snapshot {
    version: i64,
    filters: GraphFilters,
    graph: GraphData,
    generated_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

impl Snapshots {
    fn insert(&self, filters: GraphFilters, graph: GraphData) -> Result<Arc<Snapshot>, AppError> {
        let now = Utc::now();
        let mut snapshots = self.0.lock().map_err(|_| snapshot_error())?;
        snapshots.retain(|_, snapshot| snapshot.expires_at > now);
        let entry = loop {
            let version = (Uuid::new_v4().as_u128() & MAX_BROWSER_INTEGER) as i64;
            if version != 0
                && let Entry::Vacant(entry) = snapshots.entry(version)
            {
                break entry;
            }
        };
        let snapshot = Arc::new(Snapshot {
            version: *entry.key(),
            filters,
            graph,
            generated_at: now,
            expires_at: now + SNAPSHOT_LIFETIME,
        });
        entry.insert(snapshot.clone());
        Ok(snapshot)
    }

    fn get(&self, token: &str) -> Result<Arc<Snapshot>, AppError> {
        let version = token
            .parse::<i64>()
            .ok()
            .filter(|version| *version > 0 && token == version.to_string())
            .ok_or_else(|| invalid("invalid data_version"))?;
        let now = Utc::now();
        let mut snapshots = self.0.lock().map_err(|_| snapshot_error())?;
        snapshots.retain(|_, snapshot| snapshot.expires_at > now);
        snapshots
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
        let snapshot = snapshots.get(&token)?;
        if snapshot.filters != graph_query {
            return Err(query_changed());
        }
        let graph = recheck_graph(&state.pool, &snapshot.graph).await?;
        return Ok(Json(display_graph(&snapshot, &graph, &[])));
    }

    let graph = load_graph(&state.pool, &graph_query).await?;
    let snapshot = snapshots.insert(graph_query, graph)?;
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
        let snapshot = snapshots.get(&token)?;
        if snapshot.filters != input.graph_query {
            return Err(query_changed());
        }
        let graph = recheck_graph(&state.pool, &snapshot.graph).await?;
        let path = solve(&graph, source, target)?;
        (snapshot, Some(graph), path)
    } else {
        let graph = load_graph(&state.pool, &input.graph_query).await?;
        let path = solve(&graph, source, target)?;
        (snapshots.insert(input.graph_query, graph)?, None, path)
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
        graph.nodes.iter().map(|node| node.id),
        graph.edges.iter().map(GraphEdge::key),
    )?
    .shortest_path(source, target)
}

fn find_edge(graph: &GraphData, key: EdgeKey) -> Option<&GraphEdge> {
    let index = graph
        .edges
        .binary_search_by_key(&key, GraphEdge::key)
        .ok()?;
    graph.edges.get(index)
}

fn display_graph(snapshot: &Snapshot, graph: &GraphData, path: &[ScholarId]) -> Value {
    let mut degree = HashMap::<ScholarId, usize>::new();
    for edge in graph.edges.iter() {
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
    let mut candidates: Vec<_> = graph.nodes.iter().collect();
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
    let edges: Vec<_> = graph
        .edges
        .iter()
        .filter(|edge| selected.contains(&edge.source_id) && selected.contains(&edge.target_id))
        .map(|edge| {
            let (source, target) = edge.key();
            json!({"source_id": source, "target_id": target, "weight": edge.paper_ids.len()})
        })
        .collect();
    json!({
        "nodes": nodes, "edges": edges, "total_nodes": graph.nodes.len(),
        "total_edges": graph.edges.len(), "display_truncated": graph.nodes.len() > MAX_DISPLAY_NODES,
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
