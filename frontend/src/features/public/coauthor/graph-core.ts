import Graph from 'graphology'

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

export const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5))
export const SIGMA_STAGE_PADDING = 38
export const OVERVIEW_TARGET_ASPECT = 1.75
export const EGO_TARGET_ASPECT = 1.42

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
export function computeSigmaPxPerUnit(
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
export function computeConservativePxPerUnit(graphW: number, graphH: number): number {
  return Math.min(
    computeSigmaPxPerUnit(graphW, graphH, 1141, 589, SIGMA_STAGE_PADDING),
    computeSigmaPxPerUnit(graphW, graphH, 1140, 580, SIGMA_STAGE_PADDING),
    computeSigmaPxPerUnit(graphW, graphH, 1036, 586, SIGMA_STAGE_PADDING),
  )
}

export function normalizeZero(v: number): number {
  return Object.is(v, -0) || Math.abs(v) < 1e-12 ? 0 : v
}

export function compareCodePoint(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0
}

export function cleanAffiliation(raw?: string | null): string {
  return (raw ?? '').trim()
}

export function normalizeAffiliationKey(raw?: string | null): string {
  return cleanAffiliation(raw).toLowerCase().replace(/\s+/g, ' ')
}

export function formatCommunityTitle(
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

export function blendHexColors(hexA: string, hexB: string, ratioA: number): string {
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

export interface NormalizedEdgeRecord {
  key: string
  sourceId: string
  targetId: string
  weight: number
}

export function deduplicateUndirectedEdges(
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
export function buildCategoryLegendAndColors(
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
      ? Math.round((0.85 + normWeight * (1.85 - 0.85)) * 100) / 100
      : Math.round((0.45 + normWeight * (0.9 - 0.45)) * 100) / 100
    graph.addUndirectedEdgeWithKey(e.key, e.sourceId, e.targetId, {
      size,
      color: e.inBackbone ? 'rgba(56, 98, 88, 0.4)' : 'rgba(130, 146, 141, 0.14)',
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
