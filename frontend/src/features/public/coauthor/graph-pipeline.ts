import Graph from 'graphology'
import louvain from 'graphology-communities-louvain'
import forceAtlas2 from 'graphology-layout-forceatlas2'
import noverlap from 'graphology-layout-noverlap'

/**
 * Editorial Mineral Palette for Academic Community & Structural Coloring
 */
export const MINERAL_PALETTE = [
  '#0f5142', // Community 1 / Brand Deep Forest Emerald
  '#2b5b84', // Community 2 / Oxford Slate Blue
  '#9e6324', // Community 3 / Muted Raw Sienna
  '#674a78', // Community 4 / Restrained Aubergine
  '#257373', // Community 5 / Pine Verdigris
  '#994444', // Community 6 / Venetian Terracotta
] as const

/**
 * Expanded 12-Hue Editorial Mineral / Academic Atlas Palette for Level 0 Team Super-Graph
 * & Multi-Category Semantic Coloring (high contrast on #f8faf9 canvas with white node borders).
 */
export const SUPERGRAPH_PALETTE = [
  '#0f5142', // 1. Deep Forest Emerald
  '#2b5b84', // 2. Oxford Slate Blue
  '#9e6324', // 3. Muted Raw Sienna
  '#674a78', // 4. Restrained Aubergine
  '#257373', // 5. Pine Verdigris
  '#994444', // 6. Venetian Terracotta
  '#394b85', // 7. Cobalt Indigo
  '#5b6e2d', // 8. Olive Moss
  '#b57c1e', // 9. Ochre Amber
  '#7a4b63', // 10. Plum Slate
  '#2e6b7e', // 11. Teal Slate
  '#784c33', // 12. Burnt Umber
] as const

export const SUPERGRAPH_OTHER_COLOR = '#8a9690'
export const SUPERGRAPH_OTHER_KEY = '__other__'
export const BRIDGE_HIGHLIGHT_COLOR = '#b45309'

/**
 * 4-step sequential ink-teal / warm-amber intensity ramp for cross-team `bridge_degree`.
 */
export const BRIDGE_DEGREE_PALETTE = [
  { key: 'bridge:0', label: '独立团队 (0)', color: '#94a39e', min: 0, max: 0 },
  { key: 'bridge:1-2', label: '弱跨团连接 (1–2)', color: '#3b7a75', min: 1, max: 2 },
  { key: 'bridge:3-7', label: '活跃桥梁团 (3–7)', color: '#1b5678', min: 3, max: 7 },
  { key: 'bridge:8+', label: '核心枢纽团 (8+)', color: '#b45309', min: 8, max: Number.POSITIVE_INFINITY },
] as const

export const MINOR_CLUSTER_COLOR = '#7c8b85'
export const SAME_ORG_COLOR = '#1f6f5b'
export const CROSS_ORG_COLOR = '#2b5b84'
export const CENTER_NODE_COLOR = '#0f5142'

export type EgoLayoutMode = 'cluster' | 'orbit'
export type EgoColorMode = 'org' | 'community'
export type BackboneMode = 'core' | 'strict' | 'all'
export type TeamColorMode = 'auto' | 'topic' | 'org' | 'bridge'
export type ChordMode = 'backbone' | 'all' | 'hidden'
export type LabelDensityMode = 'sparse' | 'balanced' | 'dense'

export interface TeamLegendItem {
  key: string
  label: string
  color: string
  count: number
  scholarCount: number
}

export interface TeamSuperGraphLeaderInput {
  scholar_id: string
  name: string
  affiliation: string | null
  paper_count: number
  internal_degree: number
}

export interface TeamSuperGraphNodeInput {
  team_id: string
  title: string
  member_count: number
  paper_count: number
  bridge_degree: number
  primary_topic: { id: string; name: string } | null
  primary_org: { id: string; name: string } | null
  leaders: TeamSuperGraphLeaderInput[]
  x: number
  y: number
}

export interface TeamSuperGraphEdgeInput {
  source_team_id: string
  target_team_id: string
  weight: number
  in_backbone: boolean
}

export interface TeamDetailBridgeTeamInput {
  team_id: string
  title: string
  weight: number
}

export interface TeamDetailScholarInput {
  id: string
  name: string
  affiliation: string | null
  degree: number
  paper_count: number
  is_leader: boolean
  bridge_teams: TeamDetailBridgeTeamInput[]
}

export interface TeamDetailEdgeInput {
  source_id: string
  target_id: string
  weight: number
}

export type CoauthorNodeRole =
  | 'center'
  | 'collaborator'
  | 'hub'
  | 'member'
  | 'path'
  | 'context'
  | 'team'

export type CoauthorEdgeKind =
  | 'center'
  | 'chord'
  | 'core'
  | 'weak'
  | 'path'
  | 'context'

export interface PipelineScholarInput {
  id: string
  name: string
  affiliation?: string | null
}

export interface PipelineCollaboratorInput extends PipelineScholarInput {
  collaboration_count: number
  latest_year?: number | null
}

export interface PipelineOverviewNodeInput extends PipelineScholarInput {
  degree: number
  paper_count: number
}

export interface PipelineEdgeInput {
  source_id: string
  target_id: string
  weight: number
}

export interface EgoPipelineInput {
  center: PipelineScholarInput
  collaborators: PipelineCollaboratorInput[]
  edges: PipelineEdgeInput[]
  layoutMode: EgoLayoutMode
  colorMode: EgoColorMode
}

export interface OverviewPipelineInput {
  nodes: PipelineOverviewNodeInput[]
  edges: PipelineEdgeInput[]
}

export interface PathPipelineInput {
  pathNodes: PipelineScholarInput[]
  pathEdges: PipelineEdgeInput[]
  contextNodes?: PipelineScholarInput[]
  contextEdges?: PipelineEdgeInput[]
}

export interface TeamSuperGraphPipelineInput {
  teams: ReadonlyArray<TeamSuperGraphNodeInput>
  edges: ReadonlyArray<TeamSuperGraphEdgeInput>
  resolvedDefaultColorBy?: 'topic' | 'org'
  viewport?: { width: number; height: number }
}

export interface TeamDetailPipelineInput {
  teamTitle: string
  nodes: ReadonlyArray<TeamDetailScholarInput>
  edges: ReadonlyArray<TeamDetailEdgeInput>
  viewport?: { width: number; height: number }
}

export interface CoauthorNodeAttrs {
  x: number
  y: number
  size: number
  baseSize?: number
  label: string
  fullTitle?: string
  shortLabel?: string
  color: string
  borderColor: string
  borderSize: number
  type: 'border'
  forceLabel?: boolean
  zIndex?: number
  fixed?: boolean
  scholarId: string
  affiliation: string
  role: CoauthorNodeRole
  communityId: number
  communityColor?: string
  communityLabel?: string
  communityKey?: string
  weightToCenter?: number
  degree: number
  paperCount?: number
  latestYear?: number
  sameOrg?: boolean
  hiddenInStrict?: boolean
  kind?: 'scholar' | 'team'
  isLeader?: boolean
  memberCount?: number
  bridgeDegree?: number
  rankIndex?: number
  topicKey?: string
  topicLabel?: string
  orgKey?: string
  orgLabel?: string
  bridgeKey?: string
  topicColor?: string
  orgColor?: string
  bridgeColor?: string
  defaultColorBy?: 'topic' | 'org'
  isBridgeScholar?: boolean
  bridgeTeamCount?: number
  bridgeTeamTitles?: string[]
  leadersPreview?: string
}

export interface CoauthorEdgeAttrs {
  size: number
  color: string
  label?: string
  forceLabel?: boolean
  zIndex?: number
  sourceId: string
  targetId: string
  sourceName: string
  targetName: string
  weight: number
  kind: CoauthorEdgeKind
  inBackboneCore: boolean
  inBackbone?: boolean
  isTeamEdge?: boolean
  hopIndex?: number
}

export type CoauthorGraph = Graph<CoauthorNodeAttrs, CoauthorEdgeAttrs>

export interface CommunitySummary {
  id: number
  color: string
  memberCount: number
  edgeCount: number
  leaders: Array<{ id: string; name: string }>
  nodeIds: string[]
  title: string
  isMinor?: boolean
}

export interface EgoGraphStats {
  collaboratorCount: number
  chordEdgeCount: number
  sameOrgCount: number
  crossOrgCount: number
}

export interface EgoGraphResult {
  graph: CoauthorGraph
  communities: CommunitySummary[]
  stats: EgoGraphStats
}

export interface OverviewGraphResult {
  graph: CoauthorGraph
  communities: CommunitySummary[]
  backboneEdgeCount: number
  strictEdgeCount: number
  strictVisibleNodeIds: string[]
}

export interface PathGraphResult {
  graph: CoauthorGraph
}

export interface TeamSuperGraphStats {
  totalTeams: number
  totalEdges: number
  backboneEdges: number
  maxWeight: number
  maxMemberCount: number
}

export interface TeamSuperGraphResult {
  graph: CoauthorGraph
  defaultColorBy: 'topic' | 'org'
  legends: {
    topic: TeamLegendItem[]
    org: TeamLegendItem[]
    bridge: TeamLegendItem[]
  }
  stats: TeamSuperGraphStats
}

export interface TeamDetailGraphStats {
  memberCount: number
  edgeCount: number
  backboneEdgeCount: number
  bridgeScholarCount: number
  leaderCount: number
  maxWeight: number
}

export interface TeamDetailGraphResult {
  graph: CoauthorGraph
  communities: CommunitySummary[]
  legends: {
    community: TeamLegendItem[]
    org: TeamLegendItem[]
  }
  stats: TeamDetailGraphStats
}

const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5))
const SIGMA_STAGE_PADDING = 38
const OVERVIEW_TARGET_ASPECT = 1.75
const EGO_TARGET_ASPECT = 1.42

/**
 * Mirrors Sigma v3's exact `getCorrectionRatio(viewportDimensions, graphDimensions)`
 * from `sigma/dist/normalization-*.esm.js`.
 */
function computeSigmaCorrectionRatio(
  stageW: number,
  stageH: number,
  graphW: number,
  graphH: number,
): number {
  const viewportRatio = stageH / stageW
  const graphRatio = graphH / graphW
  if ((viewportRatio < 1 && graphRatio > 1) || (viewportRatio > 1 && graphRatio < 1)) {
    return 1
  }
  return Math.min(
    Math.max(graphRatio, 1 / graphRatio),
    Math.max(1 / viewportRatio, viewportRatio),
  )
}

/**
 * Exact CSS-pixel-per-graph-unit multiplier (`sigma.getGraphToViewportRatio()`)
 * at default camera `{ x: 0.5, y: 0.5, angle: 0, ratio: 1 }`.
 */
function computeSigmaPxPerUnit(
  graphW: number,
  graphH: number,
  stageW: number,
  stageH: number,
  padding = SIGMA_STAGE_PADDING,
): number {
  const safeGW = graphW > 0 ? graphW : 1
  const safeGH = graphH > 0 ? graphH : 1
  const smallestDim = Math.max(1, Math.min(stageW, stageH) - 2 * padding)
  const normRatio = Math.max(safeGW, safeGH)
  const correction = computeSigmaCorrectionRatio(stageW, stageH, safeGW, safeGH)
  return (smallestDim * correction) / normRatio
}

/**
 * Conservative CSS-pixel-per-graph-unit multiplier across reference desktop widescreen stages:
 * - `1141 x 589` (production 1512x712 widescreen stage)
 * - `1140 x 580` (standard widescreen verification stage)
 * - `1036 x 586` (~960 x 510 inner stage reference)
 */
function computeConservativePxPerUnit(graphW: number, graphH: number): number {
  return Math.min(
    computeSigmaPxPerUnit(graphW, graphH, 1141, 589, SIGMA_STAGE_PADDING),
    computeSigmaPxPerUnit(graphW, graphH, 1140, 580, SIGMA_STAGE_PADDING),
    computeSigmaPxPerUnit(graphW, graphH, 1036, 586, SIGMA_STAGE_PADDING),
  )
}

function normalizeZero(v: number): number {
  return Object.is(v, -0) || Math.abs(v) < 1e-12 ? 0 : v
}

function compareCodePoint(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0
}

function cleanAffiliation(raw?: string | null): string {
  return (raw ?? '').trim()
}

function normalizeAffiliationKey(raw?: string | null): string {
  return cleanAffiliation(raw).toLowerCase().replace(/\s+/g, ' ')
}

function formatCommunityTitle(
  leaders: ReadonlyArray<{ id: string; name: string }>,
  memberCount: number,
): string {
  if (leaders.length === 0) return '独立学者'
  if (leaders.length === 1) {
    return memberCount > 1 ? `${leaders[0]!.name} 等` : leaders[0]!.name
  }
  const topPair = `${leaders[0]!.name}、${leaders[1]!.name}`
  return memberCount > 2 ? `${topPair} 等` : topPair
}

function blendHexColors(hexA: string, hexB: string, ratioA: number): string {
  const parse = (hex: string): [number, number, number] => {
    const cleaned = hex.replace('#', '')
    const num = Number.parseInt(cleaned, 16)
    return [(num >> 16) & 255, (num >> 8) & 255, num & 255]
  }
  const [r1, g1, b1] = parse(hexA)
  const [r2, g2, b2] = parse(hexB)
  const t = Math.min(1, Math.max(0, ratioA))
  const r = Math.round(r1 * t + r2 * (1 - t))
  const g = Math.round(g1 * t + g2 * (1 - t))
  const b = Math.round(b1 * t + b2 * (1 - t))
  return `#${[r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('')}`
}

/**
 * Canonical undirected edge key: `minId|maxId`
 */
export function canonicalEdgeKey(a: string, b: string): string {
  return a < b ? `${a}|${b}` : `${b}|${a}`
}

/**
 * Smooth logarithmic normalizer t(w) in [0, 1].
 * Returns 0.5 when minVal === maxVal.
 */
export function createLogScaler(minVal: number, maxVal: number): (val: number) => number {
  const lo = Math.max(0, Number.isFinite(minVal) ? minVal : 0)
  const hi = Math.max(lo, Number.isFinite(maxVal) ? maxVal : lo)
  if (hi <= lo) {
    return () => 0.5
  }
  const logLo = Math.log1p(lo)
  const logSpan = Math.log1p(hi) - logLo
  if (logSpan <= 1e-9) {
    return () => 0.5
  }
  return (val: number): number => {
    const safeVal = Number.isFinite(val) ? val : lo
    const clamped = Math.min(hi, Math.max(lo, safeVal))
    const norm = (Math.log1p(clamped) - logLo) / logSpan
    return Math.min(1, Math.max(0, norm))
  }
}

interface NormalizedEdgeRecord {
  key: string
  sourceId: string
  targetId: string
  weight: number
}

function deduplicateUndirectedEdges(
  validNodeIds: ReadonlySet<string>,
  edges: ReadonlyArray<PipelineEdgeInput>,
): NormalizedEdgeRecord[] {
  const byKey = new Map<string, NormalizedEdgeRecord>()
  for (const edge of edges) {
    if (!edge.source_id || !edge.target_id || edge.source_id === edge.target_id) {
      continue
    }
    if (
      validNodeIds.size > 0 &&
      (!validNodeIds.has(edge.source_id) || !validNodeIds.has(edge.target_id))
    ) {
      continue
    }
    const weight = Math.max(1, Number.isFinite(edge.weight) ? edge.weight : 1)
    const key = canonicalEdgeKey(edge.source_id, edge.target_id)
    const [u, v] =
      edge.source_id < edge.target_id
        ? [edge.source_id, edge.target_id]
        : [edge.target_id, edge.source_id]
    const existing = byKey.get(key)
    if (!existing || weight > existing.weight) {
      byKey.set(key, { key, sourceId: u, targetId: v, weight })
    }
  }
  return Array.from(byKey.values()).sort((a, b) => compareCodePoint(a.key, b.key))
}

/**
 * Computes pure Kruskal Maximum Spanning Forest (sorted by weight DESC, canonicalKey ASC)
 * without automatically adding redundant weight >= 2 cycle edges.
 */
