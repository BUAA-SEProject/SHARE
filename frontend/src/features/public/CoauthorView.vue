<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import type { EChartsOption } from 'echarts'
import {
  ArrowRight,
  ArrowUpDown,
  ExternalLink,
  FileText,
  GitBranch,
  Network,
  RefreshCw,
  SlidersHorizontal,
  User,
  Users,
} from '@lucide/vue'
import EChartPanel from './components/EChartPanel.vue'
import EntityPicker from './components/EntityPicker.vue'
import ScholarPicker from './components/ScholarPicker.vue'
import InfoTip from '../../shared/ui/InfoTip.vue'
import {
  PublicApiError,
  findDirectCollaborationPath,
  getCollaborationGraph,
  getScholarCollaboration,
} from './public-api'
import { isViewRebuildingError, userFacingError } from './public-errors'
import { formatNumber } from './public-format'
import type {
  DirectCollaborationPath,
  GraphResult,
  ScholarCollaborationGraph,
  ScholarSelection,
} from './public-types'

const route = useRoute()

type ViewMode = 'scholar' | 'path' | 'overview'
const activeMode = ref<ViewMode>('scholar')

const filters = reactive({
  yearFrom: null as number | null,
  yearTo: null as number | null,
  topicIds: [] as string[],
  orgIds: [] as string[],
  maxHops: 4,
})
const filtersOpen = ref(false)

// Mode 1: Scholar-Centric Ego Network
const centerSelection = ref<ScholarSelection | null>(null)
const egoGraph = ref<ScholarCollaborationGraph | null>(null)
const egoLoading = ref(false)
const egoError = ref<PublicApiError | null>(null)

// Mode 2: Direct Two-Scholar Path Finder (never blocked by global graph limits)
const fromSelection = ref<ScholarSelection | null>(null)
const toSelection = ref<ScholarSelection | null>(null)
const directPath = ref<DirectCollaborationPath | null>(null)
const pathLoading = ref(false)
const pathError = ref<PublicApiError | null>(null)

// Mode 3: Optional Filtered Overview Graph
const overviewGraph = ref<GraphResult | null>(null)
const overviewLoading = ref(false)
const overviewError = ref<PublicApiError | null>(null)

function setYear(field: 'yearFrom' | 'yearTo', event: Event) {
  const raw = (event.target as HTMLInputElement).value.trim()
  filters[field] = raw === '' ? null : Number(raw)
}

async function loadScholarNetwork(scholarId?: string) {
  const targetId = scholarId ?? centerSelection.value?.id
  if (!targetId) return
  egoLoading.value = true
  egoError.value = null
  try {
    const res = await getScholarCollaboration(targetId, {
      year_from: filters.yearFrom ?? undefined,
      year_to: filters.yearTo ?? undefined,
      topic_id: filters.topicIds[0] || undefined,
      org_id: filters.orgIds[0] || undefined,
      limit: 30,
    })
    egoGraph.value = res
    centerSelection.value = { id: res.center_scholar.scholar_id, name: res.center_scholar.name }
  } catch (err) {
    egoError.value = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
  } finally {
    egoLoading.value = false
  }
}

async function runDirectPath() {
  if (!fromSelection.value || !toSelection.value) return
  pathLoading.value = true
  pathError.value = null
  directPath.value = null
  try {
    directPath.value = await findDirectCollaborationPath({
      from_scholar_id: fromSelection.value.id,
      to_scholar_id: toSelection.value.id,
      year_from: filters.yearFrom,
      year_to: filters.yearTo,
      topic_id: filters.topicIds[0] || null,
      org_id: filters.orgIds[0] || null,
      max_hops: filters.maxHops,
    })
  } catch (err) {
    pathError.value = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
  } finally {
    pathLoading.value = false
  }
}

function swapPathEndpoints() {
  const prevFrom = fromSelection.value
  fromSelection.value = toSelection.value
  toSelection.value = prevFrom
  directPath.value = null
}

