import Graph from 'graphology'
import louvain from 'graphology-communities-louvain'
import forceAtlas2 from 'graphology-layout-forceatlas2'
import noverlap from 'graphology-layout-noverlap'
import {
  CENTER_NODE_COLOR,
  CROSS_ORG_COLOR,
  EGO_TARGET_ASPECT,
  GOLDEN_ANGLE,
  MINERAL_PALETTE,
  MINOR_CLUSTER_COLOR,
  OVERVIEW_TARGET_ASPECT,
  SAME_ORG_COLOR,
  SIGMA_STAGE_PADDING,
  SUPERGRAPH_OTHER_COLOR,
  SUPERGRAPH_OTHER_KEY,
  applyEgoColorMode,
  blendHexColors,
  buildCategoryLegendAndColors,
  canonicalEdgeKey,
  cleanAffiliation,
  compareCodePoint,
  computeBackboneEdgeKeys,
  computeConservativePxPerUnit,
  computeMsfEdgeKeys,
  computeSigmaPxPerUnit,
  createLogScaler,
  deduplicateUndirectedEdges,
  formatCommunityTitle,
  normalizeAffiliationKey,
  normalizeZero,
  type CoauthorEdgeAttrs,
  type CoauthorGraph,
  type CoauthorNodeAttrs,
  type CommunitySummary,
  type EgoGraphResult,
  type EgoPipelineInput,
  type NormalizedEdgeRecord,
  type OverviewGraphResult,
  type OverviewPipelineInput,
  type PipelineCollaboratorInput,
  type PipelineOverviewNodeInput,
  type TeamDetailGraphResult,
  type TeamDetailPipelineInput,
  type TeamDetailScholarInput,
  type TeamLegendItem,
} from './graph-core.ts'

export * from './graph-core.ts'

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
    let maxR = 4.5
    for (let i = 0; i < nCount; i += 1) {
      const r = rs[i] ?? 4.5
      if (r > maxR) maxR = r
    }

    let prevViolations = Number.POSITIVE_INFINITY
    let stalledPasses = 0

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

      // Spatial grid bucketing reduces pairwise checks from O(N^2) to near O(N)
      const cellSize = Math.max(1e-3, ((maxR * 2) * 1.18 + 3.5) / effPxPerUnit)
      const invCell = 1 / cellSize
      const grid = new Map<string, number[]>()
      for (let i = 0; i < nCount; i += 1) {
        const cx = Math.floor((xs[i] ?? 0) * invCell)
        const cy = Math.floor((ys[i] ?? 0) * invCell)
        const key = `${cx},${cy}`
        const bucket = grid.get(key)
        if (bucket) bucket.push(i)
        else grid.set(key, [i])
      }

      let violations = 0
      for (let i = 0; i < nCount; i += 1) {
        const cx = Math.floor((xs[i] ?? 0) * invCell)
        const cy = Math.floor((ys[i] ?? 0) * invCell)
        for (let dxCell = -1; dxCell <= 1; dxCell += 1) {
          for (let dyCell = -1; dyCell <= 1; dyCell += 1) {
            const bucket = grid.get(`${cx + dxCell},${cy + dyCell}`)
            if (!bucket) continue
            for (let bIdx = 0; bIdx < bucket.length; bIdx += 1) {
              const j = bucket[bIdx]!
              if (j <= i) continue
              const xi = xs[i] ?? 0
              const yi = ys[i] ?? 0
              const xj = xs[j] ?? 0
              const yj = ys[j] ?? 0
              const ri = rs[i] ?? 4.5
              const rj = rs[j] ?? 4.5
              const reqGraphDist = ((ri + rj) * 1.18 + 3.5) / effPxPerUnit
              const dx = xj - xi
              const dy = yj - yi
              const distSq = dx * dx + dy * dy
              if (distSq < (reqGraphDist - 1e-5) * (reqGraphDist - 1e-5)) {
                const dist = Math.sqrt(distSq)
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
        }
      }
      if (violations === 0) break
      if (violations >= prevViolations) {
        stalledPasses += 1
        if (stalledPasses >= 2) break
      } else {
        stalledPasses = 0
      }
      prevViolations = violations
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
