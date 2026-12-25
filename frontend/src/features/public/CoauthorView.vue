<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  AlertTriangle,
  ExternalLink,
  FileText,
  GitBranch,
  Layers,
  Loader2,
  RefreshCw,
} from '@lucide/vue'
import SlideDrawer from '../../shared/ui/SlideDrawer.vue'
import CoauthorScopeBar, { type CoauthorLens } from './coauthor/CoauthorScopeBar.vue'
import CoauthorSidebar, { type PathSuggestionItem } from './coauthor/CoauthorSidebar.vue'
import ScholarInspectorCard from './coauthor/ScholarInspectorCard.vue'
import SigmaGraphCanvas, { type EdgeClickPayload } from './coauthor/SigmaGraphCanvas.vue'
import {
  CENTER_NODE_COLOR,
  CROSS_ORG_COLOR,
  MINOR_CLUSTER_COLOR,
  SAME_ORG_COLOR,
  applyEgoColorMode,
  buildEgoGraph,
  buildOverviewGraph,
  buildPathGraph,
  canonicalEdgeKey,
  type BackboneMode,
  type CoauthorGraph,
  type CoauthorNodeAttrs,
  type CommunitySummary,
  type EgoColorMode,
  type EgoGraphStats,
  type EgoLayoutMode,
  type PipelineEdgeInput,
  type PipelineScholarInput,
} from './coauthor/graph-pipeline'
import {
  PublicApiError,
  findDirectCollaborationPath,
  getCollaborationOverview,
  getEdgeEvidence,
  getScholar,
  getScholarCollaboration,
  loadFeaturedScholars,
  loadPopularOrganizations,
  loadTopicCatalog,
} from './public-api'
import { isCursorError, isViewRebuildingError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  formatGroupedOrganizations,
  formatNumber,
  isValidUuid,
  shortUuid,
} from './public-format'
import type {
  CollaborationOverview,
  DirectCollaborationPath,
  PublicAchievement,
  ScholarCollaborationGraph,
  ScholarSelection,
} from './public-types'

const route = useRoute()
const router = useRouter()

// ==================== Core Workbench State ====================
const lens = ref<CoauthorLens>('ego')
const scope = reactive({
  yearFrom: null as number | null,
  yearTo: null as number | null,
  topicId: null as string | null,
  topicLabel: '',
  orgId: null as string | null,
  orgLabel: '',
})

const canvasRef = ref<InstanceType<typeof SigmaGraphCanvas> | null>(null)
const selectedNodeId = ref<string | null>(null)
const sidebarHoveredNodeId = ref<string | null>(null)
const canvasHoveredNodeId = ref<string | null>(null)
const focusedCommunityId = ref<number | null>(null)
const focusedHopIndex = ref<number | null>(null)
const graphAttrRevision = ref(0)

// Monotonic request sequence counters to prevent stale async overwrites
let egoReqSeq = 0
let overviewReqSeq = 0
let pathReqSeq = 0
let pathContextReqSeq = 0
let evidenceReqSeq = 0
let isBootstrapping = true
let isUnmounted = false

// Cache keys and in-flight deduplication trackers to prevent redundant concurrent fetches
let lastEgoQueryKey = ''
let lastOverviewQueryKey = ''
let inFlightEgoKey = ''
let inFlightEgoPromise: Promise<ScholarCollaborationGraph | null> | null = null
let inFlightOverviewKey = ''
let inFlightOverviewPromise: Promise<CollaborationOverview | null> | null = null

// ==================== Ego Lens State ====================
const centerSelection = ref<ScholarSelection | null>(null)
const featuredScholars = ref<ScholarSelection[]>([])
const historyTrail = ref<ScholarSelection[]>([])
const egoLimit = ref<30 | 60>(30)
const egoLayoutMode = ref<EgoLayoutMode>('cluster')
const egoColorMode = ref<EgoColorMode>('org')
const egoResponse = ref<ScholarCollaborationGraph | null>(null)
const egoGraphInstance = shallowRef<CoauthorGraph | null>(null)
const egoCommunities = ref<CommunitySummary[]>([])
const egoStats = ref<EgoGraphStats | null>(null)
const egoLoading = ref(false)
const egoError = ref<PublicApiError | null>(null)

// ==================== Landscape Lens State ====================
const backboneMode = ref<BackboneMode>('core')
const popularOrgs = ref<Array<{ id: string; name: string }>>([])
const overviewResponse = ref<CollaborationOverview | null>(null)
const overviewGraphInstance = shallowRef<CoauthorGraph | null>(null)
const overviewCommunities = ref<CommunitySummary[]>([])
const overviewBackboneEdgeCount = ref(0)
const overviewStrictEdgeCount = ref(0)
const overviewStrictVisibleNodeCount = ref(0)
const overviewStrictVisibleIds = ref<Set<string>>(new Set())
const overviewLoading = ref(false)
const overviewError = ref<PublicApiError | null>(null)

// ==================== Path Lens State ====================
const fromSelection = ref<ScholarSelection | null>(null)
const toSelection = ref<ScholarSelection | null>(null)
const maxHops = ref<3 | 4 | 6>(4)
const directPath = ref<DirectCollaborationPath | null>(null)
const pathGraphInstance = shallowRef<CoauthorGraph | null>(null)
const pathLoading = ref(false)
const pathError = ref<PublicApiError | null>(null)
const showPathContext = ref(false)
const pathContextLoading = ref(false)
const pathContextCache = ref<{
  pathSignature: string
  nodes: PipelineScholarInput[]
  edges: PipelineEdgeInput[]
} | null>(null)

// ==================== Evidence Drawer State ====================
interface EvidenceDisplayItem {
  id: string
  title: string
  year: number | null
  typeLabel: string
  venue: string
  authorsSummary: string
  orgSummary: string
}

const evidence = reactive({
  open: false,
  mode: 'api' as 'api' | 'inline',
  lensOrigin: 'ego' as CoauthorLens,
  sourceId: '',
  sourceName: '',
  targetId: '',
  targetName: '',
  expectedWeight: 0,
  dataVersion: null as string | null,
  items: [] as EvidenceDisplayItem[],
  total: null as number | null,
  nextCursor: null as string | null,
  visibilityAdjusted: false,
  lastPageRemoved: 0,
  removedTotal: 0,
  loading: false,
  loadingMore: false,
  error: null as PublicApiError | null,
  staleNotice: '',
  retried410: false,
})

// ==================== Helpers & Derived State ====================
const hasActiveScope = computed(
  () =>
    scope.yearFrom !== null ||
    scope.yearTo !== null ||
    scope.topicId !== null ||
    scope.orgId !== null,
)

const scopeKey = computed(
  () => `${scope.yearFrom ?? ''}|${scope.yearTo ?? ''}|${scope.topicId ?? ''}|${scope.orgId ?? ''}`,
)

const activeGraph = computed<CoauthorGraph | null>(() => {
  if (lens.value === 'ego') return egoGraphInstance.value
  if (lens.value === 'landscape') return overviewGraphInstance.value
  if (directPath.value?.found) return pathGraphInstance.value
  return null
})

const activeLoading = computed(() => {
  if (lens.value === 'ego') return egoLoading.value
  if (lens.value === 'landscape') return overviewLoading.value
  return pathLoading.value || pathContextLoading.value
})

const isLandscapeStrictEmpty = computed(
  () =>
    lens.value === 'landscape' &&
    backboneMode.value === 'strict' &&
    Boolean(overviewGraphInstance.value && overviewGraphInstance.value.order > 0) &&
    overviewStrictVisibleIds.value.size === 0,
)

const activeEmpty = computed(
  () => !activeGraph.value || activeGraph.value.order === 0 || isLandscapeStrictEmpty.value,
)

const activeBackboneMode = computed<BackboneMode>(() =>
  lens.value === 'landscape' ? backboneMode.value : 'all',
)

const sidebarHighlightedNodeId = computed(
  () => canvasHoveredNodeId.value ?? sidebarHoveredNodeId.value,
)

const egoCommunityColors = computed<Record<string, string>>(() => {
  const map: Record<string, string> = {}
  for (const comm of egoCommunities.value) {
    for (const id of comm.nodeIds) {
      map[id] = comm.color
    }
  }
  return map
})

const selectedNodeAttrs = computed<CoauthorNodeAttrs | null>(() => {
  void graphAttrRevision.value
  const id = selectedNodeId.value
  const graph = activeGraph.value
  if (!id || !graph || !graph.hasNode(id)) return null
  return { ...graph.getNodeAttributes(id) }
})

const selectedConnectedToCenterWeight = computed<number | null>(() => {
  const node = selectedNodeAttrs.value
  const center = centerSelection.value
  if (!node || !center || node.scholarId === center.id) return null
  if (lens.value === 'ego' && node.weightToCenter !== undefined) {
    return node.weightToCenter
  }
  const graph = activeGraph.value
  if (graph && graph.hasNode(center.id) && graph.hasNode(node.scholarId)) {
    const key = canonicalEdgeKey(center.id, node.scholarId)
    if (graph.hasEdge(key)) {
      return graph.getEdgeAttribute(key, 'weight')
    }
  }
  return null
})

