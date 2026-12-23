<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import type { EChartsOption } from 'echarts'
import {
  ArrowRight,
  ArrowUpDown,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  FileText,
  GitBranch,
  RefreshCw,
  SlidersHorizontal,
  User,
  X,
} from '@lucide/vue'
import EChartPanel from './components/EChartPanel.vue'
import EntityPicker from './components/EntityPicker.vue'
import EvidenceDrawer from './components/EvidenceDrawer.vue'
import ScholarPicker from './components/ScholarPicker.vue'
import InfoTip from '../../shared/ui/InfoTip.vue'
import { useScopeStore, parseDataScope } from '../../shared/scope'
import {
  PublicApiError,
  getCollaborationGraph,
  getShortestPath,
} from './public-api'
import { isViewRebuildingError, userFacingError } from './public-errors'
import {
  dataScopeLabels,
  formatDateTime,
  formatNumber,
  formatShortVersion,
  shortUuid,
} from './public-format'
import {
  buildGraphQuery,
  defaultGraphForm,
  graphFormErrors,
} from './public-query'
import type { GraphFormState } from './public-query'
import type {
  DataScope,
  GraphQuery,
  GraphResult,
  PathResult,
  ScholarSelection,
} from './public-types'

const PATH_NODE_PAGE_SIZE = 50
const route = useRoute()
const scopeStore = useScopeStore()

const form = reactive<GraphFormState>(defaultGraphForm())
const graph = ref<GraphResult | null>(null)
const appliedGraphQuery = ref<GraphQuery | null>(null)
const graphLoading = ref(false)
const graphError = ref<PublicApiError | null>(null)
const graphValidationError = ref('')
const pathResult = ref<PathResult | null>(null)
const pathError = ref<PublicApiError | null>(null)
const pathLoading = ref(false)
const sourceSelection = ref<ScholarSelection | null>(null)
const targetSelection = ref<ScholarSelection | null>(null)
const focusPathOnly = ref(true)
const pathNodePage = ref(0)
const panelOpen = ref(true)
const filtersExpanded = ref(false)
const selectedNode = ref<{ id: string; name: string; degree: number } | null>(null)
const evidenceOpen = ref(false)
const evidenceEdge = ref<{
  sourceId: string
  targetId: string
  sourceName: string
  targetName: string
} | null>(null)
let graphRequest = 0
let pathRequest = 0

const scopeChoices: DataScope[] = ['real', 'simulated', 'mixed']

const graphFiltersDirty = computed(() => {
  if (!graph.value || !appliedGraphQuery.value) return false
  return JSON.stringify(buildGraphQuery(form)) !== JSON.stringify(appliedGraphQuery.value)
})
const graphNodes = computed(() => graph.value?.nodes ?? [])
const graphOmitted = computed(
  () => Boolean(pathResult.value?.found && pathResult.value.graph_omitted),
)
const graphNameMap = computed(() => {
  const names = new Map<string, string>()
  for (const node of graph.value?.nodes ?? []) names.set(node.id, node.name)
  for (const node of pathResult.value?.display_graph?.nodes ?? []) names.set(node.id, node.name)
  if (sourceSelection.value) names.set(sourceSelection.value.id, sourceSelection.value.name)
  if (targetSelection.value) names.set(targetSelection.value.id, targetSelection.value.name)
  return names
})

const displayGraph = computed<GraphResult | null>(() => {
  const path = pathResult.value
  const base =
    path?.found && !path.graph_omitted ? (path.display_graph ?? graph.value) : graph.value
  if (path?.found && path.graph_omitted) return null
  if (!base) return null
  if (!path?.found || !path.ordered_scholar_ids.length) return base

  const nodeMap = new Map(base.nodes.map((node) => [node.id, node]))
  const edgeMap = new Map(base.edges.map((edge) => [pairKey(edge.source_id, edge.target_id), edge]))

  for (const id of path.ordered_scholar_ids) {
    if (!nodeMap.has(id)) {
      const deg = path.edges.filter((edge) => edge.source_id === id || edge.target_id === id).length
      nodeMap.set(id, {
        id,
        name: graphNameMap.value.get(id) ?? `学者 ${shortUuid(id)}`,
        degree: Math.max(1, deg),
      })
    }
  }
  for (const edge of path.edges) {
    const key = pairKey(edge.source_id, edge.target_id)
    if (!edgeMap.has(key)) {
      edgeMap.set(key, {
        source_id: edge.source_id,
        target_id: edge.target_id,
        weight: Math.max(1, edge.evidence_total),
      })
    }
  }

  if (focusPathOnly.value && base.nodes.length > 36) {
    const pathSet = new Set(path.ordered_scholar_ids)
    const neighborIds = new Set<string>(pathSet)
    const focusedEdges = [...edgeMap.values()].filter((edge) => {
      const touchesPath = pathSet.has(edge.source_id) || pathSet.has(edge.target_id)
      if (touchesPath && neighborIds.size < 28) {
        neighborIds.add(edge.source_id)
        neighborIds.add(edge.target_id)
      }
      return neighborIds.has(edge.source_id) && neighborIds.has(edge.target_id)
    })
    const focusedNodes = [...neighborIds]
      .map((id) => nodeMap.get(id))
      .filter((node): node is NonNullable<typeof node> => Boolean(node))
    return {
      ...base,
      nodes: focusedNodes,
      edges: focusedEdges,
    }
  }

  return {
    ...base,
    nodes: [...nodeMap.values()],
    edges: [...edgeMap.values()],
  }
})

