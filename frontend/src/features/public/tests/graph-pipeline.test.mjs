import assert from 'node:assert/strict'
import test from 'node:test'

import {
  BRIDGE_DEGREE_PALETTE,
  CENTER_NODE_COLOR,
  CROSS_ORG_COLOR,
  MINERAL_PALETTE,
  MINOR_CLUSTER_COLOR,
  SAME_ORG_COLOR,
  SUPERGRAPH_OTHER_COLOR,
  SUPERGRAPH_OTHER_KEY,
  SUPERGRAPH_PALETTE,
  applyEgoColorMode,
  buildEgoGraph,
  buildOverviewGraph,
  buildPathGraph,
  buildTeamDetailGraph,
  buildTeamSuperGraph,
  canonicalEdgeKey,
  computeBackboneEdgeKeys,
  computeMsfEdgeKeys,
  createLogScaler,
} from '../coauthor/graph-pipeline.ts'
import {
  mockFindDirectCollaborationPath,
  mockGetCollaborationOverview,
  mockGetScholarCollaboration,
} from '../mocks/index.ts'
import { mockScholarIds } from '../mocks/data.ts'
import {
  toPlainEgoInput,
  toPlainTeamDetailInput,
} from '../coauthor/graph-worker-client.ts'

function countConnectedComponents(nodeIds, edgeKeys) {
  const adj = new Map(nodeIds.map((id) => [id, []]))
  for (const key of edgeKeys) {
    const [u, v] = key.split('|')
    if (adj.has(u) && adj.has(v)) {
      adj.get(u).push(v)
      adj.get(v).push(u)
    }
  }
  const visited = new Set()
  let components = 0
  for (const id of nodeIds) {
    if (visited.has(id)) continue
    components += 1
    const stack = [id]
    visited.add(id)
    while (stack.length > 0) {
      const curr = stack.pop()
      for (const nxt of adj.get(curr) ?? []) {
        if (!visited.has(nxt)) {
          visited.add(nxt)
          stack.push(nxt)
        }
      }
    }
  }
  return components
}

function snapshotCoords(graph) {
  const entries = []
  graph.forEachNode((id, attrs) => {
    entries.push([id, attrs.x, attrs.y])
  })
  return entries.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
}

function assertAllCoordsFinite(graph) {
  graph.forEachNode((id, attrs) => {
    assert.ok(Number.isFinite(attrs.x), `node ${id} x should be finite, got ${attrs.x}`)
    assert.ok(Number.isFinite(attrs.y), `node ${id} y should be finite, got ${attrs.y}`)
  })
}

function computeSigmaPxPerUnit(spanX, spanY, stageW = 1141, stageH = 589, stagePadding = 38) {
  const safeW = spanX > 0 ? spanX : 1
  const safeH = spanY > 0 ? spanY : 1
  const viewportRatio = stageH / stageW
  const graphRatio = safeH / safeW
  const correctionRatio =
    (viewportRatio < 1 && graphRatio > 1) || (viewportRatio > 1 && graphRatio < 1)
      ? 1
      : Math.min(Math.max(graphRatio, 1 / graphRatio), Math.max(1 / viewportRatio, viewportRatio))
  const smallestDimension = Math.max(1, Math.min(stageW, stageH) - 2 * stagePadding)
  return (smallestDimension * correctionRatio) / Math.max(safeW, safeH)
}

function measureProjectedLayout(graph, stageW = 1141, stageH = 589, stagePadding = 38) {
  const nodes = []
  let minX = Number.POSITIVE_INFINITY
  let maxX = Number.NEGATIVE_INFINITY
  let minY = Number.POSITIVE_INFINITY
  let maxY = Number.NEGATIVE_INFINITY
  let minSize = Number.POSITIVE_INFINITY
  let maxSize = Number.NEGATIVE_INFINITY

  graph.forEachNode((id, attrs) => {
    nodes.push({ id, x: attrs.x, y: attrs.y, size: attrs.size })
    if (attrs.x < minX) minX = attrs.x
    if (attrs.x > maxX) maxX = attrs.x
    if (attrs.y < minY) minY = attrs.y
    if (attrs.y > maxY) maxY = attrs.y
    if (attrs.size < minSize) minSize = attrs.size
    if (attrs.size > maxSize) maxSize = attrs.size
  })

  const spanX = Math.max(1, maxX - minX)
  const spanY = Math.max(1, maxY - minY)
  const pxPerUnit = computeSigmaPxPerUnit(spanX, spanY, stageW, stageH, stagePadding)

  let overlapCount = 0
  let minGapPx = Number.POSITIVE_INFINITY
  for (let i = 0; i < nodes.length; i += 1) {
    const a = nodes[i]
    for (let j = i + 1; j < nodes.length; j += 1) {
      const b = nodes[j]
      const distPx = Math.hypot(b.x - a.x, b.y - a.y) * pxPerUnit
      const gapPx = distPx - (a.size + b.size)
      if (gapPx < minGapPx) minGapPx = gapPx
      if (distPx < a.size + b.size + 2) {
        overlapCount += 1
      }
    }
  }

  return {
    spanX,
    spanY,
    aspectRatio: spanX / spanY,
    pxPerUnit,
    minSize,
    maxSize,
    overlapCount,
    minGapPx,
  }
}

test('createLogScaler：等值边界、单调性、区间钳制与非饱和缩放', () => {
  const equal = createLogScaler(5, 5)
  assert.equal(equal(0), 0.5)
  assert.equal(equal(5), 0.5)
  assert.equal(equal(100), 0.5)

  const zero = createLogScaler(0, 0)
  assert.equal(zero(0), 0.5)

  const scaler = createLogScaler(1, 100)
  assert.equal(scaler(1), 0)
  assert.equal(scaler(100), 1)
  assert.equal(scaler(-10), 0)
  assert.equal(scaler(999), 1)
  assert.equal(scaler(Number.NaN), 0)
  assert.equal(scaler(Number.POSITIVE_INFINITY), 0)

  const samples = [1, 3, 6, 15, 30, 60, 100].map((v) => scaler(v))
  for (let i = 1; i < samples.length; i += 1) {
    assert.ok(samples[i] > samples[i - 1], `expected monotonic increase at index ${i}`)
    assert.ok(samples[i] >= 0 && samples[i] <= 1)
  }
  assert.ok(scaler(60) - scaler(6) > 0.25, 'expected strong separation between 6 and 60')
})

test('computeBackboneEdgeKeys：K10 权重为 1 的完全图保留 9 条生成树边并保持连通', () => {
  const nodes = Array.from({ length: 10 }, (_, i) => ({ id: `n${i}` }))
  const edges = []
  for (let i = 0; i < nodes.length; i += 1) {
    for (let j = i + 1; j < nodes.length; j += 1) {
      edges.push({ source_id: nodes[i].id, target_id: nodes[j].id, weight: 1 })
    }
  }
  assert.equal(edges.length, 45)

  const backbone = computeBackboneEdgeKeys(nodes, edges)
  assert.equal(backbone.size, 9)
  assert.equal(countConnectedComponents(nodes.map((n) => n.id), backbone), 1)
})

