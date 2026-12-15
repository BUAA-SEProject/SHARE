use std::collections::{BTreeSet, HashMap, VecDeque};

use share_core::AppError;
use share_domain::ScholarId;

pub(crate) const MAX_GRAPH_NODES: usize = 5_000;
pub(crate) const MAX_GRAPH_EDGES: usize = 200_000;

/// The full filtered collaboration graph used for path calculation (DI23).
pub struct CollaborationGraph {
    scholars: Vec<ScholarId>,
    indices: HashMap<ScholarId, usize>,
    neighbors: Vec<Vec<usize>>,
}

impl CollaborationGraph {
    /// Builds an undirected graph induced by the supplied scholars.
    ///
    /// The caller supplies edges backed by published papers that match the
    /// requested filters. Repeated edges and self-loops do not count toward
    /// the graph limit.
    pub fn new(
        scholars: impl IntoIterator<Item = ScholarId>,
        edges: impl IntoIterator<Item = (ScholarId, ScholarId)>,
    ) -> Result<Self, AppError> {
        let mut unique_scholars = BTreeSet::new();
        for scholar in scholars {
            unique_scholars.insert(scholar);
            if unique_scholars.len() > MAX_GRAPH_NODES {
                return Err(range_too_large());
            }
        }

        let scholars: Vec<_> = unique_scholars.into_iter().collect();
        let indices: HashMap<_, _> = scholars
            .iter()
            .copied()
            .enumerate()
            .map(|(index, scholar)| (scholar, index))
            .collect();
        let mut neighbors = vec![BTreeSet::new(); scholars.len()];
        let mut edge_count = 0;

        for (a, b) in edges {
            let (Some(&a), Some(&b)) = (indices.get(&a), indices.get(&b)) else {
                continue;
            };
            if a == b || !neighbors[a].insert(b) {
                continue;
            }
            edge_count += 1;
            if edge_count > MAX_GRAPH_EDGES {
                return Err(range_too_large());
            }
            neighbors[b].insert(a);
        }

        Ok(Self {
            scholars,
            indices,
            neighbors: neighbors
                .into_iter()
                .map(|neighbors| neighbors.into_iter().collect())
                .collect(),
        })
    }

    /// Returns every scholar on the minimum-hop path, or `None` if disconnected.
    pub fn shortest_path(
        &self,
        source: ScholarId,
        target: ScholarId,
    ) -> Result<Option<Vec<ScholarId>>, AppError> {
        let outside_scope = || AppError::Unprocessable {
            code: "ENDPOINT_OUTSIDE_SCOPE",
            message: "both scholars must be inside the filtered graph".into(),
        };
        let source = *self.indices.get(&source).ok_or_else(outside_scope)?;
        let target = *self.indices.get(&target).ok_or_else(outside_scope)?;

        let mut predecessor = vec![None; self.scholars.len()];
        let mut pending = VecDeque::from([source]);
        predecessor[source] = Some(source);

        while let Some(current) = pending.pop_front() {
            if current == target {
                break;
            }
            // Indices follow UUID order, so the first visit breaks ties consistently.
            for &neighbor in &self.neighbors[current] {
                if predecessor[neighbor].is_none() {
                    predecessor[neighbor] = Some(current);
                    pending.push_back(neighbor);
                }
            }
        }

        let mut current = target;
        let mut path = Vec::new();
        while let Some(parent) = predecessor[current] {
            path.push(self.scholars[current]);
            if current == source {
                path.reverse();
                return Ok(Some(path));
            }
            current = parent;
        }
        Ok(None)
    }
}

pub(crate) fn range_too_large() -> AppError {
    AppError::Unprocessable {
        code: "RANGE_TOO_LARGE",
        message: format!(
            "narrow the filters to at most {MAX_GRAPH_NODES} scholars and {MAX_GRAPH_EDGES} collaboration edges"
        ),
    }
}
