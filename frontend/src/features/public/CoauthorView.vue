<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  ExternalLink,
  FileText,
  GitBranch,
  Layers,
  Loader2,
  RefreshCw,
  Sparkles,
  X,
} from '@lucide/vue'
import SlideDrawer from '../../shared/ui/SlideDrawer.vue'
import CoauthorScopeBar, { type CoauthorLens } from './coauthor/CoauthorScopeBar.vue'
import CoauthorSidebar, {
  type PathSuggestionItem,
  type TeamDirectorySort,
} from './coauthor/CoauthorSidebar.vue'
import CoauthorTuningPopover, { type TuningPanelMode } from './coauthor/CoauthorTuningPopover.vue'
import ScholarInspectorCard from './coauthor/ScholarInspectorCard.vue'
import TeamInspectorCard, { type PartnerTeamItem } from './coauthor/TeamInspectorCard.vue'
import SigmaGraphCanvas, { type EdgeClickPayload } from './coauthor/SigmaGraphCanvas.vue'
import {
  CENTER_NODE_COLOR,
  CROSS_ORG_COLOR,
  MINOR_CLUSTER_COLOR,
  SAME_ORG_COLOR,
  applyEgoColorMode,
  buildPathGraph,
  buildTeamSuperGraph,
  canonicalEdgeKey,
  type ChordMode,
  type CoauthorGraph,
  type CoauthorNodeAttrs,
  type CommunitySummary,
  type EgoColorMode,
  type EgoGraphStats,
  type EgoLayoutMode,
  type LabelDensityMode,
  type PipelineEdgeInput,
  type PipelineScholarInput,
  type TeamColorMode,
  type TeamDetailGraphResult,
  type TeamLegendItem,
  type TeamSuperGraphResult,
} from './coauthor/graph-core'
import {
  buildEgoGraphAsync,
  buildTeamDetailGraphAsync,
  buildTeamSuperGraphAsync,
  disposeGraphWorker,
} from './coauthor/graph-worker-client'
import {
  PublicApiError,
  clearCollaborationTeamsCache,
  fetchCollaborationTeamDetail,
  fetchCollaborationTeamEdgeEvidence,
  fetchCollaborationTeams,
  findDirectCollaborationPath,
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
  CollaborationTeamBridgeRef,
  CollaborationTeamDetail,
  CollaborationTeamGranularity,
  CollaborationTeamSummary,
  CollaborationTeams,
  DirectCollaborationPath,
  PublicAchievement,
  ScholarCollaborationGraph,
  ScholarSelection,
} from './public-types'

const VISUAL_PREFS_STORAGE_KEY = 'share:coauthor:visual-prefs:v1'

const route = useRoute()
const router = useRouter()

// ==================== Persisted Visual Preferences ====================
function readStoredVisualPrefs(): { nodeScale: number; labelDensityMode: LabelDensityMode } {
  const fallback: { nodeScale: number; labelDensityMode: LabelDensityMode } = {
    nodeScale: 1,
    labelDensityMode: 'balanced',
  }
  if (typeof window === 'undefined') return fallback
  try {
    const raw = window.localStorage.getItem(VISUAL_PREFS_STORAGE_KEY)
    if (!raw) return fallback
    const parsed = JSON.parse(raw) as Partial<{
      nodeScale: unknown
      labelDensityMode: unknown
    }>
    const scale =
      typeof parsed.nodeScale === 'number' && Number.isFinite(parsed.nodeScale)
        ? Math.min(1.6, Math.max(0.6, Math.round(parsed.nodeScale * 20) / 20))
        : 1
    const density: LabelDensityMode =
      parsed.labelDensityMode === 'sparse' ||
      parsed.labelDensityMode === 'balanced' ||
      parsed.labelDensityMode === 'dense'
        ? parsed.labelDensityMode
        : 'balanced'
    return { nodeScale: scale, labelDensityMode: density }
  } catch {
    return fallback
  }
}

const initialVisualPrefs = readStoredVisualPrefs()
const nodeScale = ref<number>(initialVisualPrefs.nodeScale)
const labelDensityMode = ref<LabelDensityMode>(initialVisualPrefs.labelDensityMode)

function persistVisualPrefs() {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(
      VISUAL_PREFS_STORAGE_KEY,
      JSON.stringify({
        nodeScale: nodeScale.value,
        labelDensityMode: labelDensityMode.value,
      }),
    )
  } catch {
    // Ignore storage quota/privacy restrictions
  }
}

watch([nodeScale, labelDensityMode], () => {
  persistVisualPrefs()
})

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
const tuningOpen = ref(false)
const selectedNodeId = ref<string | null>(null)
const sidebarHoveredNodeId = ref<string | null>(null)
const canvasHoveredNodeId = ref<string | null>(null)
const focusedHopIndex = ref<number | null>(null)
const activeCategoryKey = ref<string | null>(null)
const graphAttrRevision = ref(0)

// Monotonic request sequence counters & timers
let egoReqSeq = 0
let teamsReqSeq = 0
let teamSearchReqSeq = 0
let teamDetailReqSeq = 0
let superGraphBuildSeq = 0
let pathReqSeq = 0
let pathContextReqSeq = 0
let evidenceReqSeq = 0
let isBootstrapping = true
let isUnmounted = false

let teamSearchDebounceTimer: ReturnType<typeof setTimeout> | null = null
let egoLimitDebounceTimer: ReturnType<typeof setTimeout> | null = null
let teamDetailLimitDebounceTimer: ReturnType<typeof setTimeout> | null = null
let pathContextLimitDebounceTimer: ReturnType<typeof setTimeout> | null = null
let pathHopsDebounceTimer: ReturnType<typeof setTimeout> | null = null
let teamsAbortController: AbortController | null = null
let teamSearchAbortController: AbortController | null = null
let teamDetailAbortController: AbortController | null = null
let egoAbortController: AbortController | null = null
let pathAbortController: AbortController | null = null
let pathContextAbortController: AbortController | null = null
let pendingHopsRequery = false

// Cache keys & in-flight deduplication trackers
let lastEgoQueryKey = ''
let lastTeamsBaseKey = ''
let inFlightEgoKey = ''
let inFlightEgoPromise: Promise<ScholarCollaborationGraph | null> | null = null

// ==================== Ego Lens State ====================
const centerSelection = ref<ScholarSelection | null>(null)
const featuredScholars = ref<ScholarSelection[]>([])
const historyTrail = ref<ScholarSelection[]>([])
const egoLimit = ref<number>(30)
const egoMinEdgeWeight = ref<number>(1)
const egoChordMode = ref<ChordMode>('backbone')
const egoLayoutMode = ref<EgoLayoutMode>('cluster')
const egoColorMode = ref<EgoColorMode>('org')
const egoResponse = ref<ScholarCollaborationGraph | null>(null)
const egoGraphInstance = shallowRef<CoauthorGraph | null>(null)
const egoCommunities = ref<CommunitySummary[]>([])
const egoStats = ref<EgoGraphStats | null>(null)
const egoLoading = ref(false)
const egoError = ref<PublicApiError | null>(null)

// ==================== Landscape Level 0 (Team Super-Graph) State ====================
const popularOrgs = ref<Array<{ id: string; name: string }>>([])
const teamGranularity = ref<CollaborationTeamGranularity>('standard')
const minTeamSize = ref<number>(2)
const maxDisplayTeams = ref<number>(260)
const adaptiveDefaultMinTeamSize = ref<number>(2)
const adaptiveDefaultMaxDisplayTeams = ref<number>(260)
const adaptiveDefaultBackboneOnly = ref<boolean>(true)
const userTunedSupergraph = ref(false)
const teamMinEdgeWeight = ref<number>(1)
const teamBackboneOnly = ref<boolean>(true)
const teamColorMode = ref<TeamColorMode>('auto')
const teamSearchQuery = ref('')
const teamSearchLoading = ref(false)
const teamSortBy = ref<TeamDirectorySort>('size')
const pinnedTeamId = ref<string | null>(null)
const matchedTeamIds = ref<string[] | null>(null)

const teamsResponse = ref<CollaborationTeams | null>(null)
const activeTeamSnapshotVersion = ref<number | null>(null)
const extraSearchedTeams = ref<CollaborationTeamSummary[]>([])
const extraSearchedEdges = ref<CollaborationTeams['edges']>([])
const superGraphResult = shallowRef<TeamSuperGraphResult | null>(null)
const teamsLoading = ref(false)
const teamsError = ref<PublicApiError | null>(null)

// ==================== Landscape Level 1 (Team Internal Drill-Down) State ====================
const activeTeamId = ref<string | null>(null)
const teamDetailLimit = ref<number>(120)
const detailMinEdgeWeight = ref<number>(1)
const detailBackboneOnly = ref<boolean>(false)
const detailHighlightBridges = ref<boolean>(false)
const detailColorMode = ref<'community' | 'org'>('community')
const teamDetailResponse = ref<CollaborationTeamDetail | null>(null)
const teamDetailGraphResult = shallowRef<TeamDetailGraphResult | null>(null)
const teamDetailLoading = ref(false)
const teamDetailError = ref<PublicApiError | null>(null)

// ==================== Path Lens State ====================
const fromSelection = ref<ScholarSelection | null>(null)
const toSelection = ref<ScholarSelection | null>(null)
const maxHops = ref<number>(4)
const directPath = ref<DirectCollaborationPath | null>(null)
const pathGraphInstance = shallowRef<CoauthorGraph | null>(null)
const pathLoading = ref(false)
const pathError = ref<PublicApiError | null>(null)
const showPathContext = ref(false)
const pathContextLimit = ref<number>(6)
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
  kind: 'scholar-edge' as 'scholar-edge' | 'team-edge',
  mode: 'api' as 'api' | 'inline',
  lensOrigin: 'ego' as CoauthorLens,
  teamOriginId: null as string | null,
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

const teamsBaseKey = computed(() => `${scopeKey.value}|${teamGranularity.value}`)

const isLevel0Landscape = computed(() => lens.value === 'landscape' && activeTeamId.value === null)
const isLevel1TeamDetail = computed(() => lens.value === 'landscape' && activeTeamId.value !== null)

const tuningPanelMode = computed<TuningPanelMode>(() => {
  if (isLevel0Landscape.value) return 'supergraph'
  if (isLevel1TeamDetail.value) return 'team-detail'
  if (lens.value === 'ego') return 'ego'
  return 'path'
})