test('computeBackboneEdgeKeys：保留所有连通分量与全部 weight >= 2 的边', () => {
  const nodes = ['a1', 'a2', 'a3', 'a4', 'b1', 'b2', 'b3'].map((id) => ({ id }))
  const edges = [
    // Component A: 4-cycle of weight 2 + redundant chord of weight 1
    { source_id: 'a1', target_id: 'a2', weight: 2 },
    { source_id: 'a2', target_id: 'a3', weight: 2 },
    { source_id: 'a3', target_id: 'a4', weight: 2 },
    { source_id: 'a4', target_id: 'a1', weight: 2 },
    { source_id: 'a1', target_id: 'a3', weight: 1 },
    // Component B: triangle of weight 1
    { source_id: 'b1', target_id: 'b2', weight: 1 },
    { source_id: 'b2', target_id: 'b3', weight: 1 },
    { source_id: 'b1', target_id: 'b3', weight: 1 },
  ]

  const backbone = computeBackboneEdgeKeys(nodes, edges)
  // Component A keeps all 4 weight-2 edges and drops the weight-1 chord
  assert.equal(backbone.has(canonicalEdgeKey('a1', 'a2')), true)
  assert.equal(backbone.has(canonicalEdgeKey('a2', 'a3')), true)
  assert.equal(backbone.has(canonicalEdgeKey('a3', 'a4')), true)
  assert.equal(backbone.has(canonicalEdgeKey('a4', 'a1')), true)
  assert.equal(backbone.has(canonicalEdgeKey('a1', 'a3')), false)
  // Component B keeps 2 spanning edges out of 3
  const bKeys = [...backbone].filter((k) => k.startsWith('b'))
  assert.equal(bKeys.length, 2)
  assert.equal(backbone.size, 6)
  assert.equal(countConnectedComponents(nodes.map((n) => n.id), backbone), 2)

  // MSF picks heavier edges in a triangle (5, 4 over 1)
  const triBackbone = computeBackboneEdgeKeys(
    [{ id: 'x' }, { id: 'y' }, { id: 'z' }],
    [
      { source_id: 'x', target_id: 'y', weight: 1 },
      { source_id: 'y', target_id: 'z', weight: 4 },
      { source_id: 'x', target_id: 'z', weight: 5 },
    ],
  )
  assert.equal(triBackbone.size, 2)
  assert.equal(triBackbone.has(canonicalEdgeKey('x', 'z')), true)
  assert.equal(triBackbone.has(canonicalEdgeKey('y', 'z')), true)
  assert.equal(triBackbone.has(canonicalEdgeKey('x', 'y')), false)
})

test('buildEgoGraph：包含中心边与合作者互连边、对数缩放不饱和、中心固定 (0,0)、确定性与配色切换', () => {
  const inputBase = {
    center: { id: 'center', name: '中心学者', affiliation: '示例大学' },
    collaborators: [
      { id: 'c-high', name: '高频合作者', affiliation: '示例大学', collaboration_count: 60, latest_year: 2025 },
      { id: 'c-mid', name: '中频合作者', affiliation: '星河大学', collaboration_count: 6, latest_year: 2024 },
      { id: 'c-low', name: '单次合作者', affiliation: '示例大学', collaboration_count: 1, latest_year: 2022 },
      { id: 'c-peer1', name: '队友甲', affiliation: '星河大学', collaboration_count: 4, latest_year: 2024 },
      { id: 'c-peer2', name: '队友乙', affiliation: '明德大学', collaboration_count: 3, latest_year: 2023 },
    ],
    edges: [
      { source_id: 'center', target_id: 'c-high', weight: 60 },
      { source_id: 'center', target_id: 'c-mid', weight: 6 },
      { source_id: 'center', target_id: 'c-low', weight: 1 },
      { source_id: 'center', target_id: 'c-peer1', weight: 4 },
      { source_id: 'center', target_id: 'c-peer2', weight: 3 },
      // Chord edges between collaborators
      { source_id: 'c-high', target_id: 'c-low', weight: 2 },
      { source_id: 'c-mid', target_id: 'c-peer1', weight: 5 },
      { source_id: 'c-peer1', target_id: 'c-peer2', weight: 3 },
    ],
  }

  const cluster1 = buildEgoGraph({ ...inputBase, layoutMode: 'cluster', colorMode: 'org' })
  const cluster2 = buildEgoGraph({
    ...inputBase,
    collaborators: [...inputBase.collaborators].reverse(),
    edges: [...inputBase.edges].reverse(),
    layoutMode: 'cluster',
    colorMode: 'org',
  })

  assert.equal(cluster1.graph.order, 6)
  assert.equal(cluster1.stats.collaboratorCount, 5)
  assert.equal(cluster1.stats.chordEdgeCount, 3)
  assert.equal(cluster1.stats.sameOrgCount, 2)
  assert.equal(cluster1.stats.crossOrgCount, 3)

  let centerEdgeCount = 0
  let chordEdgeCount = 0
  cluster1.graph.forEachEdge((_key, attrs) => {
    if (attrs.kind === 'center') centerEdgeCount += 1
    if (attrs.kind === 'chord') chordEdgeCount += 1
  })
  assert.equal(centerEdgeCount, 5)
  assert.equal(chordEdgeCount, 3)

  // Center pinned at (0, 0) in cluster mode
  assert.equal(cluster1.graph.getNodeAttribute('center', 'x'), 0)
  assert.equal(cluster1.graph.getNodeAttribute('center', 'y'), 0)
  assert.equal(cluster1.graph.getNodeAttribute('center', 'fixed'), true)
  assertAllCoordsFinite(cluster1.graph)

  // Log scaling distinguishes 60 vs 6 vs 1 (no saturation at 6)
  const highSize = cluster1.graph.getNodeAttribute('c-high', 'size')
  const midSize = cluster1.graph.getNodeAttribute('c-mid', 'size')
  const lowSize = cluster1.graph.getNodeAttribute('c-low', 'size')
  assert.ok(highSize > midSize && midSize > lowSize)

  const highEdge = cluster1.graph.getEdgeAttribute(canonicalEdgeKey('center', 'c-high'), 'size')
  const midEdge = cluster1.graph.getEdgeAttribute(canonicalEdgeKey('center', 'c-mid'), 'size')
  const lowEdge = cluster1.graph.getEdgeAttribute(canonicalEdgeKey('center', 'c-low'), 'size')
  assert.ok(highEdge > midEdge && midEdge > lowEdge)

  // 100% deterministic across repeated calls (even with reversed inputs)
  assert.deepEqual(snapshotCoords(cluster1.graph), snapshotCoords(cluster2.graph))

  // Orbit mode also pins center at (0, 0) and is deterministic
  const orbit1 = buildEgoGraph({ ...inputBase, layoutMode: 'orbit', colorMode: 'community' })
  const orbit2 = buildEgoGraph({ ...inputBase, layoutMode: 'orbit', colorMode: 'community' })
  assert.equal(orbit1.graph.getNodeAttribute('center', 'x'), 0)
  assert.equal(orbit1.graph.getNodeAttribute('center', 'y'), 0)
  assertAllCoordsFinite(orbit1.graph)
  assert.deepEqual(snapshotCoords(orbit1.graph), snapshotCoords(orbit2.graph))

  // applyEgoColorMode updates colors without mutating coordinates
  const coordsBefore = snapshotCoords(cluster1.graph)
  assert.equal(cluster1.graph.getNodeAttribute('center', 'color'), CENTER_NODE_COLOR)
  assert.equal(cluster1.graph.getNodeAttribute('c-high', 'color'), SAME_ORG_COLOR)
  assert.equal(cluster1.graph.getNodeAttribute('c-mid', 'color'), CROSS_ORG_COLOR)

  applyEgoColorMode(cluster1.graph, 'community')
  assert.equal(cluster1.graph.getNodeAttribute('center', 'color'), CENTER_NODE_COLOR)
  assert.equal(
    cluster1.graph.getNodeAttribute('c-mid', 'color'),
    cluster1.graph.getNodeAttribute('c-mid', 'communityColor'),
  )
  assert.deepEqual(snapshotCoords(cluster1.graph), coordsBefore)

  applyEgoColorMode(cluster1.graph, 'org')
  assert.equal(cluster1.graph.getNodeAttribute('c-high', 'color'), SAME_ORG_COLOR)
  assert.equal(cluster1.graph.getNodeAttribute('c-mid', 'color'), CROSS_ORG_COLOR)
  assert.deepEqual(snapshotCoords(cluster1.graph), coordsBefore)
})