const sliceScopeLabel = computed(() => {
  const parts: string[] = []
  if (scope.orgId) parts.push(scope.orgLabel || shortUuid(scope.orgId))
  if (scope.topicId) parts.push(scope.topicLabel || shortUuid(scope.topicId))
  if (scope.yearFrom !== null && scope.yearTo !== null) {
    parts.push(scope.yearFrom === scope.yearTo ? `${scope.yearFrom}` : `${scope.yearFrom}–${scope.yearTo}`)
  } else if (scope.yearFrom !== null) {
    parts.push(`${scope.yearFrom} 年起`)
  } else if (scope.yearTo !== null) {
    parts.push(`${scope.yearTo} 年及以前`)
  }
  return parts.length ? parts.join(' · ') : '全库公开切片'
})

const landscapeVisibleCounts = computed(() => {
  const res = overviewResponse.value
  if (!res) return { nodes: 0, edges: 0, hiddenInStrict: 0 }
  if (backboneMode.value === 'core') {
    return {
      nodes: res.displayed_nodes,
      edges: overviewBackboneEdgeCount.value,
      hiddenInStrict: 0,
    }
  }
  if (backboneMode.value === 'strict') {
    const visibleNodes = overviewStrictVisibleNodeCount.value
    return {
      nodes: visibleNodes,
      edges: overviewStrictEdgeCount.value,
      hiddenInStrict: Math.max(0, res.displayed_nodes - visibleNodes),
    }
  }
  return {
    nodes: res.displayed_nodes,
    edges: res.displayed_edges,
    hiddenInStrict: 0,
  }
})

const scaleBadgeText = computed(() => {
  if (lens.value === 'landscape') {
    const res = overviewResponse.value
    if (!res) return ''
    const counts = landscapeVisibleCounts.value
    const strictNote =
      counts.hiddenInStrict > 0 ? ` · 隐藏 ${counts.hiddenInStrict} 位单篇节点` : ''
    return `${sliceScopeLabel.value}｜活跃学者 ${formatNumber(res.eligible_scholar_count)} 人 · 展示 ${overviewCommunities.value.length} 个团队（${counts.nodes} 人 · ${counts.edges} 边${strictNote}）`
  }
  if (lens.value === 'ego') {
    const res = egoResponse.value
    const stats = egoStats.value
    if (!res || !stats) return ''
    return `${res.center_scholar.name} · ${stats.collaboratorCount} 位合作者 · ${stats.chordEdgeCount} 条互连边`
  }
  const path = directPath.value
  if (path?.found) {
    const hops = path.hops ?? path.path_edges.length
    const ctxNote =
      showPathContext.value && pathContextCache.value?.nodes.length
        ? ` · 沿途脉络 ${pathContextCache.value.nodes.length} 人`
        : ''
    return `${hops} 步关联 · 经过 ${path.path_nodes.length} 位学者${ctxNote}`
  }
  return ''
})

const pathSuggestions = computed<PathSuggestionItem[]>(() => {
  const suggestions: PathSuggestionItem[] = []
  const seenPairs = new Set<string>()
  const pushPair = (from: ScholarSelection, to: ScholarSelection, label: string) => {
    if (from.id === to.id) return
    const key = canonicalEdgeKey(from.id, to.id)
    if (seenPairs.has(key)) return
    seenPairs.add(key)
    suggestions.push({ from, to, label })
  }

  const center = centerSelection.value
  const featured = featuredScholars.value

  if (center) {
    const crossOrgPartner = egoResponse.value?.collaborators.find((c) => {
      const cAff = (c.affiliation ?? '').trim().toLowerCase()
      const centerAff = (egoResponse.value?.center_scholar.affiliation ?? '').trim().toLowerCase()
      return Boolean(cAff && centerAff && cAff !== centerAff)
    })
    if (crossOrgPartner) {
      pushPair(center, { id: crossOrgPartner.scholar_id, name: crossOrgPartner.name }, '核验跨机构直接合作证据')
    }
    for (const candidate of featured) {
      if (suggestions.length >= 2) break
      if (candidate.id !== center.id) {
        pushPair(center, candidate, '探索与推荐学者间的最短合著链')
      }
    }
  }

  if (suggestions.length < 3 && featured.length >= 2) {
    pushPair(featured[0], featured[1], '推荐学者跨团队关联路径')
  }
  if (suggestions.length < 3 && featured.length >= 3) {
    pushPair(featured[0], featured[2], '推荐学者跨团队关联路径')
  }

  return suggestions.slice(0, 3)
})

const emptyCanvasText = computed(() => {
  if (lens.value === 'ego') return '请选择中心学者以展开 1.5 跳合作圈图谱'
  if (isLandscapeStrictEmpty.value) {
    return '当前切片暂无合作 ≥2 篇的紧密搭档，可切换「核心骨干」或「全部连线」'
  }
  if (lens.value === 'landscape') return '当前切片暂无可展示的合作团队，请调整上方年份、学科或机构筛选'
  return '请在左侧选择起点与终点学者，查找最短合著关联路径'
})

// ==================== URL Deep-Link Synchronization ====================
function buildCanonicalQuery(): Record<string, string> {
  const query: Record<string, string> = {}
  if (lens.value !== 'ego') query.lens = lens.value
  if (centerSelection.value) query.scholar = centerSelection.value.id
  if (fromSelection.value) query.from = fromSelection.value.id
  if (toSelection.value) query.to = toSelection.value.id
  if (scope.yearFrom !== null) query.yf = String(scope.yearFrom)
  if (scope.yearTo !== null) query.yt = String(scope.yearTo)
  if (scope.topicId) query.topic = scope.topicId
  if (scope.orgId) query.org = scope.orgId
  if (maxHops.value !== 4) query.hops = String(maxHops.value)
  if (backboneMode.value !== 'core') query.backbone = backboneMode.value
  return query
}

function syncUrl() {
  if (isBootstrapping || isUnmounted || route.name !== 'coauthor') return
  const nextQuery = buildCanonicalQuery()
  const currentEntries = Object.entries(route.query)
    .map(([k, v]) => `${k}=${Array.isArray(v) ? v[0] ?? '' : v ?? ''}`)
    .sort()
    .join('&')
  const nextEntries = Object.entries(nextQuery)
    .map(([k, v]) => `${k}=${v}`)
    .sort()
    .join('&')
  if (currentEntries === nextEntries) return
  void router.replace({ name: 'coauthor', query: nextQuery })
}

// ==================== Graph Builders & API Loaders ====================
function rebuildEgoGraphFromResponse() {
  const res = egoResponse.value
  if (!res) {
    egoGraphInstance.value = null
    egoCommunities.value = []
    egoStats.value = null
    return
  }
  const built = buildEgoGraph({
    center: {
      id: res.center_scholar.scholar_id,
      name: res.center_scholar.name,
      affiliation: res.center_scholar.affiliation,
    },
    collaborators: res.collaborators.map((c) => ({
      id: c.scholar_id,
      name: c.name,
      affiliation: c.affiliation,
      collaboration_count: c.collaboration_count,
      latest_year: c.latest_year,
    })),
    edges: res.edges,
    layoutMode: egoLayoutMode.value,
    colorMode: egoColorMode.value,
  })
  egoGraphInstance.value = built.graph
  egoCommunities.value = built.communities
  egoStats.value = built.stats
  graphAttrRevision.value += 1
}

async function loadScholarNetwork(
  scholarId?: string,
  options?: { force?: boolean },
): Promise<ScholarCollaborationGraph | null> {
  const targetId =
    scholarId ?? centerSelection.value?.id ?? egoResponse.value?.center_scholar.scholar_id
  if (!targetId) return null
  const force = options?.force === true
  const queryFingerprint = `${targetId}|${egoLimit.value}|${scopeKey.value}`
  if (!force && inFlightEgoPromise && inFlightEgoKey === queryFingerprint) {
    return inFlightEgoPromise
  }

  const seq = ++egoReqSeq
  egoLoading.value = true
  egoError.value = null
  const promise = (async (): Promise<ScholarCollaborationGraph | null> => {
    try {
      const res = await getScholarCollaboration(targetId, {
        year_from: scope.yearFrom ?? undefined,
        year_to: scope.yearTo ?? undefined,
        topic_id: scope.topicId ?? undefined,
        org_id: scope.orgId ?? undefined,
        limit: egoLimit.value,
      })
      if (seq !== egoReqSeq) return null
      lastEgoQueryKey = queryFingerprint
      egoResponse.value = res
      rebuildEgoGraphFromResponse()
      if (lens.value === 'ego') {
        selectedNodeId.value = null
        focusedCommunityId.value = null
      }

      const resolvedCenter: ScholarSelection = {
        id: res.center_scholar.scholar_id,
        name: res.center_scholar.name,
      }
      centerSelection.value = resolvedCenter
      if (
        !historyTrail.value.length ||
        historyTrail.value[historyTrail.value.length - 1]?.id !== resolvedCenter.id
      ) {
        const deduped = historyTrail.value.filter((item) => item.id !== resolvedCenter.id)
        historyTrail.value = [...deduped.slice(-5), resolvedCenter]
      }
      if (!fromSelection.value) {
        fromSelection.value = { ...resolvedCenter }
      }
      syncUrl()
      return res
    } catch (err) {
      if (seq !== egoReqSeq) return null
      const apiErr = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
      egoError.value = apiErr
      if (isViewRebuildingError(apiErr) || apiErr.status === 404) {
        egoResponse.value = null
        egoGraphInstance.value = null
        egoCommunities.value = []
        egoStats.value = null
        lastEgoQueryKey = ''
        if (lens.value === 'ego') {
          selectedNodeId.value = null
          focusedCommunityId.value = null
        }
      }
      return null
    } finally {
      if (seq === egoReqSeq) {
        egoLoading.value = false
        inFlightEgoKey = ''
        inFlightEgoPromise = null
      }
    }
  })()

  inFlightEgoKey = queryFingerprint
  inFlightEgoPromise = promise
  return promise
}