const graphForSummary = computed(() => displayGraph.value ?? graph.value)
const chartEmpty = computed(() => graphOmitted.value || !displayGraph.value?.nodes.length)
const chartEmptyText = computed(() =>
  graphOmitted.value
    ? '最短路径超过 200 位学者，按规范不绘制截断路径图；请在左侧查看路径与逐边证据列表。'
    : '当前筛选条件下没有可展示的合作网络数据。',
)
const canQueryPath = computed(
  () =>
    Boolean(
      graph.value && appliedGraphQuery.value && sourceSelection.value && targetSelection.value,
    ) &&
    !graphFiltersDirty.value &&
    !pathLoading.value,
)
const activeDataVersion = computed(
  () => pathResult.value?.data_version ?? graph.value?.data_version ?? null,
)
const evidenceDataVersion = computed(() =>
  activeDataVersion.value === null ? null : String(activeDataVersion.value),
)
const pathNodePageCount = computed(() =>
  Math.max(1, Math.ceil((pathResult.value?.ordered_scholar_ids.length ?? 0) / PATH_NODE_PAGE_SIZE)),
)
const pagedPathNodes = computed(() => {
  const start = pathNodePage.value * PATH_NODE_PAGE_SIZE
  return (pathResult.value?.ordered_scholar_ids ?? []).slice(start, start + PATH_NODE_PAGE_SIZE)
})

function scopeLabel(scope: string): string {
  return dataScopeLabels[scope as DataScope] ?? scope
}

function setYear(field: 'yearFrom' | 'yearTo', event: Event) {
  const input = event.target as HTMLInputElement
  const raw = input.value.trim()
  form[field] = raw === '' ? null : Number(raw)
}

function pairKey(left: string, right: string): string {
  return left.localeCompare(right) <= 0 ? `${left}|${right}` : `${right}|${left}`
}

function scholarName(id: string): string {
  return graphNameMap.value.get(id) ?? `学者 ${shortUuid(id)}`
}

function clearPath() {
  pathRequest += 1
  pathLoading.value = false
  pathError.value = null
  pathResult.value = null
  pathNodePage.value = 0
  closeEvidence()
}

function invalidateGraph(error: PublicApiError | null) {
  graph.value = null
  appliedGraphQuery.value = null
  graphError.value = error
  selectedNode.value = null
  clearPath()
  if (error) {
    sourceSelection.value = null
    targetSelection.value = null
  }
}

