use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use uuid::Uuid;

use share_core::AppError;
use share_domain::ScholarId;

use crate::collaboration_store::{EdgeKey, GraphEdge, edge_key};

pub(crate) const MAX_GRAPH_NODES: usize = 5_000;
pub(crate) const MAX_GRAPH_EDGES: usize = 200_000;

pub(crate) const OVERVIEW_MAX_NODES: usize = 240;
pub(crate) const OVERVIEW_MAX_EDGES: usize = 1_200;
pub(crate) const OVERVIEW_SEED_CANDIDATES: usize = 48;
const OVERVIEW_SEEDS: usize = 16;
pub(crate) const OVERVIEW_PARTNERS_PER_SEED: usize = 14;

pub(crate) type SeedCandidate = (Uuid, Vec<Uuid>);

/// 按活跃度优先选择未覆盖的团队，再按原顺序补足种子。
pub(crate) fn overview_selection(candidates: &[SeedCandidate]) -> (Vec<Uuid>, HashSet<EdgeKey>) {
    // 即使各团队没有重叠，所有种子和合作者也都能保留。
    const { assert!(OVERVIEW_SEEDS * (1 + OVERVIEW_PARTNERS_PER_SEED) <= OVERVIEW_MAX_NODES) }
    let mut covered = BTreeSet::new();
    let mut required = HashSet::new();
    let mut chosen = HashSet::new();
    for fill in [false, true] {
        for (seed, partners) in candidates {
            if chosen.len() == OVERVIEW_SEEDS {
                break;
            }
            if partners.is_empty() || (!fill && covered.contains(seed)) || !chosen.insert(*seed) {
                continue;
            }
            for &partner in partners.iter().take(OVERVIEW_PARTNERS_PER_SEED) {
                covered.extend([*seed, partner]);
                required.insert(edge_key(ScholarId(*seed), ScholarId(partner)));
            }
        }
    }
    (covered.into_iter().collect(), required)
}

pub(crate) fn cap_overview_edges(
    edges: &mut Vec<GraphEdge>,
    required: &HashSet<EdgeKey>,
) -> HashMap<Uuid, usize> {
    if edges.len() > OVERVIEW_MAX_EDGES {
        edges.sort_unstable_by_key(|e| {
            (
                !required.contains(&e.key()),
                std::cmp::Reverse(e.paper_ids.len()),
                e.key(),
            )
        });
        edges.truncate(OVERVIEW_MAX_EDGES);
        edges.shrink_to_fit();
        // 证据查询按无向边的键二分查找。
        edges.sort_unstable_by_key(GraphEdge::key);
    }
    let mut degree = HashMap::new();
    for e in edges {
        *degree.entry(e.source_id.0).or_default() += 1;
        *degree.entry(e.target_id.0).or_default() += 1;
    }
    degree
}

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

/// 优先扩展较小的一层，大小相同时交替扩展，每个学者只记录通往本侧起点的父节点。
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

    pub fn frontier(&mut self) -> &[Uuid] {
        if self.frontiers[self.side].len() > self.frontiers[1 - self.side].len() {
            self.side = 1 - self.side;
        }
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
    fn expands_the_smaller_frontier_twice() {
        let [a, b, c, d, e, f] = [1, 2, 3, 4, 5, 6].map(Uuid::from_u128);
        let mut search = DirectSearch::new(a, f);
        assert_eq!(search.advance(vec![(a, c), (a, b)]), None);
        assert_eq!(search.frontier(), [f]);
        assert_eq!(search.advance(vec![(f, e)]), None);
        assert_eq!(search.frontier(), [e]);
        assert_eq!(search.advance(vec![(e, d)]), None);
        assert_eq!(search.frontier(), [d]);
        assert_eq!(
            search.advance(vec![(d, c), (d, b)]),
            Some(vec![a, b, d, e, f])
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

#[cfg(test)]
mod overview_tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn uncovered_teams_come_first_then_covered_seeds_fill_remaining_slots() {
        let mut candidates = vec![(id(1), vec![id(2)]), (id(2), vec![id(3)])];
        candidates.extend((4..=18).map(|n| (id(n), vec![id(n + 100)])));
        let (ids, required) = overview_selection(&candidates);
        assert_eq!(required.len(), 16);
        assert!(ids.contains(&id(118)));
        assert!(!ids.contains(&id(3)));
        candidates.pop();
        let (ids, required) = overview_selection(&candidates);
        assert_eq!(required.len(), 16);
        assert!(ids.contains(&id(3)));
        assert!(!ids.contains(&id(118)));
        assert!(overview_selection(&[(id(1), vec![])]).0.is_empty());
    }

    #[test]
    fn overview_cap_keeps_weak_seed_links_and_strongest_other_edges() {
        let mut edges = Vec::new();
        let mut required = HashSet::new();
        for i in 1..=51 {
            for j in i + 1..=52 {
                let source_id = ScholarId(id(i));
                let target_id = ScholarId(id(j));
                if j == 52 {
                    required.insert((source_id, target_id));
                }
                let weight = if j == 52 {
                    1
                } else if i == 50 {
                    3
                } else {
                    2
                };
                edges.push(GraphEdge {
                    source_id,
                    target_id,
                    paper_ids: vec![1; weight],
                    real_count: weight as i64,
                    simulated_count: 0,
                });
            }
        }
        let degrees = cap_overview_edges(&mut edges, &required);
        assert_eq!(edges.len(), 1200);
        assert_eq!(degrees.len(), 52);
        assert_eq!(degrees[&id(52)], 51);
        assert_eq!(degrees.values().sum::<usize>(), 2400);
        assert!(edges.iter().any(|e| e.paper_ids.len() == 3));
        assert!(edges.windows(2).all(|pair| pair[0].key() < pair[1].key()));
    }
}