const isTuningCustomized = computed(() => {
  const visualCustom = nodeScale.value !== 1 || labelDensityMode.value !== 'balanced'
  if (visualCustom) return true
  if (isLevel0Landscape.value) {
    return (
      teamGranularity.value !== 'standard' ||
      minTeamSize.value !== adaptiveDefaultMinTeamSize.value ||
      maxDisplayTeams.value !== adaptiveDefaultMaxDisplayTeams.value ||
      teamMinEdgeWeight.value !== 1 ||
      teamBackboneOnly.value !== adaptiveDefaultBackboneOnly.value ||
      teamColorMode.value !== 'auto'
    )
  }
  if (isLevel1TeamDetail.value) {
    return (
      teamDetailLimit.value !== 120 ||
      detailMinEdgeWeight.value !== 1 ||
      detailBackboneOnly.value ||
      detailHighlightBridges.value ||
      detailColorMode.value !== 'community'
    )
  }
  if (lens.value === 'ego') {
    return (
      egoLimit.value !== 30 ||
      egoMinEdgeWeight.value !== 1 ||
      egoChordMode.value !== 'backbone' ||
      egoLayoutMode.value !== 'cluster' ||
      egoColorMode.value !== 'org'
    )
  }
  return maxHops.value !== 4 || showPathContext.value || pathContextLimit.value !== 6
})

const allMergedTeams = computed<CollaborationTeamSummary[]>(() => {
  const base = teamsResponse.value?.teams ?? []
  const extras = extraSearchedTeams.value
  if (!extras.length) return base
  const byId = new Map<string, CollaborationTeamSummary>()
  for (const t of base) byId.set(t.team_id, t)
  for (const t of extras) {
    if (!byId.has(t.team_id)) byId.set(t.team_id, t)
  }
  return Array.from(byId.values())
})

const teamByIdMap = computed(() => {
  const map = new Map<string, CollaborationTeamSummary>()
  for (const t of allMergedTeams.value) {
    map.set(t.team_id, t)
  }
  return map
})

const effectiveTeamColorBy = computed<'topic' | 'org' | 'bridge'>(() => {
  if (teamColorMode.value === 'auto') {
    return superGraphResult.value?.defaultColorBy ?? (scope.orgId ? 'topic' : 'org')
  }
  return teamColorMode.value
})

let lastPinnedNodeIds: string[] = []
const pinnedNodeIds = computed<string[]>(() => {
  if (!isLevel0Landscape.value) {
    if (lastPinnedNodeIds.length === 0) return lastPinnedNodeIds
    lastPinnedNodeIds = []
    return lastPinnedNodeIds
  }
  const ids = new Set<string>()
  if (pinnedTeamId.value) ids.add(pinnedTeamId.value)
  if (matchedTeamIds.value?.length) {
    for (const id of matchedTeamIds.value) ids.add(id)
  }
  const next = Array.from(ids)
  if (
    next.length === lastPinnedNodeIds.length &&
    next.every((id, idx) => id === lastPinnedNodeIds[idx])
  ) {
    return lastPinnedNodeIds
  }
  lastPinnedNodeIds = next
  return lastPinnedNodeIds
})

const baseVisibleTeamStats = computed(() => {
  const graph = superGraphResult.value?.graph
  if (!graph || graph.order === 0) {
    return {
      visibleIds: new Set<string>(),
      visibleEdgeCount: 0,
      coveredScholars: 0,
    }
  }
  const pinned = new Set(pinnedNodeIds.value)
  const visibleIds = new Set<string>()
  let coveredScholars = 0

  graph.forEachNode((nodeId, attrs) => {
    if (!pinned.has(nodeId)) {
      if ((attrs.memberCount ?? 0) < minTeamSize.value) return
      if ((attrs.rankIndex ?? 0) >= maxDisplayTeams.value) return
    }
    visibleIds.add(nodeId)
    coveredScholars += attrs.memberCount ?? 0
  })

  let visibleEdgeCount = 0
  graph.forEachEdge((_key, attrs, source, target) => {
    if (!visibleIds.has(source) || !visibleIds.has(target)) return
    if (attrs.weight < teamMinEdgeWeight.value) return
    if (teamBackboneOnly.value && !(attrs.inBackbone ?? attrs.inBackboneCore)) return
    visibleEdgeCount += 1
  })

  return { visibleIds, visibleEdgeCount, coveredScholars }
})

const visibleTeamStats = computed(() => {
  const base = baseVisibleTeamStats.value
  const graph = superGraphResult.value?.graph
  if (!graph || graph.order === 0) return base

  const extraIds: string[] = []
  const selId = selectedNodeId.value
  if (selId && !base.visibleIds.has(selId) && graph.hasNode(selId)) {
    extraIds.push(selId)
  }
  const hovId = sidebarHoveredNodeId.value
  if (hovId && hovId !== selId && !base.visibleIds.has(hovId) && graph.hasNode(hovId)) {
    extraIds.push(hovId)
  }
  if (extraIds.length === 0) return base

  const visibleIds = new Set(base.visibleIds)
  let coveredScholars = base.coveredScholars
  let visibleEdgeCount = base.visibleEdgeCount
  for (const id of extraIds) {
    visibleIds.add(id)
    coveredScholars += graph.getNodeAttribute(id, 'memberCount') ?? 0
    graph.forEachEdge(id, (_key, attrs, source, target) => {
      const other = source === id ? target : source
      if (other !== id && !visibleIds.has(other)) return
      if (attrs.weight < teamMinEdgeWeight.value) return
      if (teamBackboneOnly.value && !(attrs.inBackbone ?? attrs.inBackboneCore)) return
      visibleEdgeCount += 1
    })
  }
  return { visibleIds, visibleEdgeCount, coveredScholars }
})

const teamColorById = computed<Record<string, string>>(() => {
  const graph = superGraphResult.value?.graph
  if (!graph) return {}
  const mode = effectiveTeamColorBy.value
  const map: Record<string, string> = {}
  graph.forEachNode((nodeId, attrs) => {
    if (mode === 'topic') map[nodeId] = attrs.topicColor ?? attrs.color
    else if (mode === 'bridge') map[nodeId] = attrs.bridgeColor ?? attrs.color
    else map[nodeId] = attrs.orgColor ?? attrs.color
  })
  return map
})

const teamDetailColorById = computed<Record<string, string>>(() => {
  const graph = teamDetailGraphResult.value?.graph
  if (!graph) return {}
  const map: Record<string, string> = {}
  graph.forEachNode((nodeId, attrs) => {
    map[nodeId] =
      detailColorMode.value === 'org'
        ? (attrs.orgColor ?? attrs.color)
        : (attrs.communityColor ?? attrs.color)
  })
  return map
})

const activeLegendItems = computed<TeamLegendItem[]>(() => {
  if (isLevel0Landscape.value && superGraphResult.value) {
    return superGraphResult.value.legends[effectiveTeamColorBy.value] ?? []
  }
  if (isLevel1TeamDetail.value && teamDetailGraphResult.value) {
    return teamDetailGraphResult.value.legends[detailColorMode.value] ?? []
  }
  return []
})

const activeCategoryLabel = computed(() => {
  if (!activeCategoryKey.value) return ''
  return activeLegendItems.value.find((item) => item.key === activeCategoryKey.value)?.label ?? ''
})

const activeGraph = computed<CoauthorGraph | null>(() => {
  if (lens.value === 'ego') return egoGraphInstance.value
  if (isLevel0Landscape.value) return superGraphResult.value?.graph ?? null
  if (isLevel1TeamDetail.value) return teamDetailGraphResult.value?.graph ?? null
  if (directPath.value?.found) return pathGraphInstance.value
  return null
})

const activeLoading = computed(() => {
  if (lens.value === 'ego') return egoLoading.value
  if (isLevel0Landscape.value) return teamsLoading.value
  if (isLevel1TeamDetail.value) return teamDetailLoading.value
  return pathLoading.value || pathContextLoading.value
})

const activeEmpty = computed(() => {
  if (!activeGraph.value || activeGraph.value.order === 0) return true
  if (isLevel0Landscape.value && visibleTeamStats.value.visibleIds.size === 0) return true
  return false
})

const activeColorByProp = computed<TeamColorMode | EgoColorMode | null>(() => {
  if (isLevel0Landscape.value) return teamColorMode.value
  if (isLevel1TeamDetail.value) return detailColorMode.value
  if (lens.value === 'ego') return egoColorMode.value
  return null
})

const activeMinEdgeWeightProp = computed<number>(() => {
  if (isLevel0Landscape.value) return teamMinEdgeWeight.value
  if (isLevel1TeamDetail.value) return detailMinEdgeWeight.value
  if (lens.value === 'ego') return egoMinEdgeWeight.value
  return 1
})

const activeBackboneOnlyProp = computed<boolean>(() => {
  if (isLevel0Landscape.value) return teamBackboneOnly.value
  if (isLevel1TeamDetail.value) return detailBackboneOnly.value
  return false
})

const activeChordModeProp = computed<ChordMode>(() =>
  lens.value === 'ego' ? egoChordMode.value : 'all',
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

const selectedTeamSummary = computed<CollaborationTeamSummary | null>(() => {
  if (!isLevel0Landscape.value || !selectedNodeId.value) return null
  return teamByIdMap.value.get(selectedNodeId.value) ?? null
})

const selectedTeamAccentColor = computed(() => {
  const team = selectedTeamSummary.value
  if (!team) return CENTER_NODE_COLOR
  return teamColorById.value[team.team_id] ?? CENTER_NODE_COLOR
})

const allMergedEdges = computed<CollaborationTeams['edges']>(() => {
  const base = teamsResponse.value?.edges ?? []
  const extras = extraSearchedEdges.value
  if (!extras.length) return base
  const byKey = new Map<string, CollaborationTeams['edges'][number]>()
  for (const e of base) byKey.set(canonicalEdgeKey(e.source_team_id, e.target_team_id), e)
  for (const e of extras) {
    const k = canonicalEdgeKey(e.source_team_id, e.target_team_id)
    if (!byKey.has(k)) byKey.set(k, e)
  }
  return Array.from(byKey.values())
})

const effectiveTeamsDataVersion = computed<number | null>(
  () => activeTeamSnapshotVersion.value ?? teamsResponse.value?.data_version ?? null,
)

const selectedTeamPartners = computed<PartnerTeamItem[]>(() => {
  const team = selectedTeamSummary.value
  const edges = allMergedEdges.value
  if (!team || !edges.length) return []
  const partners: PartnerTeamItem[] = []
  for (const edge of edges) {
    if (edge.source_team_id !== team.team_id && edge.target_team_id !== team.team_id) continue
    const otherId = edge.source_team_id === team.team_id ? edge.target_team_id : edge.source_team_id
    const otherTeam = teamByIdMap.value.get(otherId)
    partners.push({
      team_id: otherId,
      title: otherTeam?.title ?? shortUuid(otherId),
      weight: edge.weight,
    })
  }
  return partners
    .sort((a, b) => b.weight - a.weight || a.team_id.localeCompare(b.team_id))
    .slice(0, 5)
})

const selectedNodeAttrs = computed<CoauthorNodeAttrs | null>(() => {
  void graphAttrRevision.value
  if (isLevel0Landscape.value) return null
  const id = selectedNodeId.value
  const graph = activeGraph.value
  if (!id || !graph || !graph.hasNode(id)) return null
  return { ...graph.getNodeAttributes(id) }
})

const selectedScholarBridgeTeams = computed<CollaborationTeamBridgeRef[]>(() => {
  if (!isLevel1TeamDetail.value || !selectedNodeId.value || !teamDetailResponse.value) return []
  const hit = teamDetailResponse.value.nodes.find((n) => n.id === selectedNodeId.value)
  return hit?.bridge_teams ?? []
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
    parts.push(
      scope.yearFrom === scope.yearTo ? `${scope.yearFrom}` : `${scope.yearFrom}–${scope.yearTo}`,
    )
  } else if (scope.yearFrom !== null) {
    parts.push(`${scope.yearFrom} 年起`)
  } else if (scope.yearTo !== null) {
    parts.push(`${scope.yearTo} 年及以前`)
  }
  return parts.length ? parts.join(' · ') : '全库公开切片'
})

