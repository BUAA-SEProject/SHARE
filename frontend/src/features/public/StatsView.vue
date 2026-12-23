<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useDebounceFn } from '@vueuse/core'
import type { EChartsOption } from 'echarts'
import {
  ArrowUpRight,
  BarChart3,
  Building2,
  RefreshCw,
  SlidersHorizontal,
  TrendingUp,
} from '@lucide/vue'
import EChartPanel from './components/EChartPanel.vue'
import EntityPicker from './components/EntityPicker.vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import { useScopeStore, parseDataScope } from '../../shared/scope'
import { PublicApiError, getStatistics } from './public-api'
import { isViewRebuildingError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  achievementTypeOrder,
  dataScopeLabels,
  defaultOrganizationRole,
  formatDateTime,
  formatNumber,
  formatPercent,
  formatShortVersion,
  organizationRoleLabels,
  rolesForAchievementType,
  statisticLabels,
  topicSystemLabels,
} from './public-format'
import {
  buildStatisticsQuery,
  defaultStatisticsForm,
  statisticsFormErrors,
} from './public-query'
import type { StatisticsFormState } from './public-query'
import type {
  AchievementType,
  DataScope,
  StatisticsName,
  StatisticsQuery,
  StatisticsResult,
  TopicSystem,
} from './public-types'

const route = useRoute()
const router = useRouter()
const scopeStore = useScopeStore()

const form = reactive<StatisticsFormState>(defaultStatisticsForm())
const result = ref<StatisticsResult | null>(null)
const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const validationError = ref('')
const lastQuery = ref<StatisticsQuery | null>(null)
const advancedOpen = ref(false)
let requestSequence = 0
let mounted = false

const statisticChoices: Array<{ value: StatisticsName; label: string }> = [
  { value: 'institution_ranking', label: '机构排名' },
  { value: 'topic_distribution', label: '领域分布' },
  { value: 'keyword_trend', label: '热词趋势' },
]
const scopeChoices: DataScope[] = ['real', 'simulated', 'mixed']
const typeChoices = achievementTypeOrder
const topicSystemChoices: TopicSystem[] = ['topic', 'moe-2022']
const topNChoices = [10, 20, 50]

const roleOptions = computed(() => rolesForAchievementType(form.type))

function setYear(field: 'yearFrom' | 'yearTo', event: Event) {
  const input = event.target as HTMLInputElement
  const raw = input.value.trim()
  form[field] = raw === '' ? null : Number(raw)
}

function setTopN(event: Event) {
  form.topN = Number((event.target as HTMLSelectElement).value)
}

watch(
  () => form.type,
  (type: AchievementType) => {
    form.institutionRole = defaultOrganizationRole(type)
  },
)

function truncateLabel(label: string, limit = 44): string {
  return label.length > limit ? `${label.slice(0, limit - 1)}…` : label
}

function scopeLabel(scope: string): string {
  return dataScopeLabels[scope as DataScope] ?? scope
}

function sortedInstitutionRows(value: StatisticsResult) {
  return value.rows
    .filter(
      (row): row is Extract<StatisticsResult['rows'][number], { kind: 'institution_ranking' }> =>
        row.kind === 'institution_ranking',
    )
    .slice()
    .sort(
      (left, right) =>
        right.count - left.count ||
        left.rank - right.rank ||
        left.name.localeCompare(right.name, 'zh-CN'),
    )
}

function sortedTopicRows(value: StatisticsResult) {
  return value.rows
    .filter(
      (row): row is Extract<StatisticsResult['rows'][number], { kind: 'topic_distribution' }> =>
        row.kind === 'topic_distribution',
    )
    .slice()
    .sort((left, right) => right.count - left.count || left.name.localeCompare(right.name, 'zh-CN'))
}

