<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useDebounceFn } from '@vueuse/core'
import type { EChartsCoreOption as EChartsOption } from 'echarts/core'
import {
  BarChart3,
  Building2,
  Download,
  Loader2,
  SlidersHorizontal,
  TrendingUp,
} from '@lucide/vue'
import EChartPanel from './components/EChartPanel.vue'
import EntityPicker from './components/EntityPicker.vue'
import KeywordInsightsPanel from './components/KeywordInsightsPanel.vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import LoadingBar from '../../shared/ui/LoadingBar.vue'
import {
  PublicApiError,
  getKeywordInsights,
  getStatistics,
  loadTopicCatalog,
  searchOrganizations,
} from './public-api'
import { isViewRebuildingError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  achievementTypeOrder,
  defaultOrganizationRole,
  formatNumber,
  formatPercent,
  organizationRoleLabels,
  statisticalRolesForAchievementType,
  statisticLabels,
  topicSystemLabels,
} from './public-format'
import {
  buildStatisticsQuery,
  defaultStatisticsForm,
  normalizeIds,
  statisticsFormErrors,
} from './public-query'
import type { StatisticsFormState } from './public-query'
import type {
  AchievementType,
  KeywordInsightsQuery,
  KeywordInsightsResult,
  KeywordSortBy,
  OrganizationRole,
  StatisticsName,
  StatisticsResult,
  TopicSystem,
} from './public-types'

const route = useRoute()
const router = useRouter()

interface AppliedFilterSnapshot {
  type: AchievementType
  yearFrom: number | null
  yearTo: number | null
  topicIds: string[]
  topicLabels: Record<string, string>
  organizationIds: string[]
  organizationLabels: Record<string, string>
  institutionRole: OrganizationRole
}

const form = reactive<StatisticsFormState>(defaultStatisticsForm())
const topicLabelsMap = ref<Record<string, string>>({})
const orgLabelsMap = ref<Record<string, string>>({})
const result = ref<StatisticsResult | null>(null)
const keywordResult = ref<KeywordInsightsResult | null>(null)
const appliedSnapshot = ref<AppliedFilterSnapshot | null>(null)
const keywordSortBy = ref<KeywordSortBy>('total')
const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const validationError = ref('')
const advancedOpen = ref(false)
let requestSequence = 0
let mounted = false

const statisticChoices: Array<{ value: StatisticsName; label: string }> = [
  { value: 'institution_ranking', label: '机构排名' },
  { value: 'topic_distribution', label: '学科分布' },
  { value: 'keyword_trend', label: '热词趋势' },
]
const typeChoices = achievementTypeOrder
const topicSystemChoices: TopicSystem[] = ['topic', 'moe-2022']
const topNChoices = [10, 20, 50]

const roleOptions = computed(() => statisticalRolesForAchievementType(form.type))
const showRoleSelector = computed(
  () => form.statistic === 'institution_ranking' && roleOptions.value.length > 1,
)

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
    if (!mounted) return
    form.institutionRole = type === 'patent' ? 'applicant' : defaultOrganizationRole(type)
  },
)