export function computeMsfEdgeKeys(
  nodes: ReadonlyArray<{ id: string }>,
  edges: ReadonlyArray<PipelineEdgeInput>,
): Set<string> {
  const nodeIds = new Set<string>()
  for (const n of nodes) {
    if (n.id) nodeIds.add(n.id)
  }
  if (nodeIds.size === 0) {
    for (const e of edges) {
      if (e.source_id) nodeIds.add(e.source_id)
      if (e.target_id) nodeIds.add(e.target_id)
    }
  }

  const deduped = deduplicateUndirectedEdges(nodeIds, edges)
  const sorted = [...deduped].sort((a, b) => {
    if (b.weight !== a.weight) return b.weight - a.weight
    return compareCodePoint(a.key, b.key)
  })

  const parent = new Map<string, string>()
  const rank = new Map<string, number>()
  for (const id of nodeIds) {
    parent.set(id, id)
    rank.set(id, 0)
  }

  const find = (x: string): string => {
    let root = x
    while (parent.get(root) !== root) {
      const p = parent.get(root)
      if (!p) break
      root = p
    }
    let curr = x
    while (curr !== root) {
      const next = parent.get(curr)
      if (!next) break
      parent.set(curr, root)
      curr = next
    }
    return root
  }

  const union = (a: string, b: string): boolean => {
    const ra = find(a)
    const rb = find(b)
    if (ra === rb) return false
    const rankA = rank.get(ra) ?? 0
    const rankB = rank.get(rb) ?? 0
    if (rankA < rankB) {
      parent.set(ra, rb)
    } else if (rankA > rankB) {
      parent.set(rb, ra)
    } else {
      parent.set(rb, ra)
      rank.set(ra, rankA + 1)
    }
    return true
  }

  const msf = new Set<string>()
  for (const e of sorted) {
    if (union(e.sourceId, e.targetId)) {
      msf.add(e.key)
    }
  }
  return msf
}

/**
 * Computes Maximum Spanning Forest (Kruskal sorted by weight DESC, canonicalKey ASC)
 * unioned with every edge having weight >= 2.
 */
export function computeBackboneEdgeKeys(
  nodes: ReadonlyArray<{ id: string }>,
  edges: ReadonlyArray<PipelineEdgeInput>,
): Set<string> {
  const nodeIds = new Set<string>()
  for (const n of nodes) {
    if (n.id) nodeIds.add(n.id)
  }
  if (nodeIds.size === 0) {
    for (const e of edges) {
      if (e.source_id) nodeIds.add(e.source_id)
      if (e.target_id) nodeIds.add(e.target_id)
    }
  }

  const deduped = deduplicateUndirectedEdges(nodeIds, edges)
  const sorted = [...deduped].sort((a, b) => {
    if (b.weight !== a.weight) return b.weight - a.weight
    return compareCodePoint(a.key, b.key)
  })

  const parent = new Map<string, string>()
  const rank = new Map<string, number>()
  for (const id of nodeIds) {
    parent.set(id, id)
    rank.set(id, 0)
  }

  const find = (x: string): string => {
    let root = x
    while (parent.get(root) !== root) {
      const p = parent.get(root)
      if (!p) break
      root = p
    }
    let curr = x
    while (curr !== root) {
      const next = parent.get(curr)
      if (!next) break
      parent.set(curr, root)
      curr = next
    }
    return root
  }

  const union = (a: string, b: string): boolean => {
    const ra = find(a)
    const rb = find(b)
    if (ra === rb) return false
    const rankA = rank.get(ra) ?? 0
    const rankB = rank.get(rb) ?? 0
    if (rankA < rankB) {
      parent.set(ra, rb)
    } else if (rankA > rankB) {
      parent.set(rb, ra)
    } else {
      parent.set(rb, ra)
      rank.set(ra, rankA + 1)
    }
    return true
  }

  const backbone = new Set<string>()
  for (const e of sorted) {
    const inMsf = union(e.sourceId, e.targetId)
    if (inMsf || e.weight >= 2) {
      backbone.add(e.key)
    }
  }

  return backbone
}

/**
 * Mutates Ego graph node colors cleanly when switching between 'org' and 'community'
 * without re-running layout.
 */
export function applyEgoColorMode(graph: CoauthorGraph, colorMode: EgoColorMode): void {
  graph.forEachNode((nodeId, attrs) => {
    if (attrs.role === 'center') {
      graph.setNodeAttribute(nodeId, 'color', CENTER_NODE_COLOR)
      return
    }
    if (colorMode === 'org') {
      graph.setNodeAttribute(nodeId, 'color', attrs.sameOrg ? SAME_ORG_COLOR : CROSS_ORG_COLOR)
    } else {
      graph.setNodeAttribute(nodeId, 'color', attrs.communityColor ?? MINOR_CLUSTER_COLOR)
    }
  })
}

/**
 * Places items within a sector symmetrically so the top-ranked member sits near the sector center.
 */
function orderSymmetrically<T>(sortedDesc: ReadonlyArray<T>): T[] {
  const left: T[] = []
  const right: T[] = []
  sortedDesc.forEach((item, idx) => {
    if (idx % 2 === 0) {
      right.push(item)
    } else {
      left.unshift(item)
    }
  })
  return [...left, ...right]
}

/**
 * Builds deterministic Ego collaboration network around a focal scholar.
 */