async function ensurePopularOrgs() {
  if (popularOrgs.value.length) {
    if (scope.orgId && !scope.orgLabel) {
      const hit = popularOrgs.value.find((o) => o.id === scope.orgId)
      if (hit) scope.orgLabel = hit.name
    }
    return
  }
  try {
    const orgs = await loadPopularOrganizations(8)
    if (isUnmounted) return
    popularOrgs.value = orgs
    if (scope.orgId && !scope.orgLabel) {
      const hit = orgs.find((o) => o.id === scope.orgId)
      if (hit) scope.orgLabel = hit.name
    }
  } catch {
    // Non-blocking
  }
}

async function loadOverviewGraph(options?: {
  force?: boolean
}): Promise<CollaborationOverview | null> {
  const force = options?.force === true
  const queryFingerprint = scopeKey.value
  if (!force && inFlightOverviewPromise && inFlightOverviewKey === queryFingerprint) {
    return inFlightOverviewPromise
  }

  void ensurePopularOrgs()
  const seq = ++overviewReqSeq
  overviewLoading.value = true
  overviewError.value = null
  const promise = (async (): Promise<CollaborationOverview | null> => {
    try {
      const res = await getCollaborationOverview({
        org_id: scope.orgId ?? undefined,
        topic_id: scope.topicId ?? undefined,
        year_from: scope.yearFrom ?? undefined,
        year_to: scope.yearTo ?? undefined,
      })
      if (seq !== overviewReqSeq) return null
      lastOverviewQueryKey = queryFingerprint
      overviewResponse.value = res
      if (lens.value === 'landscape') {
        selectedNodeId.value = null
        focusedCommunityId.value = null
      }

      if (res.nodes.length > 0) {
        const built = buildOverviewGraph({
          nodes: res.nodes,
          edges: res.edges,
        })
        overviewGraphInstance.value = built.graph
        overviewCommunities.value = built.communities
        overviewBackboneEdgeCount.value = built.backboneEdgeCount
        overviewStrictEdgeCount.value = built.strictEdgeCount
        overviewStrictVisibleNodeCount.value = built.strictVisibleNodeIds.length
        overviewStrictVisibleIds.value = new Set(built.strictVisibleNodeIds)
      } else {
        overviewGraphInstance.value = null
        overviewCommunities.value = []
        overviewBackboneEdgeCount.value = 0
        overviewStrictEdgeCount.value = 0
        overviewStrictVisibleNodeCount.value = 0
        overviewStrictVisibleIds.value = new Set()
      }
      graphAttrRevision.value += 1
      return res
    } catch (err) {
      if (seq !== overviewReqSeq) return null
      overviewError.value = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
      overviewResponse.value = null
      overviewGraphInstance.value = null
      overviewCommunities.value = []
      overviewBackboneEdgeCount.value = 0
      overviewStrictEdgeCount.value = 0
      overviewStrictVisibleNodeCount.value = 0
      overviewStrictVisibleIds.value = new Set()
      lastOverviewQueryKey = ''
      if (lens.value === 'landscape') {
        selectedNodeId.value = null
        focusedCommunityId.value = null
      }
      return null
    } finally {
      if (seq === overviewReqSeq) {
        overviewLoading.value = false
        inFlightOverviewKey = ''
        inFlightOverviewPromise = null
      }
    }
  })()

  inFlightOverviewKey = queryFingerprint
  inFlightOverviewPromise = promise
  return promise
}

function currentPathSignature(path: DirectCollaborationPath): string {
  return `${path.path_nodes.map((n) => n.scholar_id).join('>')}|${scopeKey.value}`
}

function rebuildPathGraph(withContext: boolean) {
  const path = directPath.value
  if (!path?.found || !path.path_nodes.length) {
    pathGraphInstance.value = null
    return
  }
  const sig = currentPathSignature(path)
  const useCtx = withContext && pathContextCache.value?.pathSignature === sig
  const built = buildPathGraph({
    pathNodes: path.path_nodes.map((n) => ({
      id: n.scholar_id,
      name: n.name,
      affiliation: n.affiliation,
    })),
    pathEdges: path.path_edges.map((e) => ({
      source_id: e.source_id,
      target_id: e.target_id,
      weight: e.weight,
    })),
    contextNodes: useCtx ? pathContextCache.value?.nodes : undefined,
    contextEdges: useCtx ? pathContextCache.value?.edges : undefined,
  })
  pathGraphInstance.value = built.graph
  graphAttrRevision.value += 1
}

async function loadPathContextHalo() {
  const path = directPath.value
  if (!path?.found || !path.path_nodes.length) return
  const sig = currentPathSignature(path)
  if (pathContextCache.value?.pathSignature === sig) {
    rebuildPathGraph(true)
    return
  }
  const seq = ++pathContextReqSeq
  pathContextLoading.value = true
  try {
    const responses = await Promise.all(
      path.path_nodes.map((node) =>
        getScholarCollaboration(node.scholar_id, {
          limit: 6,
          year_from: scope.yearFrom ?? undefined,
          year_to: scope.yearTo ?? undefined,
          topic_id: scope.topicId ?? undefined,
          org_id: scope.orgId ?? undefined,
        }).catch(() => null),
      ),
    )
    if (seq !== pathContextReqSeq) return
    const pathIdSet = new Set(path.path_nodes.map((n) => n.scholar_id))
    const contextNodeMap = new Map<string, PipelineScholarInput>()
    const contextEdges: PipelineEdgeInput[] = []

    for (const res of responses) {
      if (!res) continue
      for (const col of res.collaborators) {
        if (pathIdSet.has(col.scholar_id)) continue
        if (!contextNodeMap.has(col.scholar_id)) {
          contextNodeMap.set(col.scholar_id, {
            id: col.scholar_id,
            name: col.name,
            affiliation: col.affiliation,
          })
        }
        contextEdges.push({
          source_id: res.center_scholar.scholar_id,
          target_id: col.scholar_id,
          weight: col.collaboration_count,
        })
      }
      for (const edge of res.edges) {
        contextEdges.push({
          source_id: edge.source_id,
          target_id: edge.target_id,
          weight: edge.weight,
        })
      }
    }

    pathContextCache.value = {
      pathSignature: sig,
      nodes: Array.from(contextNodeMap.values()),
      edges: contextEdges,
    }
    if (showPathContext.value) {
      rebuildPathGraph(true)
    }
  } finally {
    if (seq === pathContextReqSeq) pathContextLoading.value = false
  }
}

async function runDirectPath() {
  if (!fromSelection.value || !toSelection.value) return
  if (fromSelection.value.id === toSelection.value.id) return
  const seq = ++pathReqSeq
  pathLoading.value = true
  pathError.value = null
  focusedHopIndex.value = null
  selectedNodeId.value = null
  try {
    const res = await findDirectCollaborationPath({
      from_scholar_id: fromSelection.value.id,
      to_scholar_id: toSelection.value.id,
      year_from: scope.yearFrom,
      year_to: scope.yearTo,
      topic_id: scope.topicId,
      org_id: scope.orgId,
      max_hops: maxHops.value,
    })
    if (seq !== pathReqSeq) return
    directPath.value = res
    if (res.found && res.path_nodes.length >= 2) {
      const first = res.path_nodes[0]
      const last = res.path_nodes[res.path_nodes.length - 1]
      fromSelection.value = { id: first.scholar_id, name: first.name }
      toSelection.value = { id: last.scholar_id, name: last.name }
      rebuildPathGraph(false)
      if (showPathContext.value) {
        void loadPathContextHalo()
      }
    } else {
      pathGraphInstance.value = null
    }
    syncUrl()
  } catch (err) {
    if (seq !== pathReqSeq) return
    pathError.value = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
    directPath.value = null
    pathGraphInstance.value = null
  } finally {
    if (seq === pathReqSeq) pathLoading.value = false
  }
}