test('buildOverviewGraph：Louvain 社区配色、骨干核心标记、Hub 标签强制显示与确定性坐标', () => {
  const nodes = []
  const edges = []
  const groups = ['a', 'b', 'c']

  // Three dense 5-node cliques with high internal weights
  for (const g of groups) {
    for (let i = 0; i < 5; i += 1) {
      nodes.push({
        id: `${g}-${i}`,
        name: `${g.toUpperCase()}学者${i}`,
        affiliation: `${g.toUpperCase()}大学`,
        degree: 4,
        paper_count: 10 - i,
      })
    }
    for (let i = 0; i < 5; i += 1) {
      for (let j = i + 1; j < 5; j += 1) {
        edges.push({
          source_id: `${g}-${i}`,
          target_id: `${g}-${j}`,
          weight: i === 0 ? 4 : 1,
        })
      }
    }
  }
  // Sparse weak bridge edges between cliques
  edges.push({ source_id: 'a-0', target_id: 'b-0', weight: 1 })
  edges.push({ source_id: 'b-0', target_id: 'c-0', weight: 1 })

  // A minor isolated 2-node pair
  nodes.push(
    { id: 'm-0', name: '边缘学者甲', affiliation: '边缘所', degree: 1, paper_count: 2 },
    { id: 'm-1', name: '边缘学者乙', affiliation: '边缘所', degree: 1, paper_count: 1 },
  )
  edges.push({ source_id: 'm-0', target_id: 'm-1', weight: 1 })

  const res1 = buildOverviewGraph({ nodes, edges })
  const res2 = buildOverviewGraph({
    nodes: [...nodes].reverse(),
    edges: [...edges].reverse(),
  })

  assert.equal(res1.graph.order, 17)
  assert.equal(res1.graph.size, 33)
  assertAllCoordsFinite(res1.graph)
  assert.deepEqual(snapshotCoords(res1.graph), snapshotCoords(res2.graph))

  // Top 3 major communities get distinct MINERAL_PALETTE colors
  const majorCommunities = res1.communities.filter((c) => !c.isMinor)
  assert.ok(majorCommunities.length >= 3)
  assert.equal(majorCommunities[0].color, MINERAL_PALETTE[0])
  assert.equal(majorCommunities[1].color, MINERAL_PALETTE[1])
  assert.equal(majorCommunities[2].color, MINERAL_PALETTE[2])

  const minorCommunities = res1.communities.filter((c) => c.isMinor)
  assert.ok(minorCommunities.length >= 1)
  assert.ok(minorCommunities.every((c) => c.color === MINOR_CLUSTER_COLOR))

  // Community leaders all have forceLabel = true
  for (const comm of majorCommunities) {
    assert.equal(res1.graph.getNodeAttribute(comm.leaders[0].id, 'forceLabel'), true)
  }

  // Backbone edge flags match computeBackboneEdgeKeys exactly
  const expectedBackbone = computeBackboneEdgeKeys(nodes, edges)
  let actualCoreCount = 0
  res1.graph.forEachEdge((key, attrs) => {
    assert.equal(attrs.inBackboneCore, expectedBackbone.has(key))
    assert.equal(attrs.kind, attrs.inBackboneCore ? 'core' : 'weak')
    if (attrs.inBackboneCore) actualCoreCount += 1
  })
  assert.equal(actualCoreCount, expectedBackbone.size)
  assert.equal(res1.backboneEdgeCount, expectedBackbone.size)

  // Strict edges match weight >= 2 count (3 cliques * 4 star edges of weight 4 = 12)
  assert.equal(res1.strictEdgeCount, 12)
  assert.equal(res1.strictVisibleNodeIds.length, 15)
})

test('buildPathGraph：路径从左向右升序排列、边标签与 hopIndex、共享邻居中置布局', () => {
  const res = buildPathGraph({
    pathNodes: [
      { id: 'p0', name: '起点学者', affiliation: '大学A' },
      { id: 'p1', name: '中继学者甲', affiliation: '大学B' },
      { id: 'p2', name: '中继学者乙', affiliation: '大学C' },
      { id: 'p3', name: '终点学者', affiliation: '大学D' },
    ],
    pathEdges: [
      { source_id: 'p0', target_id: 'p1', weight: 3 },
      { source_id: 'p1', target_id: 'p2', weight: 7 },
      { source_id: 'p2', target_id: 'p3', weight: 2 },
    ],
    contextNodes: [
      { id: 'ctx-shared', name: '共同合作者', affiliation: '大学E' },
      { id: 'ctx-fan', name: '单点关联者', affiliation: '大学A' },
    ],
    contextEdges: [
      { source_id: 'p0', target_id: 'ctx-shared', weight: 2 },
      { source_id: 'p2', target_id: 'ctx-shared', weight: 1 },
      { source_id: 'p0', target_id: 'ctx-fan', weight: 1 },
    ],
  })

  assertAllCoordsFinite(res.graph)

  // Left-to-right ascending x coordinates
  const xs = ['p0', 'p1', 'p2', 'p3'].map((id) => res.graph.getNodeAttribute(id, 'x'))
  for (let i = 1; i < xs.length; i += 1) {
    assert.ok(xs[i] > xs[i - 1], `expected ascending x at path index ${i}: ${xs}`)
  }

  // Path edge labels & hopIndex
  const e0 = res.graph.getEdgeAttributes(canonicalEdgeKey('p0', 'p1'))
  const e1 = res.graph.getEdgeAttributes(canonicalEdgeKey('p1', 'p2'))
  const e2 = res.graph.getEdgeAttributes(canonicalEdgeKey('p2', 'p3'))
  assert.equal(e0.label, '3 篇')
  assert.equal(e0.hopIndex, 0)
  assert.equal(e0.kind, 'path')
  assert.equal(e0.forceLabel, true)
  assert.equal(e1.label, '7 篇')
  assert.equal(e1.hopIndex, 1)
  assert.equal(e2.label, '2 篇')
  assert.equal(e2.hopIndex, 2)

  // Shared mutual context neighbor placed between connected path nodes (p0 and p2)
  const sharedX = res.graph.getNodeAttribute('ctx-shared', 'x')
  const p0X = res.graph.getNodeAttribute('p0', 'x')
  const p2X = res.graph.getNodeAttribute('p2', 'x')
  assert.ok(sharedX > p0X && sharedX < p2X, `expected shared context x (${sharedX}) between ${p0X} and ${p2X}`)
  assert.equal(res.graph.getNodeAttribute('ctx-shared', 'role'), 'context')
  assert.equal(res.graph.getEdgeAttribute(canonicalEdgeKey('p0', 'ctx-shared'), 'kind'), 'context')
  assert.equal(res.graph.getNodeAttribute('ctx-fan', 'role'), 'context')
})

test('新版协作网络 Mock：总览、个人协作圈互连边与直连路径符合契约', () => {
  const overview = mockGetCollaborationOverview()
  assert.equal(overview.selection, 'representative_clusters')
  assert.equal(overview.data_scope, 'real')
  assert.equal(overview.simulated_count, 0)
  assert.equal(overview.displayed_nodes, overview.nodes.length)
  assert.equal(overview.displayed_edges, overview.edges.length)
  assert.equal(overview.eligible_scholar_count, 8)
  assert.ok(overview.snapshot_id.length > 0)
  assert.ok(overview.expires_at.length > 0)
  assert.ok(overview.generated_at.length > 0)
  assert.ok(overview.cutoff_at.length > 0)
  assert.ok(overview.nodes.every((n) => typeof n.paper_count === 'number' && typeof n.degree === 'number'))

  // Zhou's ego graph has center edges to lin/shen/gu AND mutual chord edge shen|gu from paperCoauthor
  const ego = mockGetScholarCollaboration(mockScholarIds.zhou)
  assert.equal(ego.center_scholar.scholar_id, mockScholarIds.zhou)
  assert.equal(ego.data_scope, 'real')
  assert.equal(ego.simulated_count, 0)
  assert.ok(ego.snapshot_id.length > 0)
  assert.ok(ego.collaborators.length >= 3)
  const chord = ego.edges.find(
    (e) =>
      e.source_id !== mockScholarIds.zhou &&
      e.target_id !== mockScholarIds.zhou,
  )
  assert.ok(chord, 'expected at least one mutual collaborator chord edge in zhou ego graph')

  const path = mockFindDirectCollaborationPath({
    from_scholar_id: mockScholarIds.lin,
    to_scholar_id: mockScholarIds.chen,
  })
  assert.equal(path.found, true)
  assert.equal(path.hops, 3)
  assert.equal(path.path_nodes.length, 4)
  assert.equal(path.path_edges.length, 3)
  assert.ok(path.path_edges.every((e) => e.evidence.length === e.weight))

  const limited = mockFindDirectCollaborationPath({
    from_scholar_id: mockScholarIds.lin,
    to_scholar_id: mockScholarIds.chen,
    max_hops: 2,
  })
  assert.equal(limited.found, false)
  assert.equal(limited.reason, 'exceeds_max_hops')
})

