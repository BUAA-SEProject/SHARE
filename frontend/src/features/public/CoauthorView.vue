<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import type { EChartsOption } from 'echarts'
import EChartPanel from './components/EChartPanel.vue'
import EntityPicker from './components/EntityPicker.vue'
import EvidenceDrawer from './components/EvidenceDrawer.vue'
import ScholarPicker from './components/ScholarPicker.vue'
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
  const base = path?.found && !path.graph_omitted
    ? (path.display_graph ?? graph.value)
    : graph.value
  if (path?.found && path.graph_omitted) return null
  if (!base) return null
  if (!path?.found || !path.ordered_scholar_ids.length) return base

  const nodeMap = new Map(base.nodes.map((node) => [node.id, node]))
  const edgeMap = new Map(base.edges.map((edge) => [pairKey(edge.source_id, edge.target_id), edge]))

  // 保证最短路径上的所有节点和边必定出现在画布中，不因 200 节点截断而丢失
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
    ? '最短路径超过 200 位学者，按规范不绘制截断路径图；请查看路径与逐边证据列表。'
    : '当前筛选条件下没有可展示的合作网络数据。',
)
const canQueryPath = computed(
  () =>
    Boolean(graph.value && appliedGraphQuery.value && sourceSelection.value && targetSelection.value) &&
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
  Math.max(
    1,
    Math.ceil((pathResult.value?.ordered_scholar_ids.length ?? 0) / PATH_NODE_PAGE_SIZE),
  ),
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
  clearPath()
  if (error) {
    sourceSelection.value = null
    targetSelection.value = null
  }
}