function truncateLabel(label: string, limit = 40): string {
  return label.length > limit ? `${label.slice(0, limit - 1)}…` : label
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

function keywordRows(value: StatisticsResult) {
  return value.rows
    .filter(
      (row): row is Extract<StatisticsResult['rows'][number], { kind: 'keyword_trend' }> =>
        row.kind === 'keyword_trend',
    )
    .slice()
    .sort((a, b) => b.year - a.year || a.rank - b.rank || b.count - a.count)
}

const kpiCards = computed<Array<{ label: string; value: string; accent?: boolean }>>(() => {
  if (form.statistic === 'keyword_trend') {
    const kwValue = keywordResult.value
    if (!kwValue) return []
    const years = kwValue.years
    const span = years.length
      ? years[0] === years[years.length - 1]
        ? `${years[0]}`
        : `${years[0]}–${years[years.length - 1]}`
      : '—'
    return [
      {
        label: `${achievementTypeLabels[form.type]}总数`,
        value: formatNumber(kwValue.total_achievements),
        accent: true,
      },
      { label: '统计年份区间', value: span },
      { label: '关键词覆盖率', value: formatPercent(kwValue.keyword_coverage) },
    ]
  }

  const value = result.value
  if (!value) return []
  const total = value.total_achievements
  if (value.statistic === 'institution_ranking') {
    const rows = sortedInstitutionRows(value)
    const top = rows[0]
    const share = top && total > 0 ? formatPercent(top.count / total) : '—'
    return [
      { label: `${achievementTypeLabels[form.type]}总数`, value: formatNumber(total), accent: true },
      { label: '展示机构', value: `${rows.length} 家` },
      { label: top ? `榜首 · ${truncateLabel(top.name, 14)}` : '榜首占比', value: share },
    ]
  }
  const rows = sortedTopicRows(value)
  const top = rows[0]
  const share = top && total > 0 ? formatPercent(top.count / total) : '—'
  return [
    { label: `${achievementTypeLabels[form.type]}总数`, value: formatNumber(total), accent: true },
    { label: '覆盖学科', value: `${rows.length} 个` },
    { label: top ? `主导学科 · ${truncateLabel(top.name, 12)}` : '主导占比', value: share },
  ]
})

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
          return `<strong>#${row.rank} ${row.name}</strong><br/>成果数：${formatNumber(row.count)}`
        },
      },
      grid: { left: 14, right: 64, top: 12, bottom: 16, containLabel: true },
      xAxis: {
        type: 'value',
        minInterval: 1,
        splitLine: { lineStyle: { color: '#e4e8e6' } },
        axisLabel: { color: '#6e7d77' },
      },
      yAxis: {
        type: 'category',
        inverse: true,
        data: rows.map((row) => truncateLabel(`#${row.rank} ${row.name}`, 40)),
        axisLabel: { color: '#111816', width: 250, overflow: 'truncate', fontSize: 12 },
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
          label: {
            show: true,
            position: 'right',
            color: '#111816',
            fontWeight: 600,
            formatter: (p: unknown) => formatNumber(Number((p as { value?: number })?.value ?? 0)),
          },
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
          return `<strong>${row.name}</strong><br/>成果数：${formatNumber(row.count)}`
        },
      },
      grid: { left: 14, right: 64, top: 12, bottom: 16, containLabel: true },
      xAxis: {
        type: 'value',
        minInterval: 1,
        splitLine: { lineStyle: { color: '#e4e8e6' } },
        axisLabel: { color: '#6e7d77' },
      },
      yAxis: {
        type: 'category',
        inverse: true,
        data: rows.map((row) => truncateLabel(row.name, 36)),
        axisLabel: { color: '#111816', width: 220, overflow: 'truncate', fontSize: 12 },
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
          itemStyle: { color: '#0f5142', borderRadius: [0, 4, 4, 0] },
          emphasis: { itemStyle: { color: '#0a3d31' } },
          label: {
            show: true,
            position: 'right',
            color: '#111816',
            fontWeight: 600,
            formatter: (p: unknown) => formatNumber(Number((p as { value?: number })?.value ?? 0)),
          },
        },
      ],
    }
  }

  const rows = keywordRows(value)
  if (!rows.length) return null
  const years = [...new Set(rows.map((row) => row.year))].sort((left, right) => left - right)
  const totals = new Map<string, number>()
  for (const row of rows) totals.set(row.keyword, (totals.get(row.keyword) ?? 0) + row.count)
  const chartLimit = Math.min(form.topN, 12)
  const topKeywords = [...totals.entries()]
    .sort((left, right) => right[1] - left[1] || left[0].localeCompare(right[0]))
    .slice(0, chartLimit)
    .map(([keyword]) => keyword)
  const counts = new Map<string, number>()
  for (const row of rows) counts.set(`${row.keyword}|${row.year}`, row.count)
  const palette = [
    '#0f5142',
    '#c27803',
    '#1d4ed8',
    '#9d174d',
    '#4d7c0f',
    '#0369a1',
    '#6d28d9',
    '#b45309',
    '#0f766e',
    '#be123c',
    '#3730a3',
    '#3f6212',
  ]
  return {
    aria: { enabled: true },
    tooltip: { trigger: 'axis' },
    legend: {
      type: 'scroll',
      top: 0,
      left: 0,
      right: 0,
      textStyle: { color: '#4a5954', fontSize: 12 },
    },
    color: palette,
    grid: { left: 14, right: 32, top: 44, bottom: 20, containLabel: true },
    xAxis: {
      type: 'category',
      boundaryGap: false,
      data: years.map((year) => `${year}`),
      axisLabel: { color: '#6e7d77' },
    },
    yAxis: {
      type: 'value',
      minInterval: 1,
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
      lineStyle: { width: 2.2 },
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
  if (!value || !value.rows.length) return '20rem'
  if (value.statistic === 'institution_ranking') {
    const count = sortedInstitutionRows(value).length
    return `${Math.max(18, Math.min(42, count * 2.0))}rem`
  }
  if (value.statistic === 'topic_distribution') {
    const count = sortedTopicRows(value).length
    return `${Math.max(16, Math.min(34, count * 2.2))}rem`
  }
  return '24rem'
})