// ==================== Evidence Drawer (Unified API + Inline + 410 Recovery) ====================
function extractVenue(item: PublicAchievement): string {
  const details = item.type_details
  if (details && typeof details === 'object' && 'venue' in details) {
    const venue = (details as { venue?: unknown }).venue
    if (typeof venue === 'string' && venue.trim()) return venue.trim()
  }
  return ''
}

function mapPublicAchievementToEvidence(item: PublicAchievement): EvidenceDisplayItem {
  const authors = item.authors_display ?? []
  const authorsSummary =
    authors.length > 5
      ? `${authors.slice(0, 5).join('、')} 等 ${authors.length} 位作者`
      : authors.join('、')
  return {
    id: item.id,
    title: item.title,
    year: item.statistical_year,
    typeLabel: achievementTypeLabels[item.type] ?? item.type,
    venue: extractVenue(item),
    authorsSummary,
    orgSummary: formatGroupedOrganizations(
      item.organization_relations as Record<string, unknown>[],
      3,
      true,
    ),
  }
}

function resetEvidenceState() {
  evidence.items = []
  evidence.total = null
  evidence.nextCursor = null
  evidence.visibilityAdjusted = false
  evidence.lastPageRemoved = 0
  evidence.removedTotal = 0
  evidence.error = null
  evidence.staleNotice = ''
  evidence.loading = false
  evidence.loadingMore = false
  evidence.retried410 = false
}

async function fetchEvidencePage(cursor: string | null) {
  if (!evidence.dataVersion) return
  const seq = ++evidenceReqSeq
  const isFirstPage = cursor === null
  if (isFirstPage) {
    evidence.loading = true
  } else {
    evidence.loadingMore = true
  }
  evidence.error = null
  evidence.staleNotice = ''

  try {
    const page = await getEdgeEvidence(
      evidence.sourceId,
      evidence.targetId,
      evidence.dataVersion,
      20,
      cursor,
    )
    if (seq !== evidenceReqSeq) return
    const mapped = page.items.map(mapPublicAchievementToEvidence)
    evidence.items = isFirstPage ? mapped : [...evidence.items, ...mapped]
    evidence.total = page.total
    evidence.nextCursor = page.next_cursor
    evidence.lastPageRemoved = page.removed_in_page
    evidence.removedTotal = isFirstPage
      ? page.removed_in_page
      : evidence.removedTotal + page.removed_in_page
    evidence.visibilityAdjusted =
      evidence.visibilityAdjusted || page.visibility_adjusted || page.removed_in_page > 0
  } catch (err) {
    if (seq !== evidenceReqSeq) return
    const apiErr = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))

    // 410 CURSOR_EXPIRED: silently refresh origin graph ONCE for a fresh data_version and retry page 1
    if (isCursorError(apiErr) && !evidence.retried410) {
      evidence.retried410 = true
      const edgeKey = canonicalEdgeKey(evidence.sourceId, evidence.targetId)
      if (evidence.lensOrigin === 'ego') {
        const egoRefreshId =
          centerSelection.value?.id ?? egoResponse.value?.center_scholar.scholar_id
        if (egoRefreshId) {
          const refreshed = await loadScholarNetwork(egoRefreshId, { force: true })
          if (seq !== evidenceReqSeq) return
          if (refreshed) {
            const edgeStillExists = refreshed.edges.some(
              (e) => canonicalEdgeKey(e.source_id, e.target_id) === edgeKey,
            )
            if (edgeStillExists) {
              evidence.dataVersion = String(refreshed.data_version)
              evidence.items = []
              evidence.removedTotal = 0
              evidence.visibilityAdjusted = false
              await fetchEvidencePage(null)
              return
            }
            evidence.items = []
            evidence.nextCursor = null
            evidence.staleNotice = '该合作关系已在最新快照中更新，当前切片下已无对应合作边。'
            return
          }
          evidence.error = egoError.value ?? apiErr
          return
        }
      } else if (evidence.lensOrigin === 'landscape') {
        const refreshed = await loadOverviewGraph({ force: true })
        if (seq !== evidenceReqSeq) return
        if (refreshed) {
          const edgeStillExists = refreshed.edges.some(
            (e) => canonicalEdgeKey(e.source_id, e.target_id) === edgeKey,
          )
          if (edgeStillExists) {
            evidence.dataVersion = String(refreshed.data_version)
            evidence.items = []
            evidence.removedTotal = 0
            evidence.visibilityAdjusted = false
            await fetchEvidencePage(null)
            return
          }
          evidence.items = []
          evidence.nextCursor = null
          evidence.staleNotice = '该合作关系已在最新快照中更新，当前切片下已无对应合作边。'
          return
        }
        evidence.error = overviewError.value ?? apiErr
        return
      }
    }

    evidence.error = apiErr
  } finally {
    if (seq === evidenceReqSeq) {
      evidence.loading = false
      evidence.loadingMore = false
    }
  }
}

function onEvidenceDrawerOpenChange(open: boolean) {
  if (!open) {
    evidenceReqSeq += 1
    evidence.open = false
    evidence.loading = false
    evidence.loadingMore = false
  } else {
    evidence.open = true
  }
}

async function openEdgeEvidenceDrawer(payload: EdgeClickPayload) {
  evidenceReqSeq += 1
  resetEvidenceState()
  evidence.open = true
  evidence.lensOrigin = lens.value
  evidence.sourceId = payload.sourceId
  evidence.sourceName = payload.sourceName
  evidence.targetId = payload.targetId
  evidence.targetName = payload.targetName
  evidence.expectedWeight = payload.weight

  // Path main edge (including ScholarInspectorCard in Path mode): render inline hop evidence immediately (0 extra request)
  if (lens.value === 'path' && directPath.value?.path_edges.length) {
    const payloadKey = canonicalEdgeKey(payload.sourceId, payload.targetId)
    const hopEdge =
      (payload.hopIndex !== undefined ? directPath.value.path_edges[payload.hopIndex] : undefined) ??
      directPath.value.path_edges.find(
        (edge) => canonicalEdgeKey(edge.source_id, edge.target_id) === payloadKey,
      )
    if (hopEdge) {
      evidence.mode = 'inline'
      evidence.total = hopEdge.weight
      evidence.items = hopEdge.evidence.map((ev) => ({
        id: ev.achievement_id,
        title: ev.title,
        year: ev.statistical_year ?? null,
        typeLabel: '合著论文',
        venue: '',
        authorsSummary: '',
        orgSummary: '',
      }))
      return
    }
  }

  // Ego or Landscape edge: unified DI21 authoritative paginated evidence endpoint
  const version =
    lens.value === 'ego'
      ? egoResponse.value?.data_version
      : lens.value === 'landscape'
        ? overviewResponse.value?.data_version
        : null

  if (version !== null && version !== undefined) {
    evidence.mode = 'api'
    evidence.dataVersion = String(version)
    await fetchEvidencePage(null)
    return
  }

  // Fallback for Path context halo edges (no shared EvidenceOnly snapshot version)
  evidence.mode = 'inline'
  const seq = ++evidenceReqSeq
  evidence.loading = true
  try {
    const res = await findDirectCollaborationPath({
      from_scholar_id: payload.sourceId,
      to_scholar_id: payload.targetId,
      year_from: scope.yearFrom,
      year_to: scope.yearTo,
      topic_id: scope.topicId,
      org_id: scope.orgId,
      max_hops: 1,
    })
    if (seq !== evidenceReqSeq) return
    const edge = res.path_edges[0]
    evidence.total = edge?.weight ?? payload.weight
    evidence.items = (edge?.evidence ?? []).map((ev) => ({
      id: ev.achievement_id,
      title: ev.title,
      year: ev.statistical_year ?? null,
      typeLabel: '合著论文',
      venue: '',
      authorsSummary: '',
      orgSummary: '',
    }))
  } catch (err) {
    if (seq !== evidenceReqSeq) return
    evidence.error = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
  } finally {
    if (seq === evidenceReqSeq) evidence.loading = false
  }
}

function retryEvidenceQuery() {
  evidence.retried410 = false
  if (evidence.mode === 'api' && evidence.dataVersion) {
    const cursor = evidence.items.length > 0 ? evidence.nextCursor : null
    void fetchEvidencePage(cursor)
  } else {
    void openEdgeEvidenceDrawer({
      sourceId: evidence.sourceId,
      sourceName: evidence.sourceName,
      targetId: evidence.targetId,
      targetName: evidence.targetName,
      weight: evidence.expectedWeight,
    })
  }
}