export function buildEgoGraph(input: EgoPipelineInput): EgoGraphResult {
  const graph: CoauthorGraph = new Graph<CoauthorNodeAttrs, CoauthorEdgeAttrs>({
    type: 'undirected',
    multi: false,
    allowSelfLoops: false,
  })

  const centerId = input.center.id
  const centerName = input.center.name.trim() || centerId
  const centerAff = cleanAffiliation(input.center.affiliation)
  const centerAffKey = normalizeAffiliationKey(input.center.affiliation)

  // Deduplicate collaborators cleanly (excluding center if present)
  const collabById = new Map<string, PipelineCollaboratorInput>()
  for (const c of input.collaborators) {
    if (!c.id || c.id === centerId) continue
    const prev = collabById.get(c.id)
    if (!prev || c.collaboration_count > prev.collaboration_count) {
      collabById.set(c.id, c)
    }
  }
  const collaborators = Array.from(collabById.values()).sort((a, b) => compareCodePoint(a.id, b.id))

  const allNodeIds = new Set<string>([centerId, ...collaborators.map((c) => c.id)])
  const dedupedEdges = deduplicateUndirectedEdges(allNodeIds, input.edges)

  // Ensure every collaborator has an explicit center edge with weight >= collaboration_count
  const edgeMap = new Map<string, NormalizedEdgeRecord>()
  for (const e of dedupedEdges) {
    edgeMap.set(e.key, e)
  }
  const weightToCenterMap = new Map<string, number>()
  for (const c of collaborators) {
    const key = canonicalEdgeKey(centerId, c.id)
    const existing = edgeMap.get(key)
    const collabCount = Math.max(
      1,
      Number.isFinite(c.collaboration_count) ? c.collaboration_count : 1,
    )
    const weight = existing ? Math.max(existing.weight, collabCount) : collabCount
    const [u, v] = centerId < c.id ? [centerId, c.id] : [c.id, centerId]
    edgeMap.set(key, { key, sourceId: u, targetId: v, weight })
    weightToCenterMap.set(c.id, weight)
  }

  const allEdges = Array.from(edgeMap.values()).sort((a, b) => compareCodePoint(a.key, b.key))
  const centerEdges = allEdges.filter((e) => e.sourceId === centerId || e.targetId === centerId)
  const chordEdges = allEdges.filter((e) => e.sourceId !== centerId && e.targetId !== centerId)

  // Build partner-only subgraph (excluding center) for Louvain sub-team detection
  const partnerGraph = new Graph<{ label: string }, { weight: number }>({
    type: 'undirected',
    multi: false,
    allowSelfLoops: false,
  })
  for (const c of collaborators) {
    partnerGraph.addNode(c.id, { label: c.name })
  }
  for (const e of chordEdges) {
    partnerGraph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, { weight: e.weight })
  }

  const rawCommByNode = new Map<string, number>()
  if (partnerGraph.order > 0 && partnerGraph.size > 0) {
    const mapping = louvain(partnerGraph, {
      getEdgeWeight: 'weight',
      randomWalk: false,
    })
    for (const c of collaborators) {
      rawCommByNode.set(c.id, mapping[c.id] ?? 0)
    }
  } else {
    collaborators.forEach((c, idx) => {
      rawCommByNode.set(c.id, idx)
    })
  }

  // Group collaborators into raw communities and sort deterministically:
  // (memberCount DESC, maxWeight DESC, firstId ASC)
  const rawGroups = new Map<number, PipelineCollaboratorInput[]>()
  for (const c of collaborators) {
    const cid = rawCommByNode.get(c.id) ?? 0
    const list = rawGroups.get(cid)
    if (list) list.push(c)
    else rawGroups.set(cid, [c])
  }

  const sortedGroups = Array.from(rawGroups.values())
    .map((members) => {
      const byIdAsc = [...members].sort((a, b) => compareCodePoint(a.id, b.id))
      const byStrengthDesc = [...members].sort((a, b) => {
        const wa = weightToCenterMap.get(a.id) ?? a.collaboration_count
        const wb = weightToCenterMap.get(b.id) ?? b.collaboration_count
        if (wb !== wa) return wb - wa
        const da = partnerGraph.degree(a.id)
        const db = partnerGraph.degree(b.id)
        if (db !== da) return db - da
        return compareCodePoint(a.id, b.id)
      })
      const maxWeight = byStrengthDesc.reduce(
        (acc, m) => Math.max(acc, weightToCenterMap.get(m.id) ?? m.collaboration_count),
        0,
      )
      return {
        membersByStrength: byStrengthDesc,
        firstId: byIdAsc[0]?.id ?? '',
        maxWeight,
      }
    })
    .sort((a, b) => {
      if (b.membersByStrength.length !== a.membersByStrength.length) {
        return b.membersByStrength.length - a.membersByStrength.length
      }
      if (b.maxWeight !== a.maxWeight) return b.maxWeight - a.maxWeight
      return compareCodePoint(a.firstId, b.firstId)
    })

  // Assign 1-based community IDs and mineral colors
  const communities: CommunitySummary[] = []
  const nodeCommMeta = new Map<
    string,
    { communityId: number; communityColor: string; communityLabel: string }
  >()

  const hasMultiMemberSubteam = sortedGroups.some((g) => g.membersByStrength.length >= 2)

  sortedGroups.forEach((group, idx) => {
    const communityId = idx + 1
    const memberCount = group.membersByStrength.length
    const isMajor =
      idx < MINERAL_PALETTE.length &&
      (memberCount >= 2 ||
        (!hasMultiMemberSubteam && sortedGroups.length <= MINERAL_PALETTE.length))
    const color = isMajor ? (MINERAL_PALETTE[idx] ?? MINOR_CLUSTER_COLOR) : MINOR_CLUSTER_COLOR
    const memberSet = new Set(group.membersByStrength.map((m) => m.id))
    let internalEdges = 0
    for (const e of chordEdges) {
      if (memberSet.has(e.sourceId) && memberSet.has(e.targetId)) {
        internalEdges += 1
      }
    }
    const leaders = group.membersByStrength.slice(0, 3).map((m) => ({
      id: m.id,
      name: m.name.trim() || m.id,
    }))
    const title = formatCommunityTitle(leaders, memberCount)
    const nodeIds = group.membersByStrength.map((m) => m.id)

    communities.push({
      id: communityId,
      color,
      memberCount,
      edgeCount: internalEdges,
      leaders,
      nodeIds,
      title,
      isMinor: !isMajor,
    })

    for (const m of group.membersByStrength) {
      nodeCommMeta.set(m.id, {
        communityId,
        communityColor: color,
        communityLabel: title,
      })
    }
  })

  // Scalers for collaborator sizes and edge thicknesses
  const weightsToCenter = collaborators.map((c) => weightToCenterMap.get(c.id) ?? 1)
  const minCollabW = weightsToCenter.length > 0 ? Math.min(...weightsToCenter) : 1
  const maxCollabW = weightsToCenter.length > 0 ? Math.max(...weightsToCenter) : 1
  const collabSizeScaler = createLogScaler(minCollabW, maxCollabW)

  const chordWeights = chordEdges.map((e) => e.weight)
  const minChordW = chordWeights.length > 0 ? Math.min(...chordWeights) : 1
  const maxChordW = chordWeights.length > 0 ? Math.max(...chordWeights) : 1
  const chordSizeScaler = createLogScaler(minChordW, maxChordW)

  // Only center scholar bypasses Sigma's collision grid; Sigma natively prioritizes
  // collaborator labels by node size without overlap!
  const forcedLabelIds = new Set<string>([centerId])
  const centerNodeSize = 13.5

  // Compute deterministic widescreen (~1.42 : 1) elliptical sector coordinates grouped by sub-team community
  const initialCoords = new Map<string, { x: number; y: number }>()
  initialCoords.set(centerId, { x: 0, y: 0 })

  const totalCollabs = collaborators.length
  if (totalCollabs > 0) {
    const groupCount = sortedGroups.length
    const gapPerGroup = groupCount > 1 ? Math.min(0.09, (Math.PI * 0.36) / groupCount) : 0
    const usableAngle = Math.PI * 2 - gapPerGroup * groupCount
    let currentAngle = -Math.PI / 2
    let globalOrderIdx = 0

    for (const group of sortedGroups) {
      const count = group.membersByStrength.length
      const sectorSpan = (count / totalCollabs) * usableAngle
      const orderedMembers = orderSymmetrically(group.membersByStrength)

      orderedMembers.forEach((member, localIdx) => {
        const frac = count === 1 ? 0.5 : (localIdx + 0.5) / count
        const theta = currentAngle + frac * sectorSpan
        const w = weightToCenterMap.get(member.id) ?? 1
        const t = collabSizeScaler(w)
        // Stronger collaborators orbit closer to center on a sleek ~1.42:1 widescreen ellipse
        const u = 1 - t * 0.56
        const stagger = (globalOrderIdx % 2 === 0 ? 1 : -1) * 13 + ((globalOrderIdx % 3) - 1) * 6
        const ry = Math.max(66, 70 + (165 - 70) * u + stagger)
        const rx = Math.max(88, ry * EGO_TARGET_ASPECT)
        initialCoords.set(member.id, {
          x: rx * Math.cos(theta),
          y: ry * Math.sin(theta),
        })
        globalOrderIdx += 1
      })

      currentAngle += sectorSpan + gapPerGroup
    }
  }

  // Add center node
  graph.addNode(centerId, {
    x: 0,
    y: 0,
    size: centerNodeSize,
    baseSize: centerNodeSize,
    label: centerName,
    color: CENTER_NODE_COLOR,
    borderColor: '#ffffff',
    borderSize: 0.18,
    type: 'border',
    forceLabel: true,
    zIndex: 20,
    fixed: true,
    scholarId: centerId,
    affiliation: centerAff,
    role: 'center',
    kind: 'scholar',
    communityId: 0,
    communityColor: CENTER_NODE_COLOR,
    communityLabel: '核心学者',
    degree: 0,
    sameOrg: true,
    hiddenInStrict: false,
  })

  let sameOrgCount = 0
  let crossOrgCount = 0
  const nameById = new Map<string, string>([[centerId, centerName]])

  for (const c of collaborators) {
    const cName = c.name.trim() || c.id
    nameById.set(c.id, cName)
    const cAff = cleanAffiliation(c.affiliation)
    const cAffKey = normalizeAffiliationKey(c.affiliation)
    const sameOrg = centerAffKey.length > 0 && cAffKey.length > 0 && centerAffKey === cAffKey
    if (sameOrg) sameOrgCount += 1
    else crossOrgCount += 1

    const w = weightToCenterMap.get(c.id) ?? 1
    const t = Math.pow(collabSizeScaler(w), 1.12)
    const size = Number((4.5 + t * (10.2 - 4.5)).toFixed(2))
    const coords = initialCoords.get(c.id) ?? { x: 110, y: 0 }
    const comm = nodeCommMeta.get(c.id)
    const isForced = forcedLabelIds.has(c.id)

    graph.addNode(c.id, {
      x: coords.x,
      y: coords.y,
      size,
      baseSize: size,
      label: cName,
      color: sameOrg ? SAME_ORG_COLOR : CROSS_ORG_COLOR,
      borderColor: '#ffffff',
      borderSize: 0.14,
      type: 'border',
      forceLabel: isForced,
      zIndex: isForced ? 8 : 4,
      fixed: false,
      scholarId: c.id,
      affiliation: cAff,
      role: 'collaborator',
      kind: 'scholar',
      communityId: comm?.communityId ?? 1,
      communityColor: comm?.communityColor ?? MINOR_CLUSTER_COLOR,
      communityLabel: comm?.communityLabel,
      communityKey: `comm:${comm?.communityId ?? 1}`,
      weightToCenter: w,
      degree: 0,
      latestYear: c.latest_year ?? undefined,
      sameOrg,
      hiddenInStrict: false,
    })
  }

  // Partner-only spanning forest + strong chords.
  // For dense mega-paper cliques (>80 chords), keep only the spanning forest + top chords
  // in the resting backbone so 400+ clique lines never obscure the center collaboration rays;
  // hovering any scholar still illuminates all of their incident chords on demand.
  const denseChords = chordEdges.length > 80
  let partnerBackboneKeys: Set<string>
  if (denseChords) {
    // Pure Kruskal MSF on partner-only graph (at most N-1 edges)
    const sorted = [...chordEdges].sort((a, b) =>
      b.weight !== a.weight ? b.weight - a.weight : compareCodePoint(a.key, b.key),
    )
    const parent = new Map<string, string>()
    for (const c of collaborators) parent.set(c.id, c.id)
    const find = (x: string): string => {
      let cur = x
      while (parent.get(cur) !== cur) cur = parent.get(cur) ?? cur
      let p = x
      while (parent.get(p) !== cur) {
        const next = parent.get(p) ?? cur
        parent.set(p, cur)
        p = next
      }
      return cur
    }
    partnerBackboneKeys = new Set<string>()
    for (const e of sorted) {
      const ra = find(e.sourceId)
      const rb = find(e.targetId)
      if (ra !== rb) {
        parent.set(ra, rb)
        partnerBackboneKeys.add(e.key)
      }
    }
  } else {
    partnerBackboneKeys = computeBackboneEdgeKeys(
      collaborators.map((c) => ({ id: c.id })),
      chordEdges.map((e) => ({ source_id: e.sourceId, target_id: e.targetId, weight: e.weight })),
    )
  }

  for (const e of centerEdges) {
    const t = collabSizeScaler(e.weight)
    const size = Number((1.1 + t * (3.6 - 1.1)).toFixed(2))
    graph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, {
      size,
      color: '#3f7a6c',
      zIndex: 3,
      sourceId: e.sourceId,
      targetId: e.targetId,
      sourceName: nameById.get(e.sourceId) ?? e.sourceId,
      targetName: nameById.get(e.targetId) ?? e.targetId,
      weight: e.weight,
      kind: 'center',
      inBackboneCore: true,
      inBackbone: true,
    })
  }

  for (const e of chordEdges) {
    const t = chordSizeScaler(e.weight)
    const isPartnerBackbone = partnerBackboneKeys.has(e.key)
    const size = Number(
      (denseChords && !isPartnerBackbone ? 0.5 : 0.5 + t * (1.6 - 0.5)).toFixed(2),
    )
    graph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, {
      size,
      color: denseChords && !isPartnerBackbone ? '#e4ebe8' : '#c4d0cc',
      zIndex: isPartnerBackbone ? 2 : 1,
      sourceId: e.sourceId,
      targetId: e.targetId,
      sourceName: nameById.get(e.sourceId) ?? e.sourceId,
      targetName: nameById.get(e.targetId) ?? e.targetId,
      weight: e.weight,
      kind: 'chord',
      inBackboneCore: isPartnerBackbone,
      inBackbone: isPartnerBackbone,
    })
  }

  // Update exact degrees and strict visibility flags
  const strictNodes = new Set<string>([centerId])
  graph.forEachEdge((_edge, attrs, source, target) => {
    if (attrs.weight >= 2) {
      strictNodes.add(source)
      strictNodes.add(target)
    }
  })
  graph.forEachNode((nodeId) => {
    graph.setNodeAttribute(nodeId, 'degree', graph.degree(nodeId))
    graph.setNodeAttribute(nodeId, 'hiddenInStrict', !strictNodes.has(nodeId))
  })

  // Apply chosen deterministic layout mode with pixel-calibrated widescreen normalization
  if (collaborators.length === 1) {
    const only = collaborators[0]
    if (only) {
      const colSize = graph.getNodeAttribute(only.id, 'size')
      graph.setNodeAttribute(only.id, 'x', Math.max(96, centerNodeSize + colSize + 28))
      graph.setNodeAttribute(only.id, 'y', 0)
    }
    graph.setNodeAttribute(centerId, 'x', 0)
    graph.setNodeAttribute(centerId, 'y', 0)
  } else if (collaborators.length > 1) {
    if (input.layoutMode === 'cluster') {
      // Cluster mode: warm-started from elliptical sector coordinates -> deterministic ForceAtlas2
      forceAtlas2.assign(graph, {
        iterations: 80,
        getEdgeWeight: 'weight',
        settings: {
          barnesHutOptimize: false,
          linLogMode: false,
          adjustSizes: true,
          edgeWeightInfluence: 0.85,
          scalingRatio: 5.5,
          strongGravityMode: false,
          gravity: 1.05,
          slowDown: 2,
        },
      })

      // Translate entire graph so center returns strictly to (0, 0), and calibrate to ~1.42:1 widescreen spread
      const cx = graph.getNodeAttribute(centerId, 'x')
      const cy = graph.getNodeAttribute(centerId, 'y')
      let cMinX = 0
      let cMaxX = 0
      let cMinY = 0
      let cMaxY = 0
      for (const c of collaborators) {
        const nx = (graph.getNodeAttribute(c.id, 'x') - cx) * 1.24
        const ny = graph.getNodeAttribute(c.id, 'y') - cy
        graph.setNodeAttribute(c.id, 'x', nx)
        graph.setNodeAttribute(c.id, 'y', ny)
        if (nx < cMinX) cMinX = nx
        if (nx > cMaxX) cMaxX = nx
        if (ny < cMinY) cMinY = ny
        if (ny > cMaxY) cMaxY = ny
      }
      if (collaborators.length >= 6) {
        const cAspect = Math.max(1, cMaxX - cMinX) / Math.max(1, cMaxY - cMinY)
        if (cAspect < 1.28 || cAspect > 1.62) {
          const adj = Math.sqrt(EGO_TARGET_ASPECT / cAspect)
          for (const c of collaborators) {
            graph.setNodeAttribute(c.id, 'x', graph.getNodeAttribute(c.id, 'x') * adj)
            graph.setNodeAttribute(c.id, 'y', graph.getNodeAttribute(c.id, 'y') / adj)
          }
        }
      }
      graph.setNodeAttribute(centerId, 'x', 0)
      graph.setNodeAttribute(centerId, 'y', 0)
    }

    // Normalize collaborator coordinates into reference pixel space (~760 x 480 px) keeping center pinned at (0, 0)
    let minX = 0
    let maxX = 0
    let minY = 0
    let maxY = 0
    for (const c of collaborators) {
      const x = graph.getNodeAttribute(c.id, 'x')
      const y = graph.getNodeAttribute(c.id, 'y')
      if (x < minX) minX = x
      if (x > maxX) maxX = x
      if (y < minY) minY = y
      if (y > maxY) maxY = y
    }
    const rawSpanX = Math.max(1, maxX - minX)
    const rawSpanY = Math.max(1, maxY - minY)
    const fitScale = Math.min(760 / rawSpanX, 480 / rawSpanY)
    if (collaborators.length >= 8 || fitScale < 1) {
      for (const c of collaborators) {
        graph.setNodeAttribute(c.id, 'x', graph.getNodeAttribute(c.id, 'x') * fitScale)
        graph.setNodeAttribute(c.id, 'y', graph.getNodeAttribute(c.id, 'y') * fitScale)
      }
    }

    // Pre-enforce minimum center clearance before noverlap
    collaborators.forEach((c, idx) => {
      let x = graph.getNodeAttribute(c.id, 'x')
      let y = graph.getNodeAttribute(c.id, 'y')
      const colSize = graph.getNodeAttribute(c.id, 'size')
      const minClear = centerNodeSize + colSize + 28
      const dist = Math.hypot(x, y)
      if (dist < minClear) {
        if (dist > 1e-6) {
          x = (x / dist) * minClear
          y = (y / dist) * minClear
        } else {
          const phi = idx * GOLDEN_ANGLE
          x = Math.cos(phi) * minClear
          y = Math.sin(phi) * minClear
        }
        graph.setNodeAttribute(c.id, 'x', x)
        graph.setNodeAttribute(c.id, 'y', y)
      }
    })

    // Run pixel-calibrated noverlap on collaborators (note: graphology noverlap applies margin per node -> 2*margin per pair)
    const collabLayoutGraph = new Graph<{ x: number; y: number; size: number }>({
      type: 'undirected',
    })
    collaborators.forEach((c, idx) => {
      const attrs = graph.getNodeAttributes(c.id)
      // Deterministic tiny sub-pixel offset prevents exact-coincidence random jitter in noverlap
      const eps = idx * 1e-4
      collabLayoutGraph.addNode(c.id, {
        x: attrs.x + Math.cos(idx * GOLDEN_ANGLE) * eps,
        y: attrs.y + Math.sin(idx * GOLDEN_ANGLE) * eps,
        size: attrs.size,
      })
    })
    noverlap.assign(collabLayoutGraph, {
      maxIterations: 48,
      settings: {
        margin: 5.5,
        ratio: 1.22,
      },
    })
    collabLayoutGraph.forEachNode((id, pos) => {
      graph.setNodeAttribute(id, 'x', pos.x)
      graph.setNodeAttribute(id, 'y', pos.y)
    })

    // Deterministic screen-space micro-pass guaranteeing zero collaborator overlap & center clearance
    const colIds = collaborators.map((c) => c.id)
    const colRadii = colIds.map((id) => graph.getNodeAttribute(id, 'size'))
    const colX = colIds.map((id) => graph.getNodeAttribute(id, 'x'))
    const colY = colIds.map((id) => graph.getNodeAttribute(id, 'y'))

    for (let pass = 0; pass < 28; pass += 1) {
      let bMinX = 0
      let bMaxX = 0
      let bMinY = 0
      let bMaxY = 0
      for (let i = 0; i < colIds.length; i += 1) {
        const xi = colX[i] ?? 0
        const yi = colY[i] ?? 0
        if (xi < bMinX) bMinX = xi
        if (xi > bMaxX) bMaxX = xi
        if (yi < bMinY) bMinY = yi
        if (yi > bMaxY) bMaxY = yi
      }
      const effPx = Math.max(
        0.3,
        computeConservativePxPerUnit(Math.max(1, bMaxX - bMinX), Math.max(1, bMaxY - bMinY)),
      )

      let violations = 0

      // 1. Center clearance (>= center.size + col.size + 28 CSS px)
      for (let i = 0; i < colIds.length; i += 1) {
        const xi = colX[i] ?? 0
        const yi = colY[i] ?? 0
        const ri = colRadii[i] ?? 5
        const reqGraph = (centerNodeSize + ri + 28) / effPx
        const dist = Math.hypot(xi, yi)
        if (dist < reqGraph - 1e-5) {
          violations += 1
          if (dist > 1e-6) {
            colX[i] = (xi / dist) * reqGraph
            colY[i] = (yi / dist) * reqGraph
          } else {
            const phi = i * GOLDEN_ANGLE
            colX[i] = Math.cos(phi) * reqGraph
            colY[i] = Math.sin(phi) * reqGraph
          }
        }
      }

      // 2. Pairwise collaborator clearance
      for (let i = 0; i < colIds.length; i += 1) {
        for (let j = i + 1; j < colIds.length; j += 1) {
          const xi = colX[i] ?? 0
          const yi = colY[i] ?? 0
          const xj = colX[j] ?? 0
          const yj = colY[j] ?? 0
          const ri = colRadii[i] ?? 5
          const rj = colRadii[j] ?? 5
          const reqGraph = ((ri + rj) * 1.22 + 5.5) / effPx
          const dx = xj - xi
          const dy = yj - yi
          const dist = Math.hypot(dx, dy)
          if (dist < reqGraph - 1e-5) {
            violations += 1
            let ux: number
            let uy: number
            if (dist > 1e-6) {
              ux = dx / dist
              uy = dy / dist
            } else {
              const phi = ((i * 11 + j * 17) % 16) * (Math.PI / 8)
              ux = Math.cos(phi)
              uy = Math.sin(phi)
            }
            const push = (reqGraph - dist) * 0.54
            const wi = rj / (ri + rj)
            const wj = 1 - wi
            colX[i] = xi - ux * push * wi
            colY[i] = yi - uy * push * wi
            colX[j] = xj + ux * push * wj
            colY[j] = yj + uy * push * wj
          }
        }
      }

      if (violations === 0) break
    }

    for (let i = 0; i < colIds.length; i += 1) {
      const id = colIds[i]
      if (!id) continue
      graph.setNodeAttribute(id, 'x', normalizeZero(colX[i] ?? 0))
      graph.setNodeAttribute(id, 'y', normalizeZero(colY[i] ?? 0))
    }
    graph.setNodeAttribute(centerId, 'x', 0)
    graph.setNodeAttribute(centerId, 'y', 0)
  }

  applyEgoColorMode(graph, input.colorMode)

  return {
    graph,
    communities,
    stats: {
      collaboratorCount: collaborators.length,
      chordEdgeCount: chordEdges.length,
      sameOrgCount,
      crossOrgCount,
    },
  }
}

/**
 * Builds deterministic Overview macro academic community graph with Maximum Spanning Forest backbone
 * and a 3-stage widescreen (~1.75 : 1) pixel-calibrated cluster-pack architecture.
 */