const tinySliceShortcutTeam = computed<CollaborationTeamSummary | null>(() => {
  const res = teamsResponse.value
  if (!isLevel0Landscape.value || !res) return null
  if (res.eligible_scholar_count <= 60 && res.total_teams >= 1 && res.total_teams <= 4) {
    return res.teams[0] ?? null
  }
  return null
})

const level0ScaleBadgeSummary = computed(() => {
  const res = teamsResponse.value
  if (!isLevel0Landscape.value || !res) return ''
  const visibleCount = visibleTeamStats.value.visibleIds.size
  const visibleEdgeCount = visibleTeamStats.value.visibleEdgeCount
  const denom = Math.max(1, res.eligible_scholar_count)
  const pct = Math.min(100, (visibleTeamStats.value.coveredScholars / denom) * 100)
  const pctText = pct >= 99.95 ? '100%' : `${pct.toFixed(1)}%`
  return `${sliceScopeLabel.value}｜识别出 ${formatNumber(res.total_teams)} 个团队（当前画布显示 ${formatNumber(visibleCount)} 个 · 覆盖 ${pctText} 活跃学者 · ${formatNumber(visibleEdgeCount)} 条跨团合作边）`
})

const granularityPillLabel = computed(() => {
  if (teamGranularity.value === 'coarse') return '学院级大团'
  if (teamGranularity.value === 'fine') return '精细小组'
  return ''
})

const scaleBadgeText = computed(() => {
  if (lens.value === 'ego') {
    const res = egoResponse.value
    const stats = egoStats.value
    if (!res || !stats) return ''
    return `${res.center_scholar.name} · ${stats.collaboratorCount} 位合作者 · ${stats.chordEdgeCount} 条互连边`
  }
  if (lens.value === 'path') {
    const path = directPath.value
    if (path?.found) {
      const hops = path.hops ?? path.path_edges.length
      const ctxNote =
        showPathContext.value && pathContextCache.value?.nodes.length
          ? ` · 沿途脉络 ${pathContextCache.value.nodes.length} 人`
          : ''
      return `${hops} 步关联 · 经过 ${path.path_nodes.length} 位学者${ctxNote}`
    }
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
      pushPair(
        center,
        { id: crossOrgPartner.scholar_id, name: crossOrgPartner.name },
        '核验跨机构直接合作证据',
      )
    }
    for (const candidate of featured) {
      if (suggestions.length >= 2) break
      if (candidate.id !== center.id) {
        pushPair(center, candidate, '探索与推荐学者间的最短合著链')
      }
    }
  }

  if (suggestions.length < 3 && featured.length >= 2) {
    pushPair(featured[0]!, featured[1]!, '推荐学者跨团队关联路径')
  }
  if (suggestions.length < 3 && featured.length >= 3) {
    pushPair(featured[0]!, featured[2]!, '推荐学者跨团队关联路径')
  }

  return suggestions.slice(0, 3)
})

const emptyCanvasText = computed(() => {
  if (lens.value === 'ego') return '请选择中心学者以展开 1.5 跳合作圈图谱'
  if (isLevel0Landscape.value && teamsResponse.value && teamsResponse.value.teams.length > 0) {
    return '当前最小团队人数阈值过滤了全部团队，请在右上角「图谱参数调优」调低门槛或恢复默认'
  }
  if (isLevel0Landscape.value) {
    return '当前切片暂无可展示的合作团队，请调整上方年份、学科或机构筛选'
  }
  if (isLevel1TeamDetail.value) {
    return '该研究团队暂无可展示的内部合著关系'
  }
  return '请在左侧选择起点与终点学者，查找最短合著关联路径'
})

// ==================== Smart Editorial Initial Defaults ====================
function computeSmartTeamDefaults(res: CollaborationTeams): {
  minSize: number
  maxDisplay: number
  backboneOnly: boolean
} {
  const totalTeams = res.total_teams
  const displayedEdges = res.displayed_edges

  if (totalTeams <= 220) {
    return {
      minSize: 2,
      maxDisplay: Math.min(2000, Math.max(totalTeams, 220)),
      backboneOnly: displayedEdges > 600,
    }
  }

  if (scope.orgId !== null || totalTeams <= 5000) {
    const sortedBuckets = [...(res.size_histogram ?? [])].sort((a, b) => a.min_size - b.min_size)
    const airyBucket = sortedBuckets.find(
      (bucket) => bucket.team_count > 0 && bucket.team_count <= 320,
    )
    if (airyBucket) {
      return {
        minSize: Math.min(50, Math.max(2, airyBucket.min_size)),
        maxDisplay: Math.min(2000, Math.max(320, totalTeams)),
        backboneOnly: displayedEdges > 500,
      }
    }
    return {
      minSize: 20,
      maxDisplay: 280,
      backboneOnly: displayedEdges > 500,
    }
  }

  // Global large-scale atlas (e.g. 35,000+ teams): calm 260 flagship teams + MSF corridors
  return {
    minSize: 2,
    maxDisplay: 260,
    backboneOnly: true,
  }
}

function applySmartTeamDefaults(res: CollaborationTeams, forceApply = false) {
  const next = computeSmartTeamDefaults(res)
  adaptiveDefaultMinTeamSize.value = next.minSize
  adaptiveDefaultMaxDisplayTeams.value = next.maxDisplay
  adaptiveDefaultBackboneOnly.value = next.backboneOnly
  if (forceApply || !userTunedSupergraph.value) {
    minTeamSize.value = next.minSize
    maxDisplayTeams.value = next.maxDisplay
    teamBackboneOnly.value = next.backboneOnly
  }
}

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
  if (lens.value === 'landscape' && teamGranularity.value !== 'standard') {
    query.granularity = teamGranularity.value
  }
  if (lens.value === 'landscape' && activeTeamId.value) {
    query.team = activeTeamId.value
  }
  return query
}