// ==================== Lens & Scope Event Handlers ====================
function onSwitchLens(nextLens: CoauthorLens) {
  if (lens.value === nextLens) return
  lens.value = nextLens
  selectedNodeId.value = null
  sidebarHoveredNodeId.value = null
  canvasHoveredNodeId.value = null
  focusedCommunityId.value = null
  focusedHopIndex.value = null

  if (nextLens === 'landscape') {
    syncUrl()
    if (!overviewResponse.value || lastOverviewQueryKey !== scopeKey.value) {
      void loadOverviewGraph()
    }
    return
  }

  if (nextLens === 'ego') {
    syncUrl()
    if (centerSelection.value) {
      void ensureFeaturedScholars()
      const expectedKey = `${centerSelection.value.id}|${egoLimit.value}|${scopeKey.value}`
      if (!egoResponse.value || lastEgoQueryKey !== expectedKey) {
        void loadScholarNetwork(centerSelection.value.id)
      }
    } else {
      void bootstrapDefaultScholar()
    }
    return
  }

  // nextLens === 'path'
  void ensureFeaturedScholars()
  if (!fromSelection.value && centerSelection.value) {
    fromSelection.value = { ...centerSelection.value }
  }
  syncUrl()
}

function onUpdateYears(payload: { yearFrom: number | null; yearTo: number | null }) {
  scope.yearFrom = payload.yearFrom
  scope.yearTo = payload.yearTo
}

function onUpdateTopic(payload: { id: string | null; label: string }) {
  scope.topicId = payload.id
  scope.topicLabel = payload.label
}

function onUpdateOrg(payload: { id: string | null; label: string }) {
  scope.orgId = payload.id
  scope.orgLabel = payload.label
}

function onResetScope() {
  scope.yearFrom = null
  scope.yearTo = null
  scope.topicId = null
  scope.topicLabel = ''
  scope.orgId = null
  scope.orgLabel = ''
}

function focusScholarInEgo(scholar: ScholarSelection) {
  centerSelection.value = { ...scholar }
  if (lens.value !== 'ego') {
    lens.value = 'ego'
  }
  selectedNodeId.value = null
  focusedCommunityId.value = null
  void ensureFeaturedScholars()
  void loadScholarNetwork(scholar.id)
}

function onUpdateEgoLimit(limit: 30 | 60) {
  if (egoLimit.value === limit) return
  egoLimit.value = limit
  const egoTargetId = centerSelection.value?.id ?? egoResponse.value?.center_scholar.scholar_id
  if (egoTargetId) {
    void loadScholarNetwork(egoTargetId)
  }
}

function onUpdateEgoColorMode(mode: EgoColorMode) {
  if (egoColorMode.value === mode) return
  egoColorMode.value = mode
  if (egoGraphInstance.value) {
    applyEgoColorMode(egoGraphInstance.value, mode)
    graphAttrRevision.value += 1
  }
}

function onUpdateEgoLayoutMode(mode: EgoLayoutMode) {
  if (egoLayoutMode.value === mode) return
  egoLayoutMode.value = mode
  rebuildEgoGraphFromResponse()
}

function invalidatePathResult() {
  pathReqSeq += 1
  pathContextReqSeq += 1
  pathLoading.value = false
  pathContextLoading.value = false
  directPath.value = null
  pathGraphInstance.value = null
  pathError.value = null
  focusedHopIndex.value = null
}

function onSwapPathEndpoints() {
  const prevFrom = fromSelection.value
  fromSelection.value = toSelection.value
  toSelection.value = prevFrom
  invalidatePathResult()
  syncUrl()
}

function onUpdateMaxHops(hops: 3 | 4 | 6) {
  if (maxHops.value === hops) return
  const hadPath = directPath.value !== null
  maxHops.value = hops
  syncUrl()
  if (fromSelection.value && toSelection.value && hadPath) {
    void runDirectPath()
  }
}

function onRunSuggestedPath(pair: { from: ScholarSelection; to: ScholarSelection }) {
  fromSelection.value = { ...pair.from }
  toSelection.value = { ...pair.to }
  void runDirectPath()
}

function onToggleHop(hopIndex: number) {
  if (focusedHopIndex.value === hopIndex) {
    focusedHopIndex.value = null
    return
  }
  selectedNodeId.value = null
  focusedHopIndex.value = hopIndex
  const edge = directPath.value?.path_edges[hopIndex]
  if (edge) {
    canvasRef.value?.focusNodes([edge.source_id, edge.target_id])
  }
}

function onRelaxFiltersAndRetryPath() {
  if (hasActiveScope.value) {
    onResetScope()
    return
  }
  void runDirectPath()
}

function onExpandHopsAndRetryPath() {
  maxHops.value = 6
  syncUrl()
  void runDirectPath()
}

function onTogglePathContext() {
  showPathContext.value = !showPathContext.value
  if (!directPath.value?.found) return
  if (showPathContext.value) {
    void loadPathContextHalo()
  } else {
    rebuildPathGraph(false)
  }
}

function onToggleCommunity(communityId: number) {
  if (focusedCommunityId.value === communityId) {
    focusedCommunityId.value = null
    canvasRef.value?.resetView()
    return
  }
  selectedNodeId.value = null
  focusedCommunityId.value = communityId
  const comm = overviewCommunities.value.find((c) => c.id === communityId)
  if (comm) {
    canvasRef.value?.focusNodes(comm.nodeIds)
  }
}

function onClearCommunityFocus() {
  focusedCommunityId.value = null
  canvasRef.value?.resetView()
}

function onCanvasNodeClick(nodeId: string) {
  selectedNodeId.value = nodeId
}

function onCanvasNodeDblclick(nodeId: string) {
  const graph = activeGraph.value
  const label = graph && graph.hasNode(nodeId) ? graph.getNodeAttribute(nodeId, 'label') : '学者'
  focusScholarInEgo({ id: nodeId, name: label })
}

function onCanvasStageClick() {
  selectedNodeId.value = null
  focusedHopIndex.value = null
}

function onSidebarSelectNode(nodeId: string) {
  selectedNodeId.value = nodeId
  canvasRef.value?.focusNodes([nodeId])
}

function onInspectorFindPathFromCenter(target: ScholarSelection) {
  if (!centerSelection.value) return
  fromSelection.value = { ...centerSelection.value }
  toSelection.value = { ...target }
  lens.value = 'path'
  selectedNodeId.value = null
  focusedCommunityId.value = null
  void ensureFeaturedScholars()
  void runDirectPath()
}

function onInspectorSetPathOrigin(origin: ScholarSelection) {
  fromSelection.value = { ...origin }
  lens.value = 'path'
  selectedNodeId.value = null
  focusedCommunityId.value = null
  void ensureFeaturedScholars()
  syncUrl()
}

// ==================== Reactive Watchers & Keyboard Shortcuts ====================
watch(
  [() => fromSelection.value?.id, () => toSelection.value?.id, maxHops],
  () => {
    if (isBootstrapping) return
    invalidatePathResult()
  },
  { flush: 'sync' },
)

watch(scopeKey, () => {
  if (isBootstrapping) return
  syncUrl()
  const hadPath = directPath.value !== null
  invalidatePathResult()
  if (lens.value === 'ego') {
    const egoTargetId = centerSelection.value?.id ?? egoResponse.value?.center_scholar.scholar_id
    if (egoTargetId) {
      void loadScholarNetwork(egoTargetId)
    }
  } else if (lens.value === 'landscape') {
    void loadOverviewGraph()
  } else if (lens.value === 'path' && fromSelection.value && toSelection.value && hadPath) {
    void runDirectPath()
  }
})

watch(backboneMode, (nextMode) => {
  if (
    lens.value === 'landscape' &&
    nextMode === 'strict' &&
    selectedNodeId.value &&
    !overviewStrictVisibleIds.value.has(selectedNodeId.value)
  ) {
    selectedNodeId.value = null
  }
  if (!isBootstrapping) syncUrl()
})

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  if (evidence.open) return
  if (selectedNodeId.value !== null || focusedCommunityId.value !== null || focusedHopIndex.value !== null) {
    selectedNodeId.value = null
    focusedCommunityId.value = null
    focusedHopIndex.value = null
  }
}

// ==================== Bootstrap & Deep-Link Hydration ====================
async function ensureFeaturedScholars(): Promise<ScholarSelection[]> {
  if (featuredScholars.value.length) return featuredScholars.value
  try {
    const candidates = await loadFeaturedScholars(6)
    if (isUnmounted) return []
    featuredScholars.value = candidates
    return candidates
  } catch {
    return []
  }
}