function buildChartOption(value: GraphResult, path: PathResult | null): EChartsOption {
  const duplicates = new Map<string, number>()
  for (const node of value.nodes) {
    duplicates.set(node.name, (duplicates.get(node.name) ?? 0) + 1)
  }
  const chartName = new Map<string, string>()
  for (const node of value.nodes) {
    chartName.set(
      node.id,
      (duplicates.get(node.name) ?? 0) > 1 ? `${node.name}（${shortUuid(node.id)}）` : node.name,
    )
  }
  const pathNodeIds = new Set(path?.found ? path.ordered_scholar_ids : [])
  const pathEdgeKeys = new Set(
    path?.found ? path.edges.map((edge) => pairKey(edge.source_id, edge.target_id)) : [],
  )
  const pathEdgeEvidence = new Map(
    path?.found
      ? path.edges.map((edge) => [pairKey(edge.source_id, edge.target_id), edge.evidence_total])
      : [],
  )
  const pathActive = pathNodeIds.size > 0
  const focusedMode = pathActive && focusPathOnly.value && value.nodes.length <= 32
  const showAllLabels = !pathActive && value.nodes.length <= 22

  // Put shortest-path nodes FIRST so ECharts hideOverlap ALWAYS prioritizes path labels over background nodes
  const orderedNodes = [...value.nodes].sort((a, b) => {
    const aPath = pathNodeIds.has(a.id) ? 0 : 1
    const bPath = pathNodeIds.has(b.id) ? 0 : 1
    return aPath - bPath || b.degree - a.degree
  })

  const nodes = orderedNodes.map((node) => {
    const onPath = pathNodeIds.has(node.id)
    const baseSize =
      value.nodes.length > 80
        ? 10 + Math.sqrt(Math.max(node.degree, 0)) * 2.1
        : 15 + Math.sqrt(Math.max(node.degree, 0)) * 3.6
    return {
      name: chartName.get(node.id) ?? node.name,
      nodeId: node.id,
      rawName: node.name,
      value: node.degree,
      z: onPath ? 10 : 2,
      symbolSize: Math.min(44, onPath ? Math.max(26, baseSize + 9) : baseSize),
      itemStyle: {
        color: onPath ? '#ea580c' : pathActive ? '#9bb8ac' : '#0f5142',
        borderColor: onPath ? '#fff7ed' : '#ffffff',
        borderWidth: onPath ? 3 : 1.5,
        shadowBlur: onPath ? 14 : 0,
        shadowColor: onPath ? 'rgba(234, 88, 12, 0.45)' : 'transparent',
        opacity: pathActive && !onPath ? 0.48 : 1,
      },
      label: {
        show: showAllLabels || onPath,
        position: (onPath ? 'top' : 'bottom') as 'top' | 'bottom',
        distance: onPath ? 12 : 7,
        color: onPath ? '#9a3412' : '#111816',
        fontWeight: onPath ? 700 : 500,
        fontSize: onPath ? 12 : 10.5,
        backgroundColor: onPath ? 'rgba(255, 247, 237, 0.96)' : 'rgba(255, 255, 255, 0.85)',
        padding: onPath ? [3, 6] : [1, 4],
        borderRadius: 4,
      },
    }
  })

  const links = value.edges.map((edge) => {
    const isPath = pathEdgeKeys.has(pairKey(edge.source_id, edge.target_id))
    const evidenceTotal =
      pathEdgeEvidence.get(pairKey(edge.source_id, edge.target_id)) ?? edge.weight
    return {
      source: chartName.get(edge.source_id) ?? edge.source_id,
      target: chartName.get(edge.target_id) ?? edge.target_id,
      sourceId: edge.source_id,
      targetId: edge.target_id,
      isPath,
      evidenceTotal,
      value: edge.weight,
      label: isPath
        ? {
            show: true,
            position: 'middle' as const,
            distance: 8,
            formatter: `${evidenceTotal} 篇`,
            color: '#9a3412',
            fontSize: 11,
            fontWeight: 700,
            backgroundColor: 'rgba(255, 247, 237, 0.96)',
            padding: [2, 6],
            borderRadius: 4,
          }
        : undefined,
      lineStyle: {
        color: isPath ? '#ea580c' : '#8cb0a2',
        width: isPath ? 4 : Math.min(3, 1.4 + Math.sqrt(edge.weight) * 0.35),
        opacity: isPath ? 1 : pathActive ? 0.25 : 0.65,
        curveness: focusedMode && isPath ? 0.12 : 0.08,
      },
    }
  })

  return {
    aria: { enabled: true },
    tooltip: {
      trigger: 'item',
      formatter: (params: unknown) => {
        const p = params as { dataType?: string; name?: string; data?: Record<string, unknown> }
        if (p.dataType === 'edge' && p.data) {
          return `<strong>合作关系</strong><br/>${p.data.source} ↔ ${p.data.target}<br/>合作论文：${p.data.evidenceTotal ?? p.data.value} 篇（点击查看证据）`
        }
        if (p.dataType === 'node' && p.data) {
          return `<strong>${p.name}</strong><br/>合作学者数：${p.data.value}（点击查看快捷操作）`
        }
        return ''
      },
    },
    animationDurationUpdate: 350,
    series: [
      {
        type: 'graph',
        layout: 'force',
        roam: true,
        zoom: value.nodes.length > 80 ? 0.72 : focusedMode ? 0.82 : 0.92,
        draggable: true,
        left: panelOpen.value ? 360 : 56,
        right: 56,
        top: 112,
        bottom: 72,
        selectedMode: false,
        data: nodes,
        links,
        edgeSymbol: ['none', 'none'],
        edgeLabel: {
          show: false,
          position: 'middle',
          fontSize: 11,
        },
        label: {
          show: false,
          position: 'top',
          distance: 6,
          formatter: '{b}',
          fontSize: 11,
          color: '#111816',
        },
        labelLayout: { hideOverlap: true, moveOverlap: 'shiftY' },
        lineStyle: { curveness: 0.08, color: '#8cb0a2', opacity: 0.65 },
        emphasis: {
          focus: 'adjacency',
          lineStyle: { width: 3.6 },
          label: { show: true },
        },
        force: {
          repulsion:
            value.nodes.length > 80
              ? 135
              : focusedMode
                ? 650
                : value.nodes.length <= 16
                  ? 420
                  : 290,
          edgeLength: value.nodes.length > 80 ? [50, 96] : focusedMode ? [175, 240] : [100, 165],
          gravity: value.nodes.length > 80 ? 0.16 : 0.05,
        },
      },
    ],
  }
}