function syncUrl() {
  if (isBootstrapping || isUnmounted || route.name !== 'coauthor') return
  const nextQuery = buildCanonicalQuery()
  const currentEntries = Object.entries(route.query)
    .map(([k, v]) => `${k}=${Array.isArray(v) ? (v[0] ?? '') : (v ?? '')}`)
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
function resetTeamSearchState(options?: { clearQuery?: boolean }) {
  if (teamSearchDebounceTimer) {
    clearTimeout(teamSearchDebounceTimer)
    teamSearchDebounceTimer = null
  }
  teamSearchReqSeq += 1
  teamSearchLoading.value = false
  matchedTeamIds.value = null
  const hadExtras = extraSearchedTeams.value.length > 0 || extraSearchedEdges.value.length > 0
  extraSearchedTeams.value = []
  extraSearchedEdges.value = []
  if (options?.clearQuery) {
    teamSearchQuery.value = ''
  }
  return hadExtras
}

function clearTeamDetailState() {
  if (teamDetailLimitDebounceTimer) {
    clearTimeout(teamDetailLimitDebounceTimer)
    teamDetailLimitDebounceTimer = null
  }
  teamDetailReqSeq += 1
  activeTeamId.value = null
  teamDetailResponse.value = null
  teamDetailGraphResult.value = null
  teamDetailError.value = null
  teamDetailLoading.value = false
}

function applyBuiltSuperGraph(built: TeamSuperGraphResult) {
  superGraphResult.value = built
  if (isLevel0Landscape.value && selectedNodeId.value && !built.graph.hasNode(selectedNodeId.value)) {
    selectedNodeId.value = null
  }
  if (pinnedTeamId.value && !built.graph.hasNode(pinnedTeamId.value)) {
    pinnedTeamId.value = null
  }
  graphAttrRevision.value += 1
}

function rebuildSuperGraphFromState() {
  const buildSeq = ++superGraphBuildSeq
  const res = teamsResponse.value
  const teams = allMergedTeams.value
  if (!res || teams.length === 0) {
    superGraphResult.value = null
    if (isLevel0Landscape.value) {
      selectedNodeId.value = null
      pinnedTeamId.value = null
    }
    return
  }
  const input = {
    teams,
    edges: allMergedEdges.value,
    resolvedDefaultColorBy: (scope.orgId ? 'topic' : 'org') as 'topic' | 'org',
  }
  if (teams.length <= 200) {
    applyBuiltSuperGraph(buildTeamSuperGraph(input))
    return
  }
  void buildTeamSuperGraphAsync(input).then((built) => {
    if (buildSeq !== superGraphBuildSeq || isUnmounted) return
    applyBuiltSuperGraph(built)
  })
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

async function loadTeamsSuperGraph(options?: {
  force?: boolean
  preserveActiveTeam?: boolean
}): Promise<CollaborationTeams | null> {
  const seq = ++teamsReqSeq
  teamsAbortController?.abort()
  const controller = new AbortController()
  teamsAbortController = controller
  teamsLoading.value = true
  teamsError.value = null
  const baseKey = teamsBaseKey.value

  try {
    const res = await fetchCollaborationTeams(
      {
        org_id: scope.orgId ?? undefined,
        topic_id: scope.topicId ?? undefined,
        year_from: scope.yearFrom ?? undefined,
        year_to: scope.yearTo ?? undefined,
        granularity: teamGranularity.value,
        max_teams: 2000,
      },
      { force: options?.force, signal: controller.signal },
    )
    if (seq !== teamsReqSeq || isUnmounted || teamsBaseKey.value !== baseKey) return null
    lastTeamsBaseKey = baseKey
    teamsResponse.value = res
    activeTeamSnapshotVersion.value = res.data_version
    extraSearchedTeams.value = []
    extraSearchedEdges.value = []
    applySmartTeamDefaults(res)
    rebuildSuperGraphFromState()

    if (!options?.preserveActiveTeam && isLevel0Landscape.value) {
      selectedNodeId.value = null
      activeCategoryKey.value = null
      pinnedTeamId.value = null
    }
    return res
  } catch (err) {
    if (seq !== teamsReqSeq || isUnmounted) return null
    teamsError.value = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
    if (!options?.preserveActiveTeam) {
      teamsResponse.value = null
      activeTeamSnapshotVersion.value = null
      extraSearchedTeams.value = []
      extraSearchedEdges.value = []
      superGraphResult.value = null
      lastTeamsBaseKey = ''
      if (isLevel0Landscape.value) {
        selectedNodeId.value = null
        activeCategoryKey.value = null
      }
    }
    return null
  } finally {
    if (seq === teamsReqSeq) {
      teamsLoading.value = false
      if (!isUnmounted) {
        void ensurePopularOrgs()
      }
    }
  }
}

async function runBackendTeamSearch(
  rawQuery: string,
  options?: { force?: boolean },
): Promise<CollaborationTeams | null> {
  const q = rawQuery.trim().slice(0, 100)
  if (!q) {
    const hadExtras = resetTeamSearchState()
    if (hadExtras) {
      rebuildSuperGraphFromState()
    }
    return null
  }

  const seq = ++teamSearchReqSeq
  teamSearchAbortController?.abort()
  const controller = new AbortController()
  teamSearchAbortController = controller
  const capturedBaseKey = teamsBaseKey.value
  teamSearchLoading.value = true
  try {
    const res = await fetchCollaborationTeams(
      {
        org_id: scope.orgId ?? undefined,
        topic_id: scope.topicId ?? undefined,
        year_from: scope.yearFrom ?? undefined,
        year_to: scope.yearTo ?? undefined,
        granularity: teamGranularity.value,
        max_teams: 2000,
        q,
      },
      { force: options?.force, signal: controller.signal },
    )
    if (
      seq !== teamSearchReqSeq ||
      isUnmounted ||
      teamsBaseKey.value !== capturedBaseKey ||
      teamSearchQuery.value.trim().slice(0, 100) !== q
    ) {
      return null
    }

    const hadExtras = extraSearchedTeams.value.length > 0 || extraSearchedEdges.value.length > 0
    matchedTeamIds.value = res.matched_team_ids ?? []
    activeTeamSnapshotVersion.value = res.data_version
    const baseIds = new Set((teamsResponse.value?.teams ?? []).map((t) => t.team_id))
    const extras = res.teams.filter((t) => !baseIds.has(t.team_id))
    const baseEdgeKeys = new Set(
      (teamsResponse.value?.edges ?? []).map((e) =>
        canonicalEdgeKey(e.source_team_id, e.target_team_id),
      ),
    )
    const extraEdges = res.edges.filter(
      (e) => !baseEdgeKeys.has(canonicalEdgeKey(e.source_team_id, e.target_team_id)),
    )
    extraSearchedTeams.value = extras
    extraSearchedEdges.value = extraEdges
    if (hadExtras || extras.length > 0 || extraEdges.length > 0 || !superGraphResult.value) {
      if (!teamsResponse.value) {
        teamsResponse.value = res
        lastTeamsBaseKey = capturedBaseKey
      }
      rebuildSuperGraphFromState()
    }
    return res
  } catch {
    if (seq !== teamSearchReqSeq || isUnmounted) return null
    matchedTeamIds.value = null
    const hadExtras = extraSearchedTeams.value.length > 0 || extraSearchedEdges.value.length > 0
    extraSearchedTeams.value = []
    extraSearchedEdges.value = []
    if (hadExtras) {
      rebuildSuperGraphFromState()
    }
    return null
  } finally {
    if (seq === teamSearchReqSeq) {
      teamSearchLoading.value = false
    }
  }
}

async function reloadTeamsForGranularityChange() {
  resetTeamSearchState({ clearQuery: false })
  const targetBaseKey = teamsBaseKey.value
  const loaded = await loadTeamsSuperGraph()
  if (!loaded || isUnmounted || teamsBaseKey.value !== targetBaseKey) return
  const activeQ = teamSearchQuery.value.trim()
  if (activeQ) {
    await runBackendTeamSearch(activeQ)
  }
}

async function openTeamDetail(
  teamId: string,
  options?: { force?: boolean; skipUrlSync?: boolean; retried410?: boolean },
): Promise<CollaborationTeamDetail | null> {
  if (!teamId) return null
  activeTeamId.value = teamId
  selectedNodeId.value = null
  sidebarHoveredNodeId.value = null
  canvasHoveredNodeId.value = null
  activeCategoryKey.value = null
  tuningOpen.value = false
  if (!options?.skipUrlSync) syncUrl()

  // Ensure we have a coherent Level 0 snapshot data_version first
  let snapshotVersion = effectiveTeamsDataVersion.value
  if (snapshotVersion === null || lastTeamsBaseKey !== teamsBaseKey.value) {
    const loaded = await loadTeamsSuperGraph({
      force: options?.force,
      preserveActiveTeam: true,
    })
    if (isUnmounted || activeTeamId.value !== teamId) return null
    if (loaded && teamSearchQuery.value.trim()) {
      await runBackendTeamSearch(teamSearchQuery.value, { force: options?.force })
      if (isUnmounted || activeTeamId.value !== teamId) return null
    }
    snapshotVersion = effectiveTeamsDataVersion.value ?? loaded?.data_version ?? null
  }

  if (snapshotVersion === null) {
    teamDetailError.value =
      teamsError.value ?? new PublicApiError('未能获取团队超图快照版本，请重试。')
    return null
  }

  const seq = ++teamDetailReqSeq
  teamDetailAbortController?.abort()
  const controller = new AbortController()
  teamDetailAbortController = controller
  teamDetailLoading.value = true
  teamDetailError.value = null

  try {
    const res = await fetchCollaborationTeamDetail(
      teamId,
      {
        data_version: snapshotVersion,
        limit: teamDetailLimit.value,
      },
      { force: options?.force, signal: controller.signal },
    )
    if (controller.signal.aborted || seq !== teamDetailReqSeq || isUnmounted || activeTeamId.value !== teamId) return null
    teamDetailResponse.value = res
    const builtDetail = await buildTeamDetailGraphAsync({
      teamTitle: res.team.title,
      nodes: res.nodes,
      edges: res.edges.map((e) => ({
      source_id: e.source_id,
      target_id: e.target_id,
      weight: e.weight,
    })),
    })
    if (seq !== teamDetailReqSeq || isUnmounted || activeTeamId.value !== teamId) return null
    teamDetailGraphResult.value = builtDetail
    graphAttrRevision.value += 1
    return res
  } catch (err) {
    if (seq !== teamDetailReqSeq || isUnmounted || activeTeamId.value !== teamId) return null
    const apiErr = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))

    // Silent 410 CURSOR_EXPIRED recovery: refresh Level 0 snapshot (preserving q if active) ONCE and retry
    if (isCursorError(apiErr) && !options?.retried410) {
      clearCollaborationTeamsCache()
      const refreshed = await loadTeamsSuperGraph({ force: true, preserveActiveTeam: true })
      if (seq !== teamDetailReqSeq || isUnmounted || activeTeamId.value !== teamId) return null
      if (refreshed) {
        if (teamSearchQuery.value.trim()) {
          await runBackendTeamSearch(teamSearchQuery.value, { force: true })
          if (seq !== teamDetailReqSeq || isUnmounted || activeTeamId.value !== teamId) return null
        }
        return openTeamDetail(teamId, {
          force: true,
          skipUrlSync: options?.skipUrlSync,
          retried410: true,
        })
      }
    }

    teamDetailError.value = apiErr
    teamDetailResponse.value = null
    teamDetailGraphResult.value = null
    return null
  } finally {
    if (seq === teamDetailReqSeq) {
      teamDetailLoading.value = false
    }
  }
}

function exitTeamDetail() {
  if (activeTeamId.value === null) return
  clearTeamDetailState()
  selectedNodeId.value = null
  sidebarHoveredNodeId.value = null
  canvasHoveredNodeId.value = null
  activeCategoryKey.value = null
  tuningOpen.value = false
  syncUrl()
  if (!teamsResponse.value || lastTeamsBaseKey !== teamsBaseKey.value) {
    void reloadTeamsForGranularityChange()
  }
}

let egoLayoutSeq = 0