test('buildOverviewGraph（16 社区 240 节点）：零像素重叠、宽屏纵横比与半径范围', () => {
  const numTeams = 16
  const teamSize = 15
  const nodes = []
  const edges = []

  for (let t = 0; t < numTeams; t += 1) {
    for (let i = 0; i < teamSize; i += 1) {
      nodes.push({
        id: `t${String(t).padStart(2, '0')}-m${String(i).padStart(2, '0')}`,
        name: `团队${t}学者${i}`,
        affiliation: `示例机构${t}`,
        degree: i === 0 ? 14 : 6,
        paper_count: Math.max(1, 24 - i - (t % 5)),
      })
    }
    // Dense intra-team structure: star from leader + ring + secondary chords
    for (let i = 1; i < teamSize; i += 1) {
      edges.push({
        source_id: `t${String(t).padStart(2, '0')}-m00`,
        target_id: `t${String(t).padStart(2, '0')}-m${String(i).padStart(2, '0')}`,
        weight: i <= 3 ? 5 : i <= 8 ? 3 : 2,
      })
    }
    for (let i = 1; i < teamSize; i += 1) {
      const next = i + 1 < teamSize ? i + 1 : 1
      edges.push({
        source_id: `t${String(t).padStart(2, '0')}-m${String(i).padStart(2, '0')}`,
        target_id: `t${String(t).padStart(2, '0')}-m${String(next).padStart(2, '0')}`,
        weight: 2,
      })
      const chord = ((i + 3) % (teamSize - 1)) + 1
      if (chord > i) {
        edges.push({
          source_id: `t${String(t).padStart(2, '0')}-m${String(i).padStart(2, '0')}`,
          target_id: `t${String(t).padStart(2, '0')}-m${String(chord).padStart(2, '0')}`,
          weight: 1,
        })
      }
    }
  }

  // Realistic sparse cross-team bridges
  for (let t = 0; t < numTeams; t += 1) {
    const nxt = (t + 1) % numTeams
    edges.push({
      source_id: `t${String(t).padStart(2, '0')}-m01`,
      target_id: `t${String(nxt).padStart(2, '0')}-m02`,
      weight: t % 3 === 0 ? 2 : 1,
    })
    if (t % 2 === 0) {
      const opp = (t + 5) % numTeams
      edges.push({
        source_id: `t${String(t).padStart(2, '0')}-m00`,
        target_id: `t${String(opp).padStart(2, '0')}-m03`,
        weight: 1,
      })
    }
  }

  const res1 = buildOverviewGraph({ nodes, edges })
  const res2 = buildOverviewGraph({
    nodes: [...nodes].reverse(),
    edges: [...edges].reverse(),
  })

  assert.equal(res1.graph.order, 240)
  assertAllCoordsFinite(res1.graph)
  assert.deepEqual(snapshotCoords(res1.graph), snapshotCoords(res2.graph))

  const metrics = measureProjectedLayout(res1.graph, 1141, 589, 38)
  assert.equal(
    metrics.overlapCount,
    0,
    `expected 0 overlapping pairs in 1141x589 projection, got ${metrics.overlapCount} (minGapPx=${metrics.minGapPx.toFixed(2)})`,
  )
  assert.ok(
    metrics.aspectRatio >= 1.3 && metrics.aspectRatio <= 2.1,
    `expected widescreen aspect ratio in [1.30, 2.10], got ${metrics.aspectRatio.toFixed(3)}`,
  )
  assert.ok(metrics.minSize >= 3.5, `expected minSize >= 3.5, got ${metrics.minSize}`)
  assert.ok(metrics.maxSize <= 11.0, `expected maxSize <= 11.0, got ${metrics.maxSize}`)
})

test('buildEgoGraph（60 合作者）：cluster 与 orbit 模式中心固定、确定性且零像素重叠', () => {
  const center = { id: 'ego-center', name: '中心学者', affiliation: '核心大学' }
  const collaborators = Array.from({ length: 60 }, (_, i) => ({
    id: `col-${String(i).padStart(2, '0')}`,
    name: `合作者${i}`,
    affiliation: i % 3 === 0 ? '核心大学' : `合作大学${i % 6}`,
    collaboration_count: Math.max(1, 30 - (i % 15) * 2),
    latest_year: 2020 + (i % 6),
  }))

  const edges = collaborators.map((c) => ({
    source_id: center.id,
    target_id: c.id,
    weight: c.collaboration_count,
  }))
  // Mutual chords forming 6 sub-teams of 10 collaborators each + light cross-team links
  for (let g = 0; g < 6; g += 1) {
    const base = g * 10
    for (let i = 0; i < 10; i += 1) {
      const a = collaborators[base + i].id
      const b = collaborators[base + ((i + 1) % 10)].id
      edges.push({ source_id: a, target_id: b, weight: i < 3 ? 3 : 1 })
      if (i < 4) {
        const c = collaborators[base + ((i + 5) % 10)].id
        edges.push({ source_id: a, target_id: c, weight: 2 })
      }
    }
    const bridgeA = collaborators[base].id
    const bridgeB = collaborators[((g + 1) % 6) * 10 + 1].id
    edges.push({ source_id: bridgeA, target_id: bridgeB, weight: 1 })
  }

  for (const layoutMode of ['cluster', 'orbit']) {
    const res1 = buildEgoGraph({
      center,
      collaborators,
      edges,
      layoutMode,
      colorMode: layoutMode === 'cluster' ? 'org' : 'community',
    })
    const res2 = buildEgoGraph({
      center,
      collaborators: [...collaborators].reverse(),
      edges: [...edges].reverse(),
      layoutMode,
      colorMode: layoutMode === 'cluster' ? 'org' : 'community',
    })

    assert.equal(res1.graph.order, 61)
    assert.equal(res1.graph.getNodeAttribute(center.id, 'x'), 0)
    assert.equal(res1.graph.getNodeAttribute(center.id, 'y'), 0)
    assertAllCoordsFinite(res1.graph)
    assert.deepEqual(snapshotCoords(res1.graph), snapshotCoords(res2.graph))

    const metrics = measureProjectedLayout(res1.graph, 1141, 589, 38)
    assert.equal(
      metrics.overlapCount,
      0,
      `expected 0 overlapping pairs in ${layoutMode} 1141x589 projection, got ${metrics.overlapCount} (minGapPx=${metrics.minGapPx.toFixed(2)})`,
    )
  }
})

function snapshotGraphFull(graph) {
  const nodes = []
  graph.forEachNode((id, attrs) => {
    nodes.push({
      id,
      x: attrs.x,
      y: attrs.y,
      size: attrs.size,
      baseSize: attrs.baseSize,
      color: attrs.color,
      rankIndex: attrs.rankIndex,
      topicKey: attrs.topicKey,
      orgKey: attrs.orgKey,
      bridgeKey: attrs.bridgeKey,
      topicColor: attrs.topicColor,
      orgColor: attrs.orgColor,
      bridgeColor: attrs.bridgeColor,
    })
  })
  nodes.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))

  const edges = []
  graph.forEachEdge((key, attrs) => {
    edges.push({
      key,
      size: attrs.size,
      color: attrs.color,
      weight: attrs.weight,
      kind: attrs.kind,
      inBackbone: attrs.inBackbone,
      inBackboneCore: attrs.inBackboneCore,
      isTeamEdge: attrs.isTeamEdge,
    })
  })
  edges.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0))

  return { nodes, edges }
}