const chartOption = computed<EChartsOption | null>(() => {
  if (graphOmitted.value || !displayGraph.value?.nodes.length) return null
  return buildChartOption(displayGraph.value, pathResult.value)
})

function onGraphClick(payload: unknown) {
  const event = payload as { dataType?: string; data?: Record<string, unknown> } | null
  const data = event?.data
  if (!data) return
  if (typeof data.sourceId === 'string' && typeof data.targetId === 'string') {
    openEvidence(data.sourceId, data.targetId)
    return
  }
  if (typeof data.nodeId === 'string') {
    selectedNode.value = {
      id: data.nodeId,
      name: typeof data.rawName === 'string' ? data.rawName : scholarName(data.nodeId),
      degree: typeof data.value === 'number' ? data.value : 0,
    }
  }
}

function setSelectedAs(role: 'source' | 'target') {
  if (!selectedNode.value) return
  const pick = { id: selectedNode.value.id, name: selectedNode.value.name }
  if (role === 'source') sourceSelection.value = pick
  else targetSelection.value = pick
  panelOpen.value = true
}

function openEvidence(sourceId: string, targetId: string) {
  if (activeDataVersion.value === null) return
  evidenceEdge.value = {
    sourceId,
    targetId,
    sourceName: scholarName(sourceId),
    targetName: scholarName(targetId),
  }
  evidenceOpen.value = true
}

function closeEvidence() {
  evidenceOpen.value = false
  evidenceEdge.value = null
}

async function loadGraph() {
  if (graphLoading.value) return
  const errors = graphFormErrors(form)
  graphValidationError.value = errors.join(' ')
  if (errors.length) return
  const query = buildGraphQuery(form)
  const sequence = ++graphRequest
  graphLoading.value = true
  invalidateGraph(null)
  try {
    const response = await getCollaborationGraph(query)
    if (sequence !== graphRequest) return
    graph.value = response
    appliedGraphQuery.value = query
  } catch (cause) {
    if (sequence !== graphRequest) return
    invalidateGraph(
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause)),
    )
  } finally {
    if (sequence === graphRequest) graphLoading.value = false
  }
}

async function queryPath() {
  if (!canQueryPath.value || !graph.value || !appliedGraphQuery.value) return
  const source = sourceSelection.value
  const target = targetSelection.value
  if (!source || !target) return
  const sequence = ++pathRequest
  pathLoading.value = true
  pathError.value = null
  pathResult.value = null
  pathNodePage.value = 0
  closeEvidence()
  try {
    const response = await getShortestPath(source.id, target.id, {
      ...appliedGraphQuery.value,
      data_version: String(graph.value.data_version),
    })
    if (sequence !== pathRequest) return
    pathResult.value = response
  } catch (cause) {
    if (sequence !== pathRequest) return
    const error =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
    if (isViewRebuildingError(error)) invalidateGraph(error)
    else pathError.value = error
  } finally {
    if (sequence === pathRequest) pathLoading.value = false
  }
}

function swapScholars() {
  const previous = sourceSelection.value
  sourceSelection.value = targetSelection.value
  targetSelection.value = previous
}

// Sync global topbar ScopeSwitch <-> Coauthor form
watch(
  () => scopeStore.dataScope,
  (next) => {
    if (form.dataScope !== next) {
      form.dataScope = next
      sourceSelection.value = null
      targetSelection.value = null
      void loadGraph()
    }
  },
)

watch(
  () => form.dataScope,
  (nextScope, prevScope) => {
    if (scopeStore.dataScope !== nextScope) {
      scopeStore.setScope(nextScope)
    }
    if (prevScope && nextScope !== prevScope) {
      sourceSelection.value = null
      targetSelection.value = null
    }
  },
)

watch([sourceSelection, targetSelection], clearPath)

watch(
  form,
  () => {
    if (graphFiltersDirty.value) clearPath()
  },
  { deep: true },
)

watch(
  () => pathResult.value?.ordered_scholar_ids.length ?? 0,
  () => {
    pathNodePage.value = 0
  },
)