export function buildOverviewGraph(input: OverviewPipelineInput): OverviewGraphResult {
  const graph: CoauthorGraph = new Graph<CoauthorNodeAttrs, CoauthorEdgeAttrs>({
    type: 'undirected',
    multi: false,
    allowSelfLoops: false,
  })

  // Deduplicate nodes by id ASC
  const nodeById = new Map<string, PipelineOverviewNodeInput>()
  for (const n of input.nodes) {
    if (!n.id) continue
    const prev = nodeById.get(n.id)
    if (!prev || n.degree > prev.degree) {
      nodeById.set(n.id, n)
    }
  }
  const sortedNodes = Array.from(nodeById.values()).sort((a, b) => compareCodePoint(a.id, b.id))
  const validNodeIds = new Set(sortedNodes.map((n) => n.id))
  const dedupedEdges = deduplicateUndirectedEdges(validNodeIds, input.edges)

  // Build temporary weighted graph for deterministic Louvain community detection
  const tempGraph = new Graph<{ degree: number; paperCount: number }, { weight: number }>({
    type: 'undirected',
    multi: false,
    allowSelfLoops: false,
  })
  for (const n of sortedNodes) {
    tempGraph.addNode(n.id, {
      degree: Math.max(0, n.degree),
      paperCount: Math.max(0, n.paper_count),
    })
  }
  for (const e of dedupedEdges) {
    tempGraph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, { weight: e.weight })
  }

  const effectiveDegree = new Map<string, number>()
  for (const n of sortedNodes) {
    effectiveDegree.set(n.id, Math.max(n.degree ?? 0, tempGraph.degree(n.id)))
  }

  const rawCommByNode = new Map<string, number>()
  if (tempGraph.order > 0 && tempGraph.size > 0) {
    const mapping = louvain(tempGraph, {
      getEdgeWeight: 'weight',
      randomWalk: false,
    })
    for (const n of sortedNodes) {
      rawCommByNode.set(n.id, mapping[n.id] ?? 0)
    }
  } else {
    sortedNodes.forEach((n, idx) => {
      rawCommByNode.set(n.id, idx)
    })
  }

  const rawGroups = new Map<number, PipelineOverviewNodeInput[]>()
  for (const n of sortedNodes) {
    const cid = rawCommByNode.get(n.id) ?? 0
    const list = rawGroups.get(cid)
    if (list) list.push(n)
    else rawGroups.set(cid, [n])
  }

  // Sort communities by (size DESC, totalDegree DESC, leaderId ASC)
  const sortedCommunities = Array.from(rawGroups.values())
    .map((members) => {
      const orderedMembers = [...members].sort((a, b) => {
        const da = effectiveDegree.get(a.id) ?? a.degree
        const db = effectiveDegree.get(b.id) ?? b.degree
        if (db !== da) return db - da
        if (b.paper_count !== a.paper_count) return b.paper_count - a.paper_count
        return compareCodePoint(a.id, b.id)
      })
      const totalDegree = orderedMembers.reduce(
        (sum, m) => sum + (effectiveDegree.get(m.id) ?? m.degree),
        0,
      )
      return {
        members: orderedMembers,
        totalDegree,
        leaderId: orderedMembers[0]?.id ?? '',
      }
    })
    .sort((a, b) => {
      if (b.members.length !== a.members.length) {
        return b.members.length - a.members.length
      }
      if (b.totalDegree !== a.totalDegree) {
        return b.totalDegree - a.totalDegree
      }
      return compareCodePoint(a.leaderId, b.leaderId)
    })

  // Assign Mineral Palette to Top 6 communities (with size >= 3) and MINOR_CLUSTER_COLOR to minor clusters
  const communities: CommunitySummary[] = []
  const nodeCommInfo = new Map<
    string,
    {
      id: number
      commIndex: number
      color: string
      title: string
      isLeader: boolean
      isMajor: boolean
      memberRank: number
      memberCount: number
    }
  >()
  const topLeaderIds = new Set<string>()
  const internalEdgesByComm: NormalizedEdgeRecord[][] = sortedCommunities.map(() => [])

  sortedCommunities.forEach((comm, rankIdx) => {
    const communityId = rankIdx + 1
    const memberCount = comm.members.length
    const isMajor = rankIdx < MINERAL_PALETTE.length && memberCount >= 3
    const color = isMajor ? (MINERAL_PALETTE[rankIdx] ?? MINOR_CLUSTER_COLOR) : MINOR_CLUSTER_COLOR
    const leaders = comm.members.slice(0, 3).map((m) => ({
      id: m.id,
      name: m.name.trim() || m.id,
    }))
    const title = formatCommunityTitle(leaders, memberCount)
    const nodeIds = comm.members.map((m) => m.id)

    if (rankIdx < MINERAL_PALETTE.length && comm.members[0]) {
      topLeaderIds.add(comm.members[0].id)
    }

    comm.members.forEach((m, memberIdx) => {
      nodeCommInfo.set(m.id, {
        id: communityId,
        commIndex: rankIdx,
        color,
        title,
        isLeader: memberIdx === 0,
        isMajor,
        memberRank: memberIdx,
        memberCount,
      })
    })

    communities.push({
      id: communityId,
      color,
      memberCount,
      edgeCount: 0,
      leaders,
      nodeIds,
      title,
      isMinor: !isMajor,
    })
  })

  // Partition internal vs cross-community edges and compute bridge connectivity
  const commCount = sortedCommunities.length
  const crossCommWeights: number[][] = Array.from({ length: commCount }, () =>
    new Array<number>(commCount).fill(0),
  )
  interface CrossCommunityEdge {
    commA: number
    commB: number
    nodeA: string
    nodeB: string
    weight: number
  }
  const crossEdges: CrossCommunityEdge[] = []
  const incidentCrossEdges: CrossCommunityEdge[][] = Array.from({ length: commCount }, () => [])
  const externalCommsByNode = new Map<string, Set<number>>()
  for (const n of sortedNodes) {
    externalCommsByNode.set(n.id, new Set<number>())
  }

  for (const e of dedupedEdges) {
    const infoA = nodeCommInfo.get(e.sourceId)
    const infoB = nodeCommInfo.get(e.targetId)
    if (!infoA || !infoB) continue
    if (infoA.commIndex === infoB.commIndex) {
      internalEdgesByComm[infoA.commIndex]?.push(e)
      const summary = communities[infoA.commIndex]
      if (summary) summary.edgeCount += 1
    } else {
      const cA = infoA.commIndex
      const cB = infoB.commIndex
      const rowA = crossCommWeights[cA]
      const rowB = crossCommWeights[cB]
      if (rowA) rowA[cB] = (rowA[cB] ?? 0) + e.weight
      if (rowB) rowB[cA] = (rowB[cA] ?? 0) + e.weight
      externalCommsByNode.get(e.sourceId)?.add(cB)
      externalCommsByNode.get(e.targetId)?.add(cA)
      const record: CrossCommunityEdge = {
        commA: cA,
        commB: cB,
        nodeA: e.sourceId,
        nodeB: e.targetId,
        weight: e.weight,
      }
      crossEdges.push(record)
      incidentCrossEdges[cA]?.push(record)
      incidentCrossEdges[cB]?.push(record)
    }
  }

  // #1 leader of each of the Top 6 communities gets forceLabel = true;
  // Sigma's size-prioritized collision grid cleanly places remaining hub labels without overlap!
  const forcedLabels = new Set<string>(topLeaderIds)

  // Refined Editorial Node Radius Hierarchy & Edge Thickness Scalers
  const degrees = sortedNodes.map((n) => effectiveDegree.get(n.id) ?? n.degree)
  const minDeg = degrees.length > 0 ? Math.min(...degrees) : 0
  const maxDeg = degrees.length > 0 ? Math.max(...degrees) : 0
  const nodeSizeScaler = createLogScaler(minDeg, maxDeg)

  const edgeWeights = dedupedEdges.map((e) => e.weight)
  const minWeight = edgeWeights.length > 0 ? Math.min(...edgeWeights) : 1
  const maxWeight = edgeWeights.length > 0 ? Math.max(...edgeWeights) : 1
  const edgeSizeScaler = createLogScaler(minWeight, maxWeight)

  const nodeSizeById = new Map<string, number>()
  for (const n of sortedNodes) {
    const deg = effectiveDegree.get(n.id) ?? n.degree
    const t = Math.pow(nodeSizeScaler(deg), 1.45)
    const comm = nodeCommInfo.get(n.id)
    const extCommCount = externalCommsByNode.get(n.id)?.size ?? 0
    const isMajorLeader = Boolean(comm?.isMajor && comm.isLeader)
    const isBridgeOrStrong =
      !isMajorLeader &&
      (extCommCount >= 1 ||
        Boolean(comm?.isMajor && comm.memberRank === 1 && comm.memberCount >= 5) ||
        Boolean(!comm?.isMajor && comm?.isLeader && comm.memberCount >= 3 && deg >= 2))

    let rawSize: number
    if (isMajorLeader) {
      rawSize = 8.6 + t * (10.6 - 8.6)
    } else if (isBridgeOrStrong) {
      const bridgeScore = Math.min(1, extCommCount * 0.22 + t * 0.78)
      rawSize = 6.2 + bridgeScore * (8.2 - 6.2)
    } else {
      rawSize = 3.6 + t * (6.2 - 3.6)
    }
    nodeSizeById.set(n.id, Number(rawSize.toFixed(2)))
  }

  // =========================================================================
  // Stage 1 — Per-Community Internal Layout (Pixel-Calibrated)
  // =========================================================================
  const localCoords = new Map<string, { x: number; y: number }>()
  const clusterRadii: number[] = new Array<number>(commCount).fill(14)

  sortedCommunities.forEach((comm, cIdx) => {
    const members = comm.members
    const k = members.length
    if (k === 0) return

    if (k === 1) {
      const m0 = members[0]!
      localCoords.set(m0.id, { x: 0, y: 0 })
      clusterRadii[cIdx] = (nodeSizeById.get(m0.id) ?? 5) + 6
      return
    }

    const tempLocal = new Map<string, { x: number; y: number }>()

    if (k === 2) {
      const m0 = members[0]!
      const m1 = members[1]!
      const r0 = nodeSizeById.get(m0.id) ?? 5
      const r1 = nodeSizeById.get(m1.id) ?? 5
      const sep = Math.max(30, r0 + r1 + 14)
      const phi = (cIdx % 4) * (Math.PI / 8)
      const dx = 0.5 * sep * Math.cos(phi)
      const dy = 0.5 * sep * Math.sin(phi)
      tempLocal.set(m0.id, { x: -dx, y: -dy })
      tempLocal.set(m1.id, { x: dx, y: dy })
    } else if (k === 3) {
      const maxR = Math.max(...members.map((m) => nodeSizeById.get(m.id) ?? 5))
      const side = Math.max(31, 2 * maxR + 14)
      const circumR = side / Math.sqrt(3)
      const basePhi = -Math.PI / 2 + (cIdx % 3) * 0.28
      members.forEach((m, j) => {
        const angle = basePhi + (j * 2 * Math.PI) / 3
        tempLocal.set(m.id, {
          x: circumR * Math.cos(angle),
          y: circumR * Math.sin(angle),
        })
      })
    } else {
      const subGraph = new Graph<{ x: number; y: number; size: number }, { weight: number }>({
        type: 'undirected',
        multi: false,
        allowSelfLoops: false,
      })

      members.forEach((m, idx) => {
        const sz = nodeSizeById.get(m.id) ?? 5
        if (idx === 0) {
          subGraph.addNode(m.id, { x: 0, y: 0, size: sz })
        } else {
          const r = 16 + 13 * Math.sqrt(idx)
          const theta = idx * GOLDEN_ANGLE + cIdx * 0.53
          subGraph.addNode(m.id, {
            x: r * Math.cos(theta),
            y: r * Math.sin(theta),
            size: sz,
          })
        }
      })

      const internalEdges = internalEdgesByComm[cIdx] ?? []
      for (const e of internalEdges) {
        subGraph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, { weight: e.weight })
      }

      if (subGraph.size > 0) {
        forceAtlas2.assign(subGraph, {
          iterations: 72,
          getEdgeWeight: 'weight',
          settings: {
            barnesHutOptimize: false,
            linLogMode: false,
            adjustSizes: true,
            edgeWeightInfluence: 0.85,
            scalingRatio: 4,
            strongGravityMode: false,
            gravity: 1.4,
            slowDown: 2,
          },
        })
      }

      // Re-center on blend of leader and centroid, capping sparse radial outliers cleanly
      const leaderId = members[0]!.id
      const lx = subGraph.getNodeAttribute(leaderId, 'x')
      const ly = subGraph.getNodeAttribute(leaderId, 'y')
      let sumX = 0
      let sumY = 0
      for (const m of members) {
        sumX += subGraph.getNodeAttribute(m.id, 'x')
        sumY += subGraph.getNodeAttribute(m.id, 'y')
      }
      const refX = 0.5 * lx + 0.5 * (sumX / k)
      const refY = 0.5 * ly + 0.5 * (sumY / k)
      let maxDist = 0
      for (const m of members) {
        const nx = subGraph.getNodeAttribute(m.id, 'x') - refX
        const ny = subGraph.getNodeAttribute(m.id, 'y') - refY
        subGraph.setNodeAttribute(m.id, 'x', nx)
        subGraph.setNodeAttribute(m.id, 'y', ny)
        const d = Math.hypot(nx, ny)
        if (d > maxDist) maxDist = d
      }
      const maxAllowedR = 24 + 14.5 * Math.sqrt(k)
      if (maxDist > maxAllowedR && maxDist > 1e-6) {
        const pullScale = maxAllowedR / maxDist
        for (const m of members) {
          subGraph.setNodeAttribute(m.id, 'x', subGraph.getNodeAttribute(m.id, 'x') * pullScale)
          subGraph.setNodeAttribute(m.id, 'y', subGraph.getNodeAttribute(m.id, 'y') * pullScale)
        }
      }

      // Note: graphology noverlap applies margin to BOTH nodes (2 * margin + ratio * (r1 + r2)),
      // so margin: 3.2, ratio: 1.22 gives >= 6.4px + 0.22*(r1+r2) (~8.5px) crisp internal gaps!
      noverlap.assign(subGraph, {
        maxIterations: 55,
        settings: {
          margin: 3.2,
          ratio: 1.22,
        },
      })

      // Explicit local >= 6.2px gap sweep inside community
      const xs = members.map((m) => subGraph.getNodeAttribute(m.id, 'x'))
      const ys = members.map((m) => subGraph.getNodeAttribute(m.id, 'y'))
      const rs = members.map((m) => nodeSizeById.get(m.id) ?? 5)
      for (let sweep = 0; sweep < 18; sweep += 1) {
        let moved = false
        for (let i = 0; i < k; i += 1) {
          for (let j = i + 1; j < k; j += 1) {
            const xi = xs[i] ?? 0
            const yi = ys[i] ?? 0
            const xj = xs[j] ?? 0
            const yj = ys[j] ?? 0
            const ri = rs[i] ?? 5
            const rj = rs[j] ?? 5
            const minSep = ri + rj + 6.2
            const dx = xj - xi
            const dy = yj - yi
            const dist = Math.hypot(dx, dy)
            if (dist < minSep - 1e-5) {
              moved = true
              let ux: number
              let uy: number
              if (dist > 1e-6) {
                ux = dx / dist
                uy = dy / dist
              } else {
                const phi = ((i * 7 + j * 13) % 16) * (Math.PI / 8)
                ux = Math.cos(phi)
                uy = Math.sin(phi)
              }
              const push = (minSep - dist) * 0.54
              const wi = rj / (ri + rj)
              const wj = 1 - wi
              xs[i] = xi - ux * push * wi
              ys[i] = yi - uy * push * wi
              xs[j] = xj + ux * push * wj
              ys[j] = yj + uy * push * wj
            }
          }
        }
        if (!moved) break
      }

      members.forEach((m, i) => {
        tempLocal.set(m.id, { x: xs[i] ?? 0, y: ys[i] ?? 0 })
      })
    }

    // Center outer circle envelope around (0, 0) to minimize tight disc radius R_c
    let minL = Number.POSITIVE_INFINITY
    let maxR = Number.NEGATIVE_INFINITY
    let minB = Number.POSITIVE_INFINITY
    let maxT = Number.NEGATIVE_INFINITY
    for (const m of members) {
      const pos = tempLocal.get(m.id) ?? { x: 0, y: 0 }
      const r = nodeSizeById.get(m.id) ?? 5
      if (pos.x - r < minL) minL = pos.x - r
      if (pos.x + r > maxR) maxR = pos.x + r
      if (pos.y - r < minB) minB = pos.y - r
      if (pos.y + r > maxT) maxT = pos.y + r
    }
    const midX = 0.5 * (minL + maxR)
    const midY = 0.5 * (minB + maxT)
    let discR = 10
    for (const m of members) {
      const pos = tempLocal.get(m.id) ?? { x: 0, y: 0 }
      const r = nodeSizeById.get(m.id) ?? 5
      const cxPos = pos.x - midX
      const cyPos = pos.y - midY
      localCoords.set(m.id, { x: cxPos, y: cyPos })
      const reach = Math.hypot(cxPos, cyPos) + r
      if (reach > discR) discR = reach
    }
    clusterRadii[cIdx] = discR + 6
  })

  // =========================================================================
  // Stage 2 — Widescreen (1.75 : 1) Inter-Cluster Packing + Bridge Placement
  // =========================================================================
  const clusterX: number[] = new Array<number>(commCount).fill(0)
  const clusterY: number[] = new Array<number>(commCount).fill(0)
  const clusterGap = commCount <= 4 ? 28 : 34

  if (commCount === 1) {
    clusterX[0] = 0
    clusterY[0] = 0
    // Gently open large single-component graphs horizontally without over-stretching small ones
    if (sortedNodes.length >= 10) {
      for (const n of sortedNodes) {
        const pos = localCoords.get(n.id)
        if (pos) {
          localCoords.set(n.id, { x: pos.x * 1.28, y: pos.y })
        }
      }
    }
  } else if (commCount === 2) {
    const r0 = clusterRadii[0] ?? 20
    const r1 = clusterRadii[1] ?? 20
    const sep = r0 + r1 + clusterGap
    clusterX[0] = -0.5 * sep
    clusterY[0] = -0.1 * sep
    clusterX[1] = 0.5 * sep
    clusterY[1] = 0.1 * sep
  } else if (commCount >= 3) {
    // Filled elliptical golden-angle phyllotaxis slots (rx = 1.75 * r, ry = r)
    const totalDiscArea = clusterRadii.reduce(
      (sum, r) => sum + Math.PI * (r + clusterGap * 0.5) * (r + clusterGap * 0.5),
      0,
    )
    const estSemiY = Math.sqrt(totalDiscArea / (Math.PI * OVERVIEW_TARGET_ASPECT * 0.64))
    const radialStep = Math.max(26, estSemiY / Math.sqrt(commCount))

    const slots: Array<{ x: number; y: number }> = []
    for (let s = 0; s < commCount; s += 1) {
      const r = radialStep * Math.sqrt(s + 0.32)
      const theta = s * GOLDEN_ANGLE + 0.24
      slots.push({
        x: OVERVIEW_TARGET_ASPECT * r * Math.cos(theta),
        y: r * Math.sin(theta),
      })
    }

    const majorCount = communities.filter((c) => !c.isMinor).length
    const interiorCount = Math.min(commCount, Math.max(majorCount, Math.min(6, commCount)))
    const slotTaken = new Array<boolean>(commCount).fill(false)

    // Assign Community #0 to central focal slot 0; assign subsequent communities with bridge affinity
    slotTaken[0] = true
    clusterX[0] = slots[0]?.x ?? 0
    clusterY[0] = slots[0]?.y ?? 0

    for (let cIdx = 1; cIdx < commCount; cIdx += 1) {
      const poolStart = cIdx < interiorCount ? 0 : interiorCount
      const poolEnd = cIdx < interiorCount ? interiorCount : commCount

      let bridgeWeightSum = 0
      let anchorX = 0
      let anchorY = 0
      for (let prev = 0; prev < cIdx; prev += 1) {
        const w = crossCommWeights[cIdx]?.[prev] ?? 0
        if (w > 0) {
          bridgeWeightSum += w
          anchorX += (clusterX[prev] ?? 0) * w
          anchorY += (clusterY[prev] ?? 0) * w
        }
      }

      let chosenSlot = -1
      if (bridgeWeightSum > 0) {
        anchorX /= bridgeWeightSum
        anchorY /= bridgeWeightSum
        let bestDistSq = Number.POSITIVE_INFINITY
        for (let s = poolStart; s < poolEnd; s += 1) {
          if (slotTaken[s]) continue
          const sl = slots[s]!
          const dSq = (sl.x - anchorX) * (sl.x - anchorX) + (sl.y - anchorY) * (sl.y - anchorY)
          if (dSq < bestDistSq - 1e-6) {
            bestDistSq = dSq
            chosenSlot = s
          }
        }
      } else {
        for (let s = poolStart; s < poolEnd; s += 1) {
          if (!slotTaken[s]) {
            chosenSlot = s
            break
          }
        }
      }

      if (chosenSlot < 0) {
        chosenSlot = slotTaken.findIndex((taken) => !taken)
      }
      if (chosenSlot >= 0) {
        slotTaken[chosenSlot] = true
        clusterX[cIdx] = slots[chosenSlot]?.x ?? 0
        clusterY[cIdx] = slots[chosenSlot]?.y ?? 0
      }
    }

    // Deterministic iterative circle packing with bridge springs & anisotropic widescreen gravity
    const packIterations = 150
    for (let iter = 0; iter < packIterations; iter += 1) {
      const alpha = 1 - 0.52 * (iter / packIterations)

      // 1. Area-weighted centroid + anisotropic elliptical gravity (gx = 0.014, gy = 0.044)
      let areaSum = 0
      let wx = 0
      let wy = 0
      for (let a = 0; a < commCount; a += 1) {
        const ra = clusterRadii[a] ?? 20
        const w = ra * ra
        areaSum += w
        wx += (clusterX[a] ?? 0) * w
        wy += (clusterY[a] ?? 0) * w
      }
      const meanX = areaSum > 0 ? wx / areaSum : 0
      const meanY = areaSum > 0 ? wy / areaSum : 0
      for (let a = 0; a < commCount; a += 1) {
        clusterX[a] = (clusterX[a] ?? 0) - ((clusterX[a] ?? 0) - meanX) * 0.014 * alpha
        clusterY[a] = (clusterY[a] ?? 0) - ((clusterY[a] ?? 0) - meanY) * 0.044 * alpha
      }

      // 2. Gentle spring attraction along cross-community bridge edges
      for (let a = 0; a < commCount; a += 1) {
        for (let b = a + 1; b < commCount; b += 1) {
          const w = crossCommWeights[a]?.[b] ?? 0
          if (w <= 0) continue
          const xa = clusterX[a] ?? 0
          const ya = clusterY[a] ?? 0
          const xb = clusterX[b] ?? 0
          const yb = clusterY[b] ?? 0
          const ra = clusterRadii[a] ?? 20
          const rb = clusterRadii[b] ?? 20
          const dx = xb - xa
          const dy = yb - ya
          const dist = Math.hypot(dx, dy)
          const idealDist = ra + rb + clusterGap + 4
          if (dist > idealDist + 1e-3) {
            const k = Math.min(0.075, 0.018 * (1 + Math.log1p(w))) * alpha
            const pull = Math.min(3.2 * alpha, (dist - idealDist) * k)
            const ux = dx / dist
            const uy = dy / dist
            const invA = 1 / Math.sqrt(ra)
            const invB = 1 / Math.sqrt(rb)
            const invSum = invA + invB
            clusterX[a] = xa + ux * pull * (invA / invSum)
            clusterY[a] = ya + uy * pull * (invA / invSum)
            clusterX[b] = xb - ux * pull * (invB / invSum)
            clusterY[b] = yb - uy * pull * (invB / invSum)
          }
        }
      }

      // 3. Hard pairwise circle-circle separation (dist >= R_a + R_b + clusterGap)
      for (let a = 0; a < commCount; a += 1) {
        for (let b = a + 1; b < commCount; b += 1) {
          const xa = clusterX[a] ?? 0
          const ya = clusterY[a] ?? 0
          const xb = clusterX[b] ?? 0
          const yb = clusterY[b] ?? 0
          const ra = clusterRadii[a] ?? 20
          const rb = clusterRadii[b] ?? 20
          const minDist = ra + rb + clusterGap
          const dx = xb - xa
          const dy = yb - ya
          const dist = Math.hypot(dx, dy)
          if (dist < minDist) {
            let ux: number
            let uy: number
            if (dist > 1e-6) {
              const bx = (dx / dist) * 1.06
              const by = (dy / dist) * 0.94
              const bLen = Math.hypot(bx, by) || 1
              ux = bx / bLen
              uy = by / bLen
            } else {
              const phi = ((a * 7 + b * 13) % 16) * (Math.PI / 8)
              ux = Math.cos(phi)
              uy = Math.sin(phi)
            }
            const overlap = (minDist - dist) * 0.62
            const wA = rb / (ra + rb)
            const wB = 1 - wA
            clusterX[a] = xa - ux * overlap * wA
            clusterY[a] = ya - uy * overlap * wA
            clusterX[b] = xb + ux * overlap * wB
            clusterY[b] = yb + uy * overlap * wB
          }
        }
      }
    }

    // Gentle widescreen macro-aspect calibration for multi-community compositions
    if (commCount >= 4 && sortedNodes.length >= 25) {
      let envMinX = Number.POSITIVE_INFINITY
      let envMaxX = Number.NEGATIVE_INFINITY
      let envMinY = Number.POSITIVE_INFINITY
      let envMaxY = Number.NEGATIVE_INFINITY
      for (let a = 0; a < commCount; a += 1) {
        const xa = clusterX[a] ?? 0
        const ya = clusterY[a] ?? 0
        const ra = clusterRadii[a] ?? 20
        if (xa - ra < envMinX) envMinX = xa - ra
        if (xa + ra > envMaxX) envMaxX = xa + ra
        if (ya - ra < envMinY) envMinY = ya - ra
        if (ya + ra > envMaxY) envMaxY = ya + ra
      }
      const envSpanX = Math.max(1, envMaxX - envMinX)
      const envSpanY = Math.max(1, envMaxY - envMinY)
      const envAspect = envSpanX / envSpanY
      if (envAspect < 1.56 || envAspect > 1.92) {
        const target = envAspect < 1.56 ? 1.72 : 1.84
        const adj = Math.sqrt(target / envAspect)
        const midX = 0.5 * (envMinX + envMaxX)
        const midY = 0.5 * (envMinY + envMaxY)
        for (let a = 0; a < commCount; a += 1) {
          clusterX[a] = midX + ((clusterX[a] ?? 0) - midX) * adj
          clusterY[a] = midY + ((clusterY[a] ?? 0) - midY) / adj
        }
      }
    }

    // Final pure hard-separation projection sweeps guaranteeing >= clusterGap channels
    for (let sweep = 0; sweep < 28; sweep += 1) {
      let moved = false
      for (let a = 0; a < commCount; a += 1) {
        for (let b = a + 1; b < commCount; b += 1) {
          const xa = clusterX[a] ?? 0
          const ya = clusterY[a] ?? 0
          const xb = clusterX[b] ?? 0
          const yb = clusterY[b] ?? 0
          const ra = clusterRadii[a] ?? 20
          const rb = clusterRadii[b] ?? 20
          const minDist = ra + rb + clusterGap
          const dx = xb - xa
          const dy = yb - ya
          const dist = Math.hypot(dx, dy)
          if (dist < minDist - 1e-4) {
            moved = true
            let ux: number
            let uy: number
            if (dist > 1e-6) {
              const bx = (dx / dist) * 1.05
              const by = (dy / dist) * 0.95
              const bLen = Math.hypot(bx, by) || 1
              ux = bx / bLen
              uy = by / bLen
            } else {
              const phi = ((a * 7 + b * 13) % 16) * (Math.PI / 8)
              ux = Math.cos(phi)
              uy = Math.sin(phi)
            }
            const overlap = (minDist - dist) * 0.58
            const wA = rb / (ra + rb)
            const wB = 1 - wA
            clusterX[a] = xa - ux * overlap * wA
            clusterY[a] = ya - uy * overlap * wA
            clusterX[b] = xb + ux * overlap * wB
            clusterY[b] = yb + uy * overlap * wB
          }
        }
      }
      if (!moved) break
    }
  }

  // Deterministic 8-angle community rotation optimization minimizing total squared bridge edge length
  if (commCount >= 2 && crossEdges.length > 0) {
    for (let pass = 0; pass < 2; pass += 1) {
      for (let cIdx = 0; cIdx < commCount; cIdx += 1) {
        const comm = sortedCommunities[cIdx]
        const incident = incidentCrossEdges[cIdx]
        if (!comm || comm.members.length < 2 || !incident || incident.length === 0) {
          continue
        }
        const cCenterX = clusterX[cIdx] ?? 0
        const cCenterY = clusterY[cIdx] ?? 0

        let bestStep = 0
        let bestScore = Number.POSITIVE_INFINITY

        for (let step = 0; step < 8; step += 1) {
          const angle = step * (Math.PI / 4)
          const cosA = Math.cos(angle)
          const sinA = Math.sin(angle)
          let score = 0

          for (const ce of incident) {
            const selfNode = ce.commA === cIdx ? ce.nodeA : ce.nodeB
            const otherNode = ce.commA === cIdx ? ce.nodeB : ce.nodeA
            const otherComm = ce.commA === cIdx ? ce.commB : ce.commA

            const selfLocal = localCoords.get(selfNode) ?? { x: 0, y: 0 }
            const otherLocal = localCoords.get(otherNode) ?? { x: 0, y: 0 }

            const sx = cCenterX + selfLocal.x * cosA - selfLocal.y * sinA
            const sy = cCenterY + selfLocal.x * sinA + selfLocal.y * cosA
            const ox = (clusterX[otherComm] ?? 0) + otherLocal.x
            const oy = (clusterY[otherComm] ?? 0) + otherLocal.y

            const dx = sx - ox
            const dy = sy - oy
            score += ce.weight * (dx * dx + dy * dy)
          }

          if (score < bestScore - 1e-6) {
            bestScore = score
            bestStep = step
          }
        }

        if (bestStep !== 0) {
          const angle = bestStep * (Math.PI / 4)
          const cosA = Math.cos(angle)
          const sinA = Math.sin(angle)
          for (const m of comm.members) {
            const pos = localCoords.get(m.id) ?? { x: 0, y: 0 }
            localCoords.set(m.id, {
              x: pos.x * cosA - pos.y * sinA,
              y: pos.x * sinA + pos.y * cosA,
            })
          }
        }
      }
    }
  }

  // =========================================================================
  // Stage 3 — Screen-Space Calibration & Mathematical Zero-Overlap Guarantee
  // =========================================================================
  const backboneKeys = computeBackboneEdgeKeys(sortedNodes, input.edges)
  const strictVisibleSet = new Set<string>()
  let strictEdgeCount = 0
  for (const e of dedupedEdges) {
    if (e.weight >= 2) {
      strictEdgeCount += 1
      strictVisibleSet.add(e.sourceId)
      strictVisibleSet.add(e.targetId)
    }
  }

  const nameById = new Map<string, string>()
  for (const n of sortedNodes) {
    const cleanName = n.name.trim() || n.id
    nameById.set(n.id, cleanName)
    const deg = effectiveDegree.get(n.id) ?? n.degree
    const size = nodeSizeById.get(n.id) ?? 4.5
    const comm = nodeCommInfo.get(n.id)
    const cIdx = comm?.commIndex ?? 0
    const local = localCoords.get(n.id) ?? { x: 0, y: 0 }
    const x = (clusterX[cIdx] ?? 0) + local.x
    const y = (clusterY[cIdx] ?? 0) + local.y
    const isHub = forcedLabels.has(n.id)

    graph.addNode(n.id, {
      x,
      y,
      size,
      baseSize: size,
      label: cleanName,
      color: comm?.color ?? MINOR_CLUSTER_COLOR,
      borderColor: '#ffffff',
      borderSize: isHub ? 0.16 : 0.13,
      type: 'border',
      forceLabel: isHub,
      zIndex: isHub ? 8 : 3,
      scholarId: n.id,
      affiliation: cleanAffiliation(n.affiliation),
      role: isHub ? 'hub' : 'member',
      kind: 'scholar',
      communityId: comm?.id ?? 1,
      communityColor: comm?.color ?? MINOR_CLUSTER_COLOR,
      communityLabel: comm?.title,
      communityKey: `comm:${comm?.id ?? 1}`,
      degree: deg,
      paperCount: n.paper_count,
      hiddenInStrict: !strictVisibleSet.has(n.id),
    })
  }

  let backboneEdgeCount = 0
  for (const e of dedupedEdges) {
    const inBackboneCore = backboneKeys.has(e.key)
    if (inBackboneCore) backboneEdgeCount += 1
    const size = Number((0.65 + edgeSizeScaler(e.weight) * (3.0 - 0.65)).toFixed(2))

    const sComm = nodeCommInfo.get(e.sourceId)
    const tComm = nodeCommInfo.get(e.targetId)
    const sameMajorCommunity =
      sComm !== undefined && tComm !== undefined && sComm.id === tComm.id && sComm.isMajor
    const color = inBackboneCore
      ? sameMajorCommunity
        ? blendHexColors(sComm.color, '#cfd9d5', 0.36)
        : '#9db0a8'
      : '#dce4e0'

    graph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, {
      size,
      color,
      zIndex: inBackboneCore ? 2 : 1,
      sourceId: e.sourceId,
      targetId: e.targetId,
      sourceName: nameById.get(e.sourceId) ?? e.sourceId,
      targetName: nameById.get(e.targetId) ?? e.targetId,
      weight: e.weight,
      kind: inBackboneCore ? 'core' : 'weak',
      inBackboneCore,
      inBackbone: inBackboneCore,
    })
  }

  if (graph.order > 1) {
    // Rescale coordinates into reference ~960 x 510 CSS pixel units (without over-stretching small graphs)
    let minX = Number.POSITIVE_INFINITY
    let maxX = Number.NEGATIVE_INFINITY
    let minY = Number.POSITIVE_INFINITY
    let maxY = Number.NEGATIVE_INFINITY
    for (const n of sortedNodes) {
      const x = graph.getNodeAttribute(n.id, 'x')
      const y = graph.getNodeAttribute(n.id, 'y')
      if (x < minX) minX = x
      if (x > maxX) maxX = x
      if (y < minY) minY = y
      if (y > maxY) maxY = y
    }
    const rawSpanX = Math.max(1, maxX - minX)
    const rawSpanY = Math.max(1, maxY - minY)
    const midX = 0.5 * (minX + maxX)
    const midY = 0.5 * (minY + maxY)
    const refScale = Math.min(960 / rawSpanX, 510 / rawSpanY)
    const applyScale = refScale < 1 || (commCount > 3 && sortedNodes.length > 25) ? refScale : 1

    for (const n of sortedNodes) {
      const x = (graph.getNodeAttribute(n.id, 'x') - midX) * applyScale
      const y = (graph.getNodeAttribute(n.id, 'y') - midY) * applyScale
      graph.setNodeAttribute(n.id, 'x', x)
      graph.setNodeAttribute(n.id, 'y', y)
    }

    // Pixel-space noverlap pass directly in calibrated ~960 x 510 coordinate units
    // (noverlap margin is per-node -> 2 * 2.5 = 5px + 0.18 * (r1 + r2))
    noverlap.assign(graph, {
      maxIterations: 48,
      settings: {
        margin: 2.5,
        ratio: 1.18,
      },
    })

    // Deterministic exact screen-space pairwise separation micro-pass
    // Guarantees projectedDist >= (r_i + r_j) * 1.18 + 3.5 CSS px across 1140x580 / 1141x589 (stagePadding 38)
    const nCount = sortedNodes.length
    const xs = sortedNodes.map((n) => graph.getNodeAttribute(n.id, 'x'))
    const ys = sortedNodes.map((n) => graph.getNodeAttribute(n.id, 'y'))
    const rs = sortedNodes.map((n) => nodeSizeById.get(n.id) ?? 4.5)

    for (let pass = 0; pass < 28; pass += 1) {
      let bMinX = Number.POSITIVE_INFINITY
      let bMaxX = Number.NEGATIVE_INFINITY
      let bMinY = Number.POSITIVE_INFINITY
      let bMaxY = Number.NEGATIVE_INFINITY
      for (let i = 0; i < nCount; i += 1) {
        const xi = xs[i] ?? 0
        const yi = ys[i] ?? 0
        if (xi < bMinX) bMinX = xi
        if (xi > bMaxX) bMaxX = xi
        if (yi < bMinY) bMinY = yi
        if (yi > bMaxY) bMaxY = yi
      }
      const effPxPerUnit = Math.max(
        0.25,
        computeConservativePxPerUnit(Math.max(1, bMaxX - bMinX), Math.max(1, bMaxY - bMinY)),
      )

      let violations = 0
      for (let i = 0; i < nCount; i += 1) {
        for (let j = i + 1; j < nCount; j += 1) {
          const xi = xs[i] ?? 0
          const yi = ys[i] ?? 0
          const xj = xs[j] ?? 0
          const yj = ys[j] ?? 0
          const ri = rs[i] ?? 4.5
          const rj = rs[j] ?? 4.5
          const reqScreenDist = (ri + rj) * 1.18 + 3.5
          const reqGraphDist = reqScreenDist / effPxPerUnit
          const dx = xj - xi
          const dy = yj - yi
          const dist = Math.hypot(dx, dy)
          if (dist < reqGraphDist - 1e-5) {
            violations += 1
            let ux: number
            let uy: number
            if (dist > 1e-6) {
              ux = dx / dist
              uy = dy / dist
            } else {
              const phi = ((i * 11 + j * 17) % 16) * (Math.PI / 8)
              ux = Math.cos(phi)
              uy = Math.sin(phi)
            }
            const push = (reqGraphDist - dist) * 0.54
            const wi = rj / (ri + rj)
            const wj = 1 - wi
            xs[i] = xi - ux * push * wi
            ys[i] = yi - uy * push * wi
            xs[j] = xj + ux * push * wj
            ys[j] = yj + uy * push * wj
          }
        }
      }
      if (violations === 0) break
    }

    // Center final coordinates cleanly around (0, 0)
    let fMinX = Number.POSITIVE_INFINITY
    let fMaxX = Number.NEGATIVE_INFINITY
    let fMinY = Number.POSITIVE_INFINITY
    let fMaxY = Number.NEGATIVE_INFINITY
    for (let i = 0; i < nCount; i += 1) {
      const xi = xs[i] ?? 0
      const yi = ys[i] ?? 0
      if (xi < fMinX) fMinX = xi
      if (xi > fMaxX) fMaxX = xi
      if (yi < fMinY) fMinY = yi
      if (yi > fMaxY) fMaxY = yi
    }
    const fMidX = 0.5 * (fMinX + fMaxX)
    const fMidY = 0.5 * (fMinY + fMaxY)
    sortedNodes.forEach((n, i) => {
      graph.setNodeAttribute(n.id, 'x', normalizeZero((xs[i] ?? 0) - fMidX))
      graph.setNodeAttribute(n.id, 'y', normalizeZero((ys[i] ?? 0) - fMidY))
    })
  }

  const strictVisibleNodeIds = Array.from(strictVisibleSet).sort(compareCodePoint)

  return {
    graph,
    communities,
    backboneEdgeCount,
    strictEdgeCount,
    strictVisibleNodeIds,
  }
}

