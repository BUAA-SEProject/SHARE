use std::collections::{BTreeSet, HashMap, VecDeque};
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

/// 两端交替扩展整层，每个学者只记录通往本侧起点的父节点。
pub(crate) struct DirectSearch {
    parents: [HashMap<Uuid, Uuid>; 2],
    frontiers: [Vec<Uuid>; 2],
    side: usize,
}

impl DirectSearch {
    pub fn new(from: Uuid, to: Uuid) -> Self {
        Self {
            parents: [from, to].map(|id| HashMap::from([(id, id)])),
            frontiers: [from, to].map(|id| vec![id]),
            side: 0,
        }
    }

    pub fn frontier(&self) -> &[Uuid] {
        &self.frontiers[self.side]
    }

    // 同层节点沿父链同步回溯，共同祖先下的两个子节点决定完整路径的字典序。
    fn compare_prefixes(&self, mut a: Uuid, mut b: Uuid) -> std::cmp::Ordering {
        while self.parents[0][&a] != self.parents[0][&b] {
            a = self.parents[0][&a];
            b = self.parents[0][&b];
        }
        a.cmp(&b)
    }

    pub fn advance(&mut self, edges: Vec<(Uuid, Uuid)>) -> Option<Vec<Uuid>> {
        let side = self.side;
        let mut next = HashMap::new();
        for (source, target) in edges {
            if self.parents[side].contains_key(&target) {
                continue;
            }
            // 正向比较完整前缀，反向只需比较走向终点的下一位学者。
            next.entry(target)
                .and_modify(|parent| {
                    if (side == 0 && self.compare_prefixes(source, *parent).is_lt())
                        || (side == 1 && source < *parent)
                    {
                        *parent = source;
                    }
                })
                .or_insert(source);
        }
        self.frontiers[side] = next.keys().copied().collect();
        self.parents[side].extend(next);
        if self.frontiers[side].is_empty() {
            return None;
        }
        self.side = 1 - side;

        // 无向图首次相遇时，所有交点都在两侧最外层，按正向前缀决胜。
        let meeting = self.frontiers[side]
            .iter()
            .copied()
            .filter(|id| self.parents[1 - side].contains_key(id))
            .min_by(|&a, &b| self.compare_prefixes(a, b))?;
        let mut path = vec![meeting];
        let mut current = meeting;
        while self.parents[0][&current] != current {
            current = self.parents[0][&current];
            path.push(current);
        }
        path.reverse();
        current = meeting;
        while self.parents[1][&current] != current {
            current = self.parents[1][&current];
            path.push(current);
        }
        Some(path)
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
    fn direct_path_compares_prefixes_before_parent_ids_and_suffixes() {
        let [a, b, c, d, e, f, g, h, i] = [1, 2, 3, 4, 5, 6, 7, 8, 9].map(Uuid::from_u128);
        let mut search = DirectSearch::new(a, i);
        assert_eq!(search.advance(vec![(a, c), (a, b)]), None);
        assert_eq!(search.advance(vec![(i, h), (i, g)]), None);
        assert_eq!(search.advance(vec![(c, d), (b, e)]), None);
        assert_eq!(search.advance(vec![(h, f), (g, f)]), None);
        assert_eq!(
            search.advance(vec![(d, f), (e, f)]),
            Some(vec![a, b, e, f, g, i])
        );
    }

    #[test]
    fn backward_intersections_use_forward_path_order() {
        let [a, b, c, d, e, f, g] = [1, 2, 3, 4, 5, 6, 7].map(Uuid::from_u128);
        let mut search = DirectSearch::new(a, g);
        assert_eq!(search.advance(vec![(a, c), (a, b)]), None);
        assert_eq!(search.advance(vec![(g, f)]), None);
        assert_eq!(search.advance(vec![(c, d), (b, e)]), None);
        assert_eq!(
            search.advance(vec![(f, d), (f, e)]),
            Some(vec![a, b, e, f, g])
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