function assertLegendMatchesGraph(legend, graph, keyAttr, expectedTotalNodes, expectedTotalScholars) {
  const expectedByKey = new Map()
  graph.forEachNode((_id, attrs) => {
    const key = attrs[keyAttr]
    const weight = attrs.kind === 'team' ? (attrs.memberCount ?? 0) : 1
    const entry = expectedByKey.get(key)
    if (entry) {
      entry.count += 1
      entry.scholarCount += weight
    } else {
      expectedByKey.set(key, { count: 1, scholarCount: weight })
    }
  })

  assert.equal(legend.length, expectedByKey.size, `legend size mismatch for ${keyAttr}`)
  let sumCount = 0
  let sumScholars = 0
  const seenKeys = new Set()
  for (const item of legend) {
    assert.ok(!seenKeys.has(item.key), `duplicate legend key ${item.key} for ${keyAttr}`)
    seenKeys.add(item.key)
    const actual = expectedByKey.get(item.key)
    assert.ok(actual, `legend key ${item.key} not found in graph ${keyAttr}`)
    assert.equal(item.count, actual.count, `count mismatch for ${keyAttr}=${item.key}`)
    assert.equal(
      item.scholarCount,
      actual.scholarCount,
      `scholarCount mismatch for ${keyAttr}=${item.key}`,
    )
    sumCount += item.count
    sumScholars += item.scholarCount
  }
  assert.equal(sumCount, expectedTotalNodes, `total count mismatch for ${keyAttr}`)
  assert.equal(sumScholars, expectedTotalScholars, `total scholarCount mismatch for ${keyAttr}`)
}

test('buildTeamSuperGraph：确定性输出、保留预计算坐标与缺失/NaN 坐标平滑回退', () => {
  const baseTeams = [
    {
      team_id: 'tm-01',
      title: '团队甲',
      member_count: 28,
      paper_count: 140,
      bridge_degree: 9,
      primary_topic: { id: 'top-ai', name: '人工智能' },
      primary_org: { id: 'org-a', name: '星河大学' },
      leaders: [{ scholar_id: 's1', name: '张甲', affiliation: '星河大学', paper_count: 40, internal_degree: 12 }],
      x: 120.5,
      y: -45.25,
    },
    {
      team_id: 'tm-02',
      title: '团队乙',
      member_count: 28,
      paper_count: 95,
      bridge_degree: 4,
      primary_topic: { id: 'top-bio', name: '生命科学' },
      primary_org: { id: 'org-b', name: '明德大学' },
      leaders: [{ scholar_id: 's2', name: '李乙', affiliation: '明德大学', paper_count: 30, internal_degree: 8 }],
      x: 240.5,
      y: 35.75,
    },
    {
      team_id: 'tm-03',
      title: '团队丙',
      member_count: 14,
      paper_count: 60,
      bridge_degree: 2,
      primary_topic: { id: 'top-ai', name: '人工智能' },
      primary_org: { id: 'org-a', name: '星河大学' },
      leaders: [{ scholar_id: 's3', name: '王丙', affiliation: '星河大学', paper_count: 20, internal_degree: 6 }],
      x: 310.0,
      y: -12.0,
    },
    {
      team_id: 'tm-04',
      title: '团队丁',
      member_count: 6,
      paper_count: 22,
      bridge_degree: 0,
      primary_topic: { id: 'top-phy', name: '物理学' },
      primary_org: { id: 'org-c', name: '青山大学' },
      leaders: [{ scholar_id: 's4', name: '赵丁', affiliation: '青山大学', paper_count: 9, internal_degree: 3 }],
      x: 80.0,
      y: 90.0,
    },
    {
      team_id: 'tm-05',
      title: '团队戊',
      member_count: 2,
      paper_count: 5,
      bridge_degree: 1,
      primary_topic: null,
      primary_org: null,
      leaders: [],
      x: 200.0,
      y: 10.0,
    },
  ]

  const baseEdges = [
    { source_team_id: 'tm-01', target_team_id: 'tm-02', weight: 8, in_backbone: true },
    { source_team_id: 'tm-02', target_team_id: 'tm-03', weight: 5, in_backbone: true },
    { source_team_id: 'tm-01', target_team_id: 'tm-03', weight: 2, in_backbone: false },
    { source_team_id: 'tm-03', target_team_id: 'tm-05', weight: 1, in_backbone: true },
  ]

  const r1 = buildTeamSuperGraph({
    teams: baseTeams,
    edges: baseEdges,
    resolvedDefaultColorBy: 'topic',
  })
  const r2 = buildTeamSuperGraph({
    teams: [...baseTeams].reverse(),
    edges: [...baseEdges].reverse(),
    resolvedDefaultColorBy: 'topic',
  })

  // Byte-identical determinism across reversed inputs
  assert.deepEqual(snapshotGraphFull(r1.graph), snapshotGraphFull(r2.graph))
  assert.deepEqual(r1.legends, r2.legends)
  assert.deepEqual(r1.stats, r2.stats)
  assert.equal(r1.defaultColorBy, 'topic')

  // Exact relative Rust (x, y) vectors preserved after centering
  for (let i = 0; i < baseTeams.length; i += 1) {
    for (let j = i + 1; j < baseTeams.length; j += 1) {
      const a = baseTeams[i]
      const b = baseTeams[j]
      const dxIn = b.x - a.x
      const dyIn = b.y - a.y
      const dxOut = r1.graph.getNodeAttribute(b.team_id, 'x') - r1.graph.getNodeAttribute(a.team_id, 'x')
      const dyOut = r1.graph.getNodeAttribute(b.team_id, 'y') - r1.graph.getNodeAttribute(a.team_id, 'y')
      assert.ok(Math.abs(dxOut - dxIn) < 1e-9, `dx mismatch for ${a.team_id}-${b.team_id}`)
      assert.ok(Math.abs(dyOut - dyIn) < 1e-9, `dy mismatch for ${a.team_id}-${b.team_id}`)
    }
  }

  // Tie-breaking rankIndex: tm-01 (28,140) < tm-02 (28,95) < tm-03 (14) < tm-04 (6) < tm-05 (2)
  assert.deepEqual(
    ['tm-01', 'tm-02', 'tm-03', 'tm-04', 'tm-05'].map((id) =>
      r1.graph.getNodeAttribute(id, 'rankIndex'),
    ),
    [0, 1, 2, 3, 4],
  )

  // Null topic/org fall into SUPERGRAPH_OTHER_KEY / SUPERGRAPH_OTHER_COLOR
  assert.equal(r1.graph.getNodeAttribute('tm-05', 'topicKey'), SUPERGRAPH_OTHER_KEY)
  assert.equal(r1.graph.getNodeAttribute('tm-05', 'topicColor'), SUPERGRAPH_OTHER_COLOR)
  assert.equal(r1.graph.getNodeAttribute('tm-05', 'orgKey'), SUPERGRAPH_OTHER_KEY)
  assert.equal(r1.graph.getNodeAttribute('tm-05', 'orgColor'), SUPERGRAPH_OTHER_COLOR)
  assert.equal(r1.graph.getNodeAttribute('tm-01', 'color'), r1.graph.getNodeAttribute('tm-01', 'topicColor'))

  // Partial missing/NaN coordinates: finite teams preserve relative coords, bad coords fall back cleanly
  const partialTeams = baseTeams.map((t) => {
    if (t.team_id === 'tm-04') return { ...t, x: Number.NaN, y: 12 }
    if (t.team_id === 'tm-05') return { ...t, x: Number.POSITIVE_INFINITY, y: Number.NaN }
    return t
  })
  const partialRes = buildTeamSuperGraph({
    teams: partialTeams,
    edges: baseEdges,
    resolvedDefaultColorBy: 'org',
  })
  assertAllCoordsFinite(partialRes.graph)
  assert.equal(
    partialRes.graph.getNodeAttribute('tm-01', 'color'),
    partialRes.graph.getNodeAttribute('tm-01', 'orgColor'),
  )
  const dx12In = baseTeams[1].x - baseTeams[0].x
  const dy12In = baseTeams[1].y - baseTeams[0].y
  const dx12Out =
    partialRes.graph.getNodeAttribute('tm-02', 'x') - partialRes.graph.getNodeAttribute('tm-01', 'x')
  const dy12Out =
    partialRes.graph.getNodeAttribute('tm-02', 'y') - partialRes.graph.getNodeAttribute('tm-01', 'y')
  assert.ok(Math.abs(dx12Out - dx12In) < 1e-9)
  assert.ok(Math.abs(dy12Out - dy12In) < 1e-9)

  // All-NaN degenerate input triggers deterministic elliptical phyllotaxis fallback
  const degenerateTeams = baseTeams.map((t) => ({ ...t, x: Number.NaN, y: Number.NaN }))
  const deg1 = buildTeamSuperGraph({ teams: degenerateTeams, edges: baseEdges })
  const deg2 = buildTeamSuperGraph({ teams: [...degenerateTeams].reverse(), edges: baseEdges })
  assertAllCoordsFinite(deg1.graph)
  assert.deepEqual(snapshotCoords(deg1.graph), snapshotCoords(deg2.graph))
  const uniqueFallbackPos = new Set(
    snapshotCoords(deg1.graph).map(([, x, y]) => `${x.toFixed(4)},${y.toFixed(4)}`),
  )
  assert.equal(uniqueFallbackPos.size, baseTeams.length)
})

