import assert from 'node:assert/strict'
import test from 'node:test'

import {
  CENTER_NODE_COLOR,
  CROSS_ORG_COLOR,
  MINERAL_PALETTE,
  MINOR_CLUSTER_COLOR,
  SAME_ORG_COLOR,
  applyEgoColorMode,
  buildEgoGraph,
  buildOverviewGraph,
  buildPathGraph,
  canonicalEdgeKey,
  computeBackboneEdgeKeys,
  createLogScaler,
} from '../coauthor/graph-pipeline.ts'
import {
  mockFindDirectCollaborationPath,
  mockGetCollaborationOverview,
  mockGetScholarCollaboration,
} from '../mocks/index.ts'
import { mockScholarIds } from '../mocks/data.ts'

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