async function bootstrapDefaultScholar(loadGraph = true) {
  try {
    const candidates = await ensureFeaturedScholars()
    if (isUnmounted) return

    if (!loadGraph || lens.value !== 'ego' || centerSelection.value || !candidates.length) return

    const bootSeq = ++egoReqSeq
    inFlightEgoKey = ''
    inFlightEgoPromise = null
    egoLoading.value = true
    try {
      for (const candidate of candidates.slice(0, 4)) {
        if (isUnmounted || lens.value !== 'ego' || bootSeq !== egoReqSeq) return
        const reqLimit = egoLimit.value
        const reqScopeKey = scopeKey.value
        const reqKey = `${candidate.id}|${reqLimit}|${reqScopeKey}`
        try {
          const g = await getScholarCollaboration(candidate.id, {
            year_from: scope.yearFrom ?? undefined,
            year_to: scope.yearTo ?? undefined,
            topic_id: scope.topicId ?? undefined,
            org_id: scope.orgId ?? undefined,
            limit: reqLimit,
          })
          if (isUnmounted || lens.value !== 'ego' || bootSeq !== egoReqSeq) return
          if (egoLimit.value !== reqLimit || scopeKey.value !== reqScopeKey) {
            await loadScholarNetwork(candidate.id)
            return
          }
          if (g.collaborators.length >= 2) {
            lastEgoQueryKey = reqKey
            egoResponse.value = g
            rebuildEgoGraphFromResponse()
            const resolvedCenter: ScholarSelection = {
              id: g.center_scholar.scholar_id,
              name: g.center_scholar.name,
            }
            centerSelection.value = resolvedCenter
            historyTrail.value = [resolvedCenter]
            if (!fromSelection.value) fromSelection.value = { ...resolvedCenter }
            syncUrl()
            return
          }
        } catch {
          if (isUnmounted || lens.value !== 'ego' || bootSeq !== egoReqSeq) return
          // Try next candidate
        }
      }
      if (isUnmounted || lens.value !== 'ego' || bootSeq !== egoReqSeq) return
      await loadScholarNetwork(candidates[0].id)
    } finally {
      if (bootSeq === egoReqSeq) egoLoading.value = false
    }
  } catch {
    // Non-blocking bootstrap failure
  }
}

async function hydrateScholarSelection(id: string): Promise<ScholarSelection> {
  try {
    const res = await getScholar(id, 'real')
    if (res.kind === 'detail' && res.scholar) {
      return { id: res.scholar.id, name: res.scholar.name }
    }
  } catch {
    // Fallback to short UUID
  }
  return { id, name: shortUuid(id) }
}

function parseQueryString(val: unknown): string {
  if (typeof val === 'string') return val.trim()
  if (Array.isArray(val) && typeof val[0] === 'string') return val[0].trim()
  return ''
}

function parseQueryYear(val: unknown): number | null {
  const raw = parseQueryString(val)
  if (!raw) return null
  const num = Number(raw)
  const maxYear = new Date().getFullYear() + 1
  if (!Number.isInteger(num) || num < 1000 || num > maxYear) return null
  return num
}

async function hydrateScopeLabelsFromUrl() {
  if (scope.topicId && !scope.topicLabel) {
    try {
      const catalog = await loadTopicCatalog()
      if (isUnmounted) return
      const hit = catalog.find((t) => t.id === scope.topicId)
      if (hit) scope.topicLabel = hit.name
    } catch {
      // Non-blocking
    }
  }
  if (scope.orgId && !scope.orgLabel) {
    await ensurePopularOrgs()
    if (isUnmounted) return
    const hit = popularOrgs.value.find((o) => o.id === scope.orgId)
    if (hit) {
      scope.orgLabel = hit.name
    }
  }
}

onMounted(async () => {
  window.addEventListener('keydown', onGlobalKeydown)

  // Read both canonical and legacy query params
  const qLens = parseQueryString(route.query.lens)
  const qLegacyMode = parseQueryString(route.query.mode)
  if (qLens === 'ego' || qLens === 'path' || qLens === 'landscape') {
    lens.value = qLens
  } else if (qLegacyMode === 'path') {
    lens.value = 'path'
  } else if (qLegacyMode === 'overview') {
    lens.value = 'landscape'
  } else if (qLegacyMode === 'scholar') {
    lens.value = 'ego'
  }

  const qYearFrom = parseQueryYear(route.query.yf)
  const qYearTo = parseQueryYear(route.query.yt)
  if (qYearFrom !== null && qYearTo !== null && qYearFrom > qYearTo) {
    scope.yearFrom = qYearTo
    scope.yearTo = qYearFrom
  } else {
    if (qYearFrom !== null) scope.yearFrom = qYearFrom
    if (qYearTo !== null) scope.yearTo = qYearTo
  }

  const qTopic = parseQueryString(route.query.topic)
  if (qTopic && isValidUuid(qTopic)) scope.topicId = qTopic

  const qOrg = parseQueryString(route.query.org)
  if (qOrg && isValidUuid(qOrg)) scope.orgId = qOrg

  const qHops = Number(parseQueryString(route.query.hops))
  if (qHops === 3 || qHops === 4 || qHops === 6) {
    maxHops.value = qHops
  }

  const qBackbone = parseQueryString(route.query.backbone)
  if (qBackbone === 'core' || qBackbone === 'strict' || qBackbone === 'all') {
    backboneMode.value = qBackbone
  }

  const qScholar =
    parseQueryString(route.query.scholar) || parseQueryString(route.query.scholar_id)
  const qLegacyName = parseQueryString(route.query.scholar_name)
  const qFrom = parseQueryString(route.query.from)
  const qTo = parseQueryString(route.query.to)

  if (qScholar && isValidUuid(qScholar)) {
    centerSelection.value = { id: qScholar, name: qLegacyName || shortUuid(qScholar) }
  }
  if (qFrom && isValidUuid(qFrom)) {
    fromSelection.value = { id: qFrom, name: shortUuid(qFrom) }
  }
  if (qTo && isValidUuid(qTo)) {
    toSelection.value = { id: qTo, name: shortUuid(qTo) }
  }

  // Flush pre-queued watchers (scopeKey, backboneMode) while isBootstrapping is still true
  await nextTick()
  if (isUnmounted) return

  void hydrateScopeLabelsFromUrl()

  if (lens.value === 'landscape') {
    isBootstrapping = false
    void loadOverviewGraph()
  } else if (lens.value === 'path') {
    void ensureFeaturedScholars()
    if (fromSelection.value) {
      const hydratedFrom = await hydrateScholarSelection(fromSelection.value.id)
      if (isUnmounted) return
      fromSelection.value = hydratedFrom
    }
    if (toSelection.value) {
      const hydratedTo = await hydrateScholarSelection(toSelection.value.id)
      if (isUnmounted) return
      toSelection.value = hydratedTo
    }
    isBootstrapping = false
    if (fromSelection.value && toSelection.value && fromSelection.value.id !== toSelection.value.id) {
      void runDirectPath()
    } else if (centerSelection.value) {
      if (!fromSelection.value) fromSelection.value = { ...centerSelection.value }
      void loadScholarNetwork(centerSelection.value.id)
    }
  } else {
    isBootstrapping = false
    if (centerSelection.value) {
      void ensureFeaturedScholars()
      void loadScholarNetwork(centerSelection.value.id)
    } else {
      void bootstrapDefaultScholar(true)
    }
  }
})

onBeforeUnmount(() => {
  isUnmounted = true
  egoReqSeq += 1
  overviewReqSeq += 1
  pathReqSeq += 1
  pathContextReqSeq += 1
  evidenceReqSeq += 1
  window.removeEventListener('keydown', onGlobalKeydown)
})
</script>