test('buildTeamSuperGraph（1,500 团队 / 4,500 边）：性能 < 500ms、尺寸/排序/图例/骨干不变量', () => {
  const numTeams = 1500
  const targetEdges = 4500
  const numTopics = 18
  const numOrgs = 15
  const goldenAngle = Math.PI * (3 - Math.sqrt(5))

  const teams = []
  let totalMembers = 0
  for (let i = 0; i < numTeams; i += 1) {
    const memberCount = i < 20 ? 60 + (20 - i) * 3 : 2 + ((i * 7) % 35)
    totalMembers += memberCount
    const paperCount = memberCount * 4 + ((i * 13) % 50)
    const bridgeDegree = i % 10 === 0 ? 0 : i % 7 === 0 ? 9 : i % 3 === 0 ? 4 : 1
    const r = 24 * Math.sqrt(i + 1)
    const theta = i * goldenAngle
    const topicIdx = i % numTopics
    const orgIdx = (i * 5 + Math.floor(i / 18)) % numOrgs
    teams.push({
      team_id: `team-${String(i).padStart(4, '0')}`,
      title: `合成团队${i}`,
      member_count: memberCount,
      paper_count: paperCount,
      bridge_degree: bridgeDegree,
      primary_topic: {
        id: `topic-${String(topicIdx).padStart(2, '0')}`,
        name: `学科领域${topicIdx}`,
      },
      primary_org: {
        id: `org-${String(orgIdx).padStart(2, '0')}`,
        name: `研究机构${orgIdx}`,
      },
      leaders: [
        {
          scholar_id: `leader-${i}`,
          name: `负责人${i}`,
          affiliation: `研究机构${orgIdx}`,
          paper_count: Math.max(1, Math.floor(paperCount / 3)),
          internal_degree: Math.min(memberCount - 1, 8),
        },
      ],
      x: 1.75 * r * Math.cos(theta),
      y: r * Math.sin(theta),
    })
  }

  const edges = []
  const usedEdgeKeys = new Set()
  const backboneEdgeKeys = new Set()
  // 1,499 spanning-chain backbone edges
  for (let i = 0; i < numTeams - 1; i += 1) {
    const u = teams[i].team_id
    const v = teams[i + 1].team_id
    const key = canonicalEdgeKey(u, v)
    usedEdgeKeys.add(key)
    backboneEdgeKeys.add(key)
    edges.push({
      source_team_id: u,
      target_team_id: v,
      weight: 2 + (i % 6),
      in_backbone: true,
    })
  }
  // Fill remaining 3,001 non-backbone cross-team chord edges deterministically
  let stride = 2
  while (edges.length < targetEdges) {
    for (let i = 0; i < numTeams && edges.length < targetEdges; i += 1) {
      const j = (i + stride) % numTeams
      if (i === j) continue
      const u = teams[i].team_id
      const v = teams[j].team_id
      const key = canonicalEdgeKey(u, v)
      if (usedEdgeKeys.has(key)) continue
      usedEdgeKeys.add(key)
      edges.push({
        source_team_id: u,
        target_team_id: v,
        weight: 1 + ((i + stride) % 4),
        in_backbone: false,
      })
    }
    stride += 1
  }
  assert.equal(edges.length, targetEdges)

  const t0 = performance.now()
  const res = buildTeamSuperGraph({
    teams,
    edges,
    resolvedDefaultColorBy: 'topic',
  })
  const elapsedMs = performance.now() - t0

  assert.ok(elapsedMs < 500, `expected buildTeamSuperGraph < 500ms, got ${elapsedMs.toFixed(1)}ms`)
  assert.equal(res.graph.order, numTeams)
  assert.equal(res.graph.size, targetEdges)
  assert.equal(res.stats.totalTeams, numTeams)
  assert.equal(res.stats.totalEdges, targetEdges)
  assert.equal(res.stats.backboneEdges, backboneEdgeKeys.size)
  assertAllCoordsFinite(res.graph)

  // Bubble size invariants & contiguous rankIndex ordered by (member_count DESC, paper_count DESC, bridge_degree DESC, team_id ASC)
  const expectedOrder = [...teams].sort((a, b) => {
    if (b.member_count !== a.member_count) return b.member_count - a.member_count
    if (b.paper_count !== a.paper_count) return b.paper_count - a.paper_count
    if (b.bridge_degree !== a.bridge_degree) return b.bridge_degree - a.bridge_degree
    return a.team_id < b.team_id ? -1 : a.team_id > b.team_id ? 1 : 0
  })

  const seenRanks = new Set()
  expectedOrder.forEach((team, expectedRank) => {
    const attrs = res.graph.getNodeAttributes(team.team_id)
    assert.ok(
      attrs.size >= 3.4 && attrs.size <= 13.5,
      `team ${team.team_id} size out of [3.4, 13.5]: ${attrs.size}`,
    )
    assert.equal(attrs.baseSize, attrs.size)
    assert.equal(attrs.rankIndex, expectedRank)
    seenRanks.add(attrs.rankIndex)
  })
  assert.equal(seenRanks.size, numTeams)

  // Legends: 18 topics & 15 orgs fold into top 11 palette hues + 1 neutral __other__ bucket
  assert.equal(res.legends.topic.length, SUPERGRAPH_PALETTE.length)
  assert.equal(res.legends.org.length, SUPERGRAPH_PALETTE.length)
  const topicOther = res.legends.topic.find((it) => it.key === SUPERGRAPH_OTHER_KEY)
  const orgOther = res.legends.org.find((it) => it.key === SUPERGRAPH_OTHER_KEY)
  assert.equal(topicOther?.color, SUPERGRAPH_OTHER_COLOR)
  assert.equal(orgOther?.color, SUPERGRAPH_OTHER_COLOR)

  assertLegendMatchesGraph(res.legends.topic, res.graph, 'topicKey', numTeams, totalMembers)
  assertLegendMatchesGraph(res.legends.org, res.graph, 'orgKey', numTeams, totalMembers)
  assertLegendMatchesGraph(res.legends.bridge, res.graph, 'bridgeKey', numTeams, totalMembers)

  const bridgeColorByKey = new Map(BRIDGE_DEGREE_PALETTE.map((b) => [b.key, b.color]))
  for (const item of res.legends.bridge) {
    assert.equal(item.color, bridgeColorByKey.get(item.key))
  }

  // Edge inBackbone flags match input exactly
  let actualBackbone = 0
  res.graph.forEachEdge((key, attrs) => {
    const expectedInBackbone = backboneEdgeKeys.has(key)
    assert.equal(attrs.inBackbone, expectedInBackbone)
    assert.equal(attrs.inBackboneCore, expectedInBackbone)
    assert.equal(attrs.kind, expectedInBackbone ? 'core' : 'weak')
    assert.equal(attrs.isTeamEdge, true)
    if (attrs.inBackbone) actualBackbone += 1
  })
  assert.equal(actualBackbone, numTeams - 1)
})