function chartOptionFor(value: StatisticsResult): EChartsOption | null {
  if (value.statistic === 'institution_ranking') {
    const rows = sortedInstitutionRows(value)
    if (!rows.length) return null
    return {
      aria: { enabled: true },
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: 'shadow' },
        formatter: (params: unknown) => {
          const item = Array.isArray(params) ? params[0] : params
          const idx =
            typeof (item as { dataIndex?: number })?.dataIndex === 'number'
              ? (item as { dataIndex: number }).dataIndex
              : -1
          const row = rows[idx]
          if (!row) return ''
          return `<strong>#${row.rank} ${row.name}</strong><br/>成果数：${formatNumber(row.count)}<br/><span style="color:#6e7d77;font-size:11px">点击柱条查看该机构成果</span>`
        },
      },
      grid: { left: 14, right: 48, top: 14, bottom: 18, containLabel: true },
      xAxis: {
        type: 'value',
        minInterval: 1,
        splitLine: { lineStyle: { color: '#e4e8e6' } },
        axisLabel: { color: '#6e7d77' },
      },
      yAxis: {
        type: 'category',
        inverse: true,
        data: rows.map((row) => truncateLabel(`#${row.rank} ${row.name}`, 44)),
        axisLabel: { color: '#111816', width: 270, overflow: 'truncate', fontSize: 12 },
        axisTick: { show: false },
        axisLine: { lineStyle: { color: '#e4e8e6' } },
      },
      series: [
        {
          name: '成果数',
          type: 'bar',
          cursor: 'pointer',
          barMaxWidth: 22,
          data: rows.map((row) => ({ value: row.count, orgId: row.organization_id, orgName: row.name })),
          itemStyle: { color: '#0f5142', borderRadius: [0, 4, 4, 0] },
          emphasis: { itemStyle: { color: '#0a3d31' } },
          label: { show: true, position: 'right', color: '#111816', fontWeight: 600 },
        },
      ],
    }
  }

  if (value.statistic === 'topic_distribution') {
    const rows = sortedTopicRows(value)
    if (!rows.length) return null
    return {
      aria: { enabled: true },
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: 'shadow' },
        formatter: (params: unknown) => {
          const item = Array.isArray(params) ? params[0] : params
          const idx =
            typeof (item as { dataIndex?: number })?.dataIndex === 'number'
              ? (item as { dataIndex: number }).dataIndex
              : -1
          const row = rows[idx]
          if (!row) return ''
          return `<strong>${row.name}</strong><br/>成果数：${formatNumber(row.count)}<br/><span style="color:#6e7d77;font-size:11px">点击柱条查看该领域成果</span>`
        },
      },
      grid: { left: 14, right: 48, top: 14, bottom: 18, containLabel: true },
      xAxis: {
        type: 'value',
        minInterval: 1,
        splitLine: { lineStyle: { color: '#e4e8e6' } },
        axisLabel: { color: '#6e7d77' },
      },
      yAxis: {
        type: 'category',
        inverse: true,
        data: rows.map((row) => truncateLabel(row.name, 40)),
        axisLabel: { color: '#111816', width: 240, overflow: 'truncate', fontSize: 12 },
        axisTick: { show: false },
        axisLine: { lineStyle: { color: '#e4e8e6' } },
      },
      series: [
        {
          name: '成果数',
          type: 'bar',
          cursor: 'pointer',
          barMaxWidth: 24,
          data: rows.map((row) => ({ value: row.count, topicId: row.topic_id, topicName: row.name })),
          itemStyle: { color: '#9a5b00', borderRadius: [0, 4, 4, 0] },
          label: { show: true, position: 'right', color: '#6b4200', fontWeight: 600 },
        },
      ],
    }
  }

  const rows = value.rows.filter(
    (row): row is Extract<StatisticsResult['rows'][number], { kind: 'keyword_trend' }> =>
      row.kind === 'keyword_trend',
  )
  if (!rows.length) return null
  const years = [...new Set(rows.map((row) => row.year))].sort((left, right) => left - right)
  const totals = new Map<string, number>()
  for (const row of rows) totals.set(row.keyword, (totals.get(row.keyword) ?? 0) + row.count)
  const topKeywords = [...totals.entries()]
    .sort((left, right) => right[1] - left[1] || left[0].localeCompare(right[0]))
    .slice(0, 8)
    .map(([keyword]) => keyword)
  const counts = new Map<string, number>()
  for (const row of rows) counts.set(`${row.keyword}|${row.year}`, row.count)
  const palette = [
    '#0f5142',
    '#9a5b00',
    '#1d4ed8',
    '#8a4f6d',
    '#4d7c0f',
    '#b45309',
    '#0369a1',
    '#6d28d9',
  ]
  return {
    aria: { enabled: true },
    tooltip: { trigger: 'axis' },
    legend: { type: 'scroll', bottom: 0, textStyle: { color: '#4a5954' } },
    color: palette,
    grid: { left: 14, right: 40, top: 24, bottom: 58, containLabel: true },
    xAxis: {
      type: 'category',
      boundaryGap: false,
      data: years.map((year) => `${year} 年`),
      axisLabel: { color: '#6e7d77' },
    },
    yAxis: {
      type: 'value',
      minInterval: 1,
      name: '成果数',
      nameTextStyle: { color: '#6e7d77' },
      splitLine: { lineStyle: { color: '#e4e8e6' } },
      axisLabel: { color: '#6e7d77' },
    },
    series: topKeywords.map((keyword) => ({
      name: keyword,
      type: 'line',
      cursor: 'pointer',
      data: years.map((year) => counts.get(`${keyword}|${year}`) ?? null),
      connectNulls: false,
      symbolSize: 6,
      lineStyle: { width: 2 },
      emphasis: { focus: 'series' },
    })),
  }
}