function rebuildEgoGraphFromResponse() {
  const res = egoResponse.value
  const seq = ++egoLayoutSeq
  if (!res) {
    egoGraphInstance.value = null
    egoCommunities.value = []
    egoStats.value = null
    return
  }
  const input = {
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
    edges: res.edges.map((e) => ({
      source_id: e.source_id,
      target_id: e.target_id,
      weight: e.weight,
    })),
    layoutMode: egoLayoutMode.value,
    colorMode: egoColorMode.value,
  }
  void buildEgoGraphAsync(input).then((built) => {
    if (seq !== egoLayoutSeq || isUnmounted) return
    egoGraphInstance.value = built.graph
    egoCommunities.value = built.communities
    egoStats.value = built.stats
    graphAttrRevision.value += 1
  })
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
  egoAbortController?.abort()
  const controller = new AbortController()
  egoAbortController = controller
  egoLoading.value = true
  egoError.value = null
  const promise = (async (): Promise<ScholarCollaborationGraph | null> => {
    try {
      const res = await getScholarCollaboration(
        targetId,
        {
          year_from: scope.yearFrom ?? undefined,
          year_to: scope.yearTo ?? undefined,
          topic_id: scope.topicId ?? undefined,
          org_id: scope.orgId ?? undefined,
          limit: egoLimit.value,
        },
        controller.signal,
      )
      if (seq !== egoReqSeq) return null
      lastEgoQueryKey = queryFingerprint
      egoResponse.value = res
      rebuildEgoGraphFromResponse()
      if (lens.value === 'ego') {
        selectedNodeId.value = null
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

function currentPathSignature(path: DirectCollaborationPath): string {
  return `${path.path_nodes.map((n) => n.scholar_id).join('>')}|${scopeKey.value}|ctx:${pathContextLimit.value}`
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

async function loadPathContextHalo(force = false) {
  const path = directPath.value
  if (!path?.found || !path.path_nodes.length) return
  const sig = currentPathSignature(path)
  if (!force && pathContextCache.value?.pathSignature === sig) {
    rebuildPathGraph(true)
    return
  }
  const seq = ++pathContextReqSeq
  pathContextAbortController?.abort()
  const controller = new AbortController()
  pathContextAbortController = controller
  pathContextLoading.value = true
  try {
    const responses = await Promise.all(
      path.path_nodes.map((node) =>
        getScholarCollaboration(
          node.scholar_id,
          {
            limit: pathContextLimit.value,
            year_from: scope.yearFrom ?? undefined,
            year_to: scope.yearTo ?? undefined,
            topic_id: scope.topicId ?? undefined,
            org_id: scope.orgId ?? undefined,
          },
          controller.signal,
        ).catch(() => null),
      ),
    )
    if (controller.signal.aborted || seq !== pathContextReqSeq) return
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
  cancelPendingHopsRequery()
  const seq = ++pathReqSeq
  pathAbortController?.abort()
  const controller = new AbortController()
  pathAbortController = controller
  pathLoading.value = true
  pathError.value = null
  focusedHopIndex.value = null
  selectedNodeId.value = null
  try {
    const res = await findDirectCollaborationPath(
      {
        from_scholar_id: fromSelection.value.id,
        to_scholar_id: toSelection.value.id,
        year_from: scope.yearFrom,
        year_to: scope.yearTo,
        topic_id: scope.topicId,
        org_id: scope.orgId,
        max_hops: maxHops.value,
      },
      controller.signal,
    )
    if (seq !== pathReqSeq) return
    directPath.value = res
    if (res.found && res.path_nodes.length >= 2) {
      const first = res.path_nodes[0]!
      const last = res.path_nodes[res.path_nodes.length - 1]!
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

// ==================== Unified Evidence Drawer (Scholar Edges + Cross-Team Edges + 410 Recovery) ====================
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
    const page =
      evidence.kind === 'team-edge'
        ? await fetchCollaborationTeamEdgeEvidence(evidence.sourceId, evidence.targetId, {
            data_version: Number(evidence.dataVersion),
            page_size: 20,
            cursor: cursor ?? undefined,
          })
        : await getEdgeEvidence(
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

    // Silent 410 CURSOR_EXPIRED recovery: refresh origin snapshot ONCE and retry page 1
    if (isCursorError(apiErr) && !evidence.retried410) {
      evidence.retried410 = true
      const edgeKey = canonicalEdgeKey(evidence.sourceId, evidence.targetId)

      if (evidence.kind === 'team-edge') {
        clearCollaborationTeamsCache()
        const refreshed = await loadTeamsSuperGraph({ force: true })
        if (seq !== evidenceReqSeq) return
        if (refreshed) {
          const activeQ = teamSearchQuery.value.trim()
          if (activeQ) {
            await runBackendTeamSearch(activeQ, { force: true })
            if (seq !== evidenceReqSeq) return
          }
          const edgeStillExists = allMergedEdges.value.some(
            (e) => canonicalEdgeKey(e.source_team_id, e.target_team_id) === edgeKey,
          )
          const nextVersion = effectiveTeamsDataVersion.value ?? refreshed.data_version
          if (edgeStillExists) {
            evidence.dataVersion = String(nextVersion)
            evidence.items = []
            evidence.removedTotal = 0
            evidence.visibilityAdjusted = false
            await fetchEvidencePage(null)
            return
          }
          evidence.items = []
          evidence.nextCursor = null
          evidence.staleNotice = '该跨团队合作边已在最新快照中更新，当前切片下已无对应合作边。'
          return
        }
        evidence.error = teamsError.value ?? apiErr
        return
      }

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
      } else if (evidence.lensOrigin === 'landscape' && evidence.teamOriginId) {
        clearCollaborationTeamsCache()
        const refreshed = await openTeamDetail(evidence.teamOriginId, { force: true })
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
          evidence.staleNotice = '该团队内部合作边已在最新快照中更新，当前已无对应合作边。'
          return
        }
        evidence.error = teamDetailError.value ?? apiErr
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

async function openTeamEdgeEvidenceDrawer(payload: {
  sourceTeamId: string
  sourceTeamName: string
  targetTeamId: string
  targetTeamName: string
  weight: number
}) {
  evidenceReqSeq += 1
  resetEvidenceState()
  evidence.open = true
  evidence.kind = 'team-edge'
  evidence.mode = 'api'
  evidence.lensOrigin = 'landscape'
  evidence.teamOriginId = null
  evidence.sourceId = payload.sourceTeamId
  evidence.sourceName = payload.sourceTeamName
  evidence.targetId = payload.targetTeamId
  evidence.targetName = payload.targetTeamName
  evidence.expectedWeight = payload.weight

  const version = effectiveTeamsDataVersion.value
  if (version === null || version === undefined) {
    evidence.error = new PublicApiError('缺少团队超图快照版本，请刷新后重试。')
    return
  }
  evidence.dataVersion = String(version)
  await fetchEvidencePage(null)
}

async function openEdgeEvidenceDrawer(payload: EdgeClickPayload) {
  if (payload.isTeamEdge) {
    await openTeamEdgeEvidenceDrawer({
      sourceTeamId: payload.sourceId,
      sourceTeamName: payload.sourceName,
      targetTeamId: payload.targetId,
      targetTeamName: payload.targetName,
      weight: payload.weight,
    })
    return
  }

  evidenceReqSeq += 1
  resetEvidenceState()
  evidence.open = true
  evidence.kind = 'scholar-edge'
  evidence.lensOrigin = lens.value
  evidence.teamOriginId = activeTeamId.value
  evidence.sourceId = payload.sourceId
  evidence.sourceName = payload.sourceName
  evidence.targetId = payload.targetId
  evidence.targetName = payload.targetName
  evidence.expectedWeight = payload.weight

  // Path main edge: render inline hop evidence immediately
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

  // Ego or Level 1 Team Detail edge: authoritative DI21 paginated evidence endpoint
  const version =
    lens.value === 'ego'
      ? egoResponse.value?.data_version
      : isLevel1TeamDetail.value
        ? teamDetailResponse.value?.data_version
        : null

  if (version !== null && version !== undefined) {
    evidence.mode = 'api'
    evidence.dataVersion = String(version)
    await fetchEvidencePage(null)
    return
  }

  // Fallback for Path context halo edges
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
      isTeamEdge: evidence.kind === 'team-edge',
    })
  }
}

// ==================== Lens, Scope & Continuous Tuning Handlers ====================
function onSwitchLens(nextLens: CoauthorLens) {
  if (lens.value === nextLens) return
  lens.value = nextLens
  selectedNodeId.value = null
  sidebarHoveredNodeId.value = null
  canvasHoveredNodeId.value = null
  focusedHopIndex.value = null
  activeCategoryKey.value = null
  tuningOpen.value = false

  if (nextLens === 'landscape') {
    syncUrl()
    const baseStale = !teamsResponse.value || lastTeamsBaseKey !== teamsBaseKey.value
    if (activeTeamId.value) {
      if (baseStale) {
        clearTeamDetailState()
        void reloadTeamsForGranularityChange()
      } else if (!teamDetailResponse.value) {
        void openTeamDetail(activeTeamId.value)
      }
    } else if (baseStale) {
      void reloadTeamsForGranularityChange()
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
  activeCategoryKey.value = null
  tuningOpen.value = false
  void ensureFeaturedScholars()
  void loadScholarNetwork(scholar.id)
}

function onUpdateEgoLimit(limit: number) {
  const clamped = Math.min(100, Math.max(10, Math.round(limit)))
  if (egoLimit.value === clamped) return
  egoLimit.value = clamped
  if (egoLimitDebounceTimer) clearTimeout(egoLimitDebounceTimer)
  egoLimitDebounceTimer = setTimeout(() => {
    const egoTargetId = centerSelection.value?.id ?? egoResponse.value?.center_scholar.scholar_id
    if (egoTargetId && lens.value === 'ego') {
      void loadScholarNetwork(egoTargetId)
    }
  }, 300)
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

function onUpdateGranularity(next: CollaborationTeamGranularity) {
  if (teamGranularity.value === next) return
  teamGranularity.value = next
  userTunedSupergraph.value = false
  activeCategoryKey.value = null
  selectedNodeId.value = null
  syncUrl()
  if (isLevel0Landscape.value) {
    void reloadTeamsForGranularityChange()
  }
}

function onUpdateMinTeamSize(val: number) {
  const clamped = Math.min(50, Math.max(2, Math.round(val)))
  userTunedSupergraph.value = true
  minTeamSize.value = clamped
}

function onUpdateMaxDisplayTeams(val: number) {
  const clamped = Math.min(2000, Math.max(50, Math.round(val)))
  userTunedSupergraph.value = true
  maxDisplayTeams.value = clamped
}

function onUpdateTeamBackboneOnly(val: boolean) {
  userTunedSupergraph.value = true
  teamBackboneOnly.value = val
}

function onUpdateTeamColorMode(mode: TeamColorMode) {
  if (teamColorMode.value === mode) return
  teamColorMode.value = mode
  activeCategoryKey.value = null
}

function onUpdateTeamDetailLimit(val: number) {
  const clamped = Math.min(200, Math.max(20, Math.round(val)))
  if (teamDetailLimit.value === clamped) return
  teamDetailLimit.value = clamped
  if (teamDetailLimitDebounceTimer) clearTimeout(teamDetailLimitDebounceTimer)
  teamDetailLimitDebounceTimer = setTimeout(() => {
    if (isLevel1TeamDetail.value && activeTeamId.value) {
      void openTeamDetail(activeTeamId.value, { skipUrlSync: true })
    }
  }, 300)
}

function onUpdateDetailColorMode(mode: 'community' | 'org') {
  if (detailColorMode.value === mode) return
  detailColorMode.value = mode
  activeCategoryKey.value = null
}

function onUpdateTeamSearchQuery(q: string) {
  const clamped = q.slice(0, 100)
  teamSearchQuery.value = clamped
  matchedTeamIds.value = null
  if (teamSearchDebounceTimer) {
    clearTimeout(teamSearchDebounceTimer)
    teamSearchDebounceTimer = null
  }
  if (!clamped.trim()) {
    void runBackendTeamSearch('')
    return
  }
  teamSearchDebounceTimer = setTimeout(() => {
    void runBackendTeamSearch(clamped)
  }, 300)
}

function onToggleCategoryLegend(key: string) {
  activeCategoryKey.value = activeCategoryKey.value === key ? null : key
}

function onResetTuningDefaults() {
  nodeScale.value = 1
  labelDensityMode.value = 'balanced'

  if (isLevel0Landscape.value) {
    const granularityChanged = teamGranularity.value !== 'standard'
    teamGranularity.value = 'standard'
    userTunedSupergraph.value = false
    teamMinEdgeWeight.value = 1
    teamColorMode.value = 'auto'
    activeCategoryKey.value = null
    if (granularityChanged) {
      syncUrl()
      void reloadTeamsForGranularityChange()
    } else if (teamsResponse.value) {
      applySmartTeamDefaults(teamsResponse.value, true)
    } else {
      teamBackboneOnly.value = adaptiveDefaultBackboneOnly.value
    }
    return
  }

  if (isLevel1TeamDetail.value) {
    const limitChanged = teamDetailLimit.value !== 120
    teamDetailLimit.value = 120
    detailMinEdgeWeight.value = 1
    detailBackboneOnly.value = false
    detailHighlightBridges.value = false
    detailColorMode.value = 'community'
    activeCategoryKey.value = null
    if (limitChanged && activeTeamId.value) {
      void openTeamDetail(activeTeamId.value, { skipUrlSync: true })
    }
    return
  }

  if (lens.value === 'ego') {
    const limitChanged = egoLimit.value !== 30
    const layoutChanged = egoLayoutMode.value !== 'cluster'
    egoLimit.value = 30
    egoMinEdgeWeight.value = 1
    egoChordMode.value = 'backbone'
    egoLayoutMode.value = 'cluster'
    onUpdateEgoColorMode('org')
    if (limitChanged) {
      const targetId = centerSelection.value?.id ?? egoResponse.value?.center_scholar.scholar_id
      if (targetId) void loadScholarNetwork(targetId)
    } else if (layoutChanged) {
      rebuildEgoGraphFromResponse()
    }
    return
  }

  // Path lens
  pathContextLimit.value = 6
  if (showPathContext.value) {
    showPathContext.value = false
    rebuildPathGraph(false)
  }
  if (maxHops.value !== 4) {
    onUpdateMaxHops(4, { immediate: true })
  } else {
    syncUrl()
  }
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

function cancelPendingHopsRequery() {
  if (pathHopsDebounceTimer) {
    clearTimeout(pathHopsDebounceTimer)
    pathHopsDebounceTimer = null
  }
  pendingHopsRequery = false
}

function onSwapPathEndpoints() {
  cancelPendingHopsRequery()
  const prevFrom = fromSelection.value
  fromSelection.value = toSelection.value
  toSelection.value = prevFrom
  invalidatePathResult()
  syncUrl()
}

function onUpdateMaxHops(hops: number, options?: { immediate?: boolean }) {
  const clamped = Math.min(6, Math.max(1, Math.round(hops)))
  if (maxHops.value === clamped) return
  const shouldRequery = pendingHopsRequery || directPath.value !== null || pathLoading.value
  maxHops.value = clamped
  invalidatePathResult()
  syncUrl()
  if (fromSelection.value && toSelection.value && shouldRequery) {
    if (pathHopsDebounceTimer) {
      clearTimeout(pathHopsDebounceTimer)
      pathHopsDebounceTimer = null
    }
    if (options?.immediate) {
      pendingHopsRequery = false
      void runDirectPath()
    } else {
      pendingHopsRequery = true
      pathHopsDebounceTimer = setTimeout(() => {
        pathHopsDebounceTimer = null
        pendingHopsRequery = false
        if (!isUnmounted && fromSelection.value && toSelection.value) {
          void runDirectPath()
        }
      }, 250)
    }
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
  if (maxHops.value !== 6) {
    onUpdateMaxHops(6, { immediate: true })
    return
  }
  cancelPendingHopsRequery()
  syncUrl()
  void runDirectPath()
}

function onTogglePathContext(next?: boolean) {
  const target = typeof next === 'boolean' ? next : !showPathContext.value
  if (showPathContext.value === target) return
  showPathContext.value = target
  if (!directPath.value?.found) return
  if (showPathContext.value) {
    void loadPathContextHalo()
  } else {
    rebuildPathGraph(false)
  }
}

function onUpdatePathContextLimit(val: number) {
  const clamped = Math.min(15, Math.max(3, Math.round(val)))
  if (pathContextLimit.value === clamped) return
  pathContextLimit.value = clamped
  if (pathContextLimitDebounceTimer) clearTimeout(pathContextLimitDebounceTimer)
  pathContextLimitDebounceTimer = setTimeout(() => {
    if (showPathContext.value && directPath.value?.found) {
      void loadPathContextHalo(true)
    }
  }, 300)
}

// ==================== Canvas & Sidebar Selection Interactions ====================
function onTuningOpenChange(nextOpen: boolean) {
  tuningOpen.value = nextOpen
  if (nextOpen) {
    selectedNodeId.value = null
  }
}

function onCanvasNodeClick(nodeId: string) {
  tuningOpen.value = false
  selectedNodeId.value = nodeId
}

function onCanvasNodeDblclick(nodeId: string) {
  if (isLevel0Landscape.value) {
    void openTeamDetail(nodeId)
    return
  }
  const graph = activeGraph.value
  const label = graph && graph.hasNode(nodeId) ? graph.getNodeAttribute(nodeId, 'label') : '学者'
  focusScholarInEgo({ id: nodeId, name: label })
}

function onCanvasStageClick() {
  selectedNodeId.value = null
  focusedHopIndex.value = null
  pinnedTeamId.value = null
}

function onSidebarSelectTeam(teamId: string) {
  tuningOpen.value = false
  pinnedTeamId.value = teamId
  selectedNodeId.value = teamId
  void nextTick(() => {
    canvasRef.value?.focusNode(teamId)
  })
}

function onSidebarSelectNode(nodeId: string) {
  tuningOpen.value = false
  selectedNodeId.value = nodeId
  canvasRef.value?.focusNode(nodeId)
}

function onInspectorFindPathFromCenter(target: ScholarSelection) {
  if (!centerSelection.value) return
  fromSelection.value = { ...centerSelection.value }
  toSelection.value = { ...target }
  lens.value = 'path'
  selectedNodeId.value = null
  activeCategoryKey.value = null
  void ensureFeaturedScholars()
  void runDirectPath()
}

function onInspectorSetPathOrigin(origin: ScholarSelection) {
  fromSelection.value = { ...origin }
  lens.value = 'path'
  selectedNodeId.value = null
  activeCategoryKey.value = null
  void ensureFeaturedScholars()
  syncUrl()
}

// ==================== Reactive Watchers & Keyboard Shortcuts ====================
watch(
  [() => fromSelection.value?.id, () => toSelection.value?.id],
  () => {
    if (isBootstrapping) return
    cancelPendingHopsRequery()
    invalidatePathResult()
  },
  { flush: 'sync' },
)

watch(scopeKey, () => {
  if (isBootstrapping) return
  const hadPath = directPath.value !== null || pendingHopsRequery
  cancelPendingHopsRequery()
  invalidatePathResult()

  // Reset Level 0 adaptive, search, and Level 1 team detail state across ALL lenses
  userTunedSupergraph.value = false
  activeCategoryKey.value = null
  pinnedTeamId.value = null
  resetTeamSearchState({ clearQuery: true })
  clearTeamDetailState()
  teamsReqSeq += 1
  teamsLoading.value = false
  lastTeamsBaseKey = ''
  activeTeamSnapshotVersion.value = null

  syncUrl()

  if (lens.value === 'ego') {
    const egoTargetId = centerSelection.value?.id ?? egoResponse.value?.center_scholar.scholar_id
    if (egoTargetId) {
      void loadScholarNetwork(egoTargetId)
    }
  } else if (lens.value === 'landscape') {
    void loadTeamsSuperGraph()
  } else if (lens.value === 'path' && fromSelection.value && toSelection.value && hadPath) {
    void runDirectPath()
  }
})

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  if (evidence.open || tuningOpen.value) return
  if (
    selectedNodeId.value !== null ||
    activeCategoryKey.value !== null ||
    focusedHopIndex.value !== null
  ) {
    selectedNodeId.value = null
    activeCategoryKey.value = null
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
    const reqLimit = egoLimit.value
    const reqScopeKey = scopeKey.value
    const reqYearFrom = scope.yearFrom ?? undefined
    const reqYearTo = scope.yearTo ?? undefined
    const reqTopicId = scope.topicId ?? undefined
    const reqOrgId = scope.orgId ?? undefined
    const probes = candidates.slice(0, 4)

    egoAbortController?.abort()
    const probeController = new AbortController()
    egoAbortController = probeController

    try {
      const winner = await new Promise<{
        candidate: ScholarSelection
        graph: ScholarCollaborationGraph
        reqKey: string
      } | null>((resolve) => {
        let settled = false
        let remaining = probes.length
        if (remaining === 0) {
          resolve(null)
          return
        }
        for (const candidate of probes) {
          const reqKey = `${candidate.id}|${reqLimit}|${reqScopeKey}`
          getScholarCollaboration(
            candidate.id,
            {
              year_from: reqYearFrom,
              year_to: reqYearTo,
              topic_id: reqTopicId,
              org_id: reqOrgId,
              limit: reqLimit,
            },
            probeController.signal,
          )
            .then((g) => {
              if (!settled && g.collaborators.length >= 2) {
                settled = true
                probeController.abort()
                resolve({ candidate, graph: g, reqKey })
              }
            })
            .catch(() => {
              // Losing probe aborted or candidate request failed
            })
            .finally(() => {
              remaining -= 1
              if (!settled && remaining === 0) {
                settled = true
                resolve(null)
              }
            })
        }
      })

      if (isUnmounted || lens.value !== 'ego' || bootSeq !== egoReqSeq) return
      if (winner) {
        if (egoLimit.value !== reqLimit || scopeKey.value !== reqScopeKey) {
          await loadScholarNetwork(winner.candidate.id)
          return
        }
        lastEgoQueryKey = winner.reqKey
        egoResponse.value = winner.graph
        rebuildEgoGraphFromResponse()
        const resolvedCenter: ScholarSelection = {
          id: winner.graph.center_scholar.scholar_id,
          name: winner.graph.center_scholar.name,
        }
        centerSelection.value = resolvedCenter
        historyTrail.value = [resolvedCenter]
        if (!fromSelection.value) fromSelection.value = { ...resolvedCenter }
        syncUrl()
        return
      }
      await loadScholarNetwork(candidates[0]!.id)
    } finally {
      if (egoAbortController === probeController) egoAbortController = null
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

  const qTeam = parseQueryString(route.query.team)
  const validTeamParam = qTeam && isValidUuid(qTeam) ? qTeam : null

  // Read both canonical and legacy query params
  const qLens = parseQueryString(route.query.lens)
  const qLegacyMode = parseQueryString(route.query.mode)
  if (qLens === 'ego' || qLens === 'path' || qLens === 'landscape') {
    lens.value = qLens
  } else if (qLegacyMode === 'path') {
    lens.value = 'path'
  } else if (qLegacyMode === 'overview' || validTeamParam) {
    lens.value = 'landscape'
  } else if (qLegacyMode === 'scholar') {
    lens.value = 'ego'
  }

  const qGranularity = parseQueryString(route.query.granularity)
  if (qGranularity === 'coarse' || qGranularity === 'standard' || qGranularity === 'fine') {
    teamGranularity.value = qGranularity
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
  if (Number.isInteger(qHops) && qHops >= 1 && qHops <= 6) {
    maxHops.value = qHops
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

  await nextTick()
  if (isUnmounted) return

  void hydrateScopeLabelsFromUrl()

  if (lens.value === 'landscape') {
    if (validTeamParam) {
      activeTeamId.value = validTeamParam
      isBootstrapping = false
      const loaded = await loadTeamsSuperGraph({ preserveActiveTeam: true })
      if (!isUnmounted && activeTeamId.value === validTeamParam) {
        if (loaded) {
          await openTeamDetail(validTeamParam, { skipUrlSync: true })
        } else {
          teamDetailError.value =
            teamsError.value ?? new PublicApiError('未能加载团队超图，请重试。')
        }
      }
    } else {
      isBootstrapping = false
      void loadTeamsSuperGraph()
    }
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
    if (
      fromSelection.value &&
      toSelection.value &&
      fromSelection.value.id !== toSelection.value.id
    ) {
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
  teamsAbortController?.abort()
  teamSearchAbortController?.abort()
  teamDetailAbortController?.abort()
  egoAbortController?.abort()
  pathAbortController?.abort()
  pathContextAbortController?.abort()
  egoReqSeq += 1
  teamsReqSeq += 1
  teamSearchReqSeq += 1
  teamDetailReqSeq += 1
  superGraphBuildSeq += 1
  pathReqSeq += 1
  pathContextReqSeq += 1
  evidenceReqSeq += 1
  if (teamSearchDebounceTimer) clearTimeout(teamSearchDebounceTimer)
  if (egoLimitDebounceTimer) clearTimeout(egoLimitDebounceTimer)
  if (teamDetailLimitDebounceTimer) clearTimeout(teamDetailLimitDebounceTimer)
  if (pathContextLimitDebounceTimer) clearTimeout(pathContextLimitDebounceTimer)
  if (pathHopsDebounceTimer) clearTimeout(pathHopsDebounceTimer)
  window.removeEventListener('keydown', onGlobalKeydown)
  disposeGraphWorker()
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
        :popular-orgs="popularOrgs"
        :active-org-id="scope.orgId"
        :teams-data="teamsResponse"
        :all-teams="allMergedTeams"
        :team-color-by-id="teamColorById"
        :visible-team-id-set="visibleTeamStats.visibleIds"
        :matched-team-ids="matchedTeamIds"
        :team-search-query="teamSearchQuery"
        :team-search-loading="teamSearchLoading"
        :team-sort-by="teamSortBy"
        :active-category-key="activeCategoryKey"
        :active-category-label="activeCategoryLabel"
        :teams-loading="teamsLoading"
        :teams-error="teamsError"
        :active-team-id="activeTeamId"
        :team-detail="teamDetailResponse"
        :team-detail-color-by-id="teamDetailColorById"
        :team-detail-loading="teamDetailLoading"
        :team-detail-error="teamDetailError"
        :highlight-bridges="detailHighlightBridges"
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
        @select-org-chip="onUpdateOrg"
        @update:team-search-query="onUpdateTeamSearchQuery"
        @update:team-sort-by="teamSortBy = $event"
        @clear-category-filter="activeCategoryKey = null"
        @select-team="onSidebarSelectTeam"
        @open-team-detail="openTeamDetail($event)"
        @exit-team-detail="exitTeamDetail"
        @retry-teams="loadTeamsSuperGraph({ force: true })"
        @retry-team-detail="activeTeamId && openTeamDetail(activeTeamId, { force: true })"
        @update:highlight-bridges="detailHighlightBridges = $event"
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
            :focused-hop-index="lens === 'path' ? focusedHopIndex : null"
            :render-edge-labels="lens === 'path'"
            :min-team-size="isLevel0Landscape ? minTeamSize : null"
            :max-display-teams="isLevel0Landscape ? maxDisplayTeams : null"
            :min-edge-weight="activeMinEdgeWeightProp"
            :backbone-only="activeBackboneOnlyProp"
            :chord-mode="activeChordModeProp"
            :color-by="activeColorByProp"
            :active-category-key="activeCategoryKey"
            :node-scale="nodeScale"
            :label-density-mode="labelDensityMode"
            :highlight-bridges="isLevel1TeamDetail ? detailHighlightBridges : false"
            :pinned-node-ids="pinnedNodeIds"
            @node-click="onCanvasNodeClick"
            @node-dblclick="onCanvasNodeDblclick"
            @node-hover="canvasHoveredNodeId = $event"
            @edge-click="openEdgeEvidenceDrawer"
            @stage-click="onCanvasStageClick"
          >
            <!-- Top-Left HUD: Honest Scale Badge / Level 1 Breadcrumb / Ego Trail -->
            <template #hud-top-left>
              <div class="flex flex-col items-start gap-1.5 pr-36">
                <!-- Level 0 Team Super-Graph Scale Pill -->
                <div
                  v-if="isLevel0Landscape && level0ScaleBadgeSummary"
                  class="flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] border border-hairline bg-surface/94 px-3 py-1.5 text-[12px] font-medium text-ink shadow-xs backdrop-blur tabular-nums"
                >
                  <span>{{ level0ScaleBadgeSummary }}</span>
                  <button
                    type="button"
                    class="inline-flex cursor-pointer items-center rounded-[var(--radius-xs)] border border-brand/30 bg-brand-soft/75 px-1.5 py-0.5 text-[11px] font-semibold text-brand-ink transition-colors hover:border-brand/50 hover:bg-brand-soft"
                    :title="
                      teamsResponse && visibleTeamStats.visibleIds.size < teamsResponse.total_teams
                        ? '打开图谱参数调优，可自由展开更多团队或切换全部跨团连线'
                        : '打开图谱参数调优'
                    "
                    @click="onTuningOpenChange(!tuningOpen)"
                  >
                    {{
                      teamsResponse && visibleTeamStats.visibleIds.size < teamsResponse.total_teams
                        ? '展开更多 / 调参'
                        : '调参'
                    }}
                  </button>
                  <span
                    v-if="teamsResponse"
                    :class="[
                      'tag h-[18px] px-1.5 text-[10.5px]',
                      teamsResponse.source === 'atlas' ? 'tag-brand' : 'tag-neutral',
                    ]"
                  >
                    {{ teamsResponse.source === 'atlas' ? '离线星图' : '实时聚类' }}
                  </span>
                  <span
                    v-if="granularityPillLabel"
                    class="tag tag-info h-[18px] px-1.5 text-[10.5px]"
                  >
                    {{ granularityPillLabel }}
                  </span>
                  <button
                    v-if="tinySliceShortcutTeam"
                    type="button"
                    class="inline-flex cursor-pointer items-center gap-1 rounded-[var(--radius-xs)] border border-brand/35 bg-brand-soft px-2 py-0.5 text-[11px] font-semibold text-brand-ink transition-colors hover:bg-brand-soft/80"
                    @click="openTeamDetail(tinySliceShortcutTeam.team_id)"
                  >
                    <span>直接查看团队成员</span>
                    <ArrowRight class="h-3 w-3" aria-hidden="true" />
                  </button>
                </div>

                <!-- Level 1 Team Internal Breadcrumb Bar -->
                <div
                  v-else-if="isLevel1TeamDetail"
                  class="flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] border border-hairline bg-surface/96 px-3 py-1.5 text-[12px] text-ink shadow-xs backdrop-blur"
                >
                  <button
                    type="button"
                    class="inline-flex cursor-pointer items-center gap-1 border-0 bg-transparent p-0 font-semibold text-brand hover:underline"
                    @click="exitTeamDetail"
                  >
                    <ArrowLeft class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                    <span>
                      返回全部 {{ formatNumber(teamsResponse?.total_teams ?? allMergedTeams.length) }} 个团队超图
                    </span>
                  </button>

                  <template v-if="teamDetailResponse">
                    <span class="h-3.5 w-px bg-hairline" aria-hidden="true" />
                    <span class="font-semibold text-ink">
                      {{ teamDetailResponse.team.title }}
                    </span>
                    <span class="text-ink-secondary tabular-nums">
                      {{ formatNumber(teamDetailResponse.team.member_count) }} 人
                      <template v-if="teamDetailResponse.team.primary_topic">
                        · {{ teamDetailResponse.team.primary_topic.name }}
                      </template>
                      · {{ formatNumber(teamDetailResponse.team.paper_count) }} 篇合著
                    </span>
                    <span
                      v-if="teamDetailResponse.truncated"
                      class="tag tag-neutral h-[18px] px-1.5 text-[10.5px] tabular-nums"
                    >
                      已展示核心 {{ formatNumber(teamDetailResponse.displayed_members) }} /
                      {{ formatNumber(teamDetailResponse.team.member_count) }} 位成员
                    </span>
                  </template>
                </div>

                <!-- Ego / Path Scale Pill -->
                <div
                  v-else-if="scaleBadgeText"
                  class="rounded-[var(--radius-sm)] border border-hairline bg-surface/94 px-3 py-1.5 text-[12px] font-medium text-ink shadow-xs backdrop-blur tabular-nums"
                >
                  {{ scaleBadgeText }}
                </div>

                <!-- Ego Browsing Trail -->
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

            <!-- Top-Right HUD: Progressive-Disclosure Continuous Tuning Trigger & Popover -->
            <template #hud-top-right>
              <CoauthorTuningPopover
                :open="tuningOpen"
                :mode="tuningPanelMode"
                :is-customized="isTuningCustomized"
                :granularity="teamGranularity"
                :min-team-size="minTeamSize"
                :max-display-teams="maxDisplayTeams"
                :max-display-teams-upper="2000"
                :team-min-edge-weight="teamMinEdgeWeight"
                :team-backbone-only="teamBackboneOnly"
                :team-color-mode="teamColorMode"
                :default-team-color-by="superGraphResult?.defaultColorBy ?? (scope.orgId ? 'topic' : 'org')"
                :team-detail-limit="teamDetailLimit"
                :detail-min-edge-weight="detailMinEdgeWeight"
                :detail-backbone-only="detailBackboneOnly"
                :highlight-bridges="detailHighlightBridges"
                :detail-color-mode="detailColorMode"
                :ego-limit="egoLimit"
                :ego-min-edge-weight="egoMinEdgeWeight"
                :ego-chord-mode="egoChordMode"
                :ego-layout-mode="egoLayoutMode"
                :ego-color-mode="egoColorMode"
                :path-max-hops="maxHops"
                :show-path-context="showPathContext"
                :path-context-limit="pathContextLimit"
                :node-scale="nodeScale"
                :label-density-mode="labelDensityMode"
                @update:open="onTuningOpenChange"
                @reset-defaults="onResetTuningDefaults"
                @update:granularity="onUpdateGranularity"
                @update:min-team-size="onUpdateMinTeamSize"
                @update:max-display-teams="onUpdateMaxDisplayTeams"
                @update:team-min-edge-weight="teamMinEdgeWeight = $event"
                @update:team-backbone-only="onUpdateTeamBackboneOnly"
                @update:team-color-mode="onUpdateTeamColorMode"
                @update:team-detail-limit="onUpdateTeamDetailLimit"
                @update:detail-min-edge-weight="detailMinEdgeWeight = $event"
                @update:detail-backbone-only="detailBackboneOnly = $event"
                @update:highlight-bridges="detailHighlightBridges = $event"
                @update:detail-color-mode="onUpdateDetailColorMode"
                @update:ego-limit="onUpdateEgoLimit"
                @update:ego-min-edge-weight="egoMinEdgeWeight = $event"
                @update:ego-chord-mode="egoChordMode = $event"
                @update:ego-layout-mode="onUpdateEgoLayoutMode"
                @update:ego-color-mode="onUpdateEgoColorMode"
                @update:path-max-hops="onUpdateMaxHops"
                @update:show-path-context="onTogglePathContext($event)"
                @update:path-context-limit="onUpdatePathContextLimit"
                @update:node-scale="nodeScale = $event"
                @update:label-density-mode="labelDensityMode = $event"
              />
            </template>

            <!-- Bottom-Left HUD: Interactive Legend Strip & Contextual Toggles -->
            <template #hud-bottom-left>
              <div
                v-if="!activeEmpty"
                class="flex flex-wrap items-center gap-1.5 rounded-[var(--radius-sm)] border border-hairline bg-surface/94 px-2.5 py-1.5 text-[11.5px] text-ink-secondary shadow-xs backdrop-blur"
              >
                <!-- Level 0 Interactive Semantic Legend Chips -->
                <template v-if="isLevel0Landscape">
                  <span class="mr-0.5 text-[11px] font-medium text-ink-muted">
                    {{
                      effectiveTeamColorBy === 'topic'
                        ? '主学科'
                        : effectiveTeamColorBy === 'bridge'
                          ? '跨团桥梁度'
                          : '主机构'
                    }}：
                  </span>
                  <button
                    v-for="item in activeLegendItems.slice(0, 8)"
                    :key="item.key"
                    type="button"
                    :title="`${item.label}（${item.count} 个团队 · ${formatNumber(item.scholarCount)} 位学者）`"
                    :class="[
                      'inline-flex max-w-[132px] cursor-pointer items-center gap-1 rounded-[var(--radius-xs)] border px-1.5 py-0.5 text-[11px] transition-colors',
                      activeCategoryKey === item.key
                        ? 'border-brand/45 bg-brand-soft font-semibold text-brand-ink'
                        : activeCategoryKey !== null
                          ? 'border-transparent bg-transparent text-ink-muted opacity-65 hover:opacity-100'
                          : 'border-transparent bg-transparent text-ink-secondary hover:border-hairline hover:bg-canvas hover:text-ink',
                    ]"
                    @click="onToggleCategoryLegend(item.key)"
                  >
                    <span
                      class="h-2 w-2 shrink-0 rounded-full"
                      :style="{ backgroundColor: item.color }"
                      aria-hidden="true"
                    />
                    <span class="truncate">{{ item.label }}</span>
                  </button>
                  <button
                    v-if="activeCategoryKey"
                    type="button"
                    class="inline-flex cursor-pointer items-center gap-0.5 rounded-[var(--radius-xs)] border border-hairline bg-canvas px-1.5 py-0.5 text-[10.5px] font-medium text-brand hover:border-brand/35"
                    @click="activeCategoryKey = null"
                  >
                    <X class="h-2.5 w-2.5" />
                    <span>全部</span>
                  </button>
                </template>

                <!-- Level 1 Team Internal Legend + Bridge Highlight Toggle -->
                <template v-else-if="isLevel1TeamDetail">
                  <span class="mr-0.5 text-[11px] font-medium text-ink-muted">
                    {{ detailColorMode === 'org' ? '所属机构' : '内部子群' }}：
                  </span>
                  <button
                    v-for="item in activeLegendItems.slice(0, 6)"
                    :key="item.key"
                    type="button"
                    :class="[
                      'inline-flex max-w-[120px] cursor-pointer items-center gap-1 rounded-[var(--radius-xs)] border px-1.5 py-0.5 text-[11px] transition-colors',
                      activeCategoryKey === item.key
                        ? 'border-brand/45 bg-brand-soft font-semibold text-brand-ink'
                        : activeCategoryKey !== null
                          ? 'border-transparent bg-transparent text-ink-muted opacity-65 hover:opacity-100'
                          : 'border-transparent bg-transparent text-ink-secondary hover:border-hairline hover:bg-canvas hover:text-ink',
                    ]"
                    @click="onToggleCategoryLegend(item.key)"
                  >
                    <span
                      class="h-2 w-2 shrink-0 rounded-full"
                      :style="{ backgroundColor: item.color }"
                      aria-hidden="true"
                    />
                    <span class="truncate">{{ item.label }}</span>
                  </button>

                  <template v-if="(teamDetailGraphResult?.stats.bridgeScholarCount ?? 0) > 0">
                    <span class="h-3.5 w-px bg-hairline" aria-hidden="true" />
                    <button
                      type="button"
                      :class="[
                        'inline-flex cursor-pointer items-center gap-1 rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11px] font-medium tabular-nums transition-colors',
                        detailHighlightBridges
                          ? 'border-amber-700/35 bg-amber-50 text-amber-900'
                          : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
                      ]"
                      @click="detailHighlightBridges = !detailHighlightBridges"
                    >
                      <Sparkles class="h-3 w-3" aria-hidden="true" />
                      <span>对外桥梁 ({{ teamDetailGraphResult?.stats.bridgeScholarCount }})</span>
                    </button>
                  </template>
                </template>

                <!-- Ego Legend + Layout Switch -->
                <template v-else-if="lens === 'ego'">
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
                <template v-else>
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
                    @click="onTogglePathContext()"
                  >
                    <Loader2 v-if="pathContextLoading" class="h-3 w-3 animate-spin" />
                    <Layers v-else class="h-3 w-3" />
                    <span>显示沿途关联圈</span>
                  </button>
                </template>
              </div>
            </template>

            <!-- Floating Bottom-Right Inspector Cards + Path Empty Overlay -->
            <template
              v-if="
                selectedTeamSummary ||
                selectedNodeAttrs ||
                (lens === 'path' && activeEmpty && !pathLoading)
              "
              #overlay
            >
              <!-- Floating Bottom-Right Team Inspector Card (Level 0) -->
              <div
                v-if="selectedTeamSummary"
                class="pointer-events-auto absolute right-4 bottom-16 z-25 flex max-h-[calc(100%-5.25rem)]"
              >
                <TeamInspectorCard
                  :team="selectedTeamSummary"
                  :accent-color="selectedTeamAccentColor"
                  :partner-teams="selectedTeamPartners"
                  @close="selectedNodeId = null"
                  @open-team-detail="openTeamDetail($event)"
                  @focus-scholar="focusScholarInEgo"
                  @open-team-edge-evidence="openTeamEdgeEvidenceDrawer"
                />
              </div>

              <!-- Floating Bottom-Right Scholar Inspector Card (Level 1 / Ego / Path) -->
              <div
                v-else-if="selectedNodeAttrs"
                class="pointer-events-auto absolute right-4 bottom-16 z-25 max-h-[calc(100%-5.25rem)] overflow-y-auto"
              >
                <ScholarInspectorCard
                  :node="selectedNodeAttrs"
                  :lens="lens"
                  :center-scholar="centerSelection"
                  :center-affiliation="egoResponse?.center_scholar.affiliation ?? null"
                  :connected-to-center-weight="selectedConnectedToCenterWeight"
                  :bridge-teams="selectedScholarBridgeTeams"
                  @close="selectedNodeId = null"
                  @set-center="focusScholarInEgo"
                  @find-path-from-center="onInspectorFindPathFromCenter"
                  @set-path-origin="onInspectorSetPathOrigin"
                  @jump-to-team="openTeamDetail($event)"
                  @open-evidence="openEdgeEvidenceDrawer"
                />
              </div>

              <!-- Path Disconnected / Unqueried Empty State Overlay -->
              <div
                v-if="lens === 'path' && activeEmpty && !pathLoading"
                class="pointer-events-auto flex h-full w-full items-center justify-center p-6"
              >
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

    <!-- Unified Slide-Over Paper Evidence Drawer (Individual Scholar Edges & Cross-Team Edges) -->
    <SlideDrawer
      :open="evidence.open"
      :title="
        evidence.sourceName && evidence.targetName
          ? `${evidence.sourceName} ↔ ${evidence.targetName}`
          : '共同署名成果证据'
      "
      :subtitle="
        evidence.total !== null
          ? evidence.kind === 'team-edge'
            ? `跨团队权威核对合著论文 · 查询时刻共 ${formatNumber(evidence.total)} 篇`
            : `权威核对共同署名成果 · 查询时刻共 ${formatNumber(evidence.total)} 篇`
          : evidence.kind === 'team-edge'
            ? `跨团队合著强度 ${evidence.expectedWeight} 篇`
            : `合作强度 ${evidence.expectedWeight} 篇`
      "
      width="lg"
      @close="onEvidenceDrawerOpenChange(false)"
      @update:open="onEvidenceDrawerOpenChange($event)"
    >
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

      <div
        v-if="evidence.staleNotice"
        class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-4 text-[13px] text-ink-secondary"
        role="status"
      >
        {{ evidence.staleNotice }}
      </div>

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

      <div
        v-else-if="evidence.loading"
        class="flex items-center justify-center gap-2 py-12 text-[13px] text-ink-secondary"
        role="status"
      >
        <Loader2 class="h-4 w-4 animate-spin text-brand" />
        <span>
          {{
            evidence.kind === 'team-edge'
              ? '正在核对跨团队合著论文证据…'
              : '正在核对共同署名论文证据…'
          }}
        </span>
      </div>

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