function buildDrilldownBase(): Record<string, string> {
  const snap = appliedSnapshot.value ?? {
    type: form.type,
    yearFrom: form.yearFrom,
    yearTo: form.yearTo,
    topicIds: normalizeIds(form.topicIds),
    topicLabels: topicLabelsMap.value,
    organizationIds: normalizeIds(form.organizationIds),
    organizationLabels: orgLabelsMap.value,
    institutionRole: form.institutionRole,
  }
  const base: Record<string, string> = {
    type: snap.type,
    ...(snap.yearFrom !== null ? { year_from: String(snap.yearFrom) } : {}),
    ...(snap.yearTo !== null ? { year_to: String(snap.yearTo) } : {}),
  }
  if (snap.topicIds.length === 1) {
    const topicId = snap.topicIds[0]!
    base.topic_id = topicId
    const name = snap.topicLabels[topicId] ?? topicLabelsMap.value[topicId]
    if (name) base.topic_name = name
  } else if (snap.topicIds.length > 1) {
    base.topic_ids = snap.topicIds.join(',')
  }
  if (snap.organizationIds.length === 1) {
    const orgId = snap.organizationIds[0]!
    base.organization_id = orgId
    const name = snap.organizationLabels[orgId] ?? orgLabelsMap.value[orgId]
    if (name) base.organization_name = name
  } else if (snap.organizationIds.length > 1) {
    base.organization_ids = snap.organizationIds.join(',')
  }
  return base
}

