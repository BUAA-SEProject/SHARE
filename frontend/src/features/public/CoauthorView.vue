<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import type { EChartsOption } from 'echarts'
import {
  ArrowRight,
  ArrowUpDown,
  ExternalLink,
  FileText,
  GitBranch,
  Network,
  SlidersHorizontal,
  Users,
} from '@lucide/vue'
import EChartPanel from './components/EChartPanel.vue'
import EntityPicker from './components/EntityPicker.vue'
import ScholarPicker from './components/ScholarPicker.vue'
import LoadingBar from '../../shared/ui/LoadingBar.vue'
import SlideDrawer from '../../shared/ui/SlideDrawer.vue'
import {
  PublicApiError,
  findDirectCollaborationPath,
  getCollaborationGraph,
  getScholarCollaboration,
  getStatistics,
  searchOrganizations,
  searchScholars,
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
const router = useRouter()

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

// Mode 1: Scholar Ego Network
const centerSelection = ref<ScholarSelection | null>(null)
const egoGraph = ref<ScholarCollaborationGraph | null>(null)
const egoLoading = ref(false)
const egoError = ref<PublicApiError | null>(null)
const featuredScholars = ref<ScholarSelection[]>([])
const historyTrail = ref<ScholarSelection[]>([])
const previewNode = ref<{ id: string; name: string; affiliation?: string | null; count?: number } | null>(null)
const showAllCollaborators = ref(false)

// Slide-over Evidence Drawer (preserves ego-network without switching modes!)
const evidenceOpen = ref(false)
const evidenceTargetName = ref('')
const evidenceLoading = ref(false)
const evidenceError = ref('')
const evidenceItems = ref<
  Array<{ achievement_id: string; title: string; statistical_year?: number | null }>
>([])
const evidenceTotalCount = ref(0)

// Mode 2: Two-Scholar Shortest Path
const fromSelection = ref<ScholarSelection | null>(null)
const toSelection = ref<ScholarSelection | null>(null)
const directPath = ref<DirectCollaborationPath | null>(null)
const pathLoading = ref(false)
const pathError = ref<PublicApiError | null>(null)

// Mode 3: Scoped Overview Graph (always scoped to an org/year to prevent 422 overflow)
const currentYear = new Date().getFullYear()
const overviewYearChoices = Array.from({ length: 6 }, (_, i) => currentYear - i)
const overviewOrgs = ref<Array<{ id: string; name: string }>>([])
const overviewSelectedOrgId = ref<string>('')
const overviewYear = ref<number>(overviewYearChoices.includes(2025) ? 2025 : currentYear)
const overviewGraph = ref<GraphResult | null>(null)
const overviewLoading = ref(false)
const overviewError = ref<string>('')

function setYear(field: 'yearFrom' | 'yearTo', event: Event) {
  const raw = (event.target as HTMLInputElement).value.trim()
  filters[field] = raw === '' ? null : Number(raw)
}

function syncUrl() {
  const query: Record<string, string> = {}
  if (activeMode.value !== 'scholar') query.mode = activeMode.value
  if (centerSelection.value) {
    query.scholar_id = centerSelection.value.id
    query.scholar_name = centerSelection.value.name
  }
  void router.replace({ name: 'coauthor', query })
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
    previewNode.value = null
    showAllCollaborators.value = false
    const resolvedCenter = { id: res.center_scholar.scholar_id, name: res.center_scholar.name }
    centerSelection.value = resolvedCenter
    if (!historyTrail.value.length || historyTrail.value[historyTrail.value.length - 1]?.id !== resolvedCenter.id) {
      historyTrail.value = [...historyTrail.value.slice(-5), resolvedCenter]
    }
    if (!fromSelection.value) {
      fromSelection.value = { ...resolvedCenter }
    }
    syncUrl()
  } catch (err) {
    egoError.value = err instanceof PublicApiError ? err : new PublicApiError(userFacingError(err))
  } finally {
    egoLoading.value = false
  }
}