function buildChartOption(
  value: GraphResult,
  path: PathResult | null,
): EChartsOption {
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
  const pathNodeIds = new Set(
    path?.found ? path.ordered_scholar_ids : [],
  )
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
  const showAllLabels = value.nodes.length <= 42

  const nodes = value.nodes.map((node) => {
    const onPath = pathNodeIds.has(node.id)
    const baseSize = value.nodes.length > 80 ? 10 + Math.sqrt(Math.max(node.degree, 0)) * 2.1 : 15 + Math.sqrt(Math.max(node.degree, 0)) * 3.6
    return {
      name: chartName.get(node.id) ?? node.name,
      nodeId: node.id,
      value: node.degree,
      symbolSize: Math.min(44, onPath ? Math.max(26, baseSize + 9) : baseSize),
      itemStyle: {
        color: onPath ? '#ea580c' : pathActive ? '#9bb8ac' : '#2d7a64',
        borderColor: onPath ? '#fff7ed' : '#ffffff',
        borderWidth: onPath ? 3 : 1.5,
        shadowBlur: onPath ? 14 : 0,
        shadowColor: onPath ? 'rgba(234, 88, 12, 0.45)' : 'transparent',
        opacity: pathActive && !onPath ? 0.55 : 1,
      },
      label: {
        show: showAllLabels || onPath,
        position: (onPath ? 'top' : 'bottom') as 'top' | 'bottom',
        distance: onPath ? 10 : 5,
        color: onPath ? '#9a3412' : '#214537',
        fontWeight: onPath ? 700 : 500,
        fontSize: onPath ? 12 : 10,
        backgroundColor: onPath ? 'rgba(255, 247, 237, 0.96)' : 'transparent',
        padding: onPath ? [3, 6] : 0,
        borderRadius: onPath ? 4 : 0,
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
          return `<strong>${p.name}</strong><br/>合作学者数（度）：${p.data.value}`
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
        zoom: value.nodes.length > 80 ? 0.72 : 0.92,
        draggable: true,
        left: 48,
        right: 48,
        top: 48,
        bottom: 48,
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
          color: '#214537',
        },
        labelLayout: { hideOverlap: !focusedMode },
        lineStyle: { curveness: 0.08, color: '#8cb0a2', opacity: 0.65 },
        emphasis: {
          focus: 'adjacency',
          lineStyle: { width: 3.6 },
          label: { show: true },
        },
        force: {
          repulsion: value.nodes.length > 80 ? 110 : focusedMode ? 520 : value.nodes.length <= 16 ? 380 : 250,
          edgeLength: value.nodes.length > 80 ? [44, 86] : focusedMode ? [150, 210] : [90, 155],
          gravity: value.nodes.length > 80 ? 0.18 : 0.06,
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
  const event = payload as { data?: Record<string, unknown> } | null
  const data = event?.data
  if (!data || typeof data.sourceId !== 'string' || typeof data.targetId !== 'string') return
  openEvidence(data.sourceId, data.targetId)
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
    invalidateGraph(cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause)))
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
    const error = cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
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

watch(
  () => form.dataScope,
  (nextScope, prevScope) => {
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
  const scopeParam = route.query.data_scope
  if (scopeParam === 'real' || scopeParam === 'simulated' || scopeParam === 'mixed') {
    form.dataScope = scopeParam
  }
  const initialScholarId = typeof route.query.scholar_id === 'string' ? route.query.scholar_id : ''
  const initialScholarName = typeof route.query.scholar_name === 'string' ? route.query.scholar_name : ''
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
  <section class="public-hero">
    <div class="public-hero-copy">
      <span class="public-hero-eyebrow">合作图谱 · SHARE</span>
      <h1>合作网络与最短路径</h1>
      <p>
        基于已发布论文的已确认作者构建学术合著网络，支持查找任意两位学者之间的最少跳数合作路径，
        并点击合作边查看去重后的论文证据。
      </p>
      <div class="public-meta-strip">
        <span class="public-badge">合著关系图谱</span>
        <span class="public-badge public-badge--muted">最少跳数路径</span>
        <span class="public-badge public-badge--muted">逐边论文证据</span>
      </div>
    </div>
  </section>

  <section class="public-card public-stack" aria-label="合作网络筛选">
    <div class="public-section-heading">
      <div>
        <h2>网络范围</h2>
        <p class="public-small">按数据范围、年份、领域与署名机构筛选合作论文，构建对应的合作关系子图。</p>
      </div>
      <div class="public-actions">
        <button class="public-button" type="button" :disabled="graphLoading" @click="loadGraph">
          {{ graphLoading ? '正在构建…' : '更新合作图' }}
        </button>
      </div>
    </div>

    <div class="public-filter-grid public-filter-grid--3">
      <div class="public-field">
        <label for="coauthor-scope">数据范围</label>
        <select id="coauthor-scope" v-model="form.dataScope">
          <option v-for="scope in scopeChoices" :key="scope" :value="scope">{{ dataScopeLabels[scope] }}</option>
        </select>
      </div>
      <div class="public-field">
        <label for="coauthor-year-from">起始年份</label>
        <input
          id="coauthor-year-from"
          type="number"
          inputmode="numeric"
          min="1000"
          max="9999"
          placeholder="不限制"
          :value="form.yearFrom ?? ''"
          @input="setYear('yearFrom', $event)"
        />
      </div>
      <div class="public-field">
        <label for="coauthor-year-to">结束年份</label>
        <input
          id="coauthor-year-to"
          type="number"
          inputmode="numeric"
          min="1000"
          max="9999"
          placeholder="不限制"
          :value="form.yearTo ?? ''"
          @input="setYear('yearTo', $event)"
        />
      </div>
      <EntityPicker
        v-model="form.topicIds"
        kind="topics"
        label="领域（可选）"
        hint="按论文分类过滤，最多 20 项。"
        placeholder="搜索主题或学科名称"
      />
      <EntityPicker
        v-model="form.organizationIds"
        kind="organizations"
        label="论文署名机构（可选）"
        hint="仅基于该署名机构的论文建图。"
        placeholder="搜索已确认机构名称"
      />
    </div>

    <p v-if="graphValidationError" class="public-error" role="alert">{{ graphValidationError }}</p>
    <p v-if="graphFiltersDirty" class="public-alert public-alert--warning" role="status">
      网络筛选已修改，请先点击“更新合作图”，再查询最短路径。
    </p>
  </section>

  <section v-if="graphLoading" class="public-loading" role="status">正在构建合作网络…</section>

  <section v-else-if="graphError" class="public-card public-stack" role="alert">
    <div v-if="isViewRebuildingError(graphError)" class="public-stack">
      <h2>合作网络视图正在重建</h2>
      <p class="public-rebuilding">
        受下架或关系变化影响的分片正在重建，当前不展示旧图与旧路径结果。请稍后重试；
        未受影响的查询仍可继续。
      </p>
    </div>
    <template v-else>
      <h2>合作网络暂不可用</h2>
      <p class="public-error">{{ userFacingError(graphError) }}</p>
    </template>
    <div class="public-actions">
      <button class="public-button" type="button" @click="loadGraph">重试当前查询</button>
    </div>
  </section>

  <template v-else-if="graph">
    <section class="public-card public-stack" aria-label="最短路径查询">
      <div class="public-section-heading">
        <div>
          <h2>查询最短路径</h2>
          <p class="public-small">
            选择两名公开学者，按无权 BFS 查找最少跳数路径；起终点相同会返回零跳结果。
          </p>
        </div>
        <span class="public-badge public-badge--muted" :title="`完整数据版本：v${graph.data_version}`">
          数据版本 {{ formatShortVersion(graph.data_version) }}
        </span>
      </div>

      <div class="public-filter-grid public-filter-grid--3" style="align-items: end">
        <ScholarPicker
          v-model="sourceSelection"
          :scope="form.dataScope"
          label="起点学者"
          :nodes="graphNodes"
          placeholder="输入起点学者姓名或别名"
        />
        <ScholarPicker
          v-model="targetSelection"
          :scope="form.dataScope"
          label="终点学者"
          :nodes="graphNodes"
          placeholder="输入终点学者姓名或别名"
        />
        <div class="public-actions">
          <button
            class="public-button"
            type="button"
            :disabled="!canQueryPath"
            :title="graphFiltersDirty ? '请先更新合作图' : undefined"
            @click="queryPath"
          >
            {{ pathLoading ? '正在查找…' : '查找最短路径' }}
          </button>
          <button
            class="public-button-secondary"
            type="button"
            :disabled="pathLoading || (!sourceSelection && !targetSelection)"
            @click="swapScholars"
          >
            交换起终
          </button>
          <button
            v-if="pathResult || pathError"
            class="public-button-ghost"
            type="button"
            :disabled="pathLoading"
            @click="clearPath"
          >
            清除路径
          </button>
        </div>
      </div>
      <p v-if="graphFiltersDirty" class="public-small">
        当前路径按钮已暂停：网络筛选与已展示的图不一致，更新后即可继续。
      </p>

      <div v-if="pathLoading" class="public-loading" role="status">正在计算最短路径…</div>
      <div v-else-if="pathError" class="public-error" role="alert">
        <p>{{ userFacingError(pathError) }}</p>
        <div class="public-actions">
          <button type="button" class="public-button-secondary" @click="queryPath">
            重试路径查询
          </button>
        </div>
      </div>
      <template v-else-if="pathResult">
        <p
          v-if="!pathResult.found"
          class="public-alert public-alert--warning"
          role="status"
        >
          在当前筛选范围内，两位学者之间没有合作路径。可以放宽年份、领域或机构筛选后重试。
        </p>
        <template v-else>
          <div class="public-alert public-success" role="status">
            已找到最短路径：经过 {{ pathResult.ordered_scholar_ids.length }} 位学者，最少 {{ pathResult.hops ?? 0 }} 跳。
            <span v-if="pathResult.graph_omitted">
              路径超过 200 位学者，未绘制截断路径图；完整路径以下方分页列表展示。
            </span>
          </div>

          <div v-if="pathResult.graph_omitted" class="public-stack">
            <h3>完整路径节点</h3>
            <ol class="public-path-node-list">
              <li v-for="(scholarId, index) in pagedPathNodes" :key="scholarId">
                <span class="public-small">{{ pathNodePage * PATH_NODE_PAGE_SIZE + index + 1 }}.</span>
                <RouterLink
                  :to="{ name: 'scholar-detail', params: { id: scholarId }, query: { data_scope: graph.data_scope } }"
                >
                  {{ scholarName(scholarId) }}
                </RouterLink>
              </li>
            </ol>
            <div v-if="pathNodePageCount > 1" class="public-pager">
              <button
                type="button"
                class="public-button-secondary"
                :disabled="pathNodePage <= 0"
                @click="pathNodePage -= 1"
              >
                上一页
              </button>
              <span class="public-pager-info">
                第 {{ pathNodePage + 1 }} / {{ pathNodePageCount }} 页
              </span>
              <button
                type="button"
                class="public-button-secondary"
                :disabled="pathNodePage >= pathNodePageCount - 1"
                @click="pathNodePage += 1"
              >
                下一页
              </button>
            </div>
          </div>

          <div v-if="pathResult.edges.length" class="public-stack">
            <h3>逐跳证据</h3>
            <ol class="public-path-steps">
              <li
                v-for="(edge, index) in pathResult.edges"
                :key="`${edge.source_id}-${edge.target_id}`"
                class="public-path-step"
              >
                <div>
                  <span class="public-small">第 {{ index + 1 }} 跳</span>
                  <strong>{{ scholarName(edge.source_id) }} → {{ scholarName(edge.target_id) }}</strong>
                  <span class="public-small">{{ formatNumber(edge.evidence_total) }} 篇论文证据</span>
                </div>
                <button
                  type="button"
                  class="public-button-secondary"
                  @click="openEvidence(edge.source_id, edge.target_id)"
                >
                  查看证据
                </button>
              </li>
            </ol>
          </div>
        </template>
      </template>
    </section>

    <section class="public-card public-stack" aria-label="合作网络图">
      <div class="public-section-heading">
        <div>
          <h2>合作网络图</h2>
          <p class="public-small">
            点击图中任意合作边查看逐边论文证据；节点大小表示合作度数，最多展示 200 个节点。
          </p>
        </div>
        <div class="public-meta-strip">
          <span class="public-badge" :class="`public-badge--${graphForSummary?.data_scope ?? graph.data_scope}`">
            {{ scopeLabel(graphForSummary?.data_scope ?? graph.data_scope) }}
          </span>
          <span>真实论文 {{ formatNumber(graphForSummary?.real_count ?? graph.real_count) }}</span>
          <span>模拟论文 {{ formatNumber(graphForSummary?.simulated_count ?? graph.simulated_count) }}</span>
        </div>
      </div>

      <div class="public-meta-strip">
        <span>完整图 {{ formatNumber(graph.total_nodes) }} 个节点 / {{ formatNumber(graph.total_edges) }} 条边</span>
        <span v-if="graphForSummary">
          当前展示 {{ formatNumber(graphForSummary.nodes.length) }} 个节点 / {{ formatNumber(graphForSummary.edges.length) }} 条边
        </span>
        <span v-if="graphForSummary?.display_truncated && !graphOmitted">展示已截断，路径仍基于完整筛选图计算。</span>
        <span>生成于 {{ formatDateTime(graph.generated_at) }}</span>
        <span>统计截止 {{ formatDateTime(graph.cutoff_at) }}</span>
      </div>

      <p v-if="graphOmitted" class="public-alert public-alert--warning" role="status">
        最短路径超过 200 位学者，按规范不绘制截断路径图；请查看上方完整路径列表与逐跳证据。
      </p>

      <div v-if="!graphOmitted" class="public-section-heading" style="align-items: center">
        <div class="public-inline">
          <span class="public-path-legend">
            <span class="public-legend-dot public-legend-dot--path" aria-hidden="true" />
            最短路径节点 / 边
          </span>
          <span class="public-path-legend">
            <span class="public-legend-dot" aria-hidden="true" />
            其他合作节点
          </span>
          <span class="public-small">支持鼠标滚轮缩放、拖拽节点，点击合作边可查看论文证据</span>
        </div>
        <div v-if="pathResult?.found && (graph?.nodes.length ?? 0) > 36" class="public-segmented" role="group" aria-label="画布视角">
          <button
            type="button"
            :class="{ 'is-active': focusPathOnly }"
            @click="focusPathOnly = true"
          >
            聚焦最短路径
          </button>
          <button
            type="button"
            :class="{ 'is-active': !focusPathOnly }"
            @click="focusPathOnly = false"
          >
            完整网络视角
          </button>
        </div>
      </div>

      <EChartPanel
        :option="chartOption"
        :empty="chartEmpty || !chartOption"
        :empty-text="chartEmptyText"
        :aria-label="pathResult?.found ? '合作网络最短路径图' : '合作网络力导向图'"
        height="34rem"
        show-zoom-controls
        @chart-click="onGraphClick"
      />

      <p v-if="graphForSummary?.nodes.length" class="public-small">
        节点和边的数量来自当前筛选范围；合作只统计已发布论文的已确认作者，不包含专利共同发明、
        共同项目或共同获奖关系。
      </p>
    </section>

    <EvidenceDrawer
      :open="evidenceOpen"
      :source-id="evidenceEdge?.sourceId ?? null"
      :target-id="evidenceEdge?.targetId ?? null"
      :source-name="evidenceEdge?.sourceName ?? null"
      :target-name="evidenceEdge?.targetName ?? null"
      :data-version="evidenceDataVersion"
      @rebuilding="invalidateGraph"
      @close="closeEvidence"
    />
  </template>
</template>

<style scoped>
.public-path-steps {
  display: grid;
  gap: 0.55rem;
  margin: 0;
  padding-left: 0;
  list-style: none;
}

.public-path-step {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.55rem 0.65rem;
  border: 1px solid #dfe9e4;
  border-radius: 0.5rem;
  background: #fbfdfc;
}

.public-path-step > div {
  display: grid;
  gap: 0.12rem;
  min-width: 0;
}

.public-path-step strong {
  color: #234a3b;
  overflow-wrap: anywhere;
}

.public-path-node-list {
  display: grid;
  gap: 0.36rem;
  margin: 0;
  padding-left: 1.2rem;
}

.public-path-node-list li {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  align-items: baseline;
}

.public-path-legend {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  color: var(--pub-muted);
  font-size: 0.8rem;
}

.public-legend-dot {
  width: 0.7rem;
  height: 0.7rem;
  border: 1px solid #f7fbf9;
  border-radius: 50%;
  background: #5f8f7e;
}

.public-legend-dot--path {
  background: #d97706;
}
</style>