test('buildTeamDetailGraph（80 学者）：1141×589 零像素重叠、负责人/跨团桥梁元数据、MSF 连通与双图例', () => {
  const numCliques = 4
  const cliqueSize = 20
  const totalScholars = numCliques * cliqueSize
  const orgs = ['星河大学', '明德大学', '青山大学', '海岳大学', '澄观研究院']
  const leaderIds = new Set(['s-00', 's-20', 's-40'])
  const bridgeSpecs = new Map([
    [
      's-01',
      [
        { team_id: 'ext-b', title: '外部团队B', weight: 2 },
        { team_id: 'ext-a', title: '外部团队A', weight: 5 },
      ],
    ],
    ['s-05', [{ team_id: 'ext-c', title: '外部团队C', weight: 3 }]],
    ['s-09', [{ team_id: 'ext-d', title: '外部团队D', weight: 1 }]],
    ['s-21', [{ team_id: 'ext-a', title: '外部团队A', weight: 4 }]],
    ['s-24', [{ team_id: 'ext-e', title: '外部团队E', weight: 2 }]],
    ['s-28', [{ team_id: 'ext-f', title: '外部团队F', weight: 6 }]],
    ['s-41', [{ team_id: 'ext-g', title: '外部团队G', weight: 3 }]],
    ['s-46', [{ team_id: 'ext-h', title: '外部团队H', weight: 2 }]],
    ['s-52', [{ team_id: 'ext-i', title: '外部团队I', weight: 5 }]],
    ['s-61', [{ team_id: 'ext-j', title: '外部团队J', weight: 1 }]],
    ['s-67', [{ team_id: 'ext-k', title: '外部团队K', weight: 4 }]],
    ['s-73', [{ team_id: 'ext-l', title: '外部团队L', weight: 3 }]],
  ])
  assert.equal(leaderIds.size, 3)
  assert.equal(bridgeSpecs.size, 12)

  const nodes = []
  const edges = []

  for (let c = 0; c < numCliques; c += 1) {
    const base = c * cliqueSize
    for (let i = 0; i < cliqueSize; i += 1) {
      const idx = base + i
      const id = `s-${String(idx).padStart(2, '0')}`
      nodes.push({
        id,
        name: `学者${idx}`,
        affiliation: idx === 79 ? null : orgs[(c + i) % orgs.length],
        degree: i === 0 ? 18 : 6,
        paper_count: Math.max(1, 35 - i),
        is_leader: leaderIds.has(id),
        bridge_teams: bridgeSpecs.get(id) ?? [],
      })
    }

    // Internal dense structure: hub star + ring + weight>=2 redundant chords (tests pure MSF vs backbone)
    const hubId = `s-${String(base).padStart(2, '0')}`
    for (let i = 1; i < cliqueSize; i += 1) {
      const mId = `s-${String(base + i).padStart(2, '0')}`
      edges.push({ source_id: hubId, target_id: mId, weight: i <= 4 ? 5 : i <= 10 ? 3 : 2 })
    }
    for (let i = 1; i < cliqueSize; i += 1) {
      const next = i + 1 < cliqueSize ? i + 1 : 1
      edges.push({
        source_id: `s-${String(base + i).padStart(2, '0')}`,
        target_id: `s-${String(base + next).padStart(2, '0')}`,
        weight: 2,
      })
      if (i <= 8) {
        edges.push({
          source_id: `s-${String(base + i).padStart(2, '0')}`,
          target_id: `s-${String(base + ((i + 4) % (cliqueSize - 1)) + 1).padStart(2, '0')}`,
          weight: 1,
        })
      }
    }
  }

  // Sparse cross-clique bridges keeping the 80-scholar team globally connected
  edges.push({ source_id: 's-01', target_id: 's-21', weight: 3 })
  edges.push({ source_id: 's-24', target_id: 's-41', weight: 2 })
  edges.push({ source_id: 's-46', target_id: 's-61', weight: 2 })
  edges.push({ source_id: 's-67', target_id: 's-05', weight: 1 })

  const res1 = buildTeamDetailGraph({
    teamTitle: '合成多子团研究团队',
    nodes,
    edges,
  })
  const res2 = buildTeamDetailGraph({
    teamTitle: '合成多子团研究团队',
    nodes: [...nodes].reverse(),
    edges: [...edges].reverse(),
  })

  assert.equal(res1.graph.order, totalScholars)
  assert.equal(res1.stats.memberCount, totalScholars)
  assert.equal(res1.stats.leaderCount, 3)
  assert.equal(res1.stats.bridgeScholarCount, 12)
  assertAllCoordsFinite(res1.graph)
  assert.deepEqual(snapshotCoords(res1.graph), snapshotCoords(res2.graph))

  // Zero overlapping pairs in exact 1141x589 Sigma v3 screen-space projection
  const metrics = measureProjectedLayout(res1.graph, 1141, 589, 38)
  assert.equal(
    metrics.overlapCount,
    0,
    `expected 0 overlapping pairs in 80-scholar team detail 1141x589 projection, got ${metrics.overlapCount} (minGapPx=${metrics.minGapPx.toFixed(2)})`,
  )

  // Leader & bridge scholar metadata invariants
  let leaderFound = 0
  let bridgeFound = 0
  res1.graph.forEachNode((id, attrs) => {
    assert.equal(attrs.baseSize, attrs.size)
    if (leaderIds.has(id)) {
      leaderFound += 1
      assert.equal(attrs.isLeader, true)
      assert.equal(attrs.forceLabel, true)
      assert.ok(attrs.size >= 9.6, `leader ${id} size should be boosted >= 9.6, got ${attrs.size}`)
      assert.ok(attrs.rankIndex < 3, `leader ${id} rankIndex should be < 3, got ${attrs.rankIndex}`)
    } else {
      assert.equal(attrs.isLeader, false)
    }

    const expectedBridges = bridgeSpecs.get(id)
    if (expectedBridges) {
      bridgeFound += 1
      assert.equal(attrs.isBridgeScholar, true)
      assert.equal(attrs.bridgeTeamCount, expectedBridges.length)
      const sortedTitles = [...expectedBridges]
        .sort((a, b) => (b.weight !== a.weight ? b.weight - a.weight : a.team_id < b.team_id ? -1 : 1))
        .map((b) => b.title)
      assert.deepEqual(attrs.bridgeTeamTitles, sortedTitles)
    } else {
      assert.equal(attrs.isBridgeScholar, false)
      assert.equal(attrs.bridgeTeamCount, 0)
      assert.deepEqual(attrs.bridgeTeamTitles, [])
    }
  })
  assert.equal(leaderFound, 3)
  assert.equal(bridgeFound, 12)

  // Pure MSF backbone connectivity & exact flag parity
  const expectedMsf = computeMsfEdgeKeys(nodes, edges)
  const allNodeIds = nodes.map((n) => n.id)
  const msfEdgeKeysFromGraph = new Set()
  let nonBackboneWeight2Count = 0
  res1.graph.forEachEdge((key, attrs) => {
    assert.equal(attrs.inBackbone, expectedMsf.has(key))
    assert.equal(attrs.kind, attrs.inBackbone ? 'core' : 'weak')
    assert.equal(attrs.isTeamEdge, false)
    if (attrs.inBackbone) {
      msfEdgeKeysFromGraph.add(key)
    } else if (attrs.weight >= 2) {
      nonBackboneWeight2Count += 1
    }
  })
  assert.equal(msfEdgeKeysFromGraph.size, totalScholars - 1)
  assert.equal(res1.stats.backboneEdgeCount, totalScholars - 1)
  assert.ok(
    nonBackboneWeight2Count > 0,
    'expected redundant weight >= 2 cycle edges to be excluded from pure MSF backbone',
  )
  assert.equal(countConnectedComponents(allNodeIds, msfEdgeKeysFromGraph), 1)

  // Community & Org legends match graph nodes strictly (including null affiliation -> __other__)
  assertLegendMatchesGraph(res1.legends.community, res1.graph, 'communityKey', totalScholars, totalScholars)
  assertLegendMatchesGraph(res1.legends.org, res1.graph, 'orgKey', totalScholars, totalScholars)
  assert.equal(res1.graph.getNodeAttribute('s-79', 'orgKey'), SUPERGRAPH_OTHER_KEY)
  assert.equal(res1.graph.getNodeAttribute('s-79', 'orgColor'), SUPERGRAPH_OTHER_COLOR)
})