/**
 * Builds graceful horizontal arc Shortest Collaboration Path graph with optional mutual/fan context ring.
 */
export function buildPathGraph(input: PathPipelineInput): PathGraphResult {
  const graph: CoauthorGraph = new Graph<CoauthorNodeAttrs, CoauthorEdgeAttrs>({
    type: 'undirected',
    multi: false,
    allowSelfLoops: false,
  })

  // Preserve exact ordered sequence of pathNodes (deduplicating accidental repeats while keeping order)
  const pathNodes: PipelineScholarInput[] = []
  const pathIndexById = new Map<string, number>()
  for (const node of input.pathNodes) {
    if (!node.id || pathIndexById.has(node.id)) continue
    pathIndexById.set(node.id, pathNodes.length)
    pathNodes.push(node)
  }

  const pathLen = pathNodes.length
  const stepX = 156
  const bowHeight = pathLen >= 3 ? Math.min(52, (pathLen - 1) * 15) : 0
  const pathCoords = new Map<string, { x: number; y: number }>()
  const nameById = new Map<string, string>()

  pathNodes.forEach((node, idx) => {
    const cleanName = node.name.trim() || node.id
    nameById.set(node.id, cleanName)
    const u = pathLen > 1 ? idx / (pathLen - 1) : 0.5
    const x = (idx - (pathLen - 1) / 2) * stepX
    // Gentle upward arc; for 2-node paths, subtle 4px tilt avoids zero-height bbox aspect degeneracy
    const y =
      pathLen >= 3
        ? 4 * u * (1 - u) * bowHeight
        : pathLen === 2
          ? idx === 0
            ? -4
            : 4
          : 0
    pathCoords.set(node.id, { x, y })

    const isEndpoint = idx === 0 || idx === pathLen - 1
    const pathNodeSize = isEndpoint ? 13.5 : 11.5
    graph.addNode(node.id, {
      x,
      y,
      size: pathNodeSize,
      baseSize: pathNodeSize,
      label: cleanName,
      color: CENTER_NODE_COLOR,
      borderColor: '#ffffff',
      borderSize: isEndpoint ? 0.18 : 0.14,
      type: 'border',
      forceLabel: true,
      zIndex: 15,
      scholarId: node.id,
      affiliation: cleanAffiliation(node.affiliation),
      role: 'path',
      kind: 'scholar',
      communityId: 1,
      communityColor: CENTER_NODE_COLOR,
      communityLabel: isEndpoint ? '路径端点' : '中继学者',
      degree: 0,
      hiddenInStrict: false,
    })
  })

  // Map consecutive path node pairs to hopIndex (0, 1, ..., pathLen - 2)
  const consecutiveHopByKey = new Map<string, number>()
  for (let h = 0; h + 1 < pathLen; h += 1) {
    const key = canonicalEdgeKey(pathNodes[h]!.id, pathNodes[h + 1]!.id)
    consecutiveHopByKey.set(key, h)
  }

  const addedEdgeKeys = new Set<string>()
  input.pathEdges.forEach((edge, idx) => {
    if (!edge.source_id || !edge.target_id || edge.source_id === edge.target_id) return
    if (!graph.hasNode(edge.source_id) || !graph.hasNode(edge.target_id)) return
    const key = canonicalEdgeKey(edge.source_id, edge.target_id)
    if (addedEdgeKeys.has(key)) return
    addedEdgeKeys.add(key)

    const weight = Math.max(1, Number.isFinite(edge.weight) ? edge.weight : 1)
    const hopIndex = consecutiveHopByKey.get(key) ?? idx
    graph.addUndirectedEdgeWithKey(key, edge.source_id, edge.target_id, {
      size: 2.8,
      color: CENTER_NODE_COLOR,
      label: `${weight} 篇`,
      forceLabel: true,
      zIndex: 12,
      sourceId: edge.source_id,
      targetId: edge.target_id,
      sourceName: nameById.get(edge.source_id) ?? edge.source_id,
      targetName: nameById.get(edge.target_id) ?? edge.target_id,
      weight,
      kind: 'path',
      inBackboneCore: true,
      inBackbone: true,
      hopIndex,
    })
  })

  // Optional context ring ("显示沿途关联圈")
  const rawContextNodes = input.contextNodes ?? []
  const rawContextEdges = input.contextEdges ?? []
  if (rawContextNodes.length > 0) {
    const contextById = new Map<string, PipelineScholarInput>()
    for (const cn of rawContextNodes) {
      if (!cn.id || pathIndexById.has(cn.id) || contextById.has(cn.id)) continue
      contextById.set(cn.id, cn)
      nameById.set(cn.id, cn.name.trim() || cn.id)
    }

    const validAllIds = new Set<string>([
      ...pathIndexById.keys(),
      ...contextById.keys(),
    ])
    const dedupedContextEdges = deduplicateUndirectedEdges(validAllIds, rawContextEdges).filter(
      (e) => !addedEdgeKeys.has(e.key),
    )

    // Determine which path node indices each context node attaches to
    const attachedPathIndices = new Map<string, number[]>()
    const maxWeightByContext = new Map<string, number>()
    for (const cnId of contextById.keys()) {
      attachedPathIndices.set(cnId, [])
      maxWeightByContext.set(cnId, 1)
    }

    for (const e of dedupedContextEdges) {
      const sIsPath = pathIndexById.has(e.sourceId)
      const tIsPath = pathIndexById.has(e.targetId)
      if (sIsPath && contextById.has(e.targetId)) {
        attachedPathIndices.get(e.targetId)?.push(pathIndexById.get(e.sourceId) ?? 0)
        maxWeightByContext.set(
          e.targetId,
          Math.max(maxWeightByContext.get(e.targetId) ?? 1, e.weight),
        )
      } else if (tIsPath && contextById.has(e.sourceId)) {
        attachedPathIndices.get(e.sourceId)?.push(pathIndexById.get(e.targetId) ?? 0)
        maxWeightByContext.set(
          e.sourceId,
          Math.max(maxWeightByContext.get(e.sourceId) ?? 1, e.weight),
        )
      }
    }

    // Partition into shared mutual neighbors (connected to >= 2 path nodes) vs single-anchor fans
    const mutualGroups = new Map<string, string[]>()
    const singleFanGroups = new Map<number, string[]>()

    const sortedContextIds = Array.from(contextById.keys()).sort((a, b) => {
      const wa = maxWeightByContext.get(a) ?? 1
      const wb = maxWeightByContext.get(b) ?? 1
      if (wb !== wa) return wb - wa
      return compareCodePoint(a, b)
    })

    for (const cnId of sortedContextIds) {
      const uniqueIndices = Array.from(new Set(attachedPathIndices.get(cnId) ?? [])).sort(
        (a, b) => a - b,
      )
      if (uniqueIndices.length >= 2) {
        const signature = uniqueIndices.join(',')
        const bucket = mutualGroups.get(signature)
        if (bucket) bucket.push(cnId)
        else mutualGroups.set(signature, [cnId])
      } else {
        const anchorIdx = uniqueIndices[0] ?? Math.floor(pathLen / 2)
        const bucket = singleFanGroups.get(anchorIdx)
        if (bucket) bucket.push(cnId)
        else singleFanGroups.set(anchorIdx, [cnId])
      }
    }

    const contextCoords = new Map<string, { x: number; y: number }>()

    // Place shared mutual neighbors centrally between their connected path nodes
    for (const [sig, cnIds] of mutualGroups.entries()) {
      const indices = sig.split(',').map((s) => Number.parseInt(s, 10))
      let sumX = 0
      let sumY = 0
      for (const pIdx of indices) {
        const pNode = pathNodes[pIdx]
        const pCoord = pNode ? pathCoords.get(pNode.id) : undefined
        sumX += pCoord?.x ?? 0
        sumY += pCoord?.y ?? 0
      }
      const midX = sumX / Math.max(1, indices.length)
      const midY = sumY / Math.max(1, indices.length)

      cnIds.forEach((cnId, rank) => {
        const side = rank % 2 === 0 ? 1 : -1
        const tier = Math.floor(rank / 2)
        const offsetX = ((tier % 3) - 1) * 26 * (tier > 0 ? 1 : 0)
        const offsetY = side * (62 + tier * 26)
        contextCoords.set(cnId, {
          x: midX + offsetX,
          y: midY + offsetY,
        })
      })
    }

    // Place single-anchor context nodes cleanly in upper/lower fan bands
    for (const [pIdx, cnIds] of singleFanGroups.entries()) {
      const anchorNode = pathNodes[pIdx]
      const anchorCoord = (anchorNode && pathCoords.get(anchorNode.id)) ?? { x: 0, y: 0 }
      const upperBand: string[] = []
      const lowerBand: string[] = []
      cnIds.forEach((id, i) => {
        // Alternate primary fan polarity across path hops so adjacent fans interleave gracefully
        const preferUpper = (pIdx + i) % 2 === 0
        if (preferUpper) upperBand.push(id)
        else lowerBand.push(id)
      })

      const placeFanBand = (bandIds: string[], sign: 1 | -1) => {
        if (bandIds.length === 0) return
        let centerAngle = sign * (Math.PI / 2)
        if (pathLen >= 2 && pIdx === 0) {
          centerAngle = sign * (Math.PI * 0.64)
        } else if (pathLen >= 2 && pIdx === pathLen - 1) {
          centerAngle = sign * (Math.PI * 0.36)
        }
        const maxSpread = Math.min(Math.PI * 0.56, Math.max(0.24, (bandIds.length - 1) * 0.24))

        bandIds.forEach((cnId, j) => {
          const frac = bandIds.length === 1 ? 0 : j / (bandIds.length - 1) - 0.5
          const angle = centerAngle + frac * maxSpread
          const radius = 74 + (j % 2) * 18 + Math.floor(j / 6) * 24
          contextCoords.set(cnId, {
            x: anchorCoord.x + radius * Math.cos(angle),
            y: anchorCoord.y + radius * Math.sin(angle),
          })
        })
      }

      placeFanBand(upperBand, 1)
      placeFanBand(lowerBand, -1)
    }

    for (const [cnId, cn] of contextById.entries()) {
      const coords = contextCoords.get(cnId) ?? { x: 0, y: -80 }
      graph.addNode(cnId, {
        x: coords.x,
        y: coords.y,
        size: 5.2,
        baseSize: 5.2,
        label: nameById.get(cnId) ?? cnId,
        color: MINOR_CLUSTER_COLOR,
        borderColor: '#ffffff',
        borderSize: 0.14,
        type: 'border',
        forceLabel: false,
        zIndex: 3,
        scholarId: cnId,
        affiliation: cleanAffiliation(cn.affiliation),
        role: 'context',
        kind: 'scholar',
        communityId: 2,
        communityColor: MINOR_CLUSTER_COLOR,
        communityLabel: '沿途关联学者',
        degree: 0,
        hiddenInStrict: false,
      })
    }

    const ctxWeights = dedupedContextEdges.map((e) => e.weight)
    const ctxScaler = createLogScaler(
      ctxWeights.length > 0 ? Math.min(...ctxWeights) : 1,
      ctxWeights.length > 0 ? Math.max(...ctxWeights) : 1,
    )

    for (const e of dedupedContextEdges) {
      if (!graph.hasNode(e.sourceId) || !graph.hasNode(e.targetId)) continue
      addedEdgeKeys.add(e.key)
      const size = Number((0.75 + ctxScaler(e.weight) * 0.7).toFixed(2))
      graph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, {
        size,
        color: '#cfd8d4',
        zIndex: 1,
        sourceId: e.sourceId,
        targetId: e.targetId,
        sourceName: nameById.get(e.sourceId) ?? e.sourceId,
        targetName: nameById.get(e.targetId) ?? e.targetId,
        weight: e.weight,
        kind: 'context',
        inBackboneCore: e.weight >= 2,
        inBackbone: e.weight >= 2,
      })
    }
  }

  // Update node degrees and strict-mode flags
  const strictSet = new Set<string>(pathIndexById.keys())
  graph.forEachEdge((_edge, attrs, source, target) => {
    if (attrs.weight >= 2 || attrs.kind === 'path') {
      strictSet.add(source)
      strictSet.add(target)
    }
  })
  graph.forEachNode((nodeId) => {
    graph.setNodeAttribute(nodeId, 'degree', graph.degree(nodeId))
    graph.setNodeAttribute(nodeId, 'hiddenInStrict', !strictSet.has(nodeId))
  })

  return { graph }
}