async function loadOverviewGraph() {
  overviewLoading.value = true
  overviewError.value = null
  try {
    overviewGraph.value = await getCollaborationGraph({
      data_scope: 'real',
      year_from: filters.yearFrom ?? 2025,
      year_to: filters.yearTo ?? 2026,
      ...(filters.topicIds[0] ? { topic_id: filters.topicIds[0] } : {}),
      ...(filters.orgIds[0] ? { organization_id: filters.orgIds[0] } : {}),
    })
  } catch (err) {
    overviewError.value = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
  } finally {
    overviewLoading.value = false
  }
}

function focusCollaborator(scholarId: string, name: string) {
  centerSelection.value = { id: scholarId, name }
  activeMode.value = 'scholar'
  void loadScholarNetwork(scholarId)
}

function queryPathWith(targetId: string, targetName: string) {
  if (centerSelection.value) {
    fromSelection.value = { ...centerSelection.value }
  }
  toSelection.value = { id: targetId, name: targetName }
  activeMode.value = 'path'
  if (fromSelection.value && toSelection.value) {
    void runDirectPath()
  }
}

const egoChartOption = computed<EChartsOption | null>(() => {
  const g = egoGraph.value
  if (!g || !g.nodes.length) return null
  const centerId = g.center_scholar.scholar_id
  const weightByNode = new Map<string, number>()
  for (const c of g.collaborators) weightByNode.set(c.scholar_id, c.collaboration_count)

  const nodeCount = g.nodes.length
  const dynamicRepulsion = nodeCount <= 12 ? 680 : nodeCount <= 25 ? 480 : 340
  const dynamicEdgeLength: [number, number] = nodeCount <= 12 ? [130, 220] : [95, 175]

  return {
    tooltip: {
      trigger: 'item',
      backgroundColor: '#ffffff',
      borderColor: '#e4e8e6',
      textStyle: { color: '#111816', fontSize: 12 },
    },
    series: [
      {
        type: 'graph',
        layout: 'force',
        roam: true,
        draggable: true,
        zoom: nodeCount <= 15 ? 1.2 : 1.0,
        scaleLimit: { min: 0.35, max: 5 },
        force: {
          repulsion: dynamicRepulsion,
          edgeLength: dynamicEdgeLength,
          gravity: 0.05,
          layoutAnimation: true,
        },
        emphasis: {
          focus: 'adjacency',
          lineStyle: { width: 4 },
        },
        label: {
          show: true,
          position: 'right',
          distance: 6,
          fontSize: 12.5,
          color: '#111816',
        },
        lineStyle: { color: '#cbd5d1', curveness: 0.08, opacity: 0.8 },
        data: g.nodes.map((n) => {
          const isCenter = n.id === centerId
          const count = weightByNode.get(n.id) ?? 1
          return {
            id: n.id,
            name: n.name,
            symbolSize: isCenter ? 44 : Math.min(34, 20 + count * 3),
            itemStyle: {
              color: isCenter ? '#0f5142' : '#3d7a68',
              borderColor: '#ffffff',
              borderWidth: isCenter ? 3 : 2,
              shadowBlur: isCenter ? 12 : 4,
              shadowColor: 'rgba(15, 81, 66, 0.22)',
            },
            label: {
              show: isCenter || g.nodes.length <= 32,
              fontWeight: isCenter ? 700 : 500,
              fontSize: isCenter ? 13.5 : 12,
            },
          }
        }),
        links: g.edges.map((e) => ({
          source: e.source_id,
          target: e.target_id,
          value: e.weight,
          lineStyle: {
            width: Math.min(5.5, 1.5 + e.weight * 0.7),
            color: e.source_id === centerId || e.target_id === centerId ? '#0f5142' : '#cbd5d1',
          },
        })),
      },
    ],
  }
})