function exportCsv() {
  const table = chartTable.value
  const value = result.value
  if (!table || !table.rows.length || !value) return
  const escapeCell = (cell: string) => {
    const clean = cell.replaceAll('"', '""')
    return /[",\n]/.test(clean) ? `"${clean}"` : clean
  }
  const lines = [
    table.columns.map(escapeCell).join(','),
    ...table.rows.map((r) => r.cells.map(escapeCell).join(',')),
  ]
  const blob = new Blob([`\uFEFF${lines.join('\n')}`], { type: 'text/csv;charset=utf-8;' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `share-${value.statistic}-${form.type}.csv`
  a.click()
  URL.revokeObjectURL(url)
}

function syncUrlFromForm() {
  const query: Record<string, string> = {
    statistic: form.statistic,
    type: form.type,
  }
  if (form.yearFrom !== null) query.year_from = String(form.yearFrom)
  if (form.yearTo !== null) query.year_to = String(form.yearTo)
  if (form.topN !== 20) query.top_n = String(form.topN)
  if (form.statistic === 'institution_ranking') query.institution_role = form.institutionRole
  if (form.statistic === 'topic_distribution') query.topic_system = form.topicSystem
  if (form.statistic === 'keyword_trend' && keywordSortBy.value !== 'total') {
    query.sort_by = keywordSortBy.value
  }
  if (form.topicIds.length) query.topic_ids = form.topicIds.join(',')
  if (form.organizationIds.length) query.organization_ids = form.organizationIds.join(',')
  void router.replace({ name: 'stats', query })
}

function drillDown(extra: Record<string, string>) {
  const base = buildDrilldownBase()
  if ('topic_id' in extra) {
    delete base.topic_ids
  }
  if ('organization_id' in extra) {
    delete base.organization_ids
  }
  void router.push({
    name: 'public-home',
    query: { ...base, ...extra },
  })
}

function onChartClick(payload: unknown) {
  const value = result.value
  if (!value) return
  const ev = payload as { seriesName?: string; data?: Record<string, unknown> } | null
  if (!ev) return

  if (value.statistic === 'institution_ranking' && typeof ev.data?.orgId === 'string') {
    drillDown({
      organization_id: ev.data.orgId,
      organization_role: appliedSnapshot.value?.institutionRole ?? form.institutionRole,
      ...(typeof ev.data.orgName === 'string' ? { organization_name: ev.data.orgName } : {}),
    })
  } else if (value.statistic === 'topic_distribution' && typeof ev.data?.topicId === 'string') {
    drillDown({
      topic_id: ev.data.topicId,
      ...(typeof ev.data.topicName === 'string' ? { topic_name: ev.data.topicName } : {}),
    })
  } else if (value.statistic === 'keyword_trend' && typeof ev.seriesName === 'string') {
    drillDown({ q: ev.seriesName })
  }
}

type TableRowItem = {
  cells: string[]
  query: Record<string, string>
}

const chartTable = computed<{ columns: string[]; rows: TableRowItem[] } | null>(() => {
  const value = result.value
  if (!value || !value.rows.length) return null
  const total = value.total_achievements

  if (value.statistic === 'institution_ranking') {
    return {
      columns: ['名次', '机构', '成果数', '占比'],
      rows: sortedInstitutionRows(value).map((row) => ({
        cells: [
          `#${row.rank}`,
          row.name,
          formatNumber(row.count),
          total > 0 ? formatPercent(row.count / total) : '—',
        ],
        query: {
          organization_id: row.organization_id,
          organization_name: row.name,
          organization_role: row.role,
        },
      })),
    }
  }
  if (value.statistic === 'topic_distribution') {
    return {
      columns: ['学科领域', '成果数', '占比'],
      rows: sortedTopicRows(value).map((row) => ({
        cells: [
          row.name,
          formatNumber(row.count),
          total > 0 ? formatPercent(row.count / total) : '—',
        ],
        query: {
          ...(row.topic_id ? { topic_id: row.topic_id } : {}),
          topic_name: row.name,
        },
      })),
    }
  }
  return {
    columns: ['关键词', '年份', '年度排名', '命中成果数', '年度占比'],
    rows: keywordRows(value).map((row) => ({
      cells: [
        row.keyword,
        String(row.year),
        `#${row.rank}`,
        formatNumber(row.count),
        row.year_total > 0 ? formatPercent(row.count / row.year_total) : '—',
      ],
      query: { q: row.keyword, year_from: String(row.year), year_to: String(row.year) },
    })),
  }
})

function statisticLabelOf(statistic: string): string {
  return statisticLabels[statistic as StatisticsName] ?? statistic
}

let activeStatsController: AbortController | null = null

function buildKeywordInsightsPayload(): KeywordInsightsQuery {
  const topicIds = normalizeIds(form.topicIds)
  const organizationIds = normalizeIds(form.organizationIds)
  const payload: KeywordInsightsQuery = {
    type: form.type,
    data_scope: 'real',
    sort_by: keywordSortBy.value,
    top_n: form.topN,
  }
  if (form.yearFrom !== null) payload.year_from = form.yearFrom
  if (form.yearTo !== null) payload.year_to = form.yearTo
  if (topicIds.length) payload.topic_ids = topicIds
  if (organizationIds.length) payload.organization_ids = organizationIds
  return payload
}

async function fetchActiveData() {
  activeStatsController?.abort()
  const controller = new AbortController()
  activeStatsController = controller
  const sequence = ++requestSequence
  const snapshot: AppliedFilterSnapshot = {
    type: form.type,
    yearFrom: form.yearFrom,
    yearTo: form.yearTo,
    topicIds: normalizeIds(form.topicIds),
    topicLabels: { ...topicLabelsMap.value },
    organizationIds: normalizeIds(form.organizationIds),
    organizationLabels: { ...orgLabelsMap.value },
    institutionRole: form.institutionRole,
  }
  loading.value = true
  error.value = null
  try {
    if (form.statistic === 'keyword_trend') {
      const response = await getKeywordInsights(buildKeywordInsightsPayload(), controller.signal)
      if (sequence !== requestSequence) return
      keywordResult.value = response
      result.value = null
      appliedSnapshot.value = snapshot
    } else {
      const query = buildStatisticsQuery(form)
      const response = await getStatistics(query, controller.signal)
      if (sequence !== requestSequence) return
      result.value = response
      keywordResult.value = null
      appliedSnapshot.value = snapshot
    }
  } catch (cause) {
    if (controller.signal.aborted || sequence !== requestSequence) return
    result.value = null
    keywordResult.value = null
    error.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
  } finally {
    if (sequence === requestSequence) loading.value = false
  }
}

onBeforeUnmount(() => {
  activeStatsController?.abort()
})

async function applyFilters() {
  form.dataScope = 'real'
  const errors = statisticsFormErrors(form)
  validationError.value = errors.join(' ')
  if (errors.length) return
  syncUrlFromForm()
  await fetchActiveData()
}

const scheduleAutoRefresh = useDebounceFn(() => {
  if (!mounted) return
  void applyFilters()
}, 240)

async function selectStatistic(statistic: StatisticsName) {
  if (form.statistic === statistic) return
  form.statistic = statistic
  validationError.value = ''
  await applyFilters()
}

function updateKeywordSortBy(nextSort: KeywordSortBy) {
  if (keywordSortBy.value === nextSort) return
  keywordSortBy.value = nextSort
  void applyFilters()
}

async function retry() {
  await applyFilters()
}

watch(
  () => [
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

onMounted(async () => {
  form.dataScope = 'real'
  const q = route.query
  if (typeof q.statistic === 'string' && statisticChoices.some((c) => c.value === q.statistic)) {
    form.statistic = q.statistic as StatisticsName
  }
  if (typeof q.type === 'string' && typeChoices.includes(q.type as AchievementType)) {
    form.type = q.type as AchievementType
  }
  const validRoles = statisticalRolesForAchievementType(form.type)
  const rawRole = typeof q.institution_role === 'string' ? q.institution_role : ''
  form.institutionRole = validRoles.includes(rawRole as OrganizationRole)
    ? (rawRole as OrganizationRole)
    : form.type === 'patent'
      ? 'applicant'
      : defaultOrganizationRole(form.type)
  if (typeof q.year_from === 'string' && /^\d{4}$/.test(q.year_from)) {
    form.yearFrom = Number(q.year_from)
  }
  if (typeof q.year_to === 'string' && /^\d{4}$/.test(q.year_to)) {
    form.yearTo = Number(q.year_to)
  }
  if (typeof q.top_n === 'string' && topNChoices.includes(Number(q.top_n))) {
    form.topN = Number(q.top_n)
  }
  if (
    typeof q.sort_by === 'string' &&
    (['total', 'latest', 'growth'] as string[]).includes(q.sort_by)
  ) {
    keywordSortBy.value = q.sort_by as KeywordSortBy
  }
  if (typeof q.topic_system === 'string' && topicSystemChoices.includes(q.topic_system as TopicSystem)) {
    form.topicSystem = q.topic_system as TopicSystem
  }
  if (typeof q.topic_ids === 'string' && q.topic_ids.trim()) {
    form.topicIds = q.topic_ids.split(',').filter(Boolean)
    advancedOpen.value = true
  }
  if (typeof q.organization_ids === 'string' && q.organization_ids.trim()) {
    form.organizationIds = q.organization_ids.split(',').filter(Boolean)
    advancedOpen.value = true
  }
  if (form.topicIds.length) {
    void loadTopicCatalog()
      .then((list) => {
        const next = { ...topicLabelsMap.value }
        for (const topic of list) {
          if (form.topicIds.includes(topic.id)) next[topic.id] = topic.name
        }
        topicLabelsMap.value = next
      })
      .catch(() => undefined)
  }
  if (form.organizationIds.length) {
    void searchOrganizations('', 50)
      .then((page) => {
        const next = { ...orgLabelsMap.value }
        for (const org of page.items) {
          if (form.organizationIds.includes(org.id)) next[org.id] = org.name
        }
        orgLabelsMap.value = next
      })
      .catch(() => undefined)
  }
  await nextTick()
  mounted = true
  void applyFilters()
})
</script>

<template>
  <div class="space-y-4">
    <!-- Clean Page Header + Metric Switch -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-2.5">
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">统计分析</h1>
        <span
          v-if="loading"
          class="inline-flex items-center gap-1 text-[12px] font-medium text-brand"
          role="status"
        >
          <Loader2 class="h-3 w-3 animate-spin" />
          <span>更新中…</span>
        </span>
      </div>

      <div
        class="inline-flex h-[34px] items-center rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
        role="group"
        aria-label="统计维度"
      >
        <button
          v-for="choice in statisticChoices"
          :key="choice.value"
          type="button"
          :aria-pressed="form.statistic === choice.value"
          :class="[
            'inline-flex h-full cursor-pointer items-center gap-1.5 rounded-[4px] px-3 text-[13px] font-medium leading-none transition-colors',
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
    </div>

    <!-- Reactive Filter Bar (auto-updates without manual button) -->
    <section
      class="relative rounded-[var(--radius-md)] border border-hairline bg-surface p-3.5"
      aria-label="统计筛选"
    >
      <LoadingBar
        :active="loading"
        label="正在更新统计数据"
        class="absolute inset-x-0 bottom-0 rounded-b-[var(--radius-md)]"
      />
      <div class="flex flex-wrap items-end gap-3">
        <div class="w-[136px] space-y-1">
          <label for="stats-type" class="block text-[12px] font-medium text-ink-secondary">
            成果类型
          </label>
          <select id="stats-type" v-model="form.type" name="type" class="field-select">
            <option v-for="type in typeChoices" :key="type" :value="type">
              {{ achievementTypeLabels[type] }}
            </option>
          </select>
        </div>

        <div class="w-[108px] space-y-1">
          <label for="stats-year-from" class="block text-[12px] font-medium text-ink-secondary">
            起始年份
          </label>
          <input
            id="stats-year-from"
            name="year_from"
            type="number"
            inputmode="numeric"
            min="1900"
            max="2030"
            placeholder="不限"
            class="field-input tabular-nums"
            :value="form.yearFrom ?? ''"
            @input="setYear('yearFrom', $event)"
          />
        </div>

        <div class="w-[108px] space-y-1">
          <label for="stats-year-to" class="block text-[12px] font-medium text-ink-secondary">
            结束年份
          </label>
          <input
            id="stats-year-to"
            name="year_to"
            type="number"
            inputmode="numeric"
            min="1900"
            max="2030"
            placeholder="不限"
            class="field-input tabular-nums"
            :value="form.yearTo ?? ''"
            @input="setYear('yearTo', $event)"
          />
        </div>

        <div class="w-[104px] space-y-1">
          <label for="stats-top-n" class="block text-[12px] font-medium text-ink-secondary">
            展示条数
          </label>
          <select
            id="stats-top-n"
            name="top_n"
            :value="form.topN"
            class="field-select tabular-nums"
            @change="setTopN"
          >
            <option v-for="size in topNChoices" :key="size" :value="size">前 {{ size }} 项</option>
          </select>
        </div>

        <div v-if="showRoleSelector" class="w-[136px] space-y-1">
          <label for="stats-role" class="block text-[12px] font-medium text-ink-secondary">
            机构角色
          </label>
          <select id="stats-role" v-model="form.institutionRole" name="institution_role" class="field-select">
            <option v-for="role in roleOptions" :key="role" :value="role">
              {{ organizationRoleLabels[role] }}
            </option>
          </select>
        </div>

        <div v-if="form.statistic === 'topic_distribution'" class="w-[180px] space-y-1">
          <label for="stats-system" class="block text-[12px] font-medium text-ink-secondary">
            分类体系
          </label>
          <select id="stats-system" v-model="form.topicSystem" name="topic_system" class="field-select">
            <option v-for="system in topicSystemChoices" :key="system" :value="system">
              {{ topicSystemLabels[system] }}
            </option>
          </select>
        </div>

        <button
          type="button"
          class="btn-secondary ml-auto shrink-0"
          @click="advancedOpen = !advancedOpen"
        >
          <SlidersHorizontal class="h-3.5 w-3.5" />
          <span>{{ advancedOpen ? '收起限定' : '限定学科/机构' }}</span>
        </button>
      </div>

      <div v-show="advancedOpen" class="mt-3 grid grid-cols-1 gap-3 border-t border-hairline/70 pt-3 md:grid-cols-2">
        <EntityPicker
          v-model="form.topicIds"
          kind="topics"
          label="限定学科"
          placeholder="搜索学科名称…"
          :initial-labels="topicLabelsMap"
          @labels-change="(m) => (topicLabelsMap = { ...topicLabelsMap, ...m })"
        />
        <EntityPicker
          v-model="form.organizationIds"
          kind="organizations"
          label="限定机构"
          placeholder="搜索机构名称…"
          :initial-labels="orgLabelsMap"
          @labels-change="(m) => (orgLabelsMap = { ...orgLabelsMap, ...m })"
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
        {{ isViewRebuildingError(error) ? '统计正在更新' : '统计加载失败' }}
      </h2>
      <p class="mt-1.5 mb-4 text-[13px] text-ink-secondary">
        {{ isViewRebuildingError(error) ? '数据正在汇总中，请稍后重试。' : userFacingError(error) }}
      </p>
      <button class="btn-primary btn-sm" type="button" @click="retry">重试</button>
    </section>

    <!-- Keyword Insights Workbench (First-Principles Upgrade) -->
    <template v-else-if="form.statistic === 'keyword_trend' && keywordResult">
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <div
          v-for="kpi in kpiCards"
          :key="kpi.label"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3"
        >
          <div class="truncate text-[12px] text-ink-muted">{{ kpi.label }}</div>
          <div
            :class="[
              'mt-1 text-[20px] font-semibold tabular-nums',
              kpi.accent ? 'text-brand' : 'text-ink',
            ]"
          >
            {{ kpi.value }}
          </div>
        </div>
      </div>

      <KeywordInsightsPanel
        :result="keywordResult"
        :sort-by="keywordSortBy"
        :achievement-type="form.type"
        :loading="loading"
        @update:sort-by="updateKeywordSortBy"
        @drill-down="drillDown"
      />
    </template>

    <!-- Main KPIs + Chart + Clickable Drill-down Table (Institution Ranking & Topic Distribution) -->
    <template v-else-if="form.statistic !== 'keyword_trend' && result">
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <div
          v-for="kpi in kpiCards"
          :key="kpi.label"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3"
        >
          <div class="truncate text-[12px] text-ink-muted">{{ kpi.label }}</div>
          <div
            :class="[
              'mt-1 text-[20px] font-semibold tabular-nums',
              kpi.accent ? 'text-brand' : 'text-ink',
            ]"
          >
            {{ kpi.value }}
          </div>
        </div>
      </div>

      <section
        :class="[
          'relative overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface p-5 transition-opacity duration-150',
          loading ? 'opacity-65' : 'opacity-100',
        ]"
      >
        <LoadingBar
          :active="loading"
          label="正在更新统计图表"
          class="absolute inset-x-0 top-0"
        />
        <div class="mb-3 flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-2.5">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="m-0 text-[15px] font-semibold text-ink">
              {{ statisticLabelOf(result.statistic) }}
            </h2>
          </div>
          <div v-if="result.rows.length" class="flex items-center gap-2">
            <span class="hidden text-[12px] text-ink-muted sm:inline">点击图表或明细行可直达对应成果</span>
            <button
              v-if="chartTable && chartTable.rows.length"
              type="button"
              class="btn-secondary btn-sm"
              @click="exportCsv"
            >
              <Download class="h-3.5 w-3.5" />
              <span>导出 CSV</span>
            </button>
          </div>
        </div>

        <EChartPanel
          :option="chartOption"
          :empty="!result.rows.length || !chartOption"
          :empty-text="`当前筛选下暂无${statisticLabelOf(result.statistic)}数据`"
          :aria-label="`${statisticLabelOf(result.statistic)}图表`"
          :height="chartHeight"
          @chart-click="onChartClick"
        />

        <details
          v-if="chartTable && chartTable.rows.length"
          class="mt-4 border-t border-hairline pt-3"
        >
          <summary class="cursor-pointer text-[12.5px] font-medium text-ink-secondary hover:text-ink">
            展开数据明细（{{ chartTable.rows.length }} 行）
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
                <tr
                  v-for="(row, rowIndex) in chartTable.rows"
                  :key="rowIndex"
                  class="cursor-pointer transition-colors hover:bg-subtle/70"
                  @click="drillDown(row.query)"
                >
                  <td
                    v-for="(cell, cellIndex) in row.cells"
                    :key="`${rowIndex}-${cellIndex}`"
                    :class="[
                      'py-2 pr-4 tabular-nums',
                      cellIndex === (result.statistic === 'institution_ranking' ? 1 : 0)
                        ? 'font-medium text-brand'
                        : 'text-ink',
                    ]"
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

    <div
      v-else-if="loading"
      class="space-y-4"
      role="status"
      aria-label="正在加载统计数据"
    >
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <div
          v-for="n in 3"
          :key="`stats-kpi-sk-${n}`"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3"
        >
          <div class="h-3.5 w-20 animate-pulse rounded bg-subtle" />
          <div class="mt-2 h-6 w-24 animate-pulse rounded bg-subtle" />
        </div>
      </div>
      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
        <div class="mb-4 flex items-center justify-between border-b border-hairline pb-3">
          <div class="h-5 w-32 animate-pulse rounded bg-subtle" />
          <div class="h-7 w-24 animate-pulse rounded bg-subtle" />
        </div>
        <div class="h-[22rem] w-full animate-pulse rounded-[var(--radius-sm)] bg-subtle" />
      </div>
    </div>

    <EmptyState
      v-else
      title="暂无统计数据"
      description="请调整上方筛选条件。"
    />
  </div>
</template>