const chartOption = computed<EChartsOption | null>(() => {
  const value = result.value
  return value ? chartOptionFor(value) : null
})

const chartHeight = computed(() => {
  const value = result.value
  if (!value) return '24rem'
  if (value.statistic === 'institution_ranking') {
    const count = value.rows.filter((r) => r.kind === 'institution_ranking').length
    return `${Math.max(20, Math.min(44, count * 2.05))}rem`
  }
  if (value.statistic === 'topic_distribution') {
    const count = value.rows.filter((r) => r.kind === 'topic_distribution').length
    return `${Math.max(18, Math.min(36, count * 2.3))}rem`
  }
  return '25rem'
})

const chartFootnote = computed(() => {
  const stat = result.value?.statistic
  if (stat === 'institution_ranking') {
    return '点击任意机构柱条可直接下钻检索该机构成果；多机构合著成果按机构去重分别计入。'
  }
  if (stat === 'topic_distribution') {
    return '点击任意领域柱条可直接下钻检索该领域成果；不同分类体系独立统计，不作等价合并。'
  }
  return '点击折线上的关键词数据点可直接检索相关成果；图中展示年度总量最高的 8 个热词走势。'
})

function onChartClick(payload: unknown) {
  const value = result.value
  if (!value) return
  const ev = payload as { seriesName?: string; data?: Record<string, unknown> } | null
  if (!ev) return

  if (value.statistic === 'institution_ranking' && typeof ev.data?.orgId === 'string') {
    void router.push({
      name: 'public-home',
      query: {
        organization_id: ev.data.orgId,
        ...(typeof ev.data.orgName === 'string' ? { organization_name: ev.data.orgName } : {}),
        type: form.type,
        data_scope: form.dataScope,
      },
    })
  } else if (value.statistic === 'topic_distribution' && typeof ev.data?.topicId === 'string') {
    void router.push({
      name: 'public-home',
      query: {
        topic_id: ev.data.topicId,
        ...(typeof ev.data.topicName === 'string' ? { topic_name: ev.data.topicName } : {}),
        type: form.type,
        data_scope: form.dataScope,
      },
    })
  } else if (value.statistic === 'keyword_trend' && typeof ev.seriesName === 'string') {
    void router.push({
      name: 'public-home',
      query: {
        q: ev.seriesName,
        type: form.type,
        data_scope: form.dataScope,
      },
    })
  }
}

async function quickSwitchToSimulated() {
  form.dataScope = 'simulated'
  scopeStore.setScope('simulated')
  await applyFilters()
}

async function quickSwitchToRealAwards() {
  form.dataScope = 'real'
  scopeStore.setScope('real')
  form.type = 'award'
  await applyFilters()
}