const overviewChartOption = computed<EChartsOption | null>(() => {
  const g = overviewGraph.value
  if (!g || !g.nodes.length) return null
  const nodeCount = g.nodes.length
  return {
    tooltip: {
      trigger: 'item',
      backgroundColor: '#ffffff',
      borderColor: '#e4e8e6',
      textStyle: { color: '#111816', fontSize: 12 },
    },
    series: [
      {
        type: 'graph',
        layout: 'force',
        roam: true,
        draggable: true,
        zoom: nodeCount <= 25 ? 1.15 : 1.0,
        scaleLimit: { min: 0.35, max: 5 },
        force: {
          repulsion: nodeCount <= 30 ? 480 : 280,
          edgeLength: nodeCount <= 30 ? [95, 170] : [65, 130],
          gravity: 0.06,
        },
        emphasis: { focus: 'adjacency' },
        label: { show: g.nodes.length <= 36, position: 'right', distance: 5, fontSize: 12, color: '#111816' },
        lineStyle: { color: '#cbd5d1', opacity: 0.7 },
        data: g.nodes.map((n) => ({
          id: n.id,
          name: n.name,
          symbolSize: Math.min(34, 16 + Math.sqrt(n.degree) * 4),
          itemStyle: { color: '#0f5142', borderColor: '#ffffff', borderWidth: 2 },
        })),
        links: g.edges.map((e) => ({
          source: e.source_id,
          target: e.target_id,
          value: e.weight,
          lineStyle: { width: Math.min(4.5, 1.2 + e.weight * 0.5) },
        })),
      },
    ],
  }
})

function onEgoNodeClick(payload: unknown) {
  const ev = payload as { dataType?: string; data?: { id?: string; name?: string } } | null
  if (ev?.dataType === 'node' && ev.data?.id && ev.data.id !== centerSelection.value?.id) {
    focusCollaborator(ev.data.id, ev.data.name ?? '学者')
  }
}

onMounted(() => {
  const qId = typeof route.query.scholar_id === 'string' ? route.query.scholar_id : ''
  const qName = typeof route.query.scholar_name === 'string' ? route.query.scholar_name : ''
  if (qId) {
    centerSelection.value = { id: qId, name: qName || '已选学者' }
    fromSelection.value = { id: qId, name: qName || '已选学者' }
    activeMode.value = 'scholar'
    void loadScholarNetwork(qId)
  }
})
</script>

