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

export const MINOR_CLUSTER_COLOR = '#7c8b85'
export const SAME_ORG_COLOR = '#1f6f5b'
export const CROSS_ORG_COLOR = '#2b5b84'
export const CENTER_NODE_COLOR = '#0f5142'

export type EgoLayoutMode = 'cluster' | 'orbit'
export type EgoColorMode = 'org' | 'community'
export type BackboneMode = 'core' | 'strict' | 'all'

export type CoauthorNodeRole =
  | 'center'
  | 'collaborator'
  | 'hub'
  | 'member'
  | 'path'
  | 'context'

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

export interface CoauthorNodeAttrs {
  x: number
  y: number
  size: number
  label: string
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
  weightToCenter?: number
  degree: number
  paperCount?: number
  latestYear?: number
  sameOrg?: boolean
  hiddenInStrict?: boolean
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

const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5))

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
    return memberCount > 1 ? `${leaders[0].name} 等` : leaders[0].name
  }
  const topPair = `${leaders[0].name}、${leaders[1].name}`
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
    if (validNodeIds.size > 0 && (!validNodeIds.has(edge.source_id) || !validNodeIds.has(edge.target_id))) {
      continue
    }
    const weight = Math.max(1, Number.isFinite(edge.weight) ? edge.weight : 1)
    const key = canonicalEdgeKey(edge.source_id, edge.target_id)
    const [u, v] = edge.source_id < edge.target_id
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
    const collabCount = Math.max(1, Number.isFinite(c.collaboration_count) ? c.collaboration_count : 1)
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
      idx < MINERAL_PALETTE.length && (memberCount >= 2 || (!hasMultiMemberSubteam && sortedGroups.length <= MINERAL_PALETTE.length))
    const color = isMajor ? MINERAL_PALETTE[idx] : MINOR_CLUSTER_COLOR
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

  // Compute deterministic polar sector coordinates grouped by sub-team community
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
        // Stronger collaborators orbit closer to center; alternating radial stagger prevents label collisions
        const baseRadius = 228 - t * 134 // [94 .. 228]
        const stagger = (globalOrderIdx % 2 === 0 ? 1 : -1) * 14 + ((globalOrderIdx % 3) - 1) * 5
        const radius = Math.max(72, baseRadius + stagger)
        initialCoords.set(member.id, {
          x: radius * Math.cos(theta),
          y: radius * Math.sin(theta),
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
    size: 18,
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
    const t = collabSizeScaler(w)
    const size = Number((5.5 + t * (14.5 - 5.5)).toFixed(2))
    const coords = initialCoords.get(c.id) ?? { x: 100, y: 0 }
    const comm = nodeCommMeta.get(c.id)
    const isForced = forcedLabelIds.has(c.id)

    graph.addNode(c.id, {
      x: coords.x,
      y: coords.y,
      size,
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
      communityId: comm?.communityId ?? 1,
      communityColor: comm?.communityColor ?? MINOR_CLUSTER_COLOR,
      communityLabel: comm?.communityLabel,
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
    const size = Number((1.3 + t * (4.6 - 1.3)).toFixed(2))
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
    })
  }

  for (const e of chordEdges) {
    const t = chordSizeScaler(e.weight)
    const isPartnerBackbone = partnerBackboneKeys.has(e.key)
    const size = Number(
      (denseChords && !isPartnerBackbone ? 0.55 : 0.75 + t * (2.1 - 0.75)).toFixed(2),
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

  // Apply chosen deterministic layout mode
  if (collaborators.length > 1) {
    if (input.layoutMode === 'orbit') {
      // Clean concentric polar coordinates + light noverlap strictly on collaborators
      const collabLayoutGraph = new Graph<{ x: number; y: number; size: number }>({
        type: 'undirected',
      })
      for (const c of collaborators) {
        const attrs = graph.getNodeAttributes(c.id)
        collabLayoutGraph.addNode(c.id, { x: attrs.x, y: attrs.y, size: attrs.size })
      }
      noverlap.assign(collabLayoutGraph, {
        maxIterations: 22,
        settings: {
          margin: 8,
          ratio: 1.12,
        },
      })
      collabLayoutGraph.forEachNode((id, pos) => {
        let { x, y } = pos
        const dist = Math.hypot(x, y)
        if (dist < 58) {
          const scale = dist > 1e-6 ? 58 / dist : 1
          x = dist > 1e-6 ? x * scale : 58
          y = dist > 1e-6 ? y * scale : 0
        }
        graph.setNodeAttribute(id, 'x', x)
        graph.setNodeAttribute(id, 'y', y)
      })
      graph.setNodeAttribute(centerId, 'x', 0)
      graph.setNodeAttribute(centerId, 'y', 0)
    } else {
      // Cluster mode: warm-started from sector coordinates -> deterministic ForceAtlas2 -> noverlap -> re-anchor center
      forceAtlas2.assign(graph, {
        iterations: 80,
        getEdgeWeight: 'weight',
        settings: {
          barnesHutOptimize: graph.order > 100,
          linLogMode: false,
          adjustSizes: true,
          edgeWeightInfluence: 0.85,
          scalingRatio: 6,
          strongGravityMode: false,
          gravity: 1.05,
          slowDown: 2,
        },
      })
      graph.setNodeAttribute(centerId, 'x', 0)
      graph.setNodeAttribute(centerId, 'y', 0)

      noverlap.assign(graph, {
        maxIterations: 30,
        settings: {
          margin: 9,
          ratio: 1.14,
        },
      })

      // Translate entire graph so center remains strictly pinned at (0, 0)
      const cx = graph.getNodeAttribute(centerId, 'x')
      const cy = graph.getNodeAttribute(centerId, 'y')
      if (cx !== 0 || cy !== 0) {
        graph.forEachNode((id, attrs) => {
          graph.setNodeAttribute(id, 'x', attrs.x - cx)
          graph.setNodeAttribute(id, 'y', attrs.y - cy)
        })
      }
    }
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
 * Builds deterministic Overview macro academic community graph with Maximum Spanning Forest backbone.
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
    { id: number; color: string; title: string; isLeader: boolean; isMajor: boolean }
  >()
  const topLeaderIds = new Set<string>()

  sortedCommunities.forEach((comm, rankIdx) => {
    const communityId = rankIdx + 1
    const memberCount = comm.members.length
    const isMajor = rankIdx < MINERAL_PALETTE.length && memberCount >= 3
    const color = isMajor ? MINERAL_PALETTE[rankIdx] : MINOR_CLUSTER_COLOR
    const memberSet = new Set(comm.members.map((m) => m.id))
    let internalEdgeCount = 0
    for (const e of dedupedEdges) {
      if (memberSet.has(e.sourceId) && memberSet.has(e.targetId)) {
        internalEdgeCount += 1
      }
    }
    const leaders = comm.members.slice(0, 3).map((m) => ({
      id: m.id,
      name: m.name.trim() || m.id,
    }))
    const title = formatCommunityTitle(leaders, memberCount)
    const nodeIds = comm.members.map((m) => m.id)

    if (rankIdx < MINERAL_PALETTE.length && comm.members[0]) {
      topLeaderIds.add(comm.members[0].id)
    }

    communities.push({
      id: communityId,
      color,
      memberCount,
      edgeCount: internalEdgeCount,
      leaders,
      nodeIds,
      title,
      isMinor: !isMajor,
    })

    comm.members.forEach((m, memberIdx) => {
      nodeCommInfo.set(m.id, {
        id: communityId,
        color,
        title,
        isLeader: memberIdx === 0,
        isMajor,
      })
    })
  })

  // #1 leader of each of the Top 6 communities gets forceLabel = true;
  // Sigma's size-prioritized collision grid cleanly places remaining hub labels without overlap!
  const forcedLabels = new Set<string>(topLeaderIds)

  // Deterministic community sector initial placement (clean island warm-start for ForceAtlas2)
  const initialCoords = new Map<string, { x: number; y: number }>()
  const commCount = sortedCommunities.length
  const islandRingRadius = 90 + 36 * Math.sqrt(Math.max(1, sortedNodes.length))

  sortedCommunities.forEach((comm, cIdx) => {
    let centerX = 0
    let centerY = 0
    if (commCount > 1) {
      const sectorAngle = -Math.PI / 2 + (cIdx / commCount) * Math.PI * 2
      const ringFactor = cIdx < MINERAL_PALETTE.length ? 0.78 : 1.12
      centerX = Math.cos(sectorAngle) * islandRingRadius * ringFactor
      centerY = Math.sin(sectorAngle) * islandRingRadius * ringFactor
    }

    comm.members.forEach((member, mIdx) => {
      if (mIdx === 0) {
        initialCoords.set(member.id, { x: centerX, y: centerY })
      } else {
        const r = 18 * Math.sqrt(mIdx)
        const theta = mIdx * GOLDEN_ANGLE + cIdx * 0.65
        initialCoords.set(member.id, {
          x: centerX + r * Math.cos(theta),
          y: centerY + r * Math.sin(theta),
        })
      }
    })
  })

  // Scale node sizes [5 .. 16] on degree and edge sizes [0.8 .. 4.2] on weight
  const degrees = sortedNodes.map((n) => effectiveDegree.get(n.id) ?? n.degree)
  const minDeg = degrees.length > 0 ? Math.min(...degrees) : 0
  const maxDeg = degrees.length > 0 ? Math.max(...degrees) : 0
  const nodeSizeScaler = createLogScaler(minDeg, maxDeg)

  const edgeWeights = dedupedEdges.map((e) => e.weight)
  const minWeight = edgeWeights.length > 0 ? Math.min(...edgeWeights) : 1
  const maxWeight = edgeWeights.length > 0 ? Math.max(...edgeWeights) : 1
  const edgeSizeScaler = createLogScaler(minWeight, maxWeight)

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
    const size = Number((5 + nodeSizeScaler(deg) * (16 - 5)).toFixed(2))
    const coords = initialCoords.get(n.id) ?? { x: 0, y: 0 }
    const comm = nodeCommInfo.get(n.id)
    const isHub = forcedLabels.has(n.id)

    graph.addNode(n.id, {
      x: coords.x,
      y: coords.y,
      size,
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
      communityId: comm?.id ?? 1,
      communityColor: comm?.color ?? MINOR_CLUSTER_COLOR,
      communityLabel: comm?.title,
      degree: deg,
      paperCount: n.paper_count,
      hiddenInStrict: !strictVisibleSet.has(n.id),
    })
  }

  let backboneEdgeCount = 0
  for (const e of dedupedEdges) {
    const inBackboneCore = backboneKeys.has(e.key)
    if (inBackboneCore) backboneEdgeCount += 1
    const size = Number((0.8 + edgeSizeScaler(e.weight) * (4.2 - 0.8)).toFixed(2))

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
    })
  }

  if (graph.order > 1) {
    forceAtlas2.assign(graph, {
      iterations: 130,
      getEdgeWeight: 'weight',
      settings: {
        linLogMode: true,
        barnesHutOptimize: graph.order > 60,
        strongGravityMode: false,
        gravity: 0.28,
        scalingRatio: 12,
        adjustSizes: true,
      },
    })

    noverlap.assign(graph, {
      maxIterations: 40,
      settings: {
        margin: 16,
        ratio: 1.2,
      },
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
    graph.addNode(node.id, {
      x,
      y,
      size: isEndpoint ? 16 : 14,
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
    const key = canonicalEdgeKey(pathNodes[h].id, pathNodes[h + 1].id)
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
      size: 3.4,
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
        size: 6,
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
      const size = Number((0.9 + ctxScaler(e.weight) * 0.9).toFixed(2))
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