type ChartTable = { columns: string[]; rows: string[][] }
const chartTable = computed<ChartTable | null>(() => {
  const value = result.value
  if (!value) return null
  if (value.statistic === 'institution_ranking') {
    return {
      columns: ['名次', '机构', '角色', '成果数'],
      rows: sortedInstitutionRows(value).map((row) => [
        String(row.rank),
        row.name,
        organizationRoleLabels[row.role] ?? row.role,
        formatNumber(row.count),
      ]),
    }
  }
  if (value.statistic === 'topic_distribution') {
    return {
      columns: ['领域', '体系', '版本', '成果数'],
      rows: sortedTopicRows(value).map((row) => [
        row.name,
        topicSystemLabels[row.system] ?? row.system,
        row.system_version,
        formatNumber(row.count),
      ]),
    }
  }
  return {
    columns: ['关键词', '年份', '排名', '年总量', '覆盖率'],
    rows: value.rows
      .filter((row) => row.kind === 'keyword_trend')
      .map((row) => [
        row.keyword,
        String(row.year),
        String(row.rank),
        formatNumber(row.year_total),
        formatPercent(row.keyword_coverage),
      ]),
  }
})

function statisticLabelOf(statistic: string): string {
  return statisticLabels[statistic as StatisticsName] ?? statistic
}

const chartTitle = computed(() =>
  result.value ? statisticLabelOf(result.value.statistic) : '统计图表',
)
const chartSubtitle = computed(() => {
  const value = result.value
  if (!value) return ''
  if (value.statistic === 'institution_ranking') {
    const row = value.rows.find((item) => item.kind === 'institution_ranking')
    return row
      ? `机构角色：${organizationRoleLabels[row.role] ?? row.role}`
      : '当前筛选下暂无已映射的标准机构排名'
  }
  if (value.statistic === 'topic_distribution') {
    const row = value.rows.find((item) => item.kind === 'topic_distribution')
    return row
      ? `${topicSystemLabels[row.system] ?? row.system} · ${row.system_version}`
      : '当前筛选下没有领域分布数据'
  }
  return `按年度展示关键词命中成果数，支持点击折线下钻检索。`
})

async function fetchStatistics(query: StatisticsQuery) {
  const sequence = ++requestSequence
  loading.value = true
  error.value = null
  lastQuery.value = query
  try {
    const response = await getStatistics(query)
    if (sequence !== requestSequence) return
    result.value = response
  } catch (cause) {
    if (sequence !== requestSequence) return
    result.value = null
    error.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
  } finally {
    if (sequence === requestSequence) loading.value = false
  }
}

async function applyFilters() {
  const errors = statisticsFormErrors(form)
  validationError.value = errors.join(' ')
  if (errors.length) return
  const query = buildStatisticsQuery(form)
  await fetchStatistics(query)
}

const scheduleAutoRefresh = useDebounceFn(() => {
  if (!mounted) return
  void applyFilters()
}, 280)

async function selectStatistic(statistic: StatisticsName) {
  if (form.statistic === statistic) return
  form.statistic = statistic
  validationError.value = ''
  await applyFilters()
}

async function retry() {
  if (!lastQuery.value) {
    await applyFilters()
    return
  }
  await fetchStatistics(lastQuery.value)
}

// Sync global topbar ScopeSwitch <-> Stats form
watch(
  () => scopeStore.dataScope,
  (next) => {
    if (form.dataScope !== next) {
      form.dataScope = next
    }
  },
)

watch(
  () => form.dataScope,
  (next) => {
    if (scopeStore.dataScope !== next) {
      scopeStore.setScope(next)
    }
  },
)

// Auto-reactive refresh when any filter changes
watch(
  () => [
    form.dataScope,
    form.type,
    form.yearFrom,
    form.yearTo,
    form.topN,
    form.institutionRole,
    form.topicSystem,
    form.topicIds.join(','),
    form.organizationIds.join(','),
  ],
  () => {
    scheduleAutoRefresh()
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
  mounted = true
  void applyFilters()
})
</script>

