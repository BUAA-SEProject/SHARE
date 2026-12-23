use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use uuid::Uuid;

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

/// 两端交替扩展整层。每端只保留到各学者的最短路径，同长时按起点到终点的 UUID 顺序决胜。
pub(crate) struct DirectSearch {
    paths: [HashMap<Uuid, Vec<Uuid>>; 2],
    frontiers: [HashSet<Uuid>; 2],
    side: usize,
}

impl DirectSearch {
    pub fn new(from: Uuid, to: Uuid) -> Self {
        Self {
            paths: [from, to].map(|id| HashMap::from([(id, vec![id])])),
            frontiers: [from, to].map(|id| HashSet::from([id])),
            side: 0,
        }
    }

    pub fn frontier(&self) -> Vec<Uuid> {
        self.frontiers[self.side].iter().copied().collect()
    }

    pub fn advance(&mut self, edges: Vec<(Uuid, Uuid)>) -> Option<Vec<Uuid>> {
        let side = self.side;
        let mut next = HashMap::<Uuid, Vec<Uuid>>::new();
        for (source, target) in edges {
            if self.paths[side].contains_key(&target) {
                continue;
            }
            let mut path = self.paths[side][&source].clone();
            if side == 0 {
                path.push(target);
            } else {
                path.insert(0, target);
            }
            let best = next.entry(target).or_default();
            if best.is_empty() || path < *best {
                *best = path;
            }
        }
        let found = next
            .iter()
            .filter_map(|(id, path)| {
                let other = self.paths[1 - side].get(id)?;
                let (left, right) = if side == 0 {
                    (path, other)
                } else {
                    (other, path)
                };
                Some([left.as_slice(), &right[1..]].concat())
            })
            .min_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        self.frontiers[side] = next.keys().copied().collect();
        self.paths[side].extend(next);
        if !self.frontiers[side].is_empty() {
            self.side = 1 - side;
        }
        found
    }
}

#[cfg(test)]
mod direct_tests {
    use super::*;

    #[test]
    fn finds_shortest_path_by_layers_in_uuid_order() {
        let [a, b, c, d, e, f] = [1, 2, 3, 4, 5, 6].map(Uuid::from_u128);
        let mut search = DirectSearch::new(a, f);
        assert_eq!(search.frontier(), [a]);
        assert_eq!(search.advance(vec![(a, c), (a, b)]), None);
        assert_eq!(search.frontier(), [f]);
        assert_eq!(search.advance(vec![(f, d), (f, e)]), None);
        assert_eq!(
            search.advance(vec![(c, d), (b, e), (b, a)]),
            Some(vec![a, b, e, f])
        );
    }

    #[test]
    fn one_hop_does_not_depend_on_global_node_limit() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut search = DirectSearch::new(a, b);
        let neighbors = (2..5010).map(|id| (a, Uuid::from_u128(id))).collect();
        assert_eq!(search.advance(neighbors), Some(vec![a, b]));
        let mut disconnected = DirectSearch::new(a, b);
        assert!(disconnected.advance(vec![]).is_none());
        assert!(disconnected.frontier().is_empty());
    }
}