/**
 * Pure helper counting visible nodes in Overview graph under legacy BackboneMode.
 */
export function computeVisibleOverviewNodeCount(
  graph: CoauthorGraph,
  backboneMode: BackboneMode = 'all',
): number {
  if (backboneMode !== 'strict') {
    return graph.order
  }
  let count = 0
  graph.forEachNode((_id, attrs) => {
    if (!attrs.hiddenInStrict) count += 1
  })
  return count
}

interface CategoryAssignmentResult {
  legend: TeamLegendItem[]
  keyByNodeId: Map<string, string>
  labelByNodeId: Map<string, string>
  colorByNodeId: Map<string, string>
}

/**
 * Maps arbitrary categories (e.g. 26 root topics or 30+ organizations) deterministically
 * onto `SUPERGRAPH_PALETTE` (up to 12 hues, or top 11 + neutral `#8a9690` "其他 / 未分类"
 * when > 12 categories exist).
 */
function buildCategoryLegendAndColors(
  items: ReadonlyArray<{
    itemId: string
    rawKey: string | null
    rawLabel: string | null
    scholarWeight: number
  }>,
  unclassifiedFallbackLabel: string,
): CategoryAssignmentResult {
  interface Bucket {
    rawKey: string
    label: string
    count: number
    scholarCount: number
    itemIds: string[]
  }

  const buckets = new Map<string, Bucket>()
  const unclassifiedIds: string[] = []
  let unclassifiedScholarCount = 0

  for (const item of items) {
    const cleanLabel = (item.rawLabel ?? '').trim()
    const cleanKey = (item.rawKey ?? '').trim() || cleanLabel
    const weight = Math.max(0, Number.isFinite(item.scholarWeight) ? item.scholarWeight : 0)
    if (!cleanKey || !cleanLabel) {
      unclassifiedIds.push(item.itemId)
      unclassifiedScholarCount += weight
      continue
    }
    const existing = buckets.get(cleanKey)
    if (existing) {
      existing.count += 1
      existing.scholarCount += weight
      existing.itemIds.push(item.itemId)
    } else {
      buckets.set(cleanKey, {
        rawKey: cleanKey,
        label: cleanLabel,
        count: 1,
        scholarCount: weight,
        itemIds: [item.itemId],
      })
    }
  }

  const sortedBuckets = Array.from(buckets.values()).sort((a, b) => {
    if (b.count !== a.count) return b.count - a.count
    if (b.scholarCount !== a.scholarCount) return b.scholarCount - a.scholarCount
    return compareCodePoint(a.rawKey, b.rawKey)
  })

  // Keep total legend items <= 12:
  // - If <= 12 named categories and 0 unclassified -> all named categories get distinct hues (up to 12).
  // - Otherwise -> top 11 named categories get distinct hues + 1 neutral `#8a9690` bucket for tail/unclassified.
  const hasTailOrUnclassified =
    sortedBuckets.length > SUPERGRAPH_PALETTE.length || unclassifiedIds.length > 0
  const maxNamedSlots =
    sortedBuckets.length > SUPERGRAPH_PALETTE.length
      ? SUPERGRAPH_PALETTE.length - 1
      : SUPERGRAPH_PALETTE.length

  const topBuckets = sortedBuckets.slice(0, maxNamedSlots)
  const tailBuckets = sortedBuckets.slice(maxNamedSlots)

  const legend: TeamLegendItem[] = []
  const keyByNodeId = new Map<string, string>()
  const labelByNodeId = new Map<string, string>()
  const colorByNodeId = new Map<string, string>()

  topBuckets.forEach((bucket, idx) => {
    const color = SUPERGRAPH_PALETTE[idx] ?? SUPERGRAPH_OTHER_COLOR
    legend.push({
      key: bucket.rawKey,
      label: bucket.label,
      color,
      count: bucket.count,
      scholarCount: bucket.scholarCount,
    })
    for (const id of bucket.itemIds) {
      keyByNodeId.set(id, bucket.rawKey)
      labelByNodeId.set(id, bucket.label)
      colorByNodeId.set(id, color)
    }
  })

  if (hasTailOrUnclassified && (tailBuckets.length > 0 || unclassifiedIds.length > 0)) {
    let otherCount = unclassifiedIds.length
    let otherScholarCount = unclassifiedScholarCount
    for (const tail of tailBuckets) {
      otherCount += tail.count
      otherScholarCount += tail.scholarCount
      for (const id of tail.itemIds) {
        keyByNodeId.set(id, SUPERGRAPH_OTHER_KEY)
        labelByNodeId.set(id, tail.label)
        colorByNodeId.set(id, SUPERGRAPH_OTHER_COLOR)
      }
    }
    for (const id of unclassifiedIds) {
      keyByNodeId.set(id, SUPERGRAPH_OTHER_KEY)
      labelByNodeId.set(id, unclassifiedFallbackLabel)
      colorByNodeId.set(id, SUPERGRAPH_OTHER_COLOR)
    }
    const otherLabel =
      tailBuckets.length > 0 && unclassifiedIds.length > 0
        ? '其他 / 未分类'
        : tailBuckets.length > 0
          ? '其他类别'
          : unclassifiedFallbackLabel
    legend.push({
      key: SUPERGRAPH_OTHER_KEY,
      label: otherLabel,
      color: SUPERGRAPH_OTHER_COLOR,
      count: otherCount,
      scholarCount: otherScholarCount,
    })
  }

  return {
    legend,
    keyByNodeId,
    labelByNodeId,
    colorByNodeId,
  }
}