onMounted(() => {
  const scopeParam = parseDataScope(route.query.data_scope)
  if (scopeParam) {
    form.dataScope = scopeParam
    scopeStore.setScope(scopeParam)
  } else {
    form.dataScope = scopeStore.dataScope
  }
  const initialScholarId = typeof route.query.scholar_id === 'string' ? route.query.scholar_id : ''
  const initialScholarName =
    typeof route.query.scholar_name === 'string' ? route.query.scholar_name : ''
  if (initialScholarId) {
    sourceSelection.value = {
      id: initialScholarId,
      name: initialScholarName || `学者 ${shortUuid(initialScholarId)}`,
    }
  }
  void loadGraph()
})
</script>

<template>
  <!-- Full-Viewport Canvas-First Interactive Map Workspace -->
  <div class="relative h-[calc(100dvh-var(--share-header-offset,52px))] min-h-[560px] w-full overflow-hidden bg-canvas">
    <!-- Background Full-Bleed Graph Canvas -->
    <div class="absolute inset-0">
      <div
        v-if="graphError"
        class="flex h-full items-center justify-center p-6"
        role="alert"
      >
        <div class="max-w-md rounded-[var(--radius-md)] border border-hairline bg-surface p-6 text-center shadow-[var(--shadow-float)]">
          <h1 class="m-0 text-[16px] font-semibold text-ink">
            {{ isViewRebuildingError(graphError) ? '合作网络视图正在重建' : '合作网络暂不可用' }}
          </h1>
          <p class="mt-2 mb-4 text-[13px] text-ink-secondary">
            {{
              isViewRebuildingError(graphError)
                ? '受下架或关系变化影响的分片正在重建，请稍后重试。'
                : userFacingError(graphError)
            }}
          </p>
          <button class="btn-primary" type="button" @click="loadGraph">重试当前查询</button>
        </div>
      </div>

      <EChartPanel
        v-else
        :option="chartOption"
        :loading="graphLoading"
        :empty="!graphLoading && chartEmpty"
        :empty-text="chartEmptyText"
        aria-label="学者合作网络关系图"
        height="100%"
        show-zoom-controls
        zoom-position="bottom-right"
        @chart-click="onGraphClick"
      />
    </div>

    <!-- Top-Right Floating Telemetry & Legend Bar -->
    <div
      v-if="graph"
      class="pointer-events-auto absolute top-3.5 right-4 z-20 hidden max-w-[calc(100vw-380px)] flex-wrap items-center gap-2.5 rounded-[var(--radius-md)] border border-hairline bg-surface/95 px-3 py-1.5 text-[12px] text-ink-secondary shadow-[var(--shadow-float)] backdrop-blur md:flex"
    >
      <span
        :class="[
          'tag',
          (graphForSummary?.data_scope ?? graph.data_scope) === 'real'
            ? 'tag-success'
            : 'tag-warn',
        ]"
      >
        {{ scopeLabel(graphForSummary?.data_scope ?? graph.data_scope) }}
      </span>
      <span class="tabular-nums">
        展示 <strong class="text-ink">{{ formatNumber(graphForSummary?.nodes.length ?? 0) }}</strong> 节点 /
        <strong class="text-ink">{{ formatNumber(graphForSummary?.edges.length ?? 0) }}</strong> 边
      </span>
      <span class="text-ink-muted tabular-nums">
        (全图 {{ formatNumber(graph.total_nodes) }} / {{ formatNumber(graph.total_edges) }})
      </span>
      <span class="h-3.5 w-px bg-hairline" aria-hidden="true" />
      <span class="inline-flex items-center gap-1.5">
        <span class="h-2.5 w-2.5 rounded-full bg-[#ea580c]" aria-hidden="true" />
        <span>最短路径</span>
      </span>
      <span class="inline-flex items-center gap-1.5">
        <span class="h-2.5 w-2.5 rounded-full bg-brand" aria-hidden="true" />
        <span>合著节点</span>
      </span>
      <span
        class="font-mono text-[11px] text-ink-muted"
        :title="`完整版本 v${graph.data_version} · 统计截止 ${formatDateTime(graph.cutoff_at)}`"
      >
        {{ formatShortVersion(graph.data_version) }}
      </span>
    </div>

    <!-- Collapsed Panel Re-Open Trigger -->
    <button
      v-if="!panelOpen"
      type="button"
      class="btn-secondary absolute top-3.5 left-4 z-20 shadow-[var(--shadow-float)]"
      aria-label="展开合作网络面板"
      @click="panelOpen = true"
    >
      <ChevronRight class="h-4 w-4" />
      <span>路径与筛选</span>
    </button>

    <!-- Left Floating Exploration Panel (Map Navigation Style) -->
    <aside
      v-show="panelOpen"
      class="absolute top-3.5 bottom-4 left-4 z-20 flex w-[348px] max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-[var(--radius-lg)] border border-hairline bg-surface/96 shadow-[var(--shadow-float)] backdrop-blur"
      aria-label="合作网络探索面板"
    >
      <!-- Panel Header -->
      <div class="flex items-center justify-between gap-2 border-b border-hairline px-4 py-2.5">
        <div class="flex items-center gap-1.5">
          <GitBranch class="h-4 w-4 text-brand" />
          <h1 class="m-0 text-[14.5px] font-semibold text-ink">合作网络</h1>
          <InfoTip text="滚轮缩放画布；点击节点可设为起终点或查看门户；点击连边查看合著论文证据。" label="交互提示" side="right" />
        </div>
        <button
          type="button"
          class="btn-ghost h-7 w-7 p-0 text-ink-muted"
          title="收起面板"
          aria-label="收起面板"
          @click="panelOpen = false"
        >
          <ChevronLeft class="h-4 w-4" />
        </button>
      </div>

      <!-- Scrollable Controls & Path Results -->
      <div class="flex-1 space-y-4 overflow-y-auto px-4 py-3.5">
        <!-- Path Query Section -->
        <section class="space-y-2.5" aria-label="最短路径查询">
          <div class="flex items-center justify-between">
            <span class="text-[12px] font-semibold tracking-wide text-ink-muted uppercase">
              最短路径查找
            </span>
            <button
              type="button"
              class="btn-ghost btn-sm h-6 gap-1 px-1.5 text-[11.5px]"
              :disabled="pathLoading || (!sourceSelection && !targetSelection)"
              @click="swapScholars"
            >
              <ArrowUpDown class="h-3 w-3" />
              <span>交换起终</span>
            </button>
          </div>

          <ScholarPicker
            v-model="sourceSelection"
            :scope="form.dataScope"
            label="起点学者"
            :nodes="graphNodes"
            placeholder="搜索起点学者姓名…"
          />

          <ScholarPicker
            v-model="targetSelection"
            :scope="form.dataScope"
            label="终点学者"
            :nodes="graphNodes"
            placeholder="搜索终点学者姓名…"
          />

          <div class="flex items-center gap-2 pt-0.5">
            <button
              class="btn-primary flex-1"
              type="button"
              :disabled="!canQueryPath"
              :title="graphFiltersDirty ? '请先更新合作图' : undefined"
              @click="queryPath"
            >
              {{ pathLoading ? '计算中…' : '查找最短路径' }}
            </button>
            <button
              v-if="pathResult || pathError"
              class="btn-secondary"
              type="button"
              :disabled="pathLoading"
              @click="clearPath"
            >
              清除
            </button>
          </div>

          <p v-if="graphFiltersDirty" class="m-0 text-[11.5px] text-sem-warn">
            筛选条件已修改，请先更新合作图再查找路径。
          </p>

          <!-- Path Feedback & Step-by-Step Evidence -->
          <div v-if="pathLoading" class="text-[12.5px] text-ink-muted" role="status">
            正在计算最少跳数合作路径…
          </div>

          <div
            v-else-if="pathError"
            class="rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg p-3 text-[12.5px] text-sem-danger"
            role="alert"
          >
            <p class="m-0">{{ userFacingError(pathError) }}</p>
            <button type="button" class="btn-secondary btn-sm mt-2" @click="queryPath">
              重试路径查询
            </button>
          </div>

          <template v-else-if="pathResult">
            <p
              v-if="!pathResult.found"
              class="m-0 rounded-[var(--radius-sm)] border border-sem-warn/25 bg-sem-warn-bg p-3 text-[12.5px] text-sem-warn"
              role="status"
            >
              当前筛选范围内两位学者之间无合作路径。可展开下方网络筛选放宽条件。
            </p>

            <div v-else class="space-y-3">
              <div
                class="rounded-[var(--radius-sm)] border border-brand/25 bg-brand-soft/65 px-3 py-2 text-[12.5px] text-brand-ink"
                role="status"
              >
                <div class="font-semibold tabular-nums">
                  找到最短路径：{{ pathResult.hops ?? 0 }} 跳 · 经过 {{ pathResult.ordered_scholar_ids.length }} 位学者
                </div>
                <div
                  v-if="!pathResult.graph_omitted && (graph?.nodes.length ?? 0) > 36"
                  class="mt-2 inline-flex rounded-[var(--radius-sm)] border border-brand/20 bg-surface p-0.5"
                  role="group"
                  aria-label="画布视角"
                >
                  <button
                    type="button"
                    :class="[
                      'cursor-pointer rounded px-2 py-0.5 text-[11.5px] font-medium',
                      focusPathOnly ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink',
                    ]"
                    @click="focusPathOnly = true"
                  >
                    聚焦最短路径
                  </button>
                  <button
                    type="button"
                    :class="[
                      'cursor-pointer rounded px-2 py-0.5 text-[11.5px] font-medium',
                      !focusPathOnly ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink',
                    ]"
                    @click="focusPathOnly = false"
                  >
                    完整网络视角
                  </button>
                </div>
              </div>

              <!-- Step-by-step Evidence Cards -->
              <div v-if="pathResult.edges.length" class="space-y-1.5">
                <span class="block text-[11.5px] font-semibold text-ink-muted">
                  逐跳合著证据（点击查看论文）
                </span>
                <ol class="m-0 list-none space-y-1.5 p-0">
                  <li
                    v-for="(edge, index) in pathResult.edges"
                    :key="`${edge.source_id}-${edge.target_id}`"
                  >
                    <button
                      type="button"
                      class="flex w-full cursor-pointer items-center justify-between gap-2 rounded-[var(--radius-sm)] border border-hairline bg-canvas px-2.5 py-2 text-left transition-colors hover:border-brand/40 hover:bg-brand-soft/40"
                      @click="openEvidence(edge.source_id, edge.target_id)"
                    >
                      <div class="min-w-0">
                        <div class="text-[11px] font-medium text-ink-muted">第 {{ index + 1 }} 跳</div>
                        <div class="flex items-center gap-1 truncate text-[12.5px] font-medium text-ink">
                          <span class="truncate">{{ scholarName(edge.source_id) }}</span>
                          <ArrowRight class="h-3 w-3 shrink-0 text-ink-muted" />
                          <span class="truncate">{{ scholarName(edge.target_id) }}</span>
                        </div>
                      </div>
                      <span class="tag tag-warn shrink-0 tabular-nums">
                        <FileText class="h-3 w-3" />
                        <span>{{ formatNumber(edge.evidence_total) }} 篇</span>
                      </span>
                    </button>
                  </li>
                </ol>
              </div>

              <!-- Omitted Huge Path Node List -->
              <div v-if="pathResult.graph_omitted" class="space-y-2 border-t border-hairline pt-2.5">
                <span class="block text-[11.5px] font-semibold text-ink-muted">完整路径节点</span>
                <ol class="m-0 max-h-40 list-none space-y-1 overflow-y-auto p-0 text-[12.5px]">
                  <li
                    v-for="(scholarId, index) in pagedPathNodes"
                    :key="scholarId"
                    class="flex items-center gap-1.5"
                  >
                    <span class="font-mono text-[11px] text-ink-muted tabular-nums">
                      {{ pathNodePage * PATH_NODE_PAGE_SIZE + index + 1 }}.
                    </span>
                    <RouterLink
                      :to="{
                        name: 'scholar-detail',
                        params: { id: scholarId },
                        query: { data_scope: graph?.data_scope ?? form.dataScope },
                      }"
                      class="truncate text-brand hover:underline"
                    >
                      {{ scholarName(scholarId) }}
                    </RouterLink>
                  </li>
                </ol>
                <div v-if="pathNodePageCount > 1" class="flex items-center justify-between text-[12px]">
                  <button
                    type="button"
                    class="btn-secondary btn-sm"
                    :disabled="pathNodePage <= 0"
                    @click="pathNodePage -= 1"
                  >
                    上一页
                  </button>
                  <span class="tabular-nums text-ink-muted">
                    {{ pathNodePage + 1 }} / {{ pathNodePageCount }}
                  </span>
                  <button
                    type="button"
                    class="btn-secondary btn-sm"
                    :disabled="pathNodePage >= pathNodePageCount - 1"
                    @click="pathNodePage += 1"
                  >
                    下一页
                  </button>
                </div>
              </div>
            </div>
          </template>
        </section>

        <!-- Collapsible Network Scope & Facet Filters -->
        <section class="border-t border-hairline pt-3" aria-label="合作网络筛选">
          <button
            type="button"
            class="flex w-full cursor-pointer items-center justify-between border-0 bg-transparent p-0 text-[12.5px] font-semibold text-ink"
            :aria-expanded="filtersExpanded"
            @click="filtersExpanded = !filtersExpanded"
          >
            <span class="inline-flex items-center gap-1.5">
              <SlidersHorizontal class="h-3.5 w-3.5 text-ink-muted" />
              <span>网络筛选条件</span>
            </span>
            <span class="text-[11.5px] font-normal text-ink-muted">
              {{ filtersExpanded ? '收起' : '展开' }}
            </span>
          </button>

          <div v-show="filtersExpanded" class="mt-3 space-y-3">
            <div class="space-y-1">
              <label for="coauthor-scope" class="block text-[12px] font-medium text-ink-secondary">
                数据范围
              </label>
              <select id="coauthor-scope" v-model="form.dataScope" class="field-select">
                <option v-for="scope in scopeChoices" :key="scope" :value="scope">
                  {{ dataScopeLabels[scope] }}
                </option>
              </select>
            </div>

            <div class="grid grid-cols-2 gap-2">
              <div class="space-y-1">
                <label
                  for="coauthor-year-from"
                  class="block text-[12px] font-medium text-ink-secondary"
                >
                  起始年份
                </label>
                <input
                  id="coauthor-year-from"
                  type="number"
                  inputmode="numeric"
                  min="1000"
                  max="9999"
                  placeholder="不限"
                  class="field-input tabular-nums"
                  :value="form.yearFrom ?? ''"
                  @input="setYear('yearFrom', $event)"
                />
              </div>
              <div class="space-y-1">
                <label
                  for="coauthor-year-to"
                  class="block text-[12px] font-medium text-ink-secondary"
                >
                  结束年份
                </label>
                <input
                  id="coauthor-year-to"
                  type="number"
                  inputmode="numeric"
                  min="1000"
                  max="9999"
                  placeholder="不限"
                  class="field-input tabular-nums"
                  :value="form.yearTo ?? ''"
                  @input="setYear('yearTo', $event)"
                />
              </div>
            </div>

            <EntityPicker
              v-model="form.topicIds"
              kind="topics"
              label="领域（可选）"
              placeholder="搜索主题或学科…"
            />

            <EntityPicker
              v-model="form.organizationIds"
              kind="organizations"
              label="论文署名机构（可选）"
              placeholder="搜索机构名称…"
            />

            <p v-if="graphValidationError" class="m-0 text-[12px] text-sem-danger" role="alert">
              {{ graphValidationError }}
            </p>

            <button
              class="btn-primary w-full"
              type="button"
              :disabled="graphLoading"
              @click="loadGraph"
            >
              <RefreshCw class="h-3.5 w-3.5" />
              <span>{{ graphLoading ? '正在构建…' : '更新合作图' }}</span>
            </button>
          </div>
        </section>
      </div>
    </aside>

    <!-- Floating Selected Scholar Node Inspector Card (Bottom Center-Right) -->
    <div
      v-if="selectedNode"
      class="absolute bottom-4 left-1/2 z-20 flex -translate-x-1/2 flex-wrap items-center gap-2.5 rounded-[var(--radius-md)] border border-hairline bg-surface/96 px-3.5 py-2.5 shadow-[var(--shadow-float)] backdrop-blur"
    >
      <div class="flex items-center gap-2">
        <span class="flex h-7 w-7 items-center justify-center rounded-full bg-brand-soft text-brand">
          <User class="h-3.5 w-3.5" />
        </span>
        <div>
          <div class="text-[13px] font-semibold text-ink">{{ selectedNode.name }}</div>
          <div class="text-[11.5px] text-ink-muted tabular-nums">
            合著学者数：{{ formatNumber(selectedNode.degree) }}
          </div>
        </div>
      </div>

      <span class="h-5 w-px bg-hairline" aria-hidden="true" />

      <div class="flex items-center gap-1.5">
        <button type="button" class="btn-secondary btn-sm" @click="setSelectedAs('source')">
          设为起点
        </button>
        <button type="button" class="btn-secondary btn-sm" @click="setSelectedAs('target')">
          设为终点
        </button>
        <RouterLink
          class="btn-primary btn-sm"
          :to="{
            name: 'scholar-detail',
            params: { id: selectedNode.id },
            query: { data_scope: graph?.data_scope ?? form.dataScope },
          }"
        >
          <span>查看门户</span>
          <ExternalLink class="h-3 w-3" />
        </RouterLink>
        <button
          type="button"
          class="btn-ghost h-7 w-7 p-0 text-ink-muted"
          aria-label="关闭节点卡片"
          @click="selectedNode = null"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    <!-- Right-side Slide Evidence Drawer -->
    <EvidenceDrawer
      :open="evidenceOpen"
      :source-id="evidenceEdge?.sourceId ?? null"
      :target-id="evidenceEdge?.targetId ?? null"
      :source-name="evidenceEdge?.sourceName ?? null"
      :target-name="evidenceEdge?.targetName ?? null"
      :data-version="evidenceDataVersion"
      @close="closeEvidence"
      @rebuilding="(err) => invalidateGraph(err)"
    />
  </div>
</template>