test('buildEgoGraph：中心边与合作者互连弦边 inBackbone 标记（稀疏与稠密均确定性）', () => {
  // Case 1: Sparse chords (<= 80 chords) -> computeBackboneEdgeKeys on partner-only graph
  const sparseCenter = { id: 'ego-s-center', name: '中心学者', affiliation: '星河大学' }
  const sparseCollabs = Array.from({ length: 8 }, (_, i) => ({
    id: `p-${i}`,
    name: `合作者${i}`,
    affiliation: i % 2 === 0 ? '星河大学' : '明德大学',
    collaboration_count: 10 - i,
    latest_year: 2024,
  }))
  const sparseChords = [
    // 4-cycle of weight 2 (all kept in sparse backbone) + redundant weight-1 chord (dropped)
    { source_id: 'p-0', target_id: 'p-1', weight: 2 },
    { source_id: 'p-1', target_id: 'p-2', weight: 2 },
    { source_id: 'p-2', target_id: 'p-3', weight: 2 },
    { source_id: 'p-3', target_id: 'p-0', weight: 2 },
    { source_id: 'p-0', target_id: 'p-2', weight: 1 },
    // Triangle of weight 1 (2 spanning edges kept, 1 dropped)
    { source_id: 'p-4', target_id: 'p-5', weight: 1 },
    { source_id: 'p-5', target_id: 'p-6', weight: 1 },
    { source_id: 'p-4', target_id: 'p-6', weight: 1 },
  ]
  const sparseEdges = [
    ...sparseCollabs.map((c) => ({
      source_id: sparseCenter.id,
      target_id: c.id,
      weight: c.collaboration_count,
    })),
    ...sparseChords,
  ]

  const expectedSparsePartnerBackbone = computeBackboneEdgeKeys(sparseCollabs, sparseChords)
  const sp1 = buildEgoGraph({
    center: sparseCenter,
    collaborators: sparseCollabs,
    edges: sparseEdges,
    layoutMode: 'cluster',
    colorMode: 'org',
  })
  const sp2 = buildEgoGraph({
    center: sparseCenter,
    collaborators: [...sparseCollabs].reverse(),
    edges: [...sparseEdges].reverse(),
    layoutMode: 'cluster',
    colorMode: 'org',
  })

  let spChordTrue = 0
  let spChordFalse = 0
  const spFlags1 = []
  sp1.graph.forEachEdge((key, attrs) => {
    spFlags1.push([key, attrs.kind, attrs.inBackbone])
    if (attrs.kind === 'center') {
      assert.equal(attrs.inBackbone, true)
      assert.equal(attrs.inBackboneCore, true)
    } else if (attrs.kind === 'chord') {
      const expected = expectedSparsePartnerBackbone.has(key)
      assert.equal(attrs.inBackbone, expected)
      assert.equal(attrs.inBackboneCore, expected)
      if (attrs.inBackbone) spChordTrue += 1
      else spChordFalse += 1
    }
  })
  assert.ok(spChordTrue > 0 && spChordFalse > 0, 'sparse ego chords should have both inBackbone true and false')
  assert.equal(sp1.graph.getEdgeAttribute(canonicalEdgeKey('p-0', 'p-2'), 'inBackbone'), false)
  assert.equal(sp1.graph.getEdgeAttribute(canonicalEdgeKey('p-0', 'p-1'), 'inBackbone'), true)

  const spFlags2 = []
  sp2.graph.forEachEdge((key, attrs) => {
    spFlags2.push([key, attrs.kind, attrs.inBackbone])
  })
  spFlags1.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
  spFlags2.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
  assert.deepEqual(spFlags1, spFlags2)

  // Case 2: Dense chords (> 80 chords: K16 = 120 chords) -> pure Kruskal MSF (exactly 15 chords inBackbone)
  const denseCenter = { id: 'ego-d-center', name: '中心学者D', affiliation: '星河大学' }
  const denseCollabs = Array.from({ length: 16 }, (_, i) => ({
    id: `d-${String(i).padStart(2, '0')}`,
    name: `团员${i}`,
    affiliation: '星河大学',
    collaboration_count: 20 - i,
    latest_year: 2025,
  }))
  const denseChords = []
  for (let i = 0; i < denseCollabs.length; i += 1) {
    for (let j = i + 1; j < denseCollabs.length; j += 1) {
      denseChords.push({
        source_id: denseCollabs[i].id,
        target_id: denseCollabs[j].id,
        weight: 2 + ((i + j) % 5),
      })
    }
  }
  assert.equal(denseChords.length, 120)
  const denseEdges = [
    ...denseCollabs.map((c) => ({
      source_id: denseCenter.id,
      target_id: c.id,
      weight: c.collaboration_count,
    })),
    ...denseChords,
  ]

  const expectedDenseMsf = computeMsfEdgeKeys(denseCollabs, denseChords)
  assert.equal(expectedDenseMsf.size, denseCollabs.length - 1)
  const dn1 = buildEgoGraph({
    center: denseCenter,
    collaborators: denseCollabs,
    edges: denseEdges,
    layoutMode: 'orbit',
    colorMode: 'community',
  })
  const dn2 = buildEgoGraph({
    center: denseCenter,
    collaborators: [...denseCollabs].reverse(),
    edges: [...denseEdges].reverse(),
    layoutMode: 'orbit',
    colorMode: 'community',
  })

  let dnChordTrue = 0
  let dnChordFalse = 0
  const dnFlags1 = []
  dn1.graph.forEachEdge((key, attrs) => {
    dnFlags1.push([key, attrs.kind, attrs.inBackbone])
    if (attrs.kind === 'center') {
      assert.equal(attrs.inBackbone, true)
    } else if (attrs.kind === 'chord') {
      assert.equal(attrs.inBackbone, expectedDenseMsf.has(key))
      if (attrs.inBackbone) dnChordTrue += 1
      else dnChordFalse += 1
    }
  })
  assert.equal(dnChordTrue, 15)
  assert.equal(dnChordFalse, 105)

  const dnFlags2 = []
  dn2.graph.forEachEdge((key, attrs) => {
    dnFlags2.push([key, attrs.kind, attrs.inBackbone])
  })
  dnFlags1.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
  dnFlags2.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
  assert.deepEqual(dnFlags1, dnFlags2)
})

test('graph-worker-client：剥离 Vue Proxy 代理，避免 Worker.postMessage 抛 DataCloneError', () => {
  const wrapProxy = (val) => {
    if (val && typeof val === 'object') {
      if (Array.isArray(val)) return new Proxy(val.map(wrapProxy), {})
      const copy = {}
      for (const [k, v] of Object.entries(val)) copy[k] = wrapProxy(v)
      return new Proxy(copy, {})
    }
    return val
  }

  const proxiedEgo = wrapProxy({
    center: { id: 'c0', name: '中心', affiliation: '大学A' },
    collaborators: [
      { id: 'c1', name: '甲', affiliation: '大学A', collaboration_count: 3, latest_year: 2024 },
    ],
    edges: [{ source_id: 'c0', target_id: 'c1', weight: 3 }],
    layoutMode: 'cluster',
    colorMode: 'org',
  })
  assert.throws(() => structuredClone(proxiedEgo), /could not be cloned|DataCloneError/)
  const plainEgo = toPlainEgoInput(proxiedEgo)
  assert.deepEqual(structuredClone(plainEgo), plainEgo)

  const proxiedTeam = wrapProxy({
    teamTitle: '测试团队',
    nodes: [
      {
        id: 'n1',
        name: '学者1',
        affiliation: '大学A',
        degree: 2,
        paper_count: 5,
        is_leader: true,
        bridge_teams: [{ team_id: 't2', title: '团队2', weight: 1 }],
      },
    ],
    edges: [{ source_id: 'n1', target_id: 'n2', weight: 2 }],
  })
  assert.throws(() => structuredClone(proxiedTeam), /could not be cloned|DataCloneError/)
  const plainTeam = toPlainTeamDetailInput(proxiedTeam)
  assert.deepEqual(structuredClone(plainTeam), plainTeam)
})