function classifyBridgeDegreeBin(bridgeDegree: number): (typeof BRIDGE_DEGREE_PALETTE)[number] {
  const safe = Math.max(0, Number.isFinite(bridgeDegree) ? Math.floor(bridgeDegree) : 0)
  if (safe === 0) return BRIDGE_DEGREE_PALETTE[0]
  if (safe <= 2) return BRIDGE_DEGREE_PALETTE[1]
  if (safe <= 7) return BRIDGE_DEGREE_PALETTE[2]
  return BRIDGE_DEGREE_PALETTE[3]
}

function compactScholarDisplayName(rawName: string, maxChars = 15): string {
  const clean = rawName.trim().replace(/\s+/g, ' ')
  if (clean.length <= maxChars) return clean
  const parts = clean.split(' ')
  if (parts.length >= 2) {
    const firstInitialLast = `${parts[0]![0]}. ${parts[parts.length - 1]!}`
    if (firstInitialLast.length <= maxChars) {
      return firstInitialLast
    }
  }
  return `${clean.slice(0, maxChars - 1).trimEnd()}…`
}

/**
 * Formats a concise canvas-friendly team label (e.g. "吕卫锋 团队" or "Wei Zhang 团队")
 * so Level 0 labels never collide with 35-character multi-leader strings at overview zoom.
 */
export function formatConciseTeamLabel(
  rawTitle: string,
  primaryLeaderName?: string | null,
): string {
  const cleanTitle = rawTitle.trim()
  const hasMultiLeaderSep = /[、,，;/]/.test(cleanTitle)
  if (!hasMultiLeaderSep && cleanTitle.length > 0 && cleanTitle.length <= 16) {
    return cleanTitle
  }

  const leader = (primaryLeaderName ?? '').trim()
  if (leader) {
    const compactLead = compactScholarDisplayName(leader, 15)
    return /(?:团队|课题组|Team)$/i.test(compactLead) ? compactLead : `${compactLead} 团队`
  }

  if (hasMultiLeaderSep) {
    const firstSeg = (cleanTitle.split(/[、,，;/]/)[0] ?? '')
      .replace(/\s*(?:等)?(?:研究)?(?:团队|课题组|Team)\s*$/i, '')
      .trim()
    if (firstSeg) {
      return `${compactScholarDisplayName(firstSeg, 15)} 团队`
    }
  }

  return cleanTitle.length <= 18 ? cleanTitle : `${cleanTitle.slice(0, 17).trimEnd()}…`
}

/**
 * Builds Level 0 Team Super-Graph (up to 2,000+ team bubbles & 6,000 cross-team edges)
 * in < 15 ms using precomputed Rust `(x, y)` coordinates, precomputed importance `rankIndex`,
 * logarithmic bubble radii (`3.4 px` to `13.5 px`), and multi-dimension semantic colors (`topic` / `org` / `bridge`).
 */
export function buildTeamSuperGraph(input: TeamSuperGraphPipelineInput): TeamSuperGraphResult {
  const graph: CoauthorGraph = new Graph<CoauthorNodeAttrs, CoauthorEdgeAttrs>({
    type: 'undirected',
    multi: false,
    allowSelfLoops: false,
  })

  const defaultColorBy: 'topic' | 'org' = input.resolvedDefaultColorBy ?? 'org'

  // 1. Deduplicate teams by team_id
  const teamById = new Map<string, TeamSuperGraphNodeInput>()
  for (const t of input.teams) {
    if (!t.team_id) continue
    const prev = teamById.get(t.team_id)
    if (!prev || t.member_count > prev.member_count) {
      teamById.set(t.team_id, t)
    }
  }

  // 2. Rank teams deterministically by (member_count DESC, paper_count DESC, bridge_degree DESC, team_id ASC)
  const rankedTeams = Array.from(teamById.values()).sort((a, b) => {
    if (b.member_count !== a.member_count) return b.member_count - a.member_count
    if (b.paper_count !== a.paper_count) return b.paper_count - a.paper_count
    if (b.bridge_degree !== a.bridge_degree) return b.bridge_degree - a.bridge_degree
    return compareCodePoint(a.team_id, b.team_id)
  })

  const validTeamIds = new Set(rankedTeams.map((t) => t.team_id))

  // 3. Semantic category coloring: topic, org, and 4-step bridge ramp
  const topicAssignment = buildCategoryLegendAndColors(
    rankedTeams.map((t) => ({
      itemId: t.team_id,
      rawKey: t.primary_topic?.id ?? null,
      rawLabel: t.primary_topic?.name ?? null,
      scholarWeight: Math.max(0, t.member_count),
    })),
    '未分类学科',
  )

  const orgAssignment = buildCategoryLegendAndColors(
    rankedTeams.map((t) => ({
      itemId: t.team_id,
      rawKey: t.primary_org?.id ?? null,
      rawLabel: t.primary_org?.name ?? null,
      scholarWeight: Math.max(0, t.member_count),
    })),
    '未署名机构',
  )

  const bridgeCounts = new Map<string, { count: number; scholarCount: number }>()
  for (const bin of BRIDGE_DEGREE_PALETTE) {
    bridgeCounts.set(bin.key, { count: 0, scholarCount: 0 })
  }
  for (const t of rankedTeams) {
    const bin = classifyBridgeDegreeBin(t.bridge_degree)
    const entry = bridgeCounts.get(bin.key)
    if (entry) {
      entry.count += 1
      entry.scholarCount += Math.max(0, t.member_count)
    }
  }
  const bridgeLegend: TeamLegendItem[] = BRIDGE_DEGREE_PALETTE.filter(
    (bin) => (bridgeCounts.get(bin.key)?.count ?? 0) > 0,
  ).map((bin) => ({
    key: bin.key,
    label: bin.label,
    color: bin.color,
    count: bridgeCounts.get(bin.key)?.count ?? 0,
    scholarCount: bridgeCounts.get(bin.key)?.scholarCount ?? 0,
  }))

  // 4. Coordinate resolution: fast-path precomputed Rust (x, y) with deterministic elliptical fallback
  const targetAspect =
    input.viewport &&
    Number.isFinite(input.viewport.width) &&
    Number.isFinite(input.viewport.height) &&
    input.viewport.width > 200 &&
    input.viewport.height > 200
      ? Math.min(2.15, Math.max(1.3, input.viewport.width / input.viewport.height))
      : OVERVIEW_TARGET_ASPECT

  let finiteCount = 0
  let rawMinX = Number.POSITIVE_INFINITY
  let rawMaxX = Number.NEGATIVE_INFINITY
  let rawMinY = Number.POSITIVE_INFINITY
  let rawMaxY = Number.NEGATIVE_INFINITY

  for (const t of rankedTeams) {
    if (Number.isFinite(t.x) && Number.isFinite(t.y)) {
      finiteCount += 1
      if (t.x < rawMinX) rawMinX = t.x
      if (t.x > rawMaxX) rawMaxX = t.x
      if (t.y < rawMinY) rawMinY = t.y
      if (t.y > rawMaxY) rawMaxY = t.y
    }
  }

  const isDegenerate =
    rankedTeams.length > 1 &&
    (finiteCount < Math.ceil(rankedTeams.length * 0.5) ||
      (rawMaxX - rawMinX < 1e-6 && rawMaxY - rawMinY < 1e-6))

  const coordsByTeamId = new Map<string, { x: number; y: number }>()
  if (rankedTeams.length === 1) {
    coordsByTeamId.set(rankedTeams[0]!.team_id, { x: 0, y: 0 })
  } else if (!isDegenerate && finiteCount > 0) {
    const midX = 0.5 * (rawMinX + rawMaxX)
    const midY = 0.5 * (rawMinY + rawMaxY)
    const outerR = Math.max(60, 0.56 * Math.max(rawMaxX - rawMinX, rawMaxY - rawMinY) + 32)
    let missingIdx = 0

    for (const t of rankedTeams) {
      if (Number.isFinite(t.x) && Number.isFinite(t.y)) {
        coordsByTeamId.set(t.team_id, {
          x: normalizeZero(t.x - midX),
          y: normalizeZero(t.y - midY),
        })
      } else {
        const theta = missingIdx * GOLDEN_ANGLE
        const r = outerR + 18 * Math.sqrt(missingIdx + 1)
        coordsByTeamId.set(t.team_id, {
          x: normalizeZero(targetAspect * r * Math.cos(theta)),
          y: normalizeZero(r * Math.sin(theta)),
        })
        missingIdx += 1
      }
    }
  } else {
    // Deterministic widescreen golden-angle elliptical phyllotaxis fallback
    const step = 28
    let fMinX = Number.POSITIVE_INFINITY
    let fMaxX = Number.NEGATIVE_INFINITY
    let fMinY = Number.POSITIVE_INFINITY
    let fMaxY = Number.NEGATIVE_INFINITY
    const rawFallback: Array<{ id: string; x: number; y: number }> = []

    rankedTeams.forEach((t, rankIdx) => {
      const r = rankIdx === 0 ? 0 : step * Math.sqrt(rankIdx + 0.35)
      const theta = rankIdx * GOLDEN_ANGLE + 0.24
      const x = targetAspect * r * Math.cos(theta)
      const y = r * Math.sin(theta)
      if (x < fMinX) fMinX = x
      if (x > fMaxX) fMaxX = x
      if (y < fMinY) fMinY = y
      if (y > fMaxY) fMaxY = y
      rawFallback.push({ id: t.team_id, x, y })
    })

    const fMidX = Number.isFinite(fMinX) ? 0.5 * (fMinX + fMaxX) : 0
    const fMidY = Number.isFinite(fMinY) ? 0.5 * (fMinY + fMaxY) : 0
    for (const item of rawFallback) {
      coordsByTeamId.set(item.id, {
        x: normalizeZero(item.x - fMidX),
        y: normalizeZero(item.y - fMidY),
      })
    }
  }

  // 5. Smooth logarithmic bubble radius: 3.4 px (2-person team) -> 13.5 px (mega-team)
  const maxMemberCount = rankedTeams.reduce((acc, t) => Math.max(acc, t.member_count), 0)
  const sizeDomainMax = Math.max(60, maxMemberCount)
  const memberSizeScaler = createLogScaler(2, sizeDomainMax)

  const titleByTeamId = new Map<string, string>()

  rankedTeams.forEach((t, rankIdx) => {
    const cleanTitle = t.title.trim() || t.team_id
    titleByTeamId.set(t.team_id, cleanTitle)

    const safeMembers = Math.max(1, Number.isFinite(t.member_count) ? t.member_count : 1)
    const normT = safeMembers <= 2 ? 0 : memberSizeScaler(safeMembers)
    const baseSize = Math.round((3.4 + normT * (13.5 - 3.4)) * 100) / 100

    const topicColor = topicAssignment.colorByNodeId.get(t.team_id) ?? SUPERGRAPH_OTHER_COLOR
    const orgColor = orgAssignment.colorByNodeId.get(t.team_id) ?? SUPERGRAPH_OTHER_COLOR
    const bridgeBin = classifyBridgeDegreeBin(t.bridge_degree)
    const bridgeColor = bridgeBin.color

    const initialColor = defaultColorBy === 'topic' ? topicColor : orgColor
    const topicKey = topicAssignment.keyByNodeId.get(t.team_id) ?? SUPERGRAPH_OTHER_KEY
    const topicLabel = topicAssignment.labelByNodeId.get(t.team_id) ?? '未分类学科'
    const orgKey = orgAssignment.keyByNodeId.get(t.team_id) ?? SUPERGRAPH_OTHER_KEY
    const orgLabel = orgAssignment.labelByNodeId.get(t.team_id) ?? '未署名机构'
    const leadersPreview = (t.leaders ?? [])
      .slice(0, 3)
      .map((l) => l.name.trim())
      .filter(Boolean)
      .join('、')

    const pos = coordsByTeamId.get(t.team_id) ?? { x: 0, y: 0 }
    const isTopFlagship = rankIdx < 8
    const shortLabel = formatConciseTeamLabel(cleanTitle, t.leaders?.[0]?.name)

    graph.addNode(t.team_id, {
      x: pos.x,
      y: pos.y,
      size: baseSize,
      baseSize,
      label: cleanTitle,
      fullTitle: cleanTitle,
      shortLabel,
      color: initialColor,
      borderColor: '#ffffff',
      borderSize: 0.11,
      type: 'border',
      forceLabel: isTopFlagship,
      zIndex: isTopFlagship ? 10 : 4,
      scholarId: t.leaders?.[0]?.scholar_id || t.team_id,
      affiliation: orgLabel === '未署名机构' ? '' : orgLabel,
      role: 'team',
      kind: 'team',
      communityId: rankIdx + 1,
      communityColor: initialColor,
      communityLabel: topicLabel,
      degree: Math.max(0, t.bridge_degree),
      paperCount: Math.max(0, t.paper_count),
      memberCount: safeMembers,
      bridgeDegree: Math.max(0, t.bridge_degree),
      rankIndex: rankIdx,
      topicKey,
      topicLabel,
      orgKey,
      orgLabel,
      bridgeKey: bridgeBin.key,
      topicColor,
      orgColor,
      bridgeColor,
      defaultColorBy,
      leadersPreview,
      hiddenInStrict: safeMembers < 5,
    })
  })

  // 6. Deduplicate and add cross-team edges
  interface DedupedTeamEdge {
    key: string
    sourceId: string
    targetId: string
    weight: number
    inBackbone: boolean
  }

  const edgeByKey = new Map<string, DedupedTeamEdge>()
  for (const e of input.edges) {
    if (!e.source_team_id || !e.target_team_id || e.source_team_id === e.target_team_id) {
      continue
    }
    if (!validTeamIds.has(e.source_team_id) || !validTeamIds.has(e.target_team_id)) {
      continue
    }
    const weight = Math.max(1, Number.isFinite(e.weight) ? e.weight : 1)
    const key = canonicalEdgeKey(e.source_team_id, e.target_team_id)
    const [u, v] =
      e.source_team_id < e.target_team_id
        ? [e.source_team_id, e.target_team_id]
        : [e.target_team_id, e.source_team_id]
    const prev = edgeByKey.get(key)
    if (!prev) {
      edgeByKey.set(key, {
        key,
        sourceId: u,
        targetId: v,
        weight,
        inBackbone: Boolean(e.in_backbone),
      })
    } else {
      if (weight > prev.weight) prev.weight = weight
      if (e.in_backbone) prev.inBackbone = true
    }
  }

  const sortedTeamEdges = Array.from(edgeByKey.values()).sort((a, b) =>
    compareCodePoint(a.key, b.key),
  )

  let maxWeight = 0
  let minWeight = Number.POSITIVE_INFINITY
  for (const e of sortedTeamEdges) {
    if (e.weight > maxWeight) maxWeight = e.weight
    if (e.weight < minWeight) minWeight = e.weight
  }
  if (!Number.isFinite(minWeight)) minWeight = 1
  const edgeScaler = createLogScaler(minWeight, Math.max(minWeight, maxWeight))

  let backboneEdges = 0
  for (const e of sortedTeamEdges) {
    if (e.inBackbone) backboneEdges += 1
    const normWeight = edgeScaler(e.weight)
    const size = e.inBackbone
      ? Math.round((0.55 + normWeight * (1.45 - 0.55)) * 100) / 100
      : Math.round((0.35 + normWeight * (0.75 - 0.35)) * 100) / 100
    graph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, {
      size,
      color: e.inBackbone ? 'rgba(74, 108, 99, 0.22)' : 'rgba(148, 163, 158, 0.08)',
      zIndex: e.inBackbone ? 2 : 1,
      sourceId: e.sourceId,
      targetId: e.targetId,
      sourceName: titleByTeamId.get(e.sourceId) ?? e.sourceId,
      targetName: titleByTeamId.get(e.targetId) ?? e.targetId,
      weight: e.weight,
      kind: e.inBackbone ? 'core' : 'weak',
      inBackboneCore: e.inBackbone,
      inBackbone: e.inBackbone,
      isTeamEdge: true,
    })
  }

  return {
    graph,
    defaultColorBy,
    legends: {
      topic: topicAssignment.legend,
      org: orgAssignment.legend,
      bridge: bridgeLegend,
    },
    stats: {
      totalTeams: rankedTeams.length,
      totalEdges: sortedTeamEdges.length,
      backboneEdges,
      maxWeight,
      maxMemberCount,
    },
  }
}

