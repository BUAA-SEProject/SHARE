//! 从切片内去重署名构建团队。聚类使用分数权重，展示和证据始终按论文计数。
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    mem::size_of,
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TeamGranularity {
    Coarse,
    #[default]
    Standard,
    Fine,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Label {
    pub id: Uuid,
    pub name: String,
}

pub(crate) struct Scholar {
    pub scholar_id: i64,
    pub public_id: Uuid,
    pub name: String,
    pub affiliation: Option<String>,
    pub primary_org: Option<Label>,
}

pub(crate) struct Paper {
    pub id: i64,
    pub public_id: Uuid,
    /// 学者按公开编号升序排列，署名存储去重后的下标。
    pub authors: Vec<u32>,
    pub topic: Option<Label>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Leader {
    pub scholar_id: Uuid,
    pub name: String,
    pub affiliation: Option<String>,
    pub paper_count: i32,
    pub internal_degree: i32,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct TeamSummary {
    pub team_id: Uuid,
    pub title: String,
    pub member_count: usize,
    pub paper_count: usize,
    pub bridge_degree: usize,
    pub primary_topic: Option<Label>,
    pub primary_org: Option<Label>,
    pub leaders: Vec<Leader>,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct TeamEdge {
    pub source_team_id: Uuid,
    pub target_team_id: Uuid,
    pub in_backbone: bool,
    pub paper_ids: Vec<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SizeBucket {
    min_size: usize,
    team_count: usize,
    scholar_count: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct TeamAtlasPayload {
    pub teams: Vec<TeamSummary>,
    pub edges: Vec<TeamEdge>,
    pub total_edges: usize,
    pub covered_scholar_count: usize,
    pub real_count: usize,
    pub size_histogram: Vec<SizeBucket>,
    #[serde(default)]
    pub total_teams: Option<usize>,
}

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct Member {
    pub scholar_id: i64,
    pub public_id: Uuid,
    pub name: String,
    pub internal_degree: i32,
    pub paper_count: i32,
    pub is_leader: bool,
}

pub(crate) type Members = HashMap<Uuid, Vec<Member>>;

pub(crate) struct Clusters {
    pub eligible: i64,
    pub payload: TeamAtlasPayload,
    pub members: Members,
}

impl TeamAtlasPayload {
    pub fn bytes(&self) -> usize {
        self.size_histogram.capacity() * size_of::<SizeBucket>()
            + self.teams.capacity() * size_of::<TeamSummary>()
            + self.edges.capacity() * size_of::<TeamEdge>()
            + self
                .edges
                .iter()
                .map(|e| e.paper_ids.capacity() * size_of::<i64>())
                .sum::<usize>()
            + self
                .teams
                .iter()
                .map(|t| {
                    t.title.capacity()
                        + t.leaders.capacity() * size_of::<Leader>()
                        + t.primary_org
                            .iter()
                            .chain(&t.primary_topic)
                            .map(|l| l.name.capacity())
                            .sum::<usize>()
                        + t.leaders
                            .iter()
                            .map(|l| {
                                l.name.capacity()
                                    + l.affiliation.as_ref().map_or(0, String::capacity)
                            })
                            .sum::<usize>()
                })
                .sum::<usize>()
    }
}

type WeightedEdge = (u32, u32, f64);

struct Graph {
    neighbors: Vec<Vec<(u32, f64)>>,
    // 缩点后保留原始度数之和（含自环两端）。移动时自环贡献恒定，无需遍历。
    degrees: Vec<f64>,
}

impl Graph {
    fn new(n: usize, mut edges: Vec<WeightedEdge>) -> Self {
        edges.sort_unstable_by_key(|&(a, b, _)| (a, b));
        let mut neighbors = vec![Vec::new(); n];
        let mut degrees = vec![0.; n];
        for group in edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let (a, b, _) = group[0];
            let weight = group.iter().map(|e| e.2).sum::<f64>();
            degrees[a as usize] += weight;
            degrees[b as usize] += weight;
            neighbors[a as usize].push((b, weight));
            neighbors[b as usize].push((a, weight));
        }
        Self { neighbors, degrees }
    }

    fn from_papers(n: usize, papers: &[Paper]) -> Self {
        let mut pairs = Vec::new();
        for paper in papers {
            let k = paper.authors.len();
            if !(2..=50).contains(&k) {
                continue;
            }
            let w = 1. / (k - 1) as f64;
            for (i, &u) in paper.authors.iter().enumerate() {
                for &v in &paper.authors[i + 1..] {
                    pairs.push((u, v, w));
                }
            }
        }
        Self::new(n, pairs)
    }

    fn partition(&self, gamma: f64) -> (Vec<usize>, usize) {
        let n = self.degrees.len();
        let mut labels: Vec<_> = (0..n).collect();
        let mut totals = self.degrees.clone();
        let twice_m = totals.iter().sum::<f64>();
        if twice_m == 0. {
            return (labels, n);
        }
        let mut weights = vec![0.; n];
        let mut touched = Vec::new();
        for _ in 0..24 {
            let mut moved = false;
            for (i, adj) in self.neighbors.iter().enumerate() {
                if adj.is_empty() {
                    continue;
                }
                let old = labels[i];
                let k = self.degrees[i];
                totals[old] -= k;
                for &(v, w) in adj {
                    let c = labels[v as usize];
                    if weights[c] == 0. {
                        touched.push(c);
                    }
                    weights[c] += w;
                }
                // 增益乘以 m。与移出后再放回原社团比较，避免零增益振荡。
                let gain = |c: usize| weights[c] - gamma * totals[c] * k / twice_m;
                let baseline = gain(old);
                let mut best = old;
                let mut score = baseline;
                for &c in &touched {
                    let g = gain(c);
                    if g > score + 1e-12
                        || ((g - score).abs() <= 1e-12 && c < best && g > baseline + 1e-12)
                    {
                        score = g;
                        best = c;
                    }
                }
                for c in touched.drain(..) {
                    weights[c] = 0.;
                }
                labels[i] = best;
                totals[best] += k;
                moved |= best != old;
            }
            if !moved {
                break;
            }
        }
        let mut ids = vec![usize::MAX; n];
        let mut count = 0;
        for c in &mut labels {
            if ids[*c] == usize::MAX {
                ids[*c] = count;
                count += 1;
            }
            *c = ids[*c];
        }
        (labels, count)
    }

    fn coarsen(&self, labels: &[usize], count: usize) -> Self {
        let mut pairs = Vec::new();
        let mut degrees = vec![0.; count];
        for (i, adj) in self.neighbors.iter().enumerate() {
            let a = labels[i] as u32;
            degrees[a as usize] += self.degrees[i];
            for &(j, w) in adj {
                let b = labels[j as usize] as u32;
                if i < j as usize && a != b {
                    pairs.push((a.min(b), a.max(b), w));
                }
            }
        }
        let mut graph = Self::new(count, pairs);
        graph.degrees = degrees;
        graph
    }

    fn louvain(&self, gamma: f64) -> Vec<Vec<usize>> {
        let (mut labels, mut count) = self.partition(gamma);
        if count < self.degrees.len() {
            let mut graph = self.coarsen(&labels, count);
            for _ in 1..12 {
                let (next, n) = graph.partition(gamma);
                if n == count {
                    break;
                }
                for c in &mut labels {
                    *c = next[*c];
                }
                count = n;
                graph = graph.coarsen(&next, n);
            }
        }
        let mut groups = vec![Vec::new(); count];
        for (i, c) in labels.into_iter().enumerate() {
            groups[c].push(i);
        }
        groups.retain(|g| g.len() >= 2);
        groups
    }

    fn split(
        &self,
        group: Vec<usize>,
        threshold: usize,
        gamma: f64,
        depth: u8,
        out: &mut Vec<Vec<usize>>,
    ) {
        if group.len() > threshold && depth < 3 {
            let mut edges = Vec::new();
            for (i, &a) in group.iter().enumerate() {
                for &(b, w) in &self.neighbors[a] {
                    if a < b as usize
                        && let Ok(j) = group.binary_search(&(b as usize))
                    {
                        edges.push((i as u32, j as u32, w));
                    }
                }
            }
            let parts = Self::new(group.len(), edges).louvain(gamma);
            if parts.len() >= 2 {
                for part in parts {
                    self.split(
                        part.into_iter().map(|i| group[i]).collect(),
                        threshold,
                        gamma,
                        depth + 1,
                        out,
                    );
                }
                return;
            }
        }
        out.push(group);
    }

    fn teams(&self, granularity: TeamGranularity) -> Vec<Vec<usize>> {
        let (gamma, threshold, local) = match granularity {
            TeamGranularity::Coarse => return self.louvain(1.),
            TeamGranularity::Standard => (1.8, 80, 2.4),
            TeamGranularity::Fine => (2.8, 50, 3.2),
        };
        let mut result = Vec::new();
        for group in self.louvain(gamma) {
            self.split(group, threshold, local, 0, &mut result);
        }
        result
    }
}

fn mode<'a>(labels: impl Iterator<Item = &'a Label>) -> Option<Label> {
    let mut counts = HashMap::new();
    for label in labels {
        let entry = counts.entry(label.id).or_insert((0usize, label));
        entry.0 += 1;
    }
    counts
        .into_values()
        .max_by_key(|(count, label)| (*count, Reverse(label.id)))
        .map(|(_, label)| label.clone())
}

pub(crate) struct TeamSlice {
    pub scholars: Vec<Scholar>,
    pub papers: Vec<Paper>,
    graph: Graph,
}

impl TeamSlice {
    pub fn new(scholars: Vec<Scholar>, papers: Vec<Paper>) -> Self {
        let graph = Graph::from_papers(scholars.len(), &papers);
        Self {
            scholars,
            papers,
            graph,
        }
    }
}

pub(crate) fn cluster(slice: &TeamSlice, granularity: TeamGranularity) -> Clusters {
    let TeamSlice {
        scholars,
        papers,
        graph,
    } = slice;
    let groups = graph.teams(granularity);
    let mut owner = vec![usize::MAX; scholars.len()];
    let mut degrees = vec![0; scholars.len()];
    for (t, group) in groups.iter().enumerate() {
        for &i in group {
            owner[i] = t;
        }
    }
    for (i, adj) in graph.neighbors.iter().enumerate() {
        degrees[i] = adj
            .iter()
            .filter(|(j, _)| owner[i] == owner[*j as usize])
            .count() as i32;
    }
    let mut extra = HashSet::new();
    let mut counts = vec![0; scholars.len()];
    let mut team_papers = vec![Vec::new(); groups.len()];
    let mut cross = HashMap::<(usize, usize), Vec<usize>>::new();
    let mut touched = Vec::new();
    let mut large = Vec::new();
    let mut real_count = 0;
    for (p, paper) in papers.iter().enumerate() {
        touched.clear();
        for &i in &paper.authors {
            let i = i as usize;
            counts[i] += 1;
            if owner[i] != usize::MAX {
                touched.push(owner[i]);
            }
        }
        touched.sort_unstable();
        touched.dedup();
        if !touched.is_empty() {
            real_count += 1;
        }
        for &t in &touched {
            team_papers[t].push(p);
        }
        if paper.authors.len() > 50 {
            // 大论文只展开同团队内的作者对，补上普通论文未覆盖的内部度数。
            let mut by_team: HashMap<_, Vec<u32>> = HashMap::new();
            for &b in &paper.authors {
                let t = owner[b as usize];
                if t == usize::MAX {
                    continue;
                }
                let previous = by_team.entry(t).or_default();
                for &a in previous.iter() {
                    if graph.neighbors[a as usize]
                        .binary_search_by_key(&b, |e| e.0)
                        .is_err()
                        && extra.insert((a, b))
                    {
                        degrees[a as usize] += 1;
                        degrees[b as usize] += 1;
                    }
                }
                previous.push(b);
            }
        }
        // 超过 50 个团队时只新增相邻团队对，已存在的团队对仍补全所有证据。
        if touched.len() > 50 {
            large.push((p, touched.clone()));
        } else {
            for (i, &a) in touched.iter().enumerate() {
                for &b in &touched[i + 1..] {
                    cross.entry((a, b)).or_default().push(p);
                }
            }
        }
    }
    drop(extra);
    let mut teams = Vec::with_capacity(groups.len());
    let mut members = HashMap::with_capacity(groups.len());
    for (mut group, ids) in groups.into_iter().zip(team_papers) {
        group.sort_unstable_by_key(|&i| {
            (
                Reverse(degrees[i]),
                Reverse(counts[i]),
                scholars[i].public_id,
            )
        });
        let team_id = scholars[group[0]].public_id;
        let leaders: Vec<_> = group
            .iter()
            .take(3)
            .map(|&i| Leader {
                scholar_id: scholars[i].public_id,
                name: scholars[i].name.clone(),
                affiliation: scholars[i].affiliation.clone(),
                paper_count: counts[i],
                internal_degree: degrees[i],
            })
            .collect();
        teams.push(TeamSummary {
            team_id,
            title: format!("{}、{} 团队", leaders[0].name, leaders[1].name),
            member_count: group.len(),
            paper_count: ids.len(),
            bridge_degree: 0,
            primary_topic: mode(ids.iter().filter_map(|&p| papers[p].topic.as_ref())),
            primary_org: mode(
                group
                    .iter()
                    .filter_map(|&i| scholars[i].primary_org.as_ref()),
            ),
            leaders,
            x: 0.,
            y: 0.,
        });
        members.insert(
            team_id,
            group
                .into_iter()
                .enumerate()
                .map(|(rank, i)| Member {
                    scholar_id: scholars[i].scholar_id,
                    public_id: scholars[i].public_id,
                    name: scholars[i].name.clone(),
                    internal_degree: degrees[i],
                    paper_count: counts[i],
                    is_leader: rank < 3,
                })
                .collect(),
        );
    }
    // 所有论文计入内部度数后才能确定带头人。边的键仍按团队下标规范化。
    for (_, ids) in &mut large {
        ids.sort_unstable_by_key(|&i| teams[i].team_id);
        for pair in ids.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            cross.entry((a.min(b), a.max(b))).or_default();
        }
        ids.sort_unstable();
    }
    let mut partners = vec![Vec::new(); teams.len()];
    for &(a, b) in cross.keys() {
        teams[a].bridge_degree += 1;
        teams[b].bridge_degree += 1;
        if !large.is_empty() {
            partners[a].push(b);
        }
    }
    for (id, ids) in large {
        for &a in &ids {
            for &b in &partners[a] {
                if ids.binary_search(&b).is_ok() {
                    cross.get_mut(&(a, b)).unwrap().push(id);
                }
            }
        }
    }
    let total_edges = cross.len();
    let edges = prune(&teams, cross, papers);
    teams.sort_unstable_by_key(team_rank);
    layout(&mut teams, &edges);
    let size_histogram = [2, 5, 10, 20]
        .into_iter()
        .map(|min_size| {
            let team_count = teams.partition_point(|t| t.member_count >= min_size);
            SizeBucket {
                min_size,
                team_count,
                scholar_count: teams[..team_count].iter().map(|t| t.member_count).sum(),
            }
        })
        .collect();
    Clusters {
        eligible: scholars.len() as i64,
        members,
        payload: TeamAtlasPayload {
            covered_scholar_count: teams.iter().map(|t| t.member_count).sum(),
            total_teams: Some(teams.len()),
            teams,
            edges,
            total_edges,
            real_count,
            size_histogram,
        },
    }
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

pub(crate) const MAX_TEAMS: usize = 3_500;
const MAX_EDGES: usize = 6_000;
const CORE_EDGE_CAP: usize = 5_600;

fn team_rank(t: &TeamSummary) -> (Reverse<usize>, Reverse<usize>, Uuid) {
    (Reverse(t.member_count), Reverse(t.paper_count), t.team_id)
}

fn prune(
    teams: &[TeamSummary],
    cross: HashMap<(usize, usize), Vec<usize>>,
    papers: &[Paper],
) -> Vec<TeamEdge> {
    // cross 使用聚类下标，按展示排名选出主图，保留原下标直到取完边。
    let mut tail = vec![false; teams.len()];
    let cap = if teams.len() > MAX_TEAMS {
        let mut order: Vec<_> = (0..teams.len()).collect();
        order.select_nth_unstable_by_key(MAX_TEAMS, |&i| team_rank(&teams[i]));
        for &i in &order[MAX_TEAMS..] {
            tail[i] = true;
        }
        CORE_EDGE_CAP
    } else {
        MAX_EDGES
    };
    let mut ranked: Vec<_> = cross
        .into_iter()
        .map(|((a, b), papers)| {
            let (a, b) = if teams[a].team_id < teams[b].team_id {
                (a, b)
            } else {
                (b, a)
            };
            (a, b, papers)
        })
        .collect();
    // 依次处理主图内部、主图到尾部、尾部内部的边，各组按论文数降序排列。
    ranked.sort_unstable_by_key(|&(a, b, ref ids)| {
        (
            tail[a] as u8 + tail[b] as u8,
            Reverse(ids.len()),
            teams[a].team_id,
            teams[b].team_id,
        )
    });
    let make_edge = |a: usize, b: usize, mut ids: Vec<usize>, in_backbone| {
        ids.sort_unstable_by_key(|&p| papers[p].public_id);
        TeamEdge {
            source_team_id: teams[a].team_id,
            target_team_id: teams[b].team_id,
            in_backbone,
            paper_ids: ids.into_iter().map(|p| papers[p].id).collect(),
        }
    };
    let mut parent: Vec<_> = (0..teams.len()).collect();
    let mut seen = vec![0; teams.len()];
    let mut forest = Vec::new();
    let mut others = Vec::new();
    let mut ranked = ranked.into_iter().peekable();
    while let Some((a, b, ids)) = ranked.next_if(|&(a, b, _)| !tail[a] && !tail[b]) {
        let u = root(&mut parent, a);
        let v = root(&mut parent, b);
        seen[a] += 1;
        seen[b] += 1;
        if u != v {
            parent[u] = v;
            forest.push(make_edge(a, b, ids, true));
        } else if (seen[a] <= 6 || seen[b] <= 6) && others.len() < cap {
            others.push(make_edge(a, b, ids, false));
        }
    }
    forest.extend(others.into_iter().take(cap - forest.len()));
    forest.extend(
        ranked
            .take(MAX_EDGES - forest.len())
            .map(|(a, b, ids)| make_edge(a, b, ids, false)),
    );
    forest
}

const GOLDEN_ANGLE: f64 = 2.399963229728653;
const WIDTH: f64 = 1.75;
const RADIUS_SQUARE_BUDGET: f64 = 0.42;

#[derive(Clone, Copy)]
struct Disc {
    x: f64,
    y: f64,
    r: f64,
}

impl Disc {
    fn clamp(&mut self) {
        self.x = self.x.clamp(self.r - WIDTH, WIDTH - self.r);
        self.y = self.y.clamp(self.r - 1., 1. - self.r);
    }
}

struct Grid {
    cell: f64,
    cols: usize,
    buckets: Vec<Vec<usize>>,
}

impl Grid {
    fn new(cell: f64) -> Self {
        let cols = (2. * WIDTH / cell).ceil() as usize + 3;
        let rows = (2. / cell).ceil() as usize + 3;
        Self {
            cell,
            cols,
            buckets: vec![Vec::new(); rows * cols],
        }
    }

    fn index(&self, d: Disc) -> usize {
        ((d.y + 1.) / self.cell) as usize * self.cols
            + ((d.x + WIDTH) / self.cell) as usize
            + self.cols
            + 1
    }

    fn rows(&self, d: Disc) -> [usize; 3] {
        let index = self.index(d);
        [index - self.cols, index, index + self.cols]
    }

    fn free(&self, d: Disc, discs: &[Disc]) -> bool {
        for row in self.rows(d) {
            for bucket in &self.buckets[row - 1..=row + 1] {
                for &j in bucket {
                    let p = discs[j];
                    if (p.x - d.x).powi(2) + (p.y - d.y).powi(2) < (p.r + d.r).powi(2) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn place(&self, origin: Disc, discs: &[Disc]) -> Disc {
        let mut d = origin;
        for k in 0..1024 {
            if self.free(d, discs) {
                return d;
            }
            let (y, x) = ((k + 1) as f64 * GOLDEN_ANGLE).sin_cos();
            let r = d.r * ((k + 1) as f64).sqrt() * 0.5;
            d.x = origin.x + x * r;
            d.y = origin.y + y * r;
            d.clamp();
        }
        // 局部拥挤时，以当前半径的四分之一为步长扫描画布。
        let step = d.r / 4.;
        d.y = d.r - 1.;
        while d.y <= 1. - d.r {
            d.x = d.r - WIDTH;
            while d.x <= WIDTH - d.r {
                if self.free(d, discs) {
                    return d;
                }
                d.x += step;
            }
            d.y += step;
        }
        unreachable!("圆盘面积超过布局预算")
    }

    fn insert(&mut self, i: usize, d: Disc) {
        let index = self.index(d);
        self.buckets[index].push(i);
    }

    fn clear(&mut self) {
        for b in &mut self.buckets {
            b.clear();
        }
    }

    fn separate(&mut self, discs: &mut [Disc]) {
        self.clear();
        for i in 0..discs.len() {
            let mut d = discs[i];
            d.clamp();
            for row in self.rows(d) {
                for bucket in &self.buckets[row - 1..=row + 1] {
                    for &j in bucket {
                        let p = &mut discs[j];
                        let dx = d.x - p.x;
                        let dy = d.y - p.y;
                        let dist2 = dx * dx + dy * dy;
                        let target = (d.r + p.r) * 1.02;
                        if dist2 < target * target {
                            let shift = 0.5 * (target / dist2.sqrt().max(1e-12) - 1.);
                            d.x += shift * dx;
                            d.y += shift * dy;
                            p.x -= shift * dx;
                            p.y -= shift * dy;
                            p.clamp();
                        }
                    }
                }
            }
            d.clamp();
            discs[i] = d;
            self.insert(i, d);
        }
    }
}

fn seed_continents(teams: &[TeamSummary], discs: &mut [Disc]) {
    let n = teams.len();
    let mut orgs = HashMap::new();
    for org in teams.iter().filter_map(|t| t.primary_org.as_ref()) {
        *orgs.entry(org.id).or_insert(0usize) += 1;
    }
    let by_org = orgs.len() >= 3 && orgs.values().all(|&count| count * 10 < n * 7);
    let mut groups = HashMap::<_, Vec<usize>>::new();
    for (i, team) in teams.iter().enumerate() {
        let label = if by_org {
            &team.primary_org
        } else {
            &team.primary_topic
        };
        groups
            .entry(label.as_ref().map(|l| l.id))
            .or_default()
            .push(i);
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_unstable_by_key(|group| (Reverse(group.len()), group[0]));

    // 按团队数分配面积，沿椭圆螺线放置各组中心，再推开相邻组。
    let scale = 1. / (n as f64).sqrt();
    let mut centers = Vec::with_capacity(groups.len());
    let mut offset = 0;
    for (i, group) in groups.iter().enumerate() {
        let (y, x) = (i as f64 * GOLDEN_ANGLE).sin_cos();
        let distance = (offset as f64).sqrt() * scale;
        centers.push(Disc {
            x: WIDTH * x * distance,
            y: y * distance,
            r: (group.len() as f64).sqrt() * scale,
        });
        offset += group.len();
    }
    if centers.len() > 1 {
        let mut grid = Grid::new(2. * centers[0].r);
        for _ in 0..8 {
            grid.separate(&mut centers);
        }
    }

    // 组内保持展示顺序，大团队靠近中心，其余团队沿费马螺线展开。
    for (group, center) in groups.iter().zip(centers) {
        for (local, &i) in group.iter().enumerate() {
            let (y, x) = (local as f64 * GOLDEN_ANGLE).sin_cos();
            let r = scale * (local as f64 + 0.5).sqrt();
            discs[i].x = center.x + x * r;
            discs[i].y = center.y + y * r;
        }
    }
}

fn layout(teams: &mut [TeamSummary], edges: &[TeamEdge]) {
    let (teams, tail) = teams.split_at_mut(teams.len().min(MAX_TEAMS));
    // 搜索可额外展示尾部团队，沿外圈按黄金角分散，避免参与主图碰撞计算。
    for (i, team) in tail.iter_mut().enumerate() {
        let (y, x) = (i as f64 * GOLDEN_ANGLE).sin_cos();
        let r = 0.91 + 0.08 * (i % 97) as f64 / 96.;
        team.x = WIDTH * r * x;
        team.y = r * y;
    }
    let n = teams.len();
    if n < 2 {
        return;
    }
    let index: HashMap<_, _> = teams
        .iter()
        .enumerate()
        .map(|(i, t)| (t.team_id, i))
        .collect();
    let links: Vec<_> = edges
        .iter()
        .filter(|e| e.in_backbone)
        .filter_map(|e| {
            Some((
                *index.get(&e.source_team_id)?,
                *index.get(&e.target_team_id)?,
            ))
        })
        .collect();
    let mut discs: Vec<_> = teams
        .iter()
        .map(|t| Disc {
            x: 0.,
            y: 0.,
            r: 0.008 + 0.022 * (t.member_count as f64).ln(),
        })
        .collect();
    let scale = (RADIUS_SQUARE_BUDGET / discs.iter().map(|d| d.r * d.r).sum::<f64>())
        .sqrt()
        .min(1.)
        .min(0.1 / discs[0].r);
    let mut max_r = 0f64;
    for d in &mut discs {
        d.r *= scale;
        max_r = max_r.max(d.r);
    }
    seed_continents(teams, &mut discs);
    let mut grid = Grid::new(2. * max_r);
    for step in 0..48 {
        if step < 32 {
            for &(a, b) in &links {
                let dx = (discs[a].x - discs[b].x) * 0.005;
                let dy = (discs[a].y - discs[b].y) * 0.005;
                discs[a].x -= dx;
                discs[a].y -= dy;
                discs[b].x += dx;
                discs[b].y += dy;
            }
        }
        grid.separate(&mut discs);
    }
    // 按半径从大到小固定位置，对残余碰撞沿螺线寻找最近的空位。
    grid.clear();
    for i in 0..n {
        let d = grid.place(discs[i], &discs);
        grid.insert(i, d);
        discs[i] = d;
        teams[i].x = d.x;
        teams[i].y = d.y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(id: i64, authors: impl IntoIterator<Item = u32>) -> Paper {
        Paper {
            id,
            public_id: Uuid::from_u128(id as u128),
            authors: authors.into_iter().collect(),
            topic: None,
        }
    }

    fn sample() -> Clusters {
        let scholars = (0..60)
            .map(|i| Scholar {
                scholar_id: i,
                public_id: Uuid::from_u128(i as u128),
                name: format!("学者{i}"),
                affiliation: None,
                primary_org: None,
            })
            .collect();
        cluster(
            &TeamSlice::new(
                scholars,
                vec![paper(1, 0..5), paper(2, 5..10), paper(3, 0..60)],
            ),
            TeamGranularity::Standard,
        )
    }

    #[test]
    fn large_paper_preserves_two_cliques_and_exact_evidence() {
        let first = sample();
        let p = first.payload;
        assert_eq!(
            serde_json::to_vec(&p).unwrap(),
            serde_json::to_vec(&sample().payload).unwrap()
        );
        assert_eq!(p.teams.len(), 2);
        assert_eq!(p.covered_scholar_count, 10);
        assert_eq!(p.edges[0].paper_ids, [3]);
        assert_eq!(p.teams[0].leaders[0].internal_degree, 4);
        assert_eq!(p.teams[0].leaders[0].paper_count, 2);
        assert_eq!(
            first.members[&Uuid::nil()]
                .iter()
                .filter(|m| m.is_leader)
                .count(),
            3
        );
    }

    #[test]
    fn large_paper_chains_teams_in_leader_uuid_order() {
        // 每组的第一位成员按正序出现，第二位成员按乱序出现且多一篇独著，成为带头人。
        let scholars = (0..102)
            .map(|i| Scholar {
                scholar_id: 102 - i,
                public_id: Uuid::from_u128(i as u128),
                name: format!("学者{i}"),
                affiliation: None,
                primary_org: None,
            })
            .collect();
        let mut papers = Vec::new();
        for i in 0..51 {
            let leader = 51 + (i * 5) % 51;
            papers.push(paper(i as i64, [i, leader]));
            papers.push(paper(51 + i as i64, [leader]));
        }
        papers.push(paper(102, 0..102));
        let p = cluster(&TeamSlice::new(scholars, papers), TeamGranularity::Standard).payload;
        assert_eq!(p.teams.len(), 51);
        assert_eq!(p.edges.len(), 50);
        for (i, e) in p.edges.iter().enumerate() {
            assert_eq!(e.source_team_id.as_u128(), 51 + i as u128);
            assert_eq!(e.target_team_id.as_u128(), 52 + i as u128);
            assert_eq!(e.paper_ids, [102]);
        }
    }

    #[test]
    fn team_papers_and_affiliations_count_once_and_break_ties_by_uuid() {
        let label = |id| Label {
            id: Uuid::from_u128(id),
            name: format!("分类{id}"),
        };
        for granularity in [
            TeamGranularity::Coarse,
            TeamGranularity::Standard,
            TeamGranularity::Fine,
        ] {
            let scholars = (0..20)
                .map(|i| Scholar {
                    scholar_id: i,
                    public_id: Uuid::from_u128(i as u128 + 1),
                    name: format!("成员{i}"),
                    affiliation: None,
                    primary_org: (i % 5 != 4).then(|| label((i % 2 + 1) as u128)),
                })
                .collect();
            let mut papers: Vec<_> = (0..40)
                .map(|i| {
                    let first = (i / 10) * 5;
                    let mut p = paper(i as i64, first..first + 5);
                    p.topic = Some(label((2 - i % 2) as u128));
                    p
                })
                .collect();
            let mut later = paper(40, 0..10);
            later.public_id = Uuid::from_u128(100);
            papers.extend([later, paper(41, 0..10)]);
            let p = cluster(&TeamSlice::new(scholars, papers), granularity).payload;
            assert_eq!(p.teams.len(), 4);
            assert_eq!(p.teams[0].team_id, Uuid::from_u128(1));
            assert_eq!(p.teams[0].paper_count, 12);
            assert_eq!(
                p.teams[0].primary_org.as_ref().unwrap().id,
                Uuid::from_u128(1)
            );
            assert_eq!(
                p.teams[0].primary_topic.as_ref().unwrap().id,
                Uuid::from_u128(1)
            );
            assert_eq!(p.edges.len(), 1);
            assert_eq!(p.edges[0].paper_ids, [41, 40]);
            assert_eq!(p.real_count, 42);
        }
    }

    #[test]
    fn recursive_resolution_splits_a_hundred_node_component() {
        // 其余分量使全图模块度难以分辨弱桥两侧的组，局部细分后恢复。
        let mut edges = Vec::new();
        for start in [0, 25, 50, 75] {
            for i in start..start + 25 {
                for j in i + 1..start + 25 {
                    edges.push((i, j, 1.));
                }
            }
            if start > 0 {
                edges.push((start - 1, start, 0.5));
            }
        }
        edges.push((100, 101, 10_000_000.));
        let g = Graph::new(102, edges);
        assert!(
            g.teams(TeamGranularity::Coarse)
                .iter()
                .any(|g| g.len() == 100)
        );
        assert!(g.louvain(1.8).iter().any(|g| g.len() == 100));
        let groups = g.teams(TeamGranularity::Standard);
        assert_eq!(
            groups.iter().map(Vec::len).collect::<Vec<_>>(),
            [25, 25, 25, 25, 2]
        );
    }

    fn summaries(n: usize) -> Vec<TeamSummary> {
        (0..n)
            .map(|i| TeamSummary {
                team_id: Uuid::from_u128(i as u128),
                title: String::new(),
                member_count: 2 + (n - i) / 50,
                paper_count: 1,
                bridge_degree: 0,
                primary_topic: None,
                primary_org: None,
                leaders: Vec::new(),
                x: 0.,
                y: 0.,
            })
            .collect()
    }

    #[test]
    fn forest_precedes_top_six_and_hard_cap() {
        let teams = summaries(2000);
        let mut pairs = HashMap::new();
        for i in 0..10 {
            for j in i + 1..10 {
                pairs.insert((i, j), vec![1]);
            }
        }
        let edges = prune(&teams, pairs, &[paper(0, []), paper(1, [])]);
        assert_eq!(edges.iter().filter(|e| e.in_backbone).count(), 9);
        assert_eq!(edges.len(), 45 - 6);
        let mut pairs = HashMap::new();
        for i in 0..2000 {
            for j in i + 1..(i + 10).min(2000) {
                pairs.insert((i, j), vec![1]);
            }
        }
        let edges = prune(&teams, pairs, &[paper(0, []), paper(1, [])]);
        assert_eq!(edges.len(), 6000);
        assert_eq!(edges.iter().filter(|e| e.in_backbone).count(), 1999);
        assert!(edges[..1999].iter().all(|e| e.in_backbone));
    }

    #[test]
    fn heavy_tail_preserves_the_displayed_forest_and_bridges() {
        let mut teams = summaries(5_000);
        // 聚类下标与展示排名相反。前 2,000 队有一条更强的链和多条横向合作边。
        teams.reverse();
        let mut pairs = HashMap::new();
        let mut link = |a: usize, b: usize, weight: usize| {
            pairs.insert((4999 - b, 4999 - a), (0..weight).collect());
        };
        for i in 0..2000 {
            for j in i + 1..(i + 5).min(2000) {
                link(i, j, if j == i + 1 { 2 } else { 1 });
            }
        }
        for i in 3500..5000 {
            for j in 0..5 {
                link(j, i, 3);
            }
            if i > 3500 {
                link(i - 1, i, 4);
            }
        }
        let papers: Vec<_> = (0..4).map(|i| paper(i, [])).collect();
        let edges = prune(&teams, pairs, &papers);
        assert_eq!(edges.len(), 6_000);
        for (i, edge) in edges[..1999].iter().enumerate() {
            assert!(edge.in_backbone);
            assert_eq!(edge.source_team_id.as_u128(), i as u128);
            assert_eq!(edge.target_team_id.as_u128(), i as u128 + 1);
        }
        assert!(
            edges[1999..5600]
                .iter()
                .all(|e| !e.in_backbone && e.target_team_id.as_u128() < 2000)
        );
        for (i, edge) in edges[5600..].iter().enumerate() {
            assert!(!edge.in_backbone);
            assert_eq!(edge.source_team_id.as_u128(), 0);
            assert_eq!(edge.target_team_id.as_u128(), 3500 + i as u128);
        }
    }

    #[test]
    fn layout_groups_by_org_globally_and_topic_within_one_org() {
        let label = |id| {
            Some(Label {
                id: Uuid::from_u128(id),
                name: String::new(),
            })
        };
        let mut teams = summaries(600);
        for (i, t) in teams.iter_mut().enumerate() {
            t.primary_org = label((i % 6) as u128);
            t.primary_topic = label((i / 6 % 5) as u128);
        }
        layout(&mut teams, &[]);
        let positions: Vec<_> = teams.iter().map(|t| (t.x, t.y)).collect();
        // 每组围绕排名第一的团队向四个象限展开。
        for (i, &(x, y)) in positions[..6].iter().enumerate() {
            let group = positions[i..].iter().step_by(6);
            for (dx, dy) in [(1., 1.), (1., -1.), (-1., 1.), (-1., -1.)] {
                assert!(
                    group
                        .clone()
                        .any(|&(a, b)| (a - x) * dx > 0.1 && (b - y) * dy > 0.1)
                );
            }
        }
        for t in &mut teams {
            t.primary_topic = t.primary_org.clone();
            t.primary_org = label(1);
        }
        layout(&mut teams, &[]);
        for (t, original) in teams.iter().zip(positions) {
            assert_eq!((t.x, t.y), original);
        }
    }

    #[test]
    fn layout_bounds_work_for_large_atlases() {
        let mut teams = summaries(60_000);
        for (i, t) in teams[..MAX_TEAMS].iter_mut().enumerate() {
            t.primary_org = Some(Label {
                id: Uuid::from_u128((i % 6) as u128),
                name: String::new(),
            });
        }
        let links = vec![TeamEdge {
            source_team_id: teams[0].team_id,
            target_team_id: teams[3500].team_id,
            in_backbone: true,
            paper_ids: vec![1],
        }];
        let started = std::time::Instant::now();
        layout(&mut teams, &links);
        let elapsed = started.elapsed();
        let budget_ms = if cfg!(debug_assertions) { 1_000 } else { 150 };
        assert!(
            elapsed < std::time::Duration::from_millis(budget_ms),
            "布局耗时 {elapsed:?}"
        );
        assert_disjoint(&teams[..MAX_TEAMS]);
        assert!(teams[3500..].iter().all(|t| {
            let r = (t.x / WIDTH).hypot(t.y);
            (0.9..=1.).contains(&r)
        }));
        let last = (teams[59999].x, teams[59999].y);
        layout(&mut teams, &[]);
        assert_eq!(last, (teams[59999].x, teams[59999].y));
    }

    #[test]
    fn widescreen_layout_separates_two_thousand_discs() {
        let mut teams = summaries(2000);
        let links: Vec<_> = (1..2000)
            .map(|i| TeamEdge {
                source_team_id: teams[i / 2].team_id,
                target_team_id: teams[i].team_id,
                in_backbone: true,
                paper_ids: vec![1],
            })
            .collect();
        let started = std::time::Instant::now();
        layout(&mut teams, &links);
        let elapsed = started.elapsed();
        let budget_ms = if cfg!(debug_assertions) { 1_000 } else { 100 };
        assert!(
            elapsed < std::time::Duration::from_millis(budget_ms),
            "布局耗时 {elapsed:?}"
        );
        assert_disjoint(&teams);
    }

    fn assert_disjoint(teams: &[TeamSummary]) {
        let radius = |t: &TeamSummary| 0.008 + 0.022 * (t.member_count as f64).ln();
        let scale =
            (RADIUS_SQUARE_BUDGET / teams.iter().map(|t| radius(t).powi(2)).sum::<f64>()).sqrt();
        for (i, t) in teams.iter().enumerate() {
            assert!(t.x.abs() <= WIDTH && t.y.abs() <= 1.);
            for u in &teams[..i] {
                assert!((t.x - u.x).hypot(t.y - u.y) + 1e-12 >= (radius(t) + radius(u)) * scale);
            }
        }
    }
}