<template>
  <div class="space-y-4">
    <!-- Slim Page Header + Metric Segmented Switch -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h1 class="m-0 text-[20px] font-semibold tracking-tight text-ink">统计洞察</h1>
        <p class="mt-0.5 mb-0 text-[12.5px] text-ink-secondary">
          筛选条件变更即时更新图表；点击柱条或折线可直接下钻至检索列表。
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <div
          class="inline-flex rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
          role="group"
          aria-label="统计指标"
        >
          <button
            v-for="choice in statisticChoices"
            :key="choice.value"
            type="button"
            :aria-pressed="form.statistic === choice.value"
            :class="[
              'inline-flex cursor-pointer items-center gap-1.5 rounded-[4px] px-3 py-1.5 text-[13px] font-medium transition-colors',
              form.statistic === choice.value
                ? 'bg-surface text-brand shadow-xs'
                : 'text-ink-secondary hover:text-ink',
            ]"
            @click="selectStatistic(choice.value)"
          >
            <Building2 v-if="choice.value === 'institution_ranking'" class="h-3.5 w-3.5" />
            <BarChart3 v-else-if="choice.value === 'topic_distribution'" class="h-3.5 w-3.5" />
            <TrendingUp v-else class="h-3.5 w-3.5" />
            <span>{{ choice.label }}</span>
          </button>
        </div>

        <button
          class="btn-secondary h-9"
          type="button"
          :disabled="loading"
          @click="applyFilters"
        >
          <RefreshCw :class="['h-3.5 w-3.5', loading ? 'animate-spin' : '']" />
          <span>更新图表</span>
        </button>
      </div>
    </div>

    <!-- Compact Reactive Filter Bar -->
    <section
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-3.5"
      aria-label="统计筛选"
    >
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
        <div class="space-y-1">
          <label for="stats-scope" class="block text-[12px] font-medium text-ink-secondary">
            数据范围
          </label>
          <select id="stats-scope" v-model="form.dataScope" class="field-select">
            <option v-for="scope in scopeChoices" :key="scope" :value="scope">
              {{ dataScopeLabels[scope] }}
            </option>
          </select>
        </div>

        <div class="space-y-1">
          <label for="stats-type" class="block text-[12px] font-medium text-ink-secondary">
            成果类型
          </label>
          <select id="stats-type" v-model="form.type" class="field-select">
            <option v-for="type in typeChoices" :key="type" :value="type">
              {{ achievementTypeLabels[type] }}
            </option>
          </select>
        </div>

        <div class="space-y-1">
          <label for="stats-year-from" class="block text-[12px] font-medium text-ink-secondary">
            起始年份
          </label>
          <input
            id="stats-year-from"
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
          <label for="stats-year-to" class="block text-[12px] font-medium text-ink-secondary">
            结束年份
          </label>
          <input
            id="stats-year-to"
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

        <div class="space-y-1">
          <label for="stats-top-n" class="block text-[12px] font-medium text-ink-secondary">
            返回条数
          </label>
          <select
            id="stats-top-n"
            :value="form.topN"
            class="field-select tabular-nums"
            @change="setTopN"
          >
            <option v-for="size in topNChoices" :key="size" :value="size">{{ size }} 条</option>
          </select>
        </div>

        <div v-if="form.statistic === 'institution_ranking'" class="space-y-1">
          <label for="stats-role" class="block text-[12px] font-medium text-ink-secondary">
            机构角色
          </label>
          <select id="stats-role" v-model="form.institutionRole" class="field-select">
            <option v-for="role in roleOptions" :key="role" :value="role">
              {{ organizationRoleLabels[role] }}
            </option>
          </select>
        </div>

        <div v-else-if="form.statistic === 'topic_distribution'" class="space-y-1">
          <label for="stats-system" class="block text-[12px] font-medium text-ink-secondary">
            分类体系
          </label>
          <select id="stats-system" v-model="form.topicSystem" class="field-select">
            <option v-for="system in topicSystemChoices" :key="system" :value="system">
              {{ topicSystemLabels[system] }}
            </option>
          </select>
        </div>

        <div v-else class="flex items-end">
          <button
            type="button"
            class="btn-secondary w-full"
            @click="advancedOpen = !advancedOpen"
          >
            <SlidersHorizontal class="h-3.5 w-3.5" />
            <span>{{ advancedOpen ? '收起高级筛选' : '领域 / 机构筛选' }}</span>
          </button>
        </div>
      </div>

      <!-- Toggleable Entity Pickers for Non-Keyword Tabs too -->
      <div class="mt-2.5 flex items-center justify-between border-t border-hairline/70 pt-2.5">
        <button
          v-if="form.statistic !== 'keyword_trend'"
          type="button"
          class="inline-flex cursor-pointer items-center gap-1.5 border-0 bg-transparent p-0 text-[12px] font-medium text-ink-secondary hover:text-brand"
          @click="advancedOpen = !advancedOpen"
        >
          <SlidersHorizontal class="h-3.5 w-3.5" />
          <span>{{ advancedOpen ? '收起领域与机构筛选' : '按指定领域或机构进一步过滤' }}</span>
        </button>
        <span v-else class="text-[12px] text-ink-muted">按年度统计热词出现频次与覆盖率</span>
        <span v-if="loading" class="text-[12px] text-brand" role="status">同步统计中…</span>
      </div>

      <div v-show="advancedOpen" class="mt-3 grid grid-cols-1 gap-3 md:grid-cols-2">
        <EntityPicker
          v-model="form.topicIds"
          kind="topics"
          label="领域（可选）"
          placeholder="搜索主题或学科名称…"
        />
        <EntityPicker
          v-model="form.organizationIds"
          kind="organizations"
          label="机构（可选）"
          placeholder="搜索已确认机构名称…"
        />
      </div>

      <p
        v-if="validationError"
        class="mt-2.5 mb-0 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3 py-1.5 text-[12.5px] text-sem-danger"
        role="alert"
      >
        {{ validationError }}
      </p>
    </section>

    <!-- Error State -->
    <section
      v-if="error"
      class="rounded-[var(--radius-md)] border border-sem-danger/30 bg-surface p-6"
      role="alert"
    >
      <h2 class="m-0 text-[16px] font-semibold text-ink">
        {{ isViewRebuildingError(error) ? '统计视图正在重建' : '统计查询未完成' }}
      </h2>
      <p class="mt-1.5 mb-4 text-[13px] text-ink-secondary">
        {{
          isViewRebuildingError(error)
            ? '受影响分片的统计正在重建，暂时不展示旧聚合结果。请稍后重试。'
            : userFacingError(error)
        }}
      </p>
      <button class="btn-primary btn-sm" type="button" @click="retry">重试当前查询</button>
    </section>

    <!-- Main KPI Strip + Visualization Canvas -->
    <template v-else-if="result">
      <div
        :class="[
          'grid grid-cols-2 gap-3 sm:grid-cols-3',
          result.statistic === 'keyword_trend' ? 'lg:grid-cols-6' : 'lg:grid-cols-5',
        ]"
      >
        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3">
          <div class="text-[11.5px] text-ink-muted">统计成果总数</div>
          <div class="mt-1 text-[20px] font-semibold text-ink tabular-nums">
            {{ formatNumber(result.total_achievements) }}
          </div>
        </div>
        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3">
          <div class="text-[11.5px] text-ink-muted">真实数据</div>
          <div class="mt-1 text-[20px] font-semibold text-brand tabular-nums">
            {{ formatNumber(result.real_count) }}
          </div>
        </div>
        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3">
          <div class="text-[11.5px] text-ink-muted">模拟数据</div>
          <div class="mt-1 text-[20px] font-semibold text-ink-secondary tabular-nums">
            {{ formatNumber(result.simulated_count) }}
          </div>
        </div>
        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3">
          <div class="text-[11.5px] text-ink-muted">未知年份</div>
          <div class="mt-1 text-[20px] font-semibold text-ink-secondary tabular-nums">
            {{ formatNumber(result.unknown_year_count) }}
          </div>
        </div>
        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3">
          <div class="text-[11.5px] text-ink-muted">未知机构</div>
          <div class="mt-1 text-[20px] font-semibold text-ink-secondary tabular-nums">
            {{ formatNumber(result.unknown_organization_count) }}
          </div>
        </div>
        <div
          v-if="result.statistic === 'keyword_trend'"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3"
        >
          <div class="text-[11.5px] text-ink-muted">关键词覆盖率</div>
          <div class="mt-1 text-[20px] font-semibold text-brand tabular-nums">
            {{ formatPercent(result.keyword_coverage) }}
          </div>
        </div>
      </div>

      <!-- Chart Card -->
      <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
        <div class="mb-3 flex flex-wrap items-start justify-between gap-2 border-b border-hairline pb-3">
          <div>
            <h2 class="m-0 text-[15.5px] font-semibold text-ink">
              {{ statisticLabelOf(result.statistic) }}
            </h2>
            <p class="mt-0.5 mb-0 text-[12.5px] text-ink-secondary">{{ chartSubtitle }}</p>
          </div>
          <div class="flex flex-wrap items-center gap-2 text-[12px] text-ink-muted">
            <span
              :class="[
                'tag',
                result.data_scope === 'real' ? 'tag-success' : 'tag-warn',
              ]"
            >
              {{ scopeLabel(result.data_scope) }}
            </span>
            <span class="tabular-nums">截止 {{ formatDateTime(result.cutoff_at) }}</span>
            <span class="font-mono text-[11.5px]">{{ formatShortVersion(result.data_version) }}</span>
          </div>
        </div>

        <!-- Unmapped Real Org Actionable Callout -->
        <div
          v-if="
            !result.rows.length &&
            result.statistic === 'institution_ranking' &&
            result.unknown_organization_count > 0
          "
          class="rounded-[var(--radius-md)] border border-sem-warn/30 bg-sem-warn-bg/70 p-5"
          role="status"
        >
          <p class="m-0 text-[14px] font-semibold text-sem-warn">
            当前筛选下的 {{ formatNumber(result.unknown_organization_count) }} 项成果尚未归一至标准机构字典
          </p>
          <p class="mt-1.5 mb-4 text-[13px] text-ink-secondary">
            公开检索页会保留原始署名机构文本供查阅；统计看板仅聚合已确认的标准机构实体。你可以切换查看已完成标准机构映射的模拟基准数据或真实获奖数据。
          </p>
          <div class="flex flex-wrap gap-2">
            <button type="button" class="btn-primary btn-sm" @click="quickSwitchToSimulated">
              查看模拟数据机构排名
            </button>
            <button
              v-if="form.dataScope === 'real' && form.type !== 'award'"
              type="button"
              class="btn-secondary btn-sm"
              @click="quickSwitchToRealAwards"
            >
              查看真实获奖机构排名
            </button>
          </div>
        </div>

        <EChartPanel
          v-else
          :option="chartOption"
          :empty="!result.rows.length"
          empty-text="当前筛选下暂无可展示的统计行"
          :aria-label="`${chartTitle}统计图`"
          :height="chartHeight"
          @chart-click="onChartClick"
        />

        <div class="mt-3 flex flex-wrap items-center justify-between gap-2 text-[12px] text-ink-muted">
          <span class="inline-flex items-center gap-1">
            <ArrowUpRight class="h-3.5 w-3.5 text-brand" />
            <span>{{ chartFootnote }}</span>
          </span>
          <span v-if="result.has_more && result.statistic !== 'keyword_trend'">
            当前仅展示前 {{ form.topN }} 项
          </span>
        </div>

        <details
          v-if="chartTable && chartTable.rows.length"
          class="mt-4 border-t border-hairline pt-3"
        >
          <summary class="cursor-pointer text-[12.5px] font-medium text-ink-secondary hover:text-ink">
            查看统计明细表（{{ chartTable.rows.length }} 行）
          </summary>
          <div class="mt-3 overflow-x-auto">
            <table class="w-full border-collapse text-left text-[13px]">
              <thead>
                <tr class="border-b border-hairline text-ink-muted">
                  <th
                    v-for="column in chartTable.columns"
                    :key="column"
                    class="py-2 pr-4 font-medium"
                  >
                    {{ column }}
                  </th>
                </tr>
              </thead>
              <tbody class="divide-y divide-hairline/70">
                <tr v-for="(row, rowIndex) in chartTable.rows" :key="rowIndex">
                  <td
                    v-for="(cell, cellIndex) in row"
                    :key="`${rowIndex}-${cellIndex}`"
                    class="py-2 pr-4 tabular-nums"
                  >
                    {{ cell }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </details>
      </section>
    </template>

    <EmptyState
      v-else-if="!loading"
      title="尚未获得统计结果"
      description="请调整筛选条件后更新图表。"
    />
  </div>
</template>