<template>
  <section
    class="flex min-h-[calc(100dvh-52px)] flex-col bg-canvas lg:h-[calc(100dvh-52px)] lg:overflow-hidden"
  >
    <!-- Single-Row Unified Scope & Lens Bar (48px) -->
    <CoauthorScopeBar
      class="shrink-0"
      :lens="lens"
      :year-from="scope.yearFrom"
      :year-to="scope.yearTo"
      :topic-id="scope.topicId"
      :topic-label="scope.topicLabel"
      :org-id="scope.orgId"
      :org-label="scope.orgLabel"
      @update:lens="onSwitchLens"
      @update:years="onUpdateYears"
      @update:topic="onUpdateTopic"
      @update:org="onUpdateOrg"
      @reset-scope="onResetScope"
    />

    <!-- Main Split Workbench (Canvas-top on mobile, Sidebar-left / Canvas-right on desktop) -->
    <div class="flex flex-1 flex-col lg:min-h-0 lg:flex-row lg:overflow-hidden">
      <!-- Structured Analysis Sidebar -->
      <CoauthorSidebar
        class="order-2 border-t border-hairline lg:order-1 lg:border-t-0 lg:border-r"
        :lens="lens"
        :has-active-scope="hasActiveScope"
        :selected-node-id="selectedNodeId"
        :highlighted-node-id="sidebarHighlightedNodeId"
        :center-selection="centerSelection"
        :featured-scholars="featuredScholars"
        :ego-graph="egoResponse"
        :ego-stats="egoStats"
        :ego-limit="egoLimit"
        :ego-color-mode="egoColorMode"
        :ego-community-colors="egoCommunityColors"
        :ego-loading="egoLoading"
        :ego-error="egoError"
        :from-selection="fromSelection"
        :to-selection="toSelection"
        :max-hops="maxHops"
        :direct-path="directPath"
        :path-loading="pathLoading"
        :path-error="pathError"
        :focused-hop-index="focusedHopIndex"
        :path-suggestions="pathSuggestions"
        :backbone-mode="backboneMode"
        :popular-orgs="popularOrgs"
        :active-org-id="scope.orgId"
        :overview-graph="overviewResponse"
        :overview-communities="overviewCommunities"
        :strict-visible-ids="overviewStrictVisibleIds"
        :focused-community-id="focusedCommunityId"
        :overview-loading="overviewLoading"
        :overview-error="overviewError"
        @update:center-selection="centerSelection = $event"
        @focus-scholar="focusScholarInEgo"
        @update:ego-limit="onUpdateEgoLimit"
        @update:ego-color-mode="onUpdateEgoColorMode"
        @retry-ego="loadScholarNetwork(undefined, { force: true })"
        @hover-node="sidebarHoveredNodeId = $event"
        @select-node="onSidebarSelectNode"
        @open-edge-evidence="openEdgeEvidenceDrawer"
        @update:from-selection="fromSelection = $event"
        @update:to-selection="toSelection = $event"
        @swap-endpoints="onSwapPathEndpoints"
        @update:max-hops="onUpdateMaxHops"
        @run-path="runDirectPath"
        @run-suggested-path="onRunSuggestedPath"
        @toggle-hop="onToggleHop"
        @relax-filters-and-retry-path="onRelaxFiltersAndRetryPath"
        @expand-hops-and-retry-path="onExpandHopsAndRetryPath"
        @update:backbone-mode="backboneMode = $event"
        @select-org-chip="onUpdateOrg"
        @toggle-community="onToggleCommunity"
        @clear-community-focus="onClearCommunityFocus"
        @retry-overview="loadOverviewGraph({ force: true })"
      />

      <!-- Persistent WebGL Graph Stage -->
      <div
        class="order-1 h-[56dvh] min-h-[380px] w-full shrink-0 p-2.5 lg:order-2 lg:h-full lg:min-h-0 lg:flex-1 lg:p-3"
      >
        <div class="h-full w-full overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface">
          <SigmaGraphCanvas
            ref="canvasRef"
            :graph="activeGraph"
            :loading="activeLoading"
            :empty="activeEmpty"
            :empty-text="emptyCanvasText"
            :selected-node-id="selectedNodeId"
            :highlighted-node-id="sidebarHoveredNodeId"
            :focused-community-id="lens === 'landscape' ? focusedCommunityId : null"
            :backbone-mode="activeBackboneMode"
            :focused-hop-index="lens === 'path' ? focusedHopIndex : null"
            :render-edge-labels="lens === 'path'"
            @node-click="onCanvasNodeClick"
            @node-dblclick="onCanvasNodeDblclick"
            @node-hover="canvasHoveredNodeId = $event"
            @edge-click="openEdgeEvidenceDrawer"
            @stage-click="onCanvasStageClick"
          >
            <!-- Top-Left HUD: Honest Scale Badge + Browsing History Breadcrumb -->
            <template #hud-top-left>
              <div class="flex flex-col items-start gap-1.5">
                <div
                  v-if="scaleBadgeText"
                  class="rounded-[var(--radius-sm)] border border-hairline bg-surface/94 px-3 py-1.5 text-[12px] font-medium text-ink shadow-xs backdrop-blur tabular-nums"
                >
                  {{ scaleBadgeText }}
                </div>

                <nav
                  v-if="lens === 'ego' && historyTrail.length > 1"
                  aria-label="学者漫游历史"
                  class="flex max-w-full flex-wrap items-center gap-1 rounded-[var(--radius-sm)] border border-hairline bg-surface/90 px-2.5 py-1 text-[11.5px] text-ink-muted backdrop-blur"
                >
                  <span>足迹：</span>
                  <template v-for="(item, idx) in historyTrail" :key="`${item.id}-${idx}`">
                    <button
                      type="button"
                      :class="[
                        'cursor-pointer border-0 bg-transparent p-0 text-[11.5px]',
                        idx === historyTrail.length - 1
                          ? 'font-semibold text-ink'
                          : 'text-brand hover:underline',
                      ]"
                      @click="focusScholarInEgo(item)"
                    >
                      {{ item.name }}
                    </button>
                    <span v-if="idx < historyTrail.length - 1" aria-hidden="true">›</span>
                  </template>
                </nav>
              </div>
            </template>

            <!-- Top-Right HUD: Floating Scholar Inspector Card -->
            <template #hud-top-right>
              <ScholarInspectorCard
                v-if="selectedNodeAttrs"
                :node="selectedNodeAttrs"
                :lens="lens"
                :center-scholar="centerSelection"
                :center-affiliation="egoResponse?.center_scholar.affiliation ?? null"
                :connected-to-center-weight="selectedConnectedToCenterWeight"
                @close="selectedNodeId = null"
                @set-center="focusScholarInEgo"
                @find-path-from-center="onInspectorFindPathFromCenter"
                @set-path-origin="onInspectorSetPathOrigin"
                @open-evidence="openEdgeEvidenceDrawer"
              />
            </template>

            <!-- Bottom-Left HUD: Dynamic Legend + Contextual Layout / Context Toggle -->
            <template #hud-bottom-left>
              <div
                v-if="!activeEmpty"
                class="flex flex-wrap items-center gap-2.5 rounded-[var(--radius-sm)] border border-hairline bg-surface/94 px-3 py-1.5 text-[11.5px] text-ink-secondary shadow-xs backdrop-blur"
              >
                <!-- Ego Legend + Layout Switch -->
                <template v-if="lens === 'ego'">
                  <div class="flex flex-wrap items-center gap-2.5">
                    <span class="inline-flex items-center gap-1">
                      <span
                        class="h-2.5 w-2.5 rounded-full"
                        :style="{ backgroundColor: CENTER_NODE_COLOR }"
                      />
                      中心学者
                    </span>
                    <template v-if="egoColorMode === 'org'">
                      <span class="inline-flex items-center gap-1">
                        <span
                          class="h-2 w-2 rounded-full"
                          :style="{ backgroundColor: SAME_ORG_COLOR }"
                        />
                        同机构
                      </span>
                      <span class="inline-flex items-center gap-1">
                        <span
                          class="h-2 w-2 rounded-full"
                          :style="{ backgroundColor: CROSS_ORG_COLOR }"
                        />
                        跨机构
                      </span>
                    </template>
                    <template v-else>
                      <span
                        v-for="comm in egoCommunities.slice(0, 4)"
                        :key="comm.id"
                        class="inline-flex items-center gap-1"
                      >
                        <span
                          class="h-2 w-2 rounded-full"
                          :style="{ backgroundColor: comm.color }"
                        />
                        <span class="max-w-[78px] truncate">{{ comm.leaders[0]?.name ?? `子群${comm.id}` }}</span>
                      </span>
                    </template>
                  </div>

                  <span class="h-3.5 w-px bg-hairline" aria-hidden="true" />

                  <div class="inline-flex rounded-[var(--radius-xs)] border border-hairline bg-subtle p-0.5">
                    <button
                      type="button"
                      :class="[
                        'cursor-pointer rounded-[3px] px-2 py-0.5 text-[11px] font-medium transition-colors',
                        egoLayoutMode === 'cluster'
                          ? 'bg-surface text-brand shadow-xs'
                          : 'text-ink-secondary hover:text-ink',
                      ]"
                      @click="onUpdateEgoLayoutMode('cluster')"
                    >
                      星团布局
                    </button>
                    <button
                      type="button"
                      :class="[
                        'cursor-pointer rounded-[3px] px-2 py-0.5 text-[11px] font-medium transition-colors',
                        egoLayoutMode === 'orbit'
                          ? 'bg-surface text-brand shadow-xs'
                          : 'text-ink-secondary hover:text-ink',
                      ]"
                      @click="onUpdateEgoLayoutMode('orbit')"
                    >
                      同心轨道
                    </button>
                  </div>
                </template>

                <!-- Path Legend + Context Halo Toggle -->
                <template v-else-if="lens === 'path'">
                  <div class="flex items-center gap-2.5">
                    <span class="inline-flex items-center gap-1">
                      <span
                        class="h-2.5 w-2.5 rounded-full"
                        :style="{ backgroundColor: CENTER_NODE_COLOR }"
                      />
                      路径脊柱
                    </span>
                    <span v-if="showPathContext" class="inline-flex items-center gap-1">
                      <span
                        class="h-2 w-2 rounded-full"
                        :style="{ backgroundColor: MINOR_CLUSTER_COLOR }"
                      />
                      沿途关联学者
                    </span>
                  </div>

                  <span class="h-3.5 w-px bg-hairline" aria-hidden="true" />

                  <button
                    type="button"
                    :disabled="pathContextLoading"
                    :class="[
                      'inline-flex cursor-pointer items-center gap-1.5 rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11px] font-medium transition-colors disabled:opacity-60',
                      showPathContext
                        ? 'border-brand/40 bg-brand-soft text-brand-ink'
                        : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
                    ]"
                    @click="onTogglePathContext"
                  >
                    <Loader2 v-if="pathContextLoading" class="h-3 w-3 animate-spin" />
                    <Layers v-else class="h-3 w-3" />
                    <span>显示沿途关联圈</span>
                  </button>
                </template>

                <!-- Landscape Legend -->
                <template v-else>
                  <div class="flex flex-wrap items-center gap-2">
                    <span
                      v-for="comm in overviewCommunities.slice(0, 4)"
                      :key="comm.id"
                      class="inline-flex items-center gap-1"
                    >
                      <span
                        class="h-2 w-2 rounded-full"
                        :style="{ backgroundColor: comm.color }"
                      />
                      <span class="max-w-[76px] truncate">{{ comm.leaders[0]?.name ?? `团队${comm.id}` }}</span>
                    </span>
                    <span class="text-ink-muted">· 节点大小 = 连接度 · 边粗细 = 合著篇数</span>
                  </div>
                </template>
              </div>
            </template>

            <!-- Custom Overlay for Path Disconnected / Unqueried States -->
            <template v-if="lens === 'path' && activeEmpty && !pathLoading" #overlay>
              <div class="pointer-events-auto flex h-full w-full items-center justify-center p-6">
                <div
                  v-if="directPath && !directPath.found && fromSelection && toSelection"
                  class="max-w-md rounded-[var(--radius-md)] border border-hairline bg-surface/96 p-5 text-center shadow-[var(--shadow-float)] backdrop-blur"
                >
                  <div class="flex items-center justify-center gap-2 text-[13.5px] font-semibold text-ink">
                    <span class="rounded bg-subtle px-2.5 py-1">{{ fromSelection.name }}</span>
                    <span class="text-ink-muted">✕</span>
                    <span class="rounded bg-subtle px-2.5 py-1">{{ toSelection.name }}</span>
                  </div>
                  <p class="mt-3 mb-0 text-[12.5px] leading-relaxed text-ink-secondary">
                    当前切片内在 {{ maxHops }} 跳范围内未发现两位学者的合著连通路径。
                  </p>
                  <div class="mt-4 flex flex-wrap items-center justify-center gap-2">
                    <button
                      v-if="hasActiveScope"
                      type="button"
                      class="btn-primary btn-sm"
                      @click="onRelaxFiltersAndRetryPath"
                    >
                      放宽筛选重试
                    </button>
                    <button
                      v-if="maxHops < 6"
                      type="button"
                      class="btn-secondary btn-sm"
                      @click="onExpandHopsAndRetryPath"
                    >
                      扩展至 6 跳
                    </button>
                  </div>
                </div>

                <div
                  v-else
                  class="max-w-sm rounded-[var(--radius-md)] border border-hairline bg-surface/94 p-5 text-center shadow-xs backdrop-blur"
                >
                  <div class="mx-auto flex h-9 w-9 items-center justify-center rounded-full bg-brand-soft text-brand">
                    <GitBranch class="h-4 w-4" aria-hidden="true" />
                  </div>
                  <h2 class="mt-2.5 mb-0 text-[14px] font-semibold text-ink">学者最短合作路径</h2>
                  <p class="mt-1 mb-0 text-[12.5px] leading-relaxed text-ink-secondary">
                    在左侧选择起点与终点学者，或点击快捷推荐，即可呈现逐跳脊柱图与共同署名论文核验。
                  </p>
                </div>
              </div>
            </template>
          </SigmaGraphCanvas>
        </div>
      </div>
    </div>

    <!-- Unified Slide-Over Paper Evidence Drawer -->
    <SlideDrawer
      :open="evidence.open"
      :title="
        evidence.sourceName && evidence.targetName
          ? `${evidence.sourceName} ↔ ${evidence.targetName}`
          : '共同署名成果证据'
      "
      :subtitle="
        evidence.total !== null
          ? `权威核对共同署名成果 · 查询时刻共 ${formatNumber(evidence.total)} 篇`
          : `合作强度 ${evidence.expectedWeight} 篇`
      "
      width="lg"
      @close="onEvidenceDrawerOpenChange(false)"
      @update:open="onEvidenceDrawerOpenChange($event)"
    >
      <!-- Honest Visibility Adjusted Notice -->
      <div
        v-if="evidence.visibilityAdjusted && evidence.removedTotal > 0"
        class="mb-3 flex items-start gap-2 rounded-[var(--radius-sm)] border border-sem-warn/30 bg-sem-warn-bg px-3 py-2.5 text-[12px] text-sem-warn"
        role="status"
      >
        <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
        <span>
          本页有 {{ evidence.lastPageRemoved > 0 ? evidence.lastPageRemoved : evidence.removedTotal }} 项已下架，总数按查询时刻计算。
        </span>
      </div>

      <!-- Stale Snapshot Updated Notice (after 410 refresh when edge no longer exists) -->
      <div
        v-if="evidence.staleNotice"
        class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-4 text-[13px] text-ink-secondary"
        role="status"
      >
        {{ evidence.staleNotice }}
      </div>

      <!-- Error / 503 View Rebuilding Notice -->
      <div
        v-else-if="evidence.error"
        class="rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-4 text-[13px] text-sem-danger"
        role="alert"
      >
        <p class="m-0">
          {{
            isViewRebuildingError(evidence.error)
              ? '合著证据视图正在重建，当前无法完成权威核对，请稍后重试。'
              : evidence.error.message
          }}
        </p>
        <button
          type="button"
          class="btn-secondary btn-sm mt-3"
          @click="retryEvidenceQuery"
        >
          <RefreshCw class="h-3.5 w-3.5" />
          <span>重试当前查询</span>
        </button>
      </div>

      <!-- Initial Loading -->
      <div
        v-else-if="evidence.loading"
        class="flex items-center justify-center gap-2 py-12 text-[13px] text-ink-secondary"
        role="status"
      >
        <Loader2 class="h-4 w-4 animate-spin text-brand" />
        <span>正在核对共同署名论文证据…</span>
      </div>

      <!-- Evidence Items List -->
      <template v-else>
        <div v-if="evidence.items.length" class="space-y-2.5">
          <article
            v-for="item in evidence.items"
            :key="item.id"
            class="rounded-[var(--radius-sm)] border border-hairline bg-canvas/55 p-3.5 transition-colors hover:border-border-strong hover:bg-surface"
          >
            <div class="flex items-start justify-between gap-2.5">
              <RouterLink
                :to="`/works/${item.id}`"
                class="min-w-0 flex-1 text-[13.5px] font-semibold leading-snug text-ink no-underline hover:text-brand hover:underline"
              >
                {{ item.title }}
              </RouterLink>
              <span
                v-if="item.year !== null"
                class="shrink-0 font-mono text-[11.5px] font-medium text-ink-muted tabular-nums"
              >
                {{ item.year }}
              </span>
            </div>

            <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-[11.5px] text-ink-secondary">
              <span class="tag tag-neutral h-[19px] px-1.5 text-[10.5px]">{{ item.typeLabel }}</span>
              <span v-if="item.venue" class="truncate text-ink-muted">{{ item.venue }}</span>
            </div>

            <p v-if="item.authorsSummary" class="mt-1.5 mb-0 text-[11.5px] text-ink-secondary">
              {{ item.authorsSummary }}
            </p>
            <p v-if="item.orgSummary" class="mt-0.5 mb-0 text-[11px] text-ink-muted">
              {{ item.orgSummary }}
            </p>

            <div class="mt-2 flex items-center justify-end">
              <RouterLink
                :to="`/works/${item.id}`"
                class="inline-flex items-center gap-1 text-[11.5px] font-medium text-brand no-underline hover:underline"
              >
                <FileText class="h-3 w-3" aria-hidden="true" />
                <span>查看成果详情</span>
                <ExternalLink class="h-3 w-3" aria-hidden="true" />
              </RouterLink>
            </div>
          </article>
        </div>

        <p
          v-else-if="!evidence.nextCursor"
          class="py-10 text-center text-[13px] text-ink-muted"
        >
          当前公开切片下暂无可展示的共同署名论文证据。
        </p>

        <!-- Paginate Next Page (kept visible whenever next_cursor !== null, even if current page had 0 visible items) -->
        <div v-if="evidence.nextCursor" class="mt-4 text-center">
          <button
            type="button"
            class="btn-secondary w-full justify-center"
            :disabled="evidence.loadingMore"
            @click="fetchEvidencePage(evidence.nextCursor)"
          >
            <Loader2 v-if="evidence.loadingMore" class="h-3.5 w-3.5 animate-spin" />
            <span>{{ evidence.loadingMore ? '正在加载更多证据…' : '加载更多证据' }}</span>
          </button>
        </div>

        <p
          v-else-if="evidence.mode === 'inline' && evidence.total && evidence.total > evidence.items.length"
          class="mt-3 text-center text-[11.5px] text-ink-muted tabular-nums"
        >
          当前路径抽样展示前 {{ evidence.items.length }} 篇代表作（共 {{ formatNumber(evidence.total) }} 篇）
        </p>
      </template>
    </SlideDrawer>
  </section>
</template>
