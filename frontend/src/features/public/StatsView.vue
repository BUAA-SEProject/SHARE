<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import type { EChartsOption } from 'echarts'
import EChartPanel from './components/EChartPanel.vue'
import EntityPicker from './components/EntityPicker.vue'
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
const form = reactive<StatisticsFormState>(defaultStatisticsForm())
const result = ref<StatisticsResult | null>(null)
const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const validationError = ref('')
const lastQuery = ref<StatisticsQuery | null>(null)
let requestSequence = 0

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
const currentQueryKey = computed(() => {
  if (statisticsFormErrors(form).length) return ''
  return JSON.stringify(buildStatisticsQuery(form))
})
const activeQueryKey = computed(() => (lastQuery.value ? JSON.stringify(lastQuery.value) : ''))
const filtersDirty = computed(
  () => activeQueryKey.value !== '' && currentQueryKey.value !== '' && currentQueryKey.value !== activeQueryKey.value,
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
    .sort((left, right) => right.count - left.count || left.rank - right.rank || left.name.localeCompare(right.name, 'zh-CN'))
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
          const idx = typeof (item as { dataIndex?: number })?.dataIndex === 'number' ? (item as { dataIndex: number }).dataIndex : -1
          const row = rows[idx]
          if (!row) return ''
          return `<strong>#${row.rank} ${row.name}</strong><br/>成果数：${formatNumber(row.count)}`
        },
      },
      grid: { left: 14, right: 44, top: 16, bottom: 20, containLabel: true },
      xAxis: {
        type: 'value',
        minInterval: 1,
        splitLine: { lineStyle: { color: '#e5eee9' } },
        axisLabel: { color: '#5b7169' },
      },
      yAxis: {
        type: 'category',
        inverse: true,
        data: rows.map((row) => truncateLabel(`#${row.rank} ${row.name}`, 44)),
        axisLabel: { color: '#214537', width: 270, overflow: 'truncate', fontSize: 12 },
        axisTick: { show: false },
      },
      series: [
        {
          name: '成果数',
          type: 'bar',
          barMaxWidth: 24,
          data: rows.map((row) => row.count),
          itemStyle: { color: '#176650', borderRadius: [0, 4, 4, 0] },
          label: { show: true, position: 'right', color: '#274f40', fontWeight: 600 },
        },
      ],
    }
  }

  if (value.statistic === 'topic_distribution') {
    const rows = value.rows
      .filter(
        (row): row is Extract<StatisticsResult['rows'][number], { kind: 'topic_distribution' }> =>
          row.kind === 'topic_distribution',
      )
      .slice()
      .sort((left, right) => right.count - left.count || left.name.localeCompare(right.name, 'zh-CN'))
    if (!rows.length) return null
    return {
      aria: { enabled: true },
      tooltip: { trigger: 'axis', axisPointer: { type: 'shadow' } },
      grid: { left: 14, right: 44, top: 16, bottom: 20, containLabel: true },
      xAxis: {
        type: 'value',
        minInterval: 1,
        splitLine: { lineStyle: { color: '#e5eee9' } },
        axisLabel: { color: '#5b7169' },
      },
      yAxis: {
        type: 'category',
        inverse: true,
        data: rows.map((row) => truncateLabel(row.name, 40)),
        axisLabel: { color: '#214537', width: 240, overflow: 'truncate', fontSize: 12 },
        axisTick: { show: false },
      },
      series: [
        {
          name: '成果数',
          type: 'bar',
          barMaxWidth: 26,
          data: rows.map((row) => row.count),
          itemStyle: { color: '#b37a2d', borderRadius: [0, 4, 4, 0] },
          label: { show: true, position: 'right', color: '#6e4c20', fontWeight: 600 },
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
  const palette = ['#176650', '#b37a2d', '#44678a', '#8a4f6d', '#5e7d45', '#8a6438', '#4d7890', '#7b5a8f']
  return {
    aria: { enabled: true },
    tooltip: { trigger: 'axis' },
    legend: { type: 'scroll', bottom: 0, textStyle: { color: '#456155' } },
    color: palette,
    grid: { left: 14, right: 40, top: 26, bottom: 62, containLabel: true },
    xAxis: {
      type: 'category',
      boundaryGap: false,
      data: years.map((year) => `${year} 年`),
      axisLabel: { color: '#5b7169' },
    },
    yAxis: {
      type: 'value',
      minInterval: 1,
      name: '成果数',
      nameTextStyle: { color: '#5b7169' },
      splitLine: { lineStyle: { color: '#e5eee9' } },
      axisLabel: { color: '#5b7169' },
    },
    series: topKeywords.map((keyword) => ({
      name: keyword,
      type: 'line',
      data: years.map((year) => counts.get(`${keyword}|${year}`) ?? null),
      connectNulls: false,
      symbolSize: 5,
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
    return `${Math.max(22, Math.min(44, count * 2.05))}rem`
  }
  if (value.statistic === 'topic_distribution') {
    const count = value.rows.filter((r) => r.kind === 'topic_distribution').length
    return `${Math.max(20, Math.min(36, count * 2.4))}rem`
  }
  return '25rem'
})

const chartFootnote = computed(() => {
  const stat = result.value?.statistic
  if (stat === 'institution_ranking') {
    return '统计仅包含当前范围内的已发布成果；机构计数按成果去重，多机构合著成果会分别计入对应机构。'
  }
  if (stat === 'topic_distribution') {
    return '统计仅包含当前范围内的已发布成果；不同分类体系独立统计，不作等价合并。'
  }
  return '统计仅包含当前范围内的已发布成果；折线展示年度总量最高的 8 个关键词走势。'
})

async function quickSwitchToSimulated() {
  form.dataScope = 'simulated'
  await applyFilters()
}

async function quickSwitchToRealAwards() {
  form.dataScope = 'real'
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
      rows: value.rows
        .filter((row) => row.kind === 'topic_distribution')
        .map((row) => [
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

const chartTitle = computed(() => (result.value ? statisticLabelOf(result.value.statistic) : '统计图表'))
const chartSubtitle = computed(() => {
  const value = result.value
  if (!value) return ''
  if (value.statistic === 'institution_ranking') {
    const row = value.rows.find((item) => item.kind === 'institution_ranking')
    return row ? `机构角色：${organizationRoleLabels[row.role] ?? row.role}` : '当前筛选下没有可排名的机构'
  }
  if (value.statistic === 'topic_distribution') {
    const row = value.rows.find((item) => item.kind === 'topic_distribution')
    return row ? `${topicSystemLabels[row.system] ?? row.system} · ${row.system_version}` : '当前筛选下没有领域分布数据'
  }
  return `按年度展示关键词命中成果数；图中展示总量最高的 8 个热词。${value.keyword_coverage === null ? '当前范围没有关键词覆盖数据。' : ''}`
})

async function fetchStatistics(query: StatisticsQuery) {
  const sequence = ++requestSequence
  loading.value = true
  error.value = null
  result.value = null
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
  if (loading.value) return
  const errors = statisticsFormErrors(form)
  validationError.value = errors.join(' ')
  if (errors.length) return
  const query = buildStatisticsQuery(form)
  await fetchStatistics(query)
}

async function selectStatistic(statistic: StatisticsName) {
  if (loading.value || form.statistic === statistic) return
  form.statistic = statistic
  validationError.value = ''
  await applyFilters()
}

async function retry() {
  if (!lastQuery.value) {
    await applyFilters()
    return
  }
  const query = lastQuery.value
  await fetchStatistics(query)
}

onMounted(() => {
  const scopeParam = route.query.data_scope
  if (scopeParam === 'real' || scopeParam === 'simulated' || scopeParam === 'mixed') {
    form.dataScope = scopeParam
  }
  void applyFilters()
})
</script>

<template>
  <section class="public-hero">
    <div class="public-hero-copy">
      <span class="public-hero-eyebrow">数据洞察 · SHARE</span>
      <h1>统计仪表盘</h1>
      <p>
        查看机构排名、领域分布与热词趋势。每项统计均标注数据范围、真实与模拟构成、
        未知年份与机构缺失量，以及统计截止时间。
      </p>
    </div>
  </section>

  <section class="public-card public-stack" aria-label="统计筛选">
    <div class="public-section-heading">
      <div>
        <h2>统计指标与筛选</h2>
        <p class="public-small">切换指标会立即重新查询；调整筛选条件后点击右侧“更新图表”。</p>
      </div>
      <div class="public-actions">
        <div class="public-segmented" role="group" aria-label="统计指标">
          <button
            v-for="choice in statisticChoices"
            :key="choice.value"
            type="button"
            :class="{ 'is-active': form.statistic === choice.value }"
            :aria-pressed="form.statistic === choice.value"
            :disabled="loading"
            @click="selectStatistic(choice.value)"
          >
            {{ choice.label }}
          </button>
        </div>
        <button class="public-button" type="button" :disabled="loading" @click="applyFilters">
          {{ loading ? '正在统计…' : '更新图表' }}
        </button>
      </div>
    </div>

    <div class="public-filter-grid public-filter-grid--4">
      <div class="public-field">
        <label for="stats-scope">数据范围</label>
        <select id="stats-scope" v-model="form.dataScope">
          <option v-for="scope in scopeChoices" :key="scope" :value="scope">{{ dataScopeLabels[scope] }}</option>
        </select>
      </div>
      <div class="public-field">
        <label for="stats-type">成果类型</label>
        <select id="stats-type" v-model="form.type">
          <option v-for="type in typeChoices" :key="type" :value="type">{{ achievementTypeLabels[type] }}</option>
        </select>
      </div>
      <div class="public-field">
        <label for="stats-year-from">起始年份</label>
        <input
          id="stats-year-from"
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
        <label for="stats-year-to">结束年份</label>
        <input
          id="stats-year-to"
          type="number"
          inputmode="numeric"
          min="1000"
          max="9999"
          placeholder="不限制"
          :value="form.yearTo ?? ''"
          @input="setYear('yearTo', $event)"
        />
      </div>
      <div class="public-field">
        <label for="stats-top-n">返回条数</label>
        <select id="stats-top-n" :value="form.topN" @change="setTopN">
          <option v-for="size in topNChoices" :key="size" :value="size">{{ size }} 条</option>
        </select>
      </div>
      <div v-if="form.statistic === 'institution_ranking'" class="public-field">
        <label for="stats-role">机构角色</label>
        <select id="stats-role" v-model="form.institutionRole">
          <option v-for="role in roleOptions" :key="role" :value="role">{{ organizationRoleLabels[role] }}</option>
        </select>
        <span class="public-label-note">论文默认署名机构；专利默认权利人。</span>
      </div>
      <div v-if="form.statistic === 'topic_distribution'" class="public-field">
        <label for="stats-system">分类体系</label>
        <select id="stats-system" v-model="form.topicSystem">
          <option v-for="system in topicSystemChoices" :key="system" :value="system">
            {{ topicSystemLabels[system] }}
          </option>
        </select>
        <span class="public-label-note">不同体系分别统计，不作合并。</span>
      </div>
      <EntityPicker
        v-model="form.topicIds"
        kind="topics"
        label="领域（可选）"
        hint="支持平台主题或教育部学科，最多 20 项。"
        placeholder="搜索主题或学科名称"
      />
      <EntityPicker
        v-model="form.organizationIds"
        kind="organizations"
        label="机构（可选）"
        placeholder="搜索已确认机构名称"
        hint="按当前统计角色对成果去重。"
      />
    </div>

    <p v-if="validationError" class="public-error" role="alert">{{ validationError }}</p>
    <p v-if="filtersDirty" class="public-alert public-alert--warning" role="status">
      筛选条件已修改，点击右上角“更新图表”应用最新筛选。
    </p>
  </section>

  <section v-if="loading" class="public-loading" role="status">正在读取统计视图…</section>

  <section v-else-if="error" class="public-card public-stack" role="alert">
    <div v-if="isViewRebuildingError(error)" class="public-stack">
      <h2>统计视图正在重建</h2>
      <p class="public-rebuilding" role="status">
        受影响分片的统计正在重建，暂时不展示旧聚合结果。请稍后重试；未受影响的统计查询仍可继续。
      </p>
    </div>
    <template v-else>
      <h2>统计查询未完成</h2>
      <p class="public-error">{{ userFacingError(error) }}</p>
    </template>
    <div class="public-actions">
      <button class="public-button" type="button" @click="retry">重试当前查询</button>
    </div>
  </section>

  <template v-else-if="result">
    <section class="public-card public-stack">
      <div class="public-section-heading">
        <div>
          <h2>{{ statisticLabelOf(result.statistic) }}</h2>
          <p class="public-small">{{ chartSubtitle }}</p>
        </div>
        <div class="public-meta-strip">
          <span class="public-badge" :class="`public-badge--${result.data_scope}`">
            {{ scopeLabel(result.data_scope) }}
          </span>
          <span :title="`完整数据版本：v${result.data_version}`">数据版本 {{ formatShortVersion(result.data_version) }}</span>
        </div>
      </div>

      <div class="public-stat-grid">
        <div class="public-stat-card">
          <span>统计成果总数</span>
          <strong>{{ formatNumber(result.total_achievements) }}</strong>
        </div>
        <div class="public-stat-card">
          <span>真实数据</span>
          <strong>{{ formatNumber(result.real_count) }}</strong>
        </div>
        <div class="public-stat-card">
          <span>模拟数据</span>
          <strong>{{ formatNumber(result.simulated_count) }}</strong>
        </div>
        <div class="public-stat-card">
          <span>未知年份</span>
          <strong>{{ formatNumber(result.unknown_year_count) }}</strong>
        </div>
        <div class="public-stat-card">
          <span>未知机构</span>
          <strong>{{ formatNumber(result.unknown_organization_count) }}</strong>
        </div>
        <div v-if="result.statistic === 'keyword_trend'" class="public-stat-card">
          <span>关键词覆盖率</span>
          <strong>{{ formatPercent(result.keyword_coverage) }}</strong>
        </div>
      </div>

      <div class="public-meta-strip">
        <span>统计截止 <time :datetime="result.cutoff_at">{{ formatDateTime(result.cutoff_at) }}</time></span>
        <span>生成于 {{ formatDateTime(result.generated_at) }}</span>
        <span v-if="result.affected_partitions_rebuilt_at">
          受影响分片重建于 {{ formatDateTime(result.affected_partitions_rebuilt_at) }}
        </span>
        <span v-if="result.has_more && result.statistic !== 'keyword_trend'">仅展示前 {{ form.topN }} 项，仍有更多未展示。</span>
      </div>

      <div
        v-if="!result.rows.length && result.statistic === 'institution_ranking' && result.unknown_organization_count > 0"
        class="public-alert public-alert--warning"
        role="status"
      >
        <strong>当前筛选下的 {{ formatNumber(result.unknown_organization_count) }} 项成果尚未归一至标准机构字典</strong>
        <p class="public-small">
          公开检索页会保留原始署名机构文本供查阅；统计看板仅聚合已确认的标准机构实体。你可以切换查看已完成标准机构映射的模拟基准数据或真实获奖数据。
        </p>
        <div class="public-actions">
          <button type="button" class="public-button-secondary" @click="quickSwitchToSimulated">
            查看模拟数据机构排名
          </button>
          <button
            v-if="form.dataScope === 'real' && form.type !== 'award'"
            type="button"
            class="public-button-ghost"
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
        :empty-text="'当前筛选下暂无可展示的统计行'"
        :aria-label="`${chartTitle}统计图`"
        :height="chartHeight"
      />

      <p class="public-small">{{ chartFootnote }}</p>

      <details v-if="chartTable && chartTable.rows.length" class="public-sort-box">
        <summary>查看当前统计明细（{{ chartTable.rows.length }} 行）</summary>
        <div class="public-table-wrap" style="margin-top: 0.55rem">
          <table class="public-table">
            <thead>
              <tr>
                <th v-for="column in chartTable.columns" :key="column">{{ column }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(row, rowIndex) in chartTable.rows" :key="rowIndex">
                <td v-for="(cell, cellIndex) in row" :key="`${rowIndex}-${cellIndex}`">{{ cell }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </details>
    </section>
  </template>

  <section v-else class="public-empty">
    <strong>尚未获得统计结果</strong>
    <p>请调整筛选条件后更新图表。</p>
  </section>
</template>