<template>
  <section class="mx-auto max-w-[1440px] space-y-4 px-4 py-5 lg:px-6">
    <!-- Top Header & Mode Switcher -->
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <Network class="h-5 w-5 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">学术合作网络</h1>
        <InfoTip text="以学者为中心直接展开合作关系，或无需加载全图即可实时计算任意两位学者的最短合著路径与论文证据。" />
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <div class="inline-flex rounded-[var(--radius-md)] border border-hairline bg-surface p-1">
          <button
            type="button"
            :class="['inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3 py-1.5 text-[13px] font-medium transition-colors', activeMode === 'scholar' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink']"
            @click="activeMode = 'scholar'"
          >
            <Users class="h-3.5 w-3.5" />
            <span>学者合作圈</span>
          </button>
          <button
            type="button"
            :class="['inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3 py-1.5 text-[13px] font-medium transition-colors', activeMode === 'path' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink']"
            @click="activeMode = 'path'"
          >
            <GitBranch class="h-3.5 w-3.5" />
            <span>双人最短路径</span>
          </button>
          <button
            type="button"
            :class="['inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3 py-1.5 text-[13px] font-medium transition-colors', activeMode === 'overview' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink']"
            @click="activeMode = 'overview'; if (!overviewGraph && !overviewLoading) loadOverviewGraph()"
          >
            <Network class="h-3.5 w-3.5" />
            <span>范围总览图</span>
          </button>
        </div>

        <button type="button" class="btn-secondary btn-sm" @click="filtersOpen = !filtersOpen">
          <SlidersHorizontal class="h-3.5 w-3.5" />
          <span>{{ filtersOpen ? '收起条件' : '年份/学科筛选' }}</span>
        </button>
      </div>
    </header>

    <!-- Optional Shared Scope Filter Strip -->
    <div v-if="filtersOpen" class="grid grid-cols-1 gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-4 sm:grid-cols-2 lg:grid-cols-4">
      <label class="block space-y-1 text-[12.5px] font-medium text-ink-secondary">
        <span>起始年份（选填）</span>
        <input :value="filters.yearFrom ?? ''" type="number" min="1950" max="2030" placeholder="不限" class="field-input tabular-nums" @input="setYear('yearFrom', $event)" />
      </label>
      <label class="block space-y-1 text-[12.5px] font-medium text-ink-secondary">
        <span>结束年份（选填）</span>
        <input :value="filters.yearTo ?? ''" type="number" min="1950" max="2030" placeholder="不限" class="field-input tabular-nums" @input="setYear('yearTo', $event)" />
      </label>
      <div>
        <EntityPicker v-model="filters.orgIds" kind="organizations" :max="1" label="限定机构（选填）" />
      </div>
      <div>
        <EntityPicker v-model="filters.topicIds" kind="topics" :max="1" label="限定领域（选填）" />
      </div>
    </div>

    <!-- MODE 1: Scholar-Centric Collaboration Network -->
    <template v-if="activeMode === 'scholar'">
      <div class="grid grid-cols-1 gap-4 lg:grid-cols-12">
        <!-- Left Control + Collaborator Ranking List -->
        <aside class="space-y-4 lg:col-span-4">
          <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
            <ScholarPicker
              v-model="centerSelection"
              scope="real"
              label="选择中心学者"
              placeholder="输入学者中英文姓名检索…"
              @update:model-value="(val) => { if (val) loadScholarNetwork(val.id) }"
            />
            <button
              v-if="centerSelection"
              type="button"
              class="btn-primary w-full"
              :disabled="egoLoading"
              @click="loadScholarNetwork()"
            >
              <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': egoLoading }" />
              <span>{{ egoLoading ? '加载合作关系…' : '刷新该学者合作圈' }}</span>
            </button>
          </div>

          <p v-if="egoError" class="rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger/5 p-3 text-[13px] text-sem-danger" role="alert">
            {{ isViewRebuildingError(egoError) ? '合著统计正在同步更新，请稍后重试。' : egoError.message }}
          </p>

          <div v-if="egoGraph" class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
            <div class="flex items-start justify-between gap-2 border-b border-hairline pb-3">
              <div>
                <div class="text-[15px] font-semibold text-ink">{{ egoGraph.center_scholar.name }}</div>
                <div v-if="egoGraph.center_scholar.affiliation" class="text-[12px] text-ink-secondary">
                  {{ egoGraph.center_scholar.affiliation }}
                </div>
              </div>
              <RouterLink class="btn-secondary btn-sm shrink-0" :to="`/scholars/${egoGraph.center_scholar.scholar_id}`">
                <ExternalLink class="h-3 w-3" />
                <span>门户</span>
              </RouterLink>
            </div>

            <div class="flex items-center justify-between text-[12px] text-ink-secondary">
              <span>主要直接合作者（前 {{ egoGraph.collaborators.length }} 位）</span>
              <span class="tabular-nums">共 {{ egoGraph.edges.length }} 条合作边</span>
            </div>

            <div v-if="egoGraph.collaborators.length" class="max-h-[460px] divide-y divide-hairline overflow-y-auto">
              <div
                v-for="col in egoGraph.collaborators"
                :key="col.scholar_id"
                class="flex items-center justify-between gap-2 py-2.5"
              >
                <div class="min-w-0">
                  <button
                    type="button"
                    class="truncate text-left text-[13.5px] font-semibold text-ink hover:text-brand"
                    @click="focusCollaborator(col.scholar_id, col.name)"
                  >
                    {{ col.name }}
                  </button>
                  <div class="truncate text-[11.5px] text-ink-muted">
                    {{ col.affiliation || '机构待确认' }}
                    <template v-if="col.latest_year"> · 最近合作 {{ col.latest_year }}</template>
                  </div>
                </div>
                <div class="flex shrink-0 items-center gap-1.5">
                  <span class="tag tag-brand tabular-nums">{{ col.collaboration_count }} 篇</span>
                  <button
                    type="button"
                    class="btn-ghost btn-sm text-[11.5px]"
                    title="查看与该学者的合作证据"
                    @click="queryPathWith(col.scholar_id, col.name)"
                  >
                    证据
                  </button>
                </div>
              </div>
            </div>
            <p v-else class="m-0 py-4 text-center text-[13px] text-ink-muted">
              当前筛选条件下暂无已确认的合作学者记录。
            </p>
          </div>
        </aside>

        <!-- Right Interactive Ego Graph -->
        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-2 lg:col-span-8">
          <div v-if="egoChartOption" class="h-[calc(100dvh-185px)] min-h-[580px] w-full">
            <EChartPanel
              :option="egoChartOption"
              height="100%"
              show-zoom-controls
              aria-label="学者合作关系网络图"
              @chart-click="onEgoNodeClick"
            />
          </div>
          <div v-else class="flex h-[calc(100dvh-185px)] min-h-[520px] flex-col items-center justify-center gap-2 text-center">
            <User class="h-9 w-9 text-ink-muted/60" />
            <strong class="text-[14.5px] text-ink">在左侧搜索任意学者，秒级展开其学术合作圈</strong>
            <p class="m-0 max-w-md text-[13px] text-ink-muted">
              按指定学者直接查询 1 跳合作网络与合作频次，在 5 万–100 万级真实数据下依然稳定秒开；点击任意节点即可切换中心学者。
            </p>
          </div>
        </div>
      </div>
    </template>

    <!-- MODE 2: Direct Two-Scholar Shortest Path -->
    <template v-else-if="activeMode === 'path'">
      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-4">
        <div class="grid grid-cols-1 gap-3 md:grid-cols-[1fr_auto_1fr_auto] items-end">
          <ScholarPicker v-model="fromSelection" scope="real" label="起点学者" placeholder="搜索起点学者姓名…" />
          <button type="button" class="btn-secondary h-9 px-2.5" title="互换起终点" @click="swapPathEndpoints">
            <ArrowUpDown class="h-4 w-4" />
          </button>
          <ScholarPicker v-model="toSelection" scope="real" label="终点学者" placeholder="搜索终点学者姓名…" />
          <button
            type="button"
            class="btn-primary h-9"
            :disabled="pathLoading || !fromSelection || !toSelection"
            @click="runDirectPath"
          >
            <GitBranch class="h-4 w-4" />
            <span>{{ pathLoading ? '计算中…' : '查找最短合作路径' }}</span>
          </button>
        </div>

        <p v-if="pathError" class="rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger/5 p-3 text-[13px] text-sem-danger" role="alert">
          {{ isViewRebuildingError(pathError) ? '合著索引正在重建，请稍后再试。' : pathError.message }}
        </p>

        <div v-if="directPath" class="space-y-4 border-t border-hairline pt-4">
          <div v-if="directPath.found" class="space-y-4">
            <div class="flex flex-wrap items-center gap-2">
              <span class="tag tag-success">已找到最短合著路径</span>
              <span class="text-[13.5px] font-semibold text-ink tabular-nums">
                共 {{ directPath.hops ?? 0 }} 跳（{{ directPath.path_nodes.length }} 位学者）
              </span>
            </div>

            <!-- Visual Scholar Chain -->
            <div class="flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5">
              <template v-for="(node, idx) in directPath.path_nodes" :key="node.scholar_id">
                <RouterLink
                  :to="`/scholars/${node.scholar_id}`"
                  class="rounded-[var(--radius-sm)] border border-brand/30 bg-surface px-3 py-1.5 text-[13px] font-semibold text-ink no-underline hover:border-brand hover:text-brand"
                >
                  <div>{{ node.name }}</div>
                  <div v-if="node.affiliation" class="text-[11px] font-normal text-ink-muted">{{ node.affiliation }}</div>
                </RouterLink>
                <ArrowRight v-if="idx < directPath.path_nodes.length - 1" class="h-4 w-4 text-brand shrink-0" />
              </template>
            </div>

            <!-- Per-Edge Co-Authored Paper Evidence -->
            <div v-if="directPath.path_edges.length" class="space-y-3">
              <h3 class="m-0 text-[14px] font-semibold text-ink">逐边合著论文证据</h3>
              <div
                v-for="(edge, idx) in directPath.path_edges"
                :key="`${edge.source_id}-${edge.target_id}`"
                class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 space-y-2"
              >
                <div class="flex items-center justify-between gap-2 text-[13px]">
                  <strong class="text-ink">
                    第 {{ idx + 1 }} 跳：{{ directPath.path_nodes[idx]?.name }} ↔ {{ directPath.path_nodes[idx + 1]?.name }}
                  </strong>
                  <span class="tag tag-brand tabular-nums">共合著 {{ formatNumber(edge.weight) }} 篇</span>
                </div>
                <div class="divide-y divide-hairline rounded border border-hairline bg-surface">
                  <RouterLink
                    v-for="ev in edge.evidence"
                    :key="ev.achievement_id"
                    :to="`/works/${ev.achievement_id}`"
                    class="flex items-center justify-between gap-3 px-3 py-2 text-[12.5px] no-underline hover:bg-canvas"
                  >
                    <span class="flex items-center gap-2 min-w-0">
                      <FileText class="h-3.5 w-3.5 shrink-0 text-ink-muted" />
                      <span class="truncate text-ink">{{ ev.title }}</span>
                    </span>
                    <span class="shrink-0 text-[11.5px] text-ink-muted tabular-nums">{{ ev.statistical_year ?? '—' }}</span>
                  </RouterLink>
                </div>
              </div>
            </div>
          </div>

          <div v-else class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-5 text-center">
            <strong class="text-[14px] text-ink">在 {{ filters.maxHops }} 跳范围内未发现直接或间接合著路径</strong>
            <p class="mt-1 mb-0 text-[12.5px] text-ink-muted">
              两位学者在当前筛选范围内尚无共同署名链条，可放宽年份/机构条件后重试。
            </p>
          </div>
        </div>
      </div>
    </template>

    <!-- MODE 3: Optional Filtered Overview Graph -->
    <template v-else>
      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="text-[13px] text-ink-secondary">
            范围总览图适用于特定年份/机构/学科下的中小型子集（默认展示 2025–2026 核心合作骨干，最多渲染 800 条强连接边）。
          </div>
          <button type="button" class="btn-primary btn-sm" :disabled="overviewLoading" @click="loadOverviewGraph">
            <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': overviewLoading }" />
            <span>{{ overviewLoading ? '加载中…' : '按当前条件刷新总览图' }}</span>
          </button>
        </div>

        <div v-if="overviewError" class="rounded-[var(--radius-sm)] border border-sem-warn/30 bg-sem-warn/5 p-4 space-y-2 text-[13px]">
          <div class="font-semibold text-ink">{{ overviewError.message }}</div>
          <div class="flex flex-wrap gap-2">
            <button type="button" class="btn-primary btn-sm" @click="activeMode = 'scholar'">切换到「学者合作圈」（大库无上限）</button>
            <button type="button" class="btn-secondary btn-sm" @click="filtersOpen = true">展开年份/机构筛选缩小范围</button>
          </div>
        </div>

        <div v-else-if="overviewChartOption" class="h-[calc(100dvh-225px)] min-h-[580px] w-full">
          <EChartPanel
            :option="overviewChartOption"
            height="100%"
            show-zoom-controls
            aria-label="范围合作网络总览图"
          />
        </div>
        <div v-else-if="!overviewLoading" class="py-12 text-center text-[13px] text-ink-muted">
          当前筛选条件下暂无合作网络数据。
        </div>
      </div>
    </template>
  </section>
</template>