/**
 * Builds Level 1 Team Internal Scholar Network using Louvain internal sub-group detection,
 * our proven 3-stage widescreen (~1.75 : 1) pixel-calibrated cluster packing + zero-overlap disc separation,
 * MST backbone tagging (`inBackbone`), semantic `community` vs `org` coloring, and external bridge scholar metadata.
 */
export function buildTeamDetailGraph(input: TeamDetailPipelineInput): TeamDetailGraphResult {
  // 1. Deduplicate scholar nodes deterministically
  const scholarById = new Map<string, TeamDetailScholarInput>()
  for (const n of input.nodes) {
    if (!n.id) continue
    const prev = scholarById.get(n.id)
    if (!prev || n.degree > prev.degree) {
      scholarById.set(n.id, n)
    }
  }
  const sortedScholars = Array.from(scholarById.values()).sort((a, b) =>
    compareCodePoint(a.id, b.id),
  )

  // 2. Reuse our proven 3-stage Louvain + widescreen (~1.75:1) zero-overlap layout engine!
  const baseOverview = buildOverviewGraph({
    nodes: sortedScholars.map((s) => ({
      id: s.id,
      name: s.name,
      affiliation: s.affiliation,
      degree: s.degree,
      paper_count: s.paper_count,
    })),
    edges: [...input.edges],
  })

  const graph = baseOverview.graph

  // Pre-boost official team leaders before running final zero-overlap screen-space separation
  let leaderCount = 0
  for (const s of sortedScholars) {
    if (!s.is_leader || !graph.hasNode(s.id)) continue
    leaderCount += 1
    const curSize = graph.getNodeAttribute(s.id, 'size')
    const boosted = Math.max(curSize, 9.6)
    graph.setNodeAttribute(s.id, 'size', boosted)
    graph.setNodeAttribute(s.id, 'baseSize', boosted)
  }

  // Re-verify zero-overlap after leader boost or when caller passes a custom viewport
  const hasCustomViewport = Boolean(
    input.viewport &&
      Number.isFinite(input.viewport.width) &&
      Number.isFinite(input.viewport.height) &&
      input.viewport.width > 240 &&
      input.viewport.height > 200,
  )
  if (graph.order > 1 && (leaderCount > 0 || hasCustomViewport)) {
    const stageW = hasCustomViewport ? input.viewport!.width : 1141
    const stageH = hasCustomViewport ? input.viewport!.height : 589
    const nCount = sortedScholars.length
    const xs = sortedScholars.map((s) => graph.getNodeAttribute(s.id, 'x'))
    const ys = sortedScholars.map((s) => graph.getNodeAttribute(s.id, 'y'))
    const rs = sortedScholars.map((s) => graph.getNodeAttribute(s.id, 'size'))

    for (let pass = 0; pass < 16; pass += 1) {
      let bMinX = Number.POSITIVE_INFINITY
      let bMaxX = Number.NEGATIVE_INFINITY
      let bMinY = Number.POSITIVE_INFINITY
      let bMaxY = Number.NEGATIVE_INFINITY
      for (let i = 0; i < nCount; i += 1) {
        const xi = xs[i] ?? 0
        const yi = ys[i] ?? 0
        if (xi < bMinX) bMinX = xi
        if (xi > bMaxX) bMaxX = xi
        if (yi < bMinY) bMinY = yi
        if (yi > bMaxY) bMaxY = yi
      }
      const spanX = Math.max(1, bMaxX - bMinX)
      const spanY = Math.max(1, bMaxY - bMinY)
      const effPxPerUnit = Math.max(
        0.25,
        Math.min(
          computeConservativePxPerUnit(spanX, spanY),
          computeSigmaPxPerUnit(spanX, spanY, stageW, stageH, SIGMA_STAGE_PADDING),
        ),
      )

      let violations = 0
      for (let i = 0; i < nCount; i += 1) {
        for (let j = i + 1; j < nCount; j += 1) {
          const xi = xs[i] ?? 0
          const yi = ys[i] ?? 0
          const xj = xs[j] ?? 0
          const yj = ys[j] ?? 0
          const ri = rs[i] ?? 4.5
          const rj = rs[j] ?? 4.5
          const reqGraphDist = ((ri + rj) * 1.18 + 3.5) / effPxPerUnit
          const dx = xj - xi
          const dy = yj - yi
          const dist = Math.hypot(dx, dy)
          if (dist < reqGraphDist - 1e-5) {
            violations += 1
            let ux: number
            let uy: number
            if (dist > 1e-6) {
              ux = dx / dist
              uy = dy / dist
            } else {
              const phi = ((i * 11 + j * 17) % 16) * (Math.PI / 8)
              ux = Math.cos(phi)
              uy = Math.sin(phi)
            }
            const push = (reqGraphDist - dist) * 0.54
            const wi = rj / (ri + rj)
            const wj = 1 - wi
            xs[i] = xi - ux * push * wi
            ys[i] = yi - uy * push * wi
            xs[j] = xj + ux * push * wj
            ys[j] = yj + uy * push * wj
          }
        }
      }
      if (violations === 0) break
    }

    let fMinX = Number.POSITIVE_INFINITY
    let fMaxX = Number.NEGATIVE_INFINITY
    let fMinY = Number.POSITIVE_INFINITY
    let fMaxY = Number.NEGATIVE_INFINITY
    for (let i = 0; i < nCount; i += 1) {
      const xi = xs[i] ?? 0
      const yi = ys[i] ?? 0
      if (xi < fMinX) fMinX = xi
      if (xi > fMaxX) fMaxX = xi
      if (yi < fMinY) fMinY = yi
      if (yi > fMaxY) fMaxY = yi
    }
    const fMidX = Number.isFinite(fMinX) ? 0.5 * (fMinX + fMaxX) : 0
    const fMidY = Number.isFinite(fMinY) ? 0.5 * (fMinY + fMaxY) : 0
    sortedScholars.forEach((s, i) => {
      graph.setNodeAttribute(s.id, 'x', normalizeZero((xs[i] ?? 0) - fMidX))
      graph.setNodeAttribute(s.id, 'y', normalizeZero((ys[i] ?? 0) - fMidY))
    })
  }

  // 3. Build affiliation (org) semantic palette & internal sub-community legend
  const orgAssignment = buildCategoryLegendAndColors(
    sortedScholars.map((s) => {
      const cleanAff = cleanAffiliation(s.affiliation)
      const normKey = normalizeAffiliationKey(s.affiliation)
      return {
        itemId: s.id,
        rawKey: normKey ? `org:${normKey}` : null,
        rawLabel: cleanAff || null,
        scholarWeight: 1,
      }
    }),
    '未署名机构',
  )

  const communityLegend: TeamLegendItem[] = baseOverview.communities.map((comm) => ({
    key: `comm:${comm.id}`,
    label: comm.title,
    color: comm.color,
    count: comm.memberCount,
    scholarCount: comm.memberCount,
  }))

  // 4. Rank scholars by (is_leader DESC, degree DESC, paper_count DESC, id ASC) and enrich bridge/leader attributes
  const rankedScholars = [...sortedScholars].sort((a, b) => {
    if (a.is_leader !== b.is_leader) return a.is_leader ? -1 : 1
    const da = graph.hasNode(a.id) ? graph.getNodeAttribute(a.id, 'degree') : a.degree
    const db = graph.hasNode(b.id) ? graph.getNodeAttribute(b.id, 'degree') : b.degree
    if (db !== da) return db - da
    if (b.paper_count !== a.paper_count) return b.paper_count - a.paper_count
    return compareCodePoint(a.id, b.id)
  })
  const rankByScholarId = new Map<string, number>()
  rankedScholars.forEach((s, idx) => {
    rankByScholarId.set(s.id, idx)
  })

  let bridgeScholarCount = 0

  for (const s of sortedScholars) {
    if (!graph.hasNode(s.id)) continue
    const sortedBridges = [...(s.bridge_teams ?? [])].sort((a, b) => {
      if (b.weight !== a.weight) return b.weight - a.weight
      return compareCodePoint(a.team_id, b.team_id)
    })
    const bridgeCount = sortedBridges.length
    const isBridgeScholar = bridgeCount > 0
    if (isBridgeScholar) bridgeScholarCount += 1

    const existingAttrs = graph.getNodeAttributes(s.id)
    const commColor = existingAttrs.communityColor ?? existingAttrs.color
    const orgColor = orgAssignment.colorByNodeId.get(s.id) ?? SUPERGRAPH_OTHER_COLOR
    const orgKey = orgAssignment.keyByNodeId.get(s.id) ?? SUPERGRAPH_OTHER_KEY
    const orgLabel = orgAssignment.labelByNodeId.get(s.id) ?? '未署名机构'
    const rankIdx = rankByScholarId.get(s.id) ?? 0
    const finalSize = existingAttrs.baseSize ?? existingAttrs.size

    graph.mergeNodeAttributes(s.id, {
      size: finalSize,
      baseSize: finalSize,
      kind: 'scholar',
      isLeader: Boolean(s.is_leader),
      role: s.is_leader ? 'hub' : existingAttrs.role,
      forceLabel: Boolean(s.is_leader) || Boolean(existingAttrs.forceLabel),
      zIndex: s.is_leader ? 12 : existingAttrs.zIndex,
      rankIndex: rankIdx,
      communityColor: commColor,
      communityKey: `comm:${existingAttrs.communityId}`,
      orgKey,
      orgLabel,
      orgColor,
      isBridgeScholar,
      bridgeTeamCount: bridgeCount,
      bridgeTeamTitles: sortedBridges.map((b) => b.title.trim() || b.team_id),
      bridgeDegree: bridgeCount,
    })
  }

  // 5. Tag pure MST/MSF backbone edges (`inBackbone = true`, `kind = 'core' | 'weak'`)
  const msfEdgeKeys = computeMsfEdgeKeys(sortedScholars, input.edges)
  let backboneEdgeCount = 0
  let maxWeight = 0

  graph.forEachEdge((edgeKey, attrs, source, target) => {
    const inMst = msfEdgeKeys.has(edgeKey)
    if (inMst) backboneEdgeCount += 1
    if (attrs.weight > maxWeight) maxWeight = attrs.weight

    const sCommId = graph.getNodeAttribute(source, 'communityId')
    const tCommId = graph.getNodeAttribute(target, 'communityId')
    const sCommColor = graph.getNodeAttribute(source, 'communityColor') ?? MINOR_CLUSTER_COLOR
    const color = inMst
      ? sCommId === tCommId && sCommColor !== MINOR_CLUSTER_COLOR
        ? blendHexColors(sCommColor, '#cfd9d5', 0.38)
        : '#9db0a8'
      : '#dce4e0'

    graph.mergeEdgeAttributes(edgeKey, {
      color,
      zIndex: inMst ? 2 : 1,
      kind: inMst ? 'core' : 'weak',
      inBackbone: inMst,
      isTeamEdge: false,
    })
  })

  return {
    graph,
    communities: baseOverview.communities,
    legends: {
      community: communityLegend,
      org: orgAssignment.legend,
    },
    stats: {
      memberCount: graph.order,
      edgeCount: graph.size,
      backboneEdgeCount,
      bridgeScholarCount,
      leaderCount,
      maxWeight,
    },
  }
}