async function openEvidenceDrawer(targetId: string, targetName: string, count: number) {
  if (!centerSelection.value) return
  evidenceOpen.value = true
  evidenceTargetName.value = targetName
  evidenceTotalCount.value = count
  evidenceLoading.value = true
  evidenceError.value = ''
  evidenceItems.value = []
  try {
    const res = await findDirectCollaborationPath({
      from_scholar_id: centerSelection.value.id,
      to_scholar_id: targetId,
      year_from: filters.yearFrom,
      year_to: filters.yearTo,
      topic_id: filters.topicIds[0] || null,
      org_id: filters.orgIds[0] || null,
      max_hops: 1,
    })
    evidenceItems.value = res.path_edges[0]?.evidence ?? []
  } catch (err) {
    evidenceError.value = userFacingError(err)
  } finally {
    evidenceLoading.value = false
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

function formatOverviewError(err: unknown): string {
  const msg = err instanceof Error ? err.message : String(err)
  if (msg.toLowerCase().includes('narrow the filters') || msg.includes('5000')) {
    return '该机构与年份组合的合作节点较多，请改选更小的时间区间或切换特定学科。'
  }
  return userFacingError(err)
}

async function ensureOverviewOrgs() {
  if (overviewOrgs.value.length) return
  try {
    const stats = await getStatistics({
      statistic: 'institution_ranking',
      type: 'paper',
      institution_role: 'affiliation',
      data_scope: 'real',
      top_n: 8,
    })
    const topOrgs = stats.rows
      .filter((r): r is Extract<typeof r, { kind: 'institution_ranking' }> => r.kind === 'institution_ranking')
      .map((r) => ({ id: r.organization_id, name: r.name }))
    if (topOrgs.length) {
      overviewOrgs.value = topOrgs
      if (!overviewSelectedOrgId.value) {
        overviewSelectedOrgId.value = topOrgs[0].id
      }
      return
    }
  } catch {
    // fallback to directory search below
  }
  try {
    const page = await searchOrganizations('', 8)
    overviewOrgs.value = page.items.map((o) => ({ id: o.id, name: o.name }))
    if (!overviewSelectedOrgId.value && overviewOrgs.value.length) {
      overviewSelectedOrgId.value = overviewOrgs.value[0].id
    }
  } catch {
    // Non-blocking
  }
}

async function loadOverviewGraph(orgIdOverride?: string) {
  await ensureOverviewOrgs()
  const chosenOrg = orgIdOverride ?? filters.orgIds[0] ?? overviewSelectedOrgId.value
  const allowAutoFallback = !orgIdOverride && !filters.orgIds.length
  const candidates = allowAutoFallback
    ? [
        ...(chosenOrg ? [chosenOrg] : []),
        ...overviewOrgs.value.map((o) => o.id).filter((id) => id !== chosenOrg),
      ]
    : [chosenOrg]

  overviewLoading.value = true
  overviewError.value = ''
  try {
    let lastErr: unknown = null
    for (const orgId of candidates) {
      try {
        overviewGraph.value = await getCollaborationGraph({
          data_scope: 'real',
          year_from: filters.yearFrom ?? overviewYear.value,
          year_to: filters.yearTo ?? overviewYear.value,
          ...(filters.topicIds.length ? { topic_ids: [...filters.topicIds] } : {}),
          ...(orgId ? { organization_ids: [orgId] } : {}),
        })
        if (orgId) overviewSelectedOrgId.value = orgId
        return
      } catch (err) {
        lastErr = err
        const isTooLarge =
          err instanceof PublicApiError &&
          (err.code === 'RANGE_TOO_LARGE' || err.message.includes('5000'))
        if (!allowAutoFallback || !isTooLarge) break
      }
    }
    overviewGraph.value = null
    overviewError.value = formatOverviewError(lastErr)
  } finally {
    overviewLoading.value = false
  }
}

function switchMode(mode: ViewMode) {
  activeMode.value = mode
  syncUrl()
  if (mode === 'overview' && !overviewGraph.value && !overviewLoading.value) {
    void loadOverviewGraph()
  }
}

function focusCollaborator(scholarId: string, name: string) {
  centerSelection.value = { id: scholarId, name }
  activeMode.value = 'scholar'
  void loadScholarNetwork(scholarId)
}

watch(
  () => [filters.yearFrom, filters.yearTo, filters.topicIds.join(','), filters.orgIds.join(',')],
  () => {
    if (activeMode.value === 'scholar' && centerSelection.value) {
      void loadScholarNetwork()
    } else if (activeMode.value === 'overview') {
      void loadOverviewGraph()
    }
  },
)

const egoChartOption = computed<EChartsOption | null>(() => {
  const g = egoGraph.value
  if (!g || !g.nodes.length) return null
  const centerId = g.center_scholar.scholar_id
  const centerAff = g.center_scholar.affiliation?.trim() ?? ''
  const colById = new Map(g.collaborators.map((c) => [c.scholar_id, c]))

  const nodeCount = g.nodes.length
  const compactViewport = typeof window !== 'undefined' && window.innerWidth < 640
  const dynamicRepulsion = compactViewport
    ? nodeCount <= 12 ? 320 : 220
    : nodeCount <= 12 ? 680 : nodeCount <= 25 ? 480 : 360
  const dynamicEdgeLength: [number, number] = compactViewport
    ? [65, 115]
    : nodeCount <= 12 ? [125, 200] : [95, 165]

  return {
    tooltip: {
      trigger: 'item',
      backgroundColor: '#ffffff',
      borderColor: '#e4e8e6',
      textStyle: { color: '#111816', fontSize: 12 },
      formatter: (params: unknown) => {
        const p = params as { dataType?: string; data?: { id?: string; name?: string; value?: number } }
        if (p.dataType === 'edge') {
          return `合作成果：<strong>${p.data?.value ?? 1}</strong> 篇`
        }
        const id = p.data?.id ?? ''
        if (id === centerId) {
          return `<strong>${g.center_scholar.name}</strong>${centerAff ? `<br/>${centerAff}` : ''}`
        }
        const col = colById.get(id)
        if (!col) return p.data?.name ?? ''
        return `<strong>${col.name}</strong>${col.affiliation ? `<br/>${col.affiliation}` : ''}<br/>合作 ${col.collaboration_count} 篇`
      },
    },
    series: [
      {
        type: 'graph',
        layout: 'force',
        roam: true,
        draggable: true,
        top: '12%',
        bottom: '12%',
        left: '12%',
        right: '12%',
        zoom: compactViewport ? 0.68 : nodeCount <= 15 ? 0.96 : 0.82,
        scaleLimit: { min: 0.35, max: 5 },
        force: {
          repulsion: dynamicRepulsion,
          edgeLength: dynamicEdgeLength,
          gravity: compactViewport ? 0.14 : 0.09,
          layoutAnimation: true,
        },
        emphasis: {
          focus: 'adjacency',
          lineStyle: { width: 4 },
        },
        label: {
          show: true,
          position: 'top',
          distance: 5,
          fontSize: 12,
          color: '#111816',
          textBorderColor: '#ffffff',
          textBorderWidth: 3,
        },
        lineStyle: { color: '#cbd5d1', curveness: 0.08, opacity: 0.72 },
        data: g.nodes.map((n) => {
          const isCenter = n.id === centerId
          const col = colById.get(n.id)
          const count = col?.collaboration_count ?? 1
          const sameOrg = Boolean(
            centerAff && col?.affiliation && col.affiliation.trim() === centerAff,
          )
          return {
            id: n.id,
            name: n.name,
            symbolSize: isCenter ? 42 : Math.min(32, 18 + count * 2.6),
            itemStyle: {
              color: isCenter ? '#0f5142' : sameOrg ? '#2f7a67' : '#c27803',
              borderColor: '#ffffff',
              borderWidth: isCenter ? 3 : 2,
              shadowBlur: isCenter ? 12 : 4,
              shadowColor: 'rgba(15, 81, 66, 0.18)',
            },
            label: {
              show: isCenter || g.nodes.length <= 32,
              fontWeight: isCenter ? 700 : 500,
              fontSize: isCenter ? 13.5 : 11.5,
              textBorderColor: '#ffffff',
              textBorderWidth: 3.5,
            },
          }
        }),
        links: g.edges.map((e) => ({
          source: e.source_id,
          target: e.target_id,
          value: e.weight,
          lineStyle: {
            width: Math.min(5, 1.4 + e.weight * 0.6),
            color: e.source_id === centerId || e.target_id === centerId ? '#0f5142' : '#cbd5d1',
            opacity: e.source_id === centerId || e.target_id === centerId ? 0.65 : 0.4,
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
        top: '10%',
        bottom: '10%',
        left: '10%',
        right: '10%',
        zoom: nodeCount <= 25 ? 0.95 : 0.82,
        scaleLimit: { min: 0.35, max: 5 },
        force: {
          repulsion: nodeCount <= 30 ? 420 : 250,
          edgeLength: nodeCount <= 30 ? [85, 150] : [60, 120],
          gravity: 0.09,
        },
        emphasis: { focus: 'adjacency' },
        label: {
          show: g.nodes.length <= 40,
          position: 'top',
          distance: 4,
          fontSize: 11.5,
          color: '#111816',
          textBorderColor: '#ffffff',
          textBorderWidth: 3,
        },
        lineStyle: { color: '#cbd5d1', opacity: 0.65 },
        data: g.nodes.map((n) => ({
          id: n.id,
          name: n.name,
          symbolSize: Math.min(34, 15 + Math.sqrt(n.degree) * 3.8),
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
  const ev = payload as {
    dataType?: string
    data?: { id?: string; name?: string; source?: string; target?: string; value?: number }
  } | null
  if (!ev) return
  if (ev.dataType === 'edge' && ev.data && egoGraph.value) {
    const centerId = egoGraph.value.center_scholar.scholar_id
    const otherId = ev.data.source === centerId ? ev.data.target : ev.data.source
    if (!otherId) return
    const col = egoGraph.value.collaborators.find((c) => c.scholar_id === otherId)
    const nodeName =
      col?.name ?? egoGraph.value.nodes.find((n) => n.id === otherId)?.name ?? '合作学者'
    void openEvidenceDrawer(otherId, nodeName, col?.collaboration_count ?? ev.data.value ?? 1)
    return
  }
  if (ev.dataType === 'node' && ev.data?.id && ev.data.id !== centerSelection.value?.id) {
    const col = egoGraph.value?.collaborators.find((c) => c.scholar_id === ev.data?.id)
    previewNode.value = {
      id: ev.data.id,
      name: col?.name ?? ev.data.name ?? '学者',
      affiliation: col?.affiliation ?? null,
      count: col?.collaboration_count,
    }
  }
}

const visibleCollaborators = computed(() => {
  const all = egoGraph.value?.collaborators ?? []
  return showAllCollaborators.value ? all : all.slice(0, 10)
})

async function bootstrapDefaultScholar() {
  try {
    const res = await searchScholars({
      mode: 'scholar',
      q: '',
      page_size: 8,
      data_scope: 'real',
      sort: 'time',
    })
    const candidates = res.results.slice(0, 6).map((s) => ({ id: s.id, name: s.name }))
    featuredScholars.value = candidates
    if (!centerSelection.value && candidates.length) {
      // Pick first scholar that has collaborators
      for (const c of candidates.slice(0, 4)) {
        try {
          const g = await getScholarCollaboration(c.id, { limit: 30 })
          if (g.collaborators.length >= 2) {
            egoGraph.value = g
            centerSelection.value = { id: g.center_scholar.scholar_id, name: g.center_scholar.name }
            fromSelection.value = { ...centerSelection.value }
            syncUrl()
            return
          }
        } catch {
          // try next
        }
      }
      await loadScholarNetwork(candidates[0].id)
    }
  } catch {
    // Non-blocking
  }
}

onMounted(() => {
  const qMode = typeof route.query.mode === 'string' ? route.query.mode : ''
  const qId = typeof route.query.scholar_id === 'string' ? route.query.scholar_id : ''
  const qName = typeof route.query.scholar_name === 'string' ? route.query.scholar_name : ''
  if (qMode === 'path' || qMode === 'overview') {
    activeMode.value = qMode
  }
  if (qId) {
    centerSelection.value = { id: qId, name: qName || '已选学者' }
    fromSelection.value = { id: qId, name: qName || '已选学者' }
    void loadScholarNetwork(qId)
  } else {
    void bootstrapDefaultScholar()
  }
  if (activeMode.value === 'overview') {
    void loadOverviewGraph()
  }
})
</script>

<template>
  <section class="mx-auto max-w-[1440px] space-y-4 px-4 py-4 lg:px-6">
    <!-- Clean Header & Mode Switch -->
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <Network class="h-5 w-5 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">合作网络</h1>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <div class="inline-flex rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5">
          <button
            type="button"
            :class="[
              'inline-flex h-[30px] cursor-pointer items-center gap-1.5 rounded-[4px] px-3 text-[13px] font-medium transition-colors',
              activeMode === 'scholar' ? 'bg-surface text-brand shadow-xs' : 'text-ink-secondary hover:text-ink',
            ]"
            @click="switchMode('scholar')"
          >
            <Users class="h-3.5 w-3.5" />
            <span>学者合作圈</span>
          </button>
          <button
            type="button"
            :class="[
              'inline-flex h-[30px] cursor-pointer items-center gap-1.5 rounded-[4px] px-3 text-[13px] font-medium transition-colors',
              activeMode === 'path' ? 'bg-surface text-brand shadow-xs' : 'text-ink-secondary hover:text-ink',
            ]"
            @click="switchMode('path')"
          >
            <GitBranch class="h-3.5 w-3.5" />
            <span>合作路径</span>
          </button>
          <button
            type="button"
            :class="[
              'inline-flex h-[30px] cursor-pointer items-center gap-1.5 rounded-[4px] px-3 text-[13px] font-medium transition-colors',
              activeMode === 'overview' ? 'bg-surface text-brand shadow-xs' : 'text-ink-secondary hover:text-ink',
            ]"
            @click="switchMode('overview')"
          >
            <Network class="h-3.5 w-3.5" />
            <span>机构总览</span>
          </button>
        </div>

        <button type="button" class="btn-secondary btn-sm" @click="filtersOpen = !filtersOpen">
          <SlidersHorizontal class="h-3.5 w-3.5" />
          <span>{{ filtersOpen ? '收起筛选' : '年份与学科' }}</span>
        </button>
      </div>
    </header>

    <!-- Collapsible Filter Strip -->
    <div
      v-if="filtersOpen"
      class="grid grid-cols-1 gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-4 sm:grid-cols-2 lg:grid-cols-4"
    >
      <label class="block space-y-1 text-[12px] font-medium text-ink-secondary">
        <span>起始年份</span>
        <input
          id="coauthor-year-from"
          name="year_from"
          :value="filters.yearFrom ?? ''"
          type="number"
          min="1950"
          max="2030"
          placeholder="不限"
          class="field-input tabular-nums"
          @input="setYear('yearFrom', $event)"
        />
      </label>
      <label class="block space-y-1 text-[12px] font-medium text-ink-secondary">
        <span>结束年份</span>
        <input
          id="coauthor-year-to"
          name="year_to"
          :value="filters.yearTo ?? ''"
          type="number"
          min="1950"
          max="2030"
          placeholder="不限"
          class="field-input tabular-nums"
          @input="setYear('yearTo', $event)"
        />
      </label>
      <div>
        <EntityPicker v-model="filters.orgIds" kind="organizations" :max="1" label="限定机构" />
      </div>
      <div>
        <EntityPicker v-model="filters.topicIds" kind="topics" :max="1" label="限定学科" />
      </div>
    </div>

    <!-- MODE 1: Scholar Ego Network -->
    <template v-if="activeMode === 'scholar'">
      <div class="grid grid-cols-1 gap-4 lg:grid-cols-12">
        <aside class="space-y-3.5 lg:col-span-4">
          <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
            <ScholarPicker
              v-model="centerSelection"
              scope="real"
              label="搜索中心学者"
              placeholder="输入学者姓名…"
              @update:model-value="(val) => { if (val) loadScholarNetwork(val.id) }"
            />
            <div v-if="featuredScholars.length" class="flex flex-wrap items-center gap-1.5">
              <span class="text-[11.5px] text-ink-muted">推荐：</span>
              <button
                v-for="s in featuredScholars.slice(0, 4)"
                :key="s.id"
                type="button"
                :class="[
                  'cursor-pointer rounded border px-2 py-0.5 text-[11.5px] transition-colors',
                  centerSelection?.id === s.id
                    ? 'border-brand/40 bg-brand-soft font-medium text-brand-ink'
                    : 'border-hairline bg-canvas text-ink-secondary hover:border-brand/40 hover:text-brand',
                ]"
                @click="focusCollaborator(s.id, s.name)"
              >
                {{ s.name }}
              </button>
            </div>
          </div>

          <p
            v-if="egoError"
            class="rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-3 text-[13px] text-sem-danger"
            role="alert"
          >
            {{ isViewRebuildingError(egoError) ? '合著关系正在同步，请稍后重试。' : egoError.message }}
          </p>

          <div v-if="egoGraph" class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
            <div class="flex items-start justify-between gap-2 border-b border-hairline pb-3">
              <div class="min-w-0">
                <div class="truncate text-[15px] font-semibold text-ink">
                  {{ egoGraph.center_scholar.name }}
                </div>
                <div v-if="egoGraph.center_scholar.affiliation" class="truncate text-[12px] text-ink-secondary">
                  {{ egoGraph.center_scholar.affiliation }}
                </div>
              </div>
              <RouterLink
                class="btn-secondary btn-sm shrink-0"
                :to="`/scholars/${egoGraph.center_scholar.scholar_id}`"
              >
                <span>主页</span>
                <ExternalLink class="h-3 w-3" />
              </RouterLink>
            </div>

            <div class="flex items-center justify-between text-[12px] text-ink-muted">
              <span>主要合作者（{{ egoGraph.collaborators.length }} 位）</span>
              <span class="flex items-center gap-2 text-[11px]">
                <span class="inline-flex items-center gap-1">
                  <span class="h-2 w-2 rounded-full bg-[#2f7a67]" />同机构
                </span>
                <span class="inline-flex items-center gap-1">
                  <span class="h-2 w-2 rounded-full bg-[#c27803]" />跨机构
                </span>
              </span>
            </div>

            <div v-if="egoGraph.collaborators.length" class="divide-y divide-hairline">
              <div
                v-for="col in visibleCollaborators"
                :key="col.scholar_id"
                class="flex items-center justify-between gap-2 py-2.5"
              >
                <div class="min-w-0">
                  <button
                    type="button"
                    class="cursor-pointer truncate border-0 bg-transparent p-0 text-left text-[13.5px] font-semibold text-ink hover:text-brand"
                    @click="focusCollaborator(col.scholar_id, col.name)"
                  >
                    {{ col.name }}
                  </button>
                  <div class="truncate text-[11.5px] text-ink-muted">
                    <template v-if="col.affiliation">{{ col.affiliation }}</template>
                    <template v-if="col.affiliation && col.latest_year"> · </template>
                    <template v-if="col.latest_year">{{ col.latest_year }} 年</template>
                  </div>
                </div>
                <div class="flex shrink-0 items-center gap-1.5">
                  <button
                    type="button"
                    class="tag tag-brand cursor-pointer border-0 tabular-nums hover:opacity-85"
                    title="查看共同署名成果"
                    @click="openEvidenceDrawer(col.scholar_id, col.name, col.collaboration_count)"
                  >
                    {{ col.collaboration_count }} 篇
                  </button>
                </div>
              </div>
              <div v-if="egoGraph.collaborators.length > 10" class="pt-2.5 text-center">
                <button
                  type="button"
                  class="btn-secondary btn-sm w-full justify-center"
                  @click="showAllCollaborators = !showAllCollaborators"
                >
                  {{
                    showAllCollaborators
                      ? '收起列表'
                      : `展开全部 ${egoGraph.collaborators.length} 位合作者`
                  }}
                </button>
              </div>
            </div>
            <p v-else class="m-0 py-4 text-center text-[13px] text-ink-muted">
              当前条件下暂无合作记录。
            </p>
          </div>
        </aside>

        <!-- Right Interactive Graph -->
        <div class="space-y-2.5 rounded-[var(--radius-md)] border border-hairline bg-surface p-3 lg:col-span-8">
          <div
            v-if="historyTrail.length > 1 || previewNode"
            class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-2 text-[12px]"
          >
            <div v-if="historyTrail.length > 1" class="flex flex-wrap items-center gap-1 text-ink-muted">
              <span>浏览路径：</span>
              <template v-for="(item, idx) in historyTrail" :key="`${item.id}-${idx}`">
                <button
                  type="button"
                  :class="[
                    'cursor-pointer border-0 bg-transparent p-0 text-[12px]',
                    idx === historyTrail.length - 1
                      ? 'font-semibold text-ink'
                      : 'text-brand hover:underline',
                  ]"
                  @click="focusCollaborator(item.id, item.name)"
                >
                  {{ item.name }}
                </button>
                <span v-if="idx < historyTrail.length - 1">›</span>
              </template>
            </div>
            <div
              v-if="previewNode"
              class="ml-auto flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] border border-brand/25 bg-brand-soft/60 px-2.5 py-1"
            >
              <span class="font-semibold text-brand-ink">{{ previewNode.name }}</span>
              <span v-if="previewNode.affiliation" class="text-ink-secondary">
                {{ previewNode.affiliation }}
              </span>
              <button
                type="button"
                class="btn-primary btn-sm h-6 px-2 text-[11.5px]"
                @click="focusCollaborator(previewNode.id, previewNode.name)"
              >
                设为中心
              </button>
              <button
                v-if="previewNode.count"
                type="button"
                class="btn-secondary btn-sm h-6 px-2 text-[11.5px]"
                @click="openEvidenceDrawer(previewNode.id, previewNode.name, previewNode.count)"
              >
                共同成果 ({{ previewNode.count }})
              </button>
              <RouterLink
                class="btn-secondary btn-sm h-6 px-2 text-[11.5px] no-underline"
                :to="`/scholars/${previewNode.id}`"
              >
                查看主页
              </RouterLink>
            </div>
          </div>

          <div class="h-[calc(100dvh-190px)] min-h-[540px] w-full">
            <EChartPanel
              :option="egoChartOption"
              :loading="egoLoading"
              :empty="!egoLoading && !egoChartOption"
              empty-text="在左侧搜索学者查看合作关系图"
              height="100%"
              show-zoom-controls
              aria-label="学者合作关系网络图"
              @chart-click="onEgoNodeClick"
            />
          </div>
        </div>
      </div>
    </template>

    <!-- MODE 2: Two-Scholar Shortest Path -->
    <template v-else-if="activeMode === 'path'">
      <div class="relative rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-4">
        <LoadingBar
          :active="pathLoading"
          label="正在计算合作路径"
          class="absolute inset-x-0 top-0 rounded-t-[var(--radius-md)]"
        />
        <div class="grid grid-cols-1 items-end gap-3 md:grid-cols-[1fr_auto_1fr_auto]">
          <ScholarPicker v-model="fromSelection" scope="real" label="起点学者" placeholder="搜索学者姓名…" />
          <button type="button" class="btn-secondary h-[34px] px-2.5" title="互换" @click="swapPathEndpoints">
            <ArrowUpDown class="h-4 w-4" />
          </button>
          <ScholarPicker v-model="toSelection" scope="real" label="终点学者" placeholder="搜索学者姓名…" />
          <button
            type="button"
            class="btn-primary h-[34px]"
            :disabled="pathLoading || !fromSelection || !toSelection"
            @click="runDirectPath"
          >
            <GitBranch class="h-4 w-4" />
            <span>{{ pathLoading ? '查找中…' : '查找路径' }}</span>
          </button>
        </div>

        <p
          v-if="pathError"
          class="rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-3 text-[13px] text-sem-danger"
          role="alert"
        >
          {{ isViewRebuildingError(pathError) ? '合著索引正在同步，请稍后重试。' : pathError.message }}
        </p>

        <div v-if="directPath" class="space-y-4 border-t border-hairline pt-4">
          <div v-if="directPath.found" class="space-y-4">
            <div class="flex flex-wrap items-center gap-2">
              <span class="tag tag-success">
                {{ directPath.hops === 1 ? '直接合作' : `${directPath.hops} 步关联` }}
              </span>
              <span class="text-[13px] text-ink-secondary tabular-nums">
                经过 {{ directPath.path_nodes.length }} 位学者
              </span>
            </div>

            <div class="flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5">
              <template v-for="(node, idx) in directPath.path_nodes" :key="node.scholar_id">
                <RouterLink
                  :to="`/scholars/${node.scholar_id}`"
                  class="rounded-[var(--radius-sm)] border border-brand/30 bg-surface px-3 py-1.5 text-[13px] font-semibold text-ink no-underline hover:border-brand hover:text-brand"
                >
                  <div>{{ node.name }}</div>
                  <div v-if="node.affiliation" class="text-[11px] font-normal text-ink-muted">
                    {{ node.affiliation }}
                  </div>
                </RouterLink>
                <ArrowRight v-if="idx < directPath.path_nodes.length - 1" class="h-4 w-4 shrink-0 text-brand" />
              </template>
            </div>

            <div v-if="directPath.path_edges.length" class="space-y-3">
              <h3 class="m-0 text-[14px] font-semibold text-ink">合作论文</h3>
              <div
                v-for="(edge, idx) in directPath.path_edges"
                :key="`${edge.source_id}-${edge.target_id}`"
                class="space-y-2 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5"
              >
                <div class="flex items-center justify-between gap-2 text-[13px]">
                  <strong class="text-ink">
                    {{ directPath.path_nodes[idx]?.name }} ↔ {{ directPath.path_nodes[idx + 1]?.name }}
                  </strong>
                  <span class="tag tag-brand tabular-nums">{{ formatNumber(edge.weight) }} 篇</span>
                </div>
                <div class="divide-y divide-hairline rounded border border-hairline bg-surface">
                  <RouterLink
                    v-for="ev in edge.evidence"
                    :key="ev.achievement_id"
                    :to="`/works/${ev.achievement_id}`"
                    class="flex items-center justify-between gap-3 px-3 py-2 text-[12.5px] no-underline hover:bg-canvas"
                  >
                    <span class="flex min-w-0 items-center gap-2">
                      <FileText class="h-3.5 w-3.5 shrink-0 text-ink-muted" />
                      <span class="truncate text-ink">{{ ev.title }}</span>
                    </span>
                    <span class="shrink-0 text-[11.5px] text-ink-muted tabular-nums">
                      {{ ev.statistical_year ?? '—' }}
                    </span>
                  </RouterLink>
                </div>
              </div>
            </div>
          </div>

          <div v-else class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-5 text-center">
            <strong class="text-[14px] text-ink">未找到合作路径</strong>
            <p class="mt-1 mb-0 text-[12.5px] text-ink-muted">
              两位学者在当前筛选范围内暂未形成合著关联。
            </p>
          </div>
        </div>
      </div>
    </template>

    <!-- MODE 3: Scoped Institution Overview -->
    <template v-else>
      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              v-for="org in overviewOrgs"
              :key="org.id"
              type="button"
              :class="[
                'cursor-pointer rounded-[var(--radius-sm)] border px-2.5 py-1 text-[12.5px] font-medium transition-colors',
                overviewSelectedOrgId === org.id
                  ? 'border-brand bg-brand-soft text-brand-ink'
                  : 'border-hairline bg-canvas text-ink-secondary hover:border-brand/40 hover:text-ink',
              ]"
              @click="overviewSelectedOrgId = org.id; loadOverviewGraph(org.id)"
            >
              {{ org.name }}
            </button>
          </div>

          <div class="flex items-center gap-2">
            <label for="overview-year" class="text-[12px] text-ink-muted">年份</label>
            <select
              id="overview-year"
              v-model.number="overviewYear"
              name="overview_year"
              class="field-select h-[30px] w-auto py-0 text-[12.5px] tabular-nums"
              @change="loadOverviewGraph()"
            >
              <option v-for="y in overviewYearChoices" :key="y" :value="y">{{ y }}</option>
            </select>
          </div>
        </div>

        <div
          v-if="overviewError"
          class="rounded-[var(--radius-sm)] border border-sem-warn/30 bg-sem-warn-bg p-4 space-y-2 text-[13px]"
        >
          <div class="font-medium text-sem-warn">{{ overviewError }}</div>
          <button type="button" class="btn-secondary btn-sm" @click="switchMode('scholar')">
            切换到学者合作圈
          </button>
        </div>

        <div v-else class="h-[calc(100dvh-220px)] min-h-[540px] w-full">
          <EChartPanel
            :option="overviewChartOption"
            :loading="overviewLoading"
            :empty="!overviewLoading && !overviewChartOption"
            empty-text="当前机构与年份下暂无合作网络"
            height="100%"
            show-zoom-controls
            aria-label="机构合作网络总览"
          />
        </div>
      </div>
    </template>

    <!-- Slide-over Coauthor Evidence Drawer (keeps Ego Graph intact!) -->
    <SlideDrawer
      v-model:open="evidenceOpen"
      :title="`${centerSelection?.name ?? ''} ↔ ${evidenceTargetName}`"
      :subtitle="`共同合作 ${evidenceTotalCount} 篇`"
    >
      <div v-if="evidenceLoading" class="space-y-2.5" role="status">
        <div v-for="n in 4" :key="n" class="h-12 animate-pulse rounded bg-subtle" />
      </div>
      <p v-else-if="evidenceError" class="text-[13px] text-sem-danger">{{ evidenceError }}</p>
      <div v-else-if="evidenceItems.length" class="divide-y divide-hairline">
        <RouterLink
          v-for="ev in evidenceItems"
          :key="ev.achievement_id"
          :to="`/works/${ev.achievement_id}`"
          class="flex items-start justify-between gap-3 py-3 no-underline hover:text-brand"
        >
          <span class="text-[13px] font-medium leading-snug text-ink hover:text-brand">
            {{ ev.title }}
          </span>
          <span class="shrink-0 font-mono text-[12px] text-ink-muted tabular-nums">
            {{ ev.statistical_year ?? '—' }}
          </span>
        </RouterLink>
      </div>
      <p v-else class="text-[13px] text-ink-muted">暂无可展示的合作成果记录。</p>
    </SlideDrawer>
  </section>
</template>
