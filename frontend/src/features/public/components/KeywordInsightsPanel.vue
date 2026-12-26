<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import type { EChartsCoreOption as EChartsOption } from 'echarts/core'
import {
  ArrowUpRight,
  Check,
  Download,
  Eye,
  EyeOff,
  Flame,
  RotateCcw,
  Sparkles,
  TrendingUp,
} from '@lucide/vue'
import EChartPanel from './EChartPanel.vue'
import SparklineSvg from './SparklineSvg.vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import LoadingBar from '../../../shared/ui/LoadingBar.vue'
import { achievementTypeLabels, formatNumber, formatPercent } from '../public-format'
import type {
  AchievementType,
  KeywordInsightItem,
  KeywordInsightsResult,
  KeywordSortBy,
  KeywordTrendTag,
} from '../public-types'

type ScaleMode = 'count' | 'share' | 'log'

const MAX_SELECTED = 8

const CURVE_PALETTE = [
  '#0f5142', // Deep Academic Emerald
  '#1d4ed8', // Royal Cobalt
  '#c2410c', // Burnt Sienna
  '#7c3aed', // Editorial Violet
  '#0369a1', // Cerulean Slate
  '#b45309', // Warm Ochre
  '#be185d', // Crimson Rose
  '#3f6212', // Moss Olive
] as const

const props = withDefaults(
  defineProps<{
    result: KeywordInsightsResult
    sortBy: KeywordSortBy
    achievementType: AchievementType
    loading?: boolean
  }>(),
  {
    loading: false,
  },
)

const emit = defineEmits<{
  'update:sortBy': [value: KeywordSortBy]
  drillDown: [extra: Record<string, string>]
}>()

const scaleMode = ref<ScaleMode>('count')
const selectedKeywords = ref<string[]>([])
const hiddenKeywords = ref<Set<string>>(new Set())
const colorSlotByKeyword = ref<Map<string, number>>(new Map())
const hoveredKeyword = ref<string | null>(null)

const sortChoices: Array<{ value: KeywordSortBy; label: string }> = [
  { value: 'total', label: '综合热度' },
  { value: 'growth', label: '年度飙升' },
  { value: 'latest', label: '最新热点' },
]

const scaleChoices: Array<{ value: ScaleMode; label: string; tip: string }> = [
  { value: 'count', label: '成果数', tip: '展示各年命中的绝对成果数量' },
  { value: 'share', label: '年度占比 (%)', tip: '消除各年收录总量波动，衡量相对关注度' },
  { value: 'log', label: '对数刻度', tip: '同屏清晰对比头部高频词与新兴飙升词' },
]

function assignSelection(keywords: string[]) {
  const unique = [...new Set(keywords)].slice(0, MAX_SELECTED)
  const nextSlots = new Map<string, number>()
  const usedSlots = new Set<number>()

  for (const kw of unique) {
    const existing = colorSlotByKeyword.value.get(kw)
    if (existing !== undefined && !usedSlots.has(existing)) {
      nextSlots.set(kw, existing)
      usedSlots.add(existing)
    }
  }
  for (const kw of unique) {
    if (nextSlots.has(kw)) continue
    for (let slot = 0; slot < MAX_SELECTED; slot += 1) {
      if (!usedSlots.has(slot)) {
        nextSlots.set(kw, slot)
        usedSlots.add(slot)
        break
      }
    }
  }

  colorSlotByKeyword.value = nextSlots
  selectedKeywords.value = unique
  hiddenKeywords.value = new Set(
    [...hiddenKeywords.value].filter((kw) => unique.includes(kw)),
  )
}

watch(
  () => props.result.items,
  (items) => {
    if (!items.length) {
      selectedKeywords.value = []
      hiddenKeywords.value = new Set()
      return
    }
    assignSelection(items.slice(0, 6).map((item) => item.keyword))
    hiddenKeywords.value = new Set()
  },
  { immediate: true },
)

const itemByKeyword = computed(() => {
  const map = new Map<string, KeywordInsightItem>()
  for (const item of props.result.items) {
    map.set(item.keyword, item)
  }
  return map
})

const yearTotalMap = computed(() => {
  const map = new Map<number, number>()
  for (const yt of props.result.year_totals) {
    map.set(yt.year, yt.total_achievements)
  }
  return map
})

const selectedItems = computed<KeywordInsightItem[]>(() =>
  selectedKeywords.value
    .map((kw) => itemByKeyword.value.get(kw))
    .filter((item): item is KeywordInsightItem => Boolean(item)),
)

const visibleSelectedItems = computed<KeywordInsightItem[]>(() =>
  selectedItems.value.filter((item) => !hiddenKeywords.value.has(item.keyword)),
)

function isKeywordSelected(keyword: string): boolean {
  return selectedKeywords.value.includes(keyword)
}

function isKeywordHidden(keyword: string): boolean {
  return hiddenKeywords.value.has(keyword)
}

function colorForKeyword(keyword: string): string {
  const slot = colorSlotByKeyword.value.get(keyword)
  if (slot === undefined) return '#6e7d77'
  return CURVE_PALETTE[slot % CURVE_PALETTE.length]!
}

function toggleKeywordSelection(keyword: string) {
  if (isKeywordSelected(keyword)) {
    assignSelection(selectedKeywords.value.filter((k) => k !== keyword))
    return
  }
  if (selectedKeywords.value.length >= MAX_SELECTED) return
  assignSelection([...selectedKeywords.value, keyword])
}

function toggleLegendVisibility(keyword: string) {
  const next = new Set(hiddenKeywords.value)
  if (next.has(keyword)) {
    next.delete(keyword)
  } else {
    next.add(keyword)
  }
  hiddenKeywords.value = next
}

function selectTop6() {
  assignSelection(props.result.items.slice(0, 6).map((item) => item.keyword))
  hiddenKeywords.value = new Set()
}

function selectSurging5() {
  const items = props.result.items.slice()
  const ranked = items.sort((a, b) => {
    const priority = (tag: KeywordTrendTag) => {
      if (tag === 'surging') return 4
      if (tag === 'emerging') return 3
      if (tag === 'rising') return 2
      if (tag === 'steady') return 1
      return 0
    }
    const diffP = priority(b.trend_tag) - priority(a.trend_tag)
    if (diffP !== 0) return diffP
    const scoreA = (a.latest_count + 5) / (a.prev_count + 5)
    const scoreB = (b.latest_count + 5) / (b.prev_count + 5)
    return scoreB - scoreA || b.latest_count - a.latest_count
  })
  assignSelection(ranked.slice(0, 5).map((item) => item.keyword))
  hiddenKeywords.value = new Set()
}

function clearSelection() {
  assignSelection([])
}

function trendBadgeMeta(item: KeywordInsightItem): { label: string; text: string; cls: string } {
  if (item.prev_year === null) {
    return {
      label: '单年',
      text: '单年',
      cls: 'tag tag-neutral',
    }
  }
  const pct =
    item.yoy_growth !== null && Number.isFinite(item.yoy_growth)
      ? Math.round(item.yoy_growth * 100)
      : null
  const signedPct = pct !== null ? (pct > 0 ? `+${pct}%` : `${pct}%`) : ''

  switch (item.trend_tag) {
    case 'surging':
      return {
        label: '飙升',
        text: signedPct ? `飙升 ${signedPct}` : '飙升',
        cls: 'tag tag-success',
      }
    case 'rising':
      return {
        label: '上升',
        text: signedPct ? `上升 ${signedPct}` : '上升',
        cls: 'tag tag-brand',
      }
    case 'emerging':
      return {
        label: '新晋',
        text: '新晋',
        cls: 'tag tag-info',
      }
    case 'cooling':
      return {
        label: '降温',
        text: signedPct ? `降温 ${signedPct}` : '降温',
        cls: 'tag tag-warn',
      }
    case 'steady':
    default:
      return {
        label: '平稳',
        text: signedPct && Math.abs(pct ?? 0) >= 2 ? `平稳 ${signedPct}` : '平稳',
        cls: 'tag tag-neutral',
      }
  }
}

function formatYoyCell(item: KeywordInsightItem): string {
  if (item.prev_year === null) return '—'
  if (item.trend_tag === 'emerging') return '新晋'
  if (item.yoy_growth === null || !Number.isFinite(item.yoy_growth)) return '—'
  const pct = (item.yoy_growth * 100).toFixed(1)
  return item.yoy_growth > 0 ? `+${pct}%` : `${pct}%`
}

/**
 * 分段单调对数变换 g(0)=0, g(c>=1)=1+log10(c)：
 * 整数刻度 0, 1, 2, 3, 4, 5 精确对应真实数量 0, 1, 10, 100, 1,000, 10,000，
 * 既支持 0 值连续不断线绘制，又彻底消除大数压扁小数。
 */
function toPseudoLog(count: number): number {
  if (count <= 0) return 0
  if (count < 1) return count
  return 1 + Math.log10(count)
}

function fromPseudoLogTick(tick: number): string {
  if (tick <= 0) return '0'
  const rounded = Math.round(tick * 100) / 100
  if (Math.abs(rounded - Math.round(rounded)) < 1e-4) {
    const exact = Math.pow(10, Math.round(rounded) - 1)
    return formatNumber(Math.round(exact))
  }
  const approx = Math.pow(10, tick - 1)
  return formatNumber(Math.round(approx))
}

function escapeHtml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
}

const highlightedSeriesName = computed<string | null>(() => {
  const kw = hoveredKeyword.value
  if (!kw || hiddenKeywords.value.has(kw)) return null
  const item = itemByKeyword.value.get(kw)
  if (!item || !isKeywordSelected(kw)) return null
  return item.display_label
})

interface PlottedPointData {
  value: number
  keyword: string
  displayLabel: string
  color: string
  year: number
  count: number
  share: number
  prevCount: number | null
}

const chartOption = computed<EChartsOption | null>(() => {
  const years = props.result.years
  const activeItems = visibleSelectedItems.value
  if (!years.length || !activeItems.length) return null

  const mode = scaleMode.value

  const series = activeItems.map((item) => {
    const color = colorForKeyword(item.keyword)
    const pointByYear = new Map(item.series.map((pt) => [pt.year, pt]))

    const data: PlottedPointData[] = years.map((yr, idx) => {
      const pt = pointByYear.get(yr)
      const count = pt?.count ?? 0
      const share = pt?.share ?? 0
      const prevYr = idx > 0 ? years[idx - 1]! : null
      const prevCount = prevYr !== null ? (pointByYear.get(prevYr)?.count ?? 0) : null

      let plotted = count
      if (mode === 'share') {
        plotted = Number((share * 100).toFixed(3))
      } else if (mode === 'log') {
        plotted = Number(toPseudoLog(count).toFixed(4))
      }

      return {
        value: plotted,
        keyword: item.keyword,
        displayLabel: item.display_label,
        color,
        year: yr,
        count,
        share,
        prevCount,
      }
    })

    return {
      name: item.display_label,
      type: 'line',
      cursor: 'pointer',
      smooth: 0.18,
      connectNulls: false,
      showSymbol: years.length <= 24,
      symbol: 'circle',
      symbolSize: 6,
      lineStyle: {
        width: 2.25,
        color,
      },
      itemStyle: {
        color,
      },
      emphasis: {
        focus: 'series',
        scale: 1.25,
        lineStyle: { width: 3.2 },
      },
      blur: {
        lineStyle: { opacity: 0.22 },
        itemStyle: { opacity: 0.22 },
      },
      data,
    }
  })

  return {
    aria: { enabled: true },
    legend: { show: false },
    tooltip: {
      trigger: 'axis',
      confine: true,
      backgroundColor: 'rgba(255, 255, 255, 0.98)',
      borderColor: '#cbd3ce',
      borderWidth: 1,
      textStyle: { color: '#111816', fontSize: 12.5 },
      extraCssText: 'box-shadow: 0 10px 28px rgba(17,24,22,0.10); border-radius: 8px; padding: 10px 12px;',
      formatter: (params: unknown) => {
        const list = (Array.isArray(params) ? params : [params]) as Array<{
          data?: PlottedPointData
        }>
        const rows = list
          .map((entry) => entry.data)
          .filter((d): d is PlottedPointData => Boolean(d))
          .sort((a, b) => b.count - a.count)
        if (!rows.length) return ''

        const year = rows[0]!.year
        const yearTotal = yearTotalMap.value.get(year)
        const headerMeta =
          yearTotal !== undefined ? ` · 年度总成果 ${formatNumber(yearTotal)} 项` : ''

        const lines = rows.map((row) => {
          let deltaHtml = '<span style="color:#6e7d77">—</span>'
          if (row.prevCount !== null) {
            if (row.prevCount === 0 && row.count > 0) {
              deltaHtml = '<span style="color:#0f5142;font-weight:600">新晋</span>'
            } else if (row.prevCount === 0 && row.count === 0) {
              deltaHtml = '<span style="color:#6e7d77">持平</span>'
            } else if (row.prevCount > 0) {
              const g = ((row.count - row.prevCount) / row.prevCount) * 100
              if (Math.abs(g) < 0.5) {
                deltaHtml = '<span style="color:#6e7d77">持平</span>'
              } else if (g > 0) {
                deltaHtml = `<span style="color:#157347;font-weight:600">+${Math.round(g)}%</span>`
              } else {
                deltaHtml = `<span style="color:#9a5b00;font-weight:600">${Math.round(g)}%</span>`
              }
            }
          }

          return `<div style="display:flex;align-items:center;justify-content:space-between;gap:14px;margin-top:5px;font-variant-numeric:tabular-nums;">
            <span style="display:inline-flex;align-items:center;gap:6px;min-width:0;">
              <span style="display:inline-block;width:8px;height:8px;border-radius:999px;background:${escapeHtml(row.color)};flex-shrink:0;"></span>
              <span style="font-weight:500;color:#111816;max-width:190px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(row.displayLabel)}</span>
            </span>
            <span style="display:inline-flex;align-items:center;gap:8px;white-space:nowrap;">
              <strong>${formatNumber(row.count)}</strong>
              <span style="color:#6e7d77;font-size:11.5px;">(${formatPercent(row.share)})</span>
              <span style="font-size:11.5px;min-width:42px;text-align:right;">${deltaHtml}</span>
            </span>
          </div>`
        })

        return `<div style="font-variant-numeric:tabular-nums;">
          <div style="font-weight:600;color:#111816;border-bottom:1px solid #e4e8e6;padding-bottom:5px;margin-bottom:4px;">
            ${year} 年${headerMeta}
          </div>
          ${lines.join('')}
          <div style="margin-top:6px;padding-top:4px;border-top:1px dashed #e4e8e6;font-size:11px;color:#6e7d77;">
            点击曲线节点可直达该年度对应成果检索
          </div>
        </div>`
      },
    },
    grid: { left: 12, right: 24, top: 18, bottom: 14, containLabel: true },
    xAxis: {
      type: 'category',
      boundaryGap: years.length <= 1,
      data: years.map((y) => `${y}`),
      axisLine: { lineStyle: { color: '#cbd3ce' } },
      axisTick: { show: false },
      axisLabel: { color: '#4a5954', fontSize: 12 },
    },
    yAxis:
      mode === 'share'
        ? {
            type: 'value',
            min: 0,
            splitLine: { lineStyle: { color: '#e4e8e6', type: 'dashed' } },
            axisLabel: {
              color: '#6e7d77',
              fontSize: 11.5,
              formatter: (val: number) => `${Number(val.toFixed(2))}%`,
            },
          }
        : mode === 'log'
          ? {
              type: 'value',
              min: 0,
              minInterval: 1,
              maxInterval: 1,
              splitLine: { lineStyle: { color: '#e4e8e6', type: 'dashed' } },
              axisLabel: {
                color: '#6e7d77',
                fontSize: 11.5,
                formatter: (val: number) => fromPseudoLogTick(val),
              },
            }
          : {
              type: 'value',
              min: 0,
              minInterval: 1,
              splitLine: { lineStyle: { color: '#e4e8e6', type: 'dashed' } },
              axisLabel: {
                color: '#6e7d77',
                fontSize: 11.5,
                formatter: (val: number) => formatNumber(val),
              },
            },
    series,
  }
})

function onChartClick(payload: unknown) {
  const ev = payload as {
    data?: Partial<PlottedPointData>
    seriesName?: string
  } | null
  if (!ev) return
  if (typeof ev.data?.keyword === 'string') {
    const extra: Record<string, string> = { q: ev.data.keyword }
    if (typeof ev.data.year === 'number') {
      extra.year_from = String(ev.data.year)
      extra.year_to = String(ev.data.year)
    }
    emit('drillDown', extra)
    return
  }
  if (typeof ev.seriesName === 'string') {
    const matched = props.result.items.find((it) => it.display_label === ev.seriesName)
    emit('drillDown', { q: matched ? matched.keyword : ev.seriesName })
  }
}

function drillDownKeyword(item: KeywordInsightItem) {
  emit('drillDown', { q: item.keyword })
}

function exportInsightsCsv() {
  const items = props.result.items
  if (!items.length) return
  const years = props.result.years
  const columns = [
    '排名',
    '规范展示热词',
    '检索代表词',
    '归并同义词',
    '趋势标签',
    '累计成果数',
    '最新统计年',
    '最新年成果数',
    '上一统计年',
    '上年成果数',
    '同比增长',
    '最新年占比',
    ...years.map((y) => `${y}年成果数`),
  ]

  const escapeCell = (cell: string) => {
    const clean = cell.replaceAll('"', '""')
    return /[",\n]/.test(clean) ? `"${clean}"` : clean
  }

  const rows = items.map((item) => {
    const byYear = new Map(item.series.map((pt) => [pt.year, pt.count]))
    const cells = [
      `#${item.rank}`,
      item.display_label,
      item.keyword,
      item.query_terms.join('; '),
      trendBadgeMeta(item).label,
      String(item.total_count),
      item.latest_year ? String(item.latest_year) : '—',
      String(item.latest_count),
      item.prev_year ? String(item.prev_year) : '—',
      String(item.prev_count),
      formatYoyCell(item),
      formatPercent(item.latest_share),
      ...years.map((y) => String(byYear.get(y) ?? 0)),
    ]
    return cells.map(escapeCell).join(',')
  })

  const csv = [columns.map(escapeCell).join(','), ...rows].join('\n')
  const blob = new Blob([`\uFEFF${csv}`], { type: 'text/csv;charset=utf-8;' })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = `share-keyword-insights-${props.achievementType}-${props.sortBy}.csv`
  link.click()
  URL.revokeObjectURL(url)
}
</script>

<template>
  <!-- Empty State (Zero Contradictory Subtitles!) -->
  <EmptyState
    v-if="!result.items.length"
    :icon="TrendingUp"
    :title="`当前筛选下暂无${achievementTypeLabels[achievementType]}热词趋势数据`"
    description="请尝试放宽起止年份区间、切换成果类型，或移除学科与机构限定条件。"
  />

  <!-- First-Principles Keyword Insights Workbench -->
  <section
    v-else
    :class="[
      'relative overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface p-4 transition-opacity duration-150 sm:p-5',
      loading ? 'opacity-65' : 'opacity-100',
    ]"
    aria-label="热词洞察工作台"
  >
    <LoadingBar
      :active="loading"
      label="正在更新热词洞察"
      class="absolute inset-x-0 top-0"
    />

    <!-- 1. Top Interactive Control Bar -->
    <div class="flex flex-col gap-3 border-b border-hairline pb-3.5 xl:flex-row xl:items-center xl:justify-between">
      <!-- Left: Perspective Switch + Scale Switch -->
      <div class="flex flex-wrap items-center gap-2.5">
        <!-- Sort Perspective Switch -->
        <div class="flex items-center gap-1.5">
          <span class="text-[12px] font-medium text-ink-muted">排行视角</span>
          <div
            class="inline-flex h-[32px] items-center rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
            role="group"
            aria-label="热词排行视角"
          >
            <button
              v-for="choice in sortChoices"
              :key="choice.value"
              type="button"
              :aria-pressed="sortBy === choice.value"
              :class="[
                'inline-flex h-full cursor-pointer items-center gap-1 rounded-[4px] px-2.5 text-[12.5px] font-medium whitespace-nowrap transition-colors',
                sortBy === choice.value
                  ? 'bg-surface font-semibold text-brand shadow-2xs'
                  : 'text-ink-secondary hover:text-ink',
              ]"
              @click="emit('update:sortBy', choice.value)"
            >
              <Flame v-if="choice.value === 'growth'" class="h-3 w-3 shrink-0" />
              <Sparkles v-else-if="choice.value === 'latest'" class="h-3 w-3 shrink-0" />
              <span>{{ choice.label }}</span>
            </button>
          </div>
        </div>

        <!-- Y-Axis Scale Mode Switch -->
        <div class="flex items-center gap-1.5">
          <span class="text-[12px] font-medium text-ink-muted">坐标尺度</span>
          <div
            class="inline-flex h-[32px] items-center rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
            role="group"
            aria-label="图表坐标尺度"
          >
            <button
              v-for="choice in scaleChoices"
              :key="choice.value"
              type="button"
              :title="choice.tip"
              :aria-pressed="scaleMode === choice.value"
              :class="[
                'inline-flex h-full cursor-pointer items-center rounded-[4px] px-2.5 text-[12.5px] font-medium whitespace-nowrap transition-colors',
                scaleMode === choice.value
                  ? 'bg-surface font-semibold text-brand shadow-2xs'
                  : 'text-ink-secondary hover:text-ink',
              ]"
              @click="scaleMode = choice.value"
            >
              {{ choice.label }}
            </button>
          </div>
        </div>
      </div>

      <!-- Right: Quick Selection Chips + CSV Export -->
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          class="btn-ghost btn-sm border border-hairline bg-canvas/70 text-[12px]"
          @click="selectTop6"
        >
          选中前 6
        </button>
        <button
          type="button"
          class="btn-ghost btn-sm border border-hairline bg-canvas/70 text-[12px]"
          @click="selectSurging5"
        >
          选中飙升前 5
        </button>
        <button
          type="button"
          class="btn-ghost btn-sm text-[12px]"
          :disabled="selectedKeywords.length === 0"
          @click="clearSelection"
        >
          <RotateCcw class="h-3 w-3" />
          <span>清空重选</span>
        </button>

        <span class="mx-0.5 hidden h-4 w-px bg-hairline sm:inline-block" aria-hidden="true" />

        <button
          type="button"
          class="btn-secondary btn-sm"
          @click="exportInsightsCsv"
        >
          <Download class="h-3.5 w-3.5" />
          <span>导出 CSV</span>
        </button>
      </div>
    </div>

    <!-- 2. Main 12-Column Dual-Pane Workbench (Left 5 Leaderboard + Right 7 Trend Chart) -->
    <div class="mt-4 grid grid-cols-1 gap-4 lg:grid-cols-12">
      <!-- Left Column (5 Cols): Interactive Keyword Leaderboard -->
      <div class="flex flex-col overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-canvas/40 lg:col-span-5">
        <div class="flex items-center justify-between gap-2 border-b border-hairline bg-surface px-3.5 py-2.5 text-[12px]">
          <span class="font-semibold text-ink">
            交互式热词榜单（Top {{ result.items.length }}）
          </span>
          <span class="font-mono text-[11.5px] text-ink-muted tabular-nums">
            对比已选 <strong class="text-brand">{{ selectedKeywords.length }}</strong> / {{ MAX_SELECTED }}
          </span>
        </div>

        <div
          class="max-h-[432px] divide-y divide-hairline/75 overflow-y-auto bg-surface"
          role="list"
          aria-label="热词排行与曲线勾选列表"
        >
          <div
            v-for="item in result.items"
            :key="item.keyword"
            role="listitem"
            :class="[
              'group flex items-center gap-2 px-3 py-2.5 transition-colors',
              hoveredKeyword === item.keyword
                ? 'bg-brand-soft/45'
                : isKeywordSelected(item.keyword)
                  ? 'bg-brand-soft/15 hover:bg-subtle/75'
                  : 'hover:bg-subtle/60',
            ]"
            @mouseenter="hoveredKeyword = item.keyword"
            @mouseleave="hoveredKeyword = null"
          >
            <!-- Colored Multi-Select Checkbox -->
            <button
              type="button"
              role="checkbox"
              :aria-checked="isKeywordSelected(item.keyword)"
              :aria-label="`勾选对比 ${item.display_label}`"
              :disabled="!isKeywordSelected(item.keyword) && selectedKeywords.length >= MAX_SELECTED"
              :title="
                !isKeywordSelected(item.keyword) && selectedKeywords.length >= MAX_SELECTED
                  ? `同屏最多勾选 ${MAX_SELECTED} 条趋势曲线`
                  : '勾选或取消右侧曲线对比'
              "
              :class="[
                'inline-grid h-4 w-4 shrink-0 cursor-pointer place-items-center rounded-[4px] border p-0 transition-all disabled:cursor-not-allowed disabled:opacity-40',
                isKeywordSelected(item.keyword)
                  ? 'border-transparent text-white shadow-2xs'
                  : 'border-border-strong bg-surface hover:border-brand',
              ]"
              :style="
                isKeywordSelected(item.keyword)
                  ? { backgroundColor: colorForKeyword(item.keyword) }
                  : undefined
              "
              @click.stop="toggleKeywordSelection(item.keyword)"
            >
              <Check v-if="isKeywordSelected(item.keyword)" class="h-3 w-3 stroke-[2.6]" />
            </button>

            <!-- Rank -->
            <span class="w-5 shrink-0 font-mono text-[11.5px] text-ink-muted tabular-nums">
              {{ item.rank }}
            </span>

            <!-- Canonical Display Label (Click to Drill Down) -->
            <button
              type="button"
              class="min-w-0 flex-1 cursor-pointer border-0 bg-transparent p-0 text-left"
              :title="`点击检索「${item.display_label}」相关成果（累计 ${formatNumber(item.total_count)} 项）`"
              @click="drillDownKeyword(item)"
            >
              <span class="block truncate text-[13px] font-medium text-ink transition-colors group-hover:text-brand">
                {{ item.display_label }}
              </span>
              <span class="block truncate text-[11px] text-ink-muted tabular-nums">
                累计 {{ formatNumber(item.total_count) }} · {{ item.latest_year }}年 {{ formatNumber(item.latest_count) }}
              </span>
            </button>

            <!-- Mini Sparkline -->
            <SparklineSvg
              :values="item.series.map((pt) => pt.count)"
              :trend="item.trend_tag"
              :color="isKeywordSelected(item.keyword) ? colorForKeyword(item.keyword) : undefined"
              :width="52"
              :height="19"
              class="hidden sm:inline-block"
            />

            <!-- YoY Trend Badge -->
            <span
              :class="[
                trendBadgeMeta(item).cls,
                'h-[20px] shrink-0 px-1.5 text-[10.5px] tabular-nums',
              ]"
            >
              {{ trendBadgeMeta(item).text }}
            </span>

            <!-- Direct Drill-Down Icon -->
            <button
              type="button"
              :aria-label="`直达检索 ${item.display_label}`"
              title="直达成果检索"
              class="inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[4px] border-0 bg-transparent p-0 text-ink-muted transition-colors hover:bg-brand-soft hover:text-brand"
              @click="drillDownKeyword(item)"
            >
              <ArrowUpRight class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      <!-- Right Column (7 Cols): Custom Flex-Wrap Pill Legend + Zero-Gap ECharts Line Chart -->
      <div class="flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-3.5 sm:p-4 lg:col-span-7">
        <!-- Custom Non-Clipping Vue Flex-Wrap Colored Pill Legend -->
        <div class="mb-3 border-b border-hairline/80 pb-2.5">
          <div class="mb-1.5 flex flex-wrap items-center justify-between gap-2 text-[11.5px] text-ink-muted">
            <span>趋势对比图例（点击药丸显隐曲线，悬停联动高亮）</span>
            <span v-if="scaleMode === 'log'" class="font-medium text-brand">
              对数尺度：0 值连续不断线，大数与新晋词同屏可辨
            </span>
            <span v-else-if="scaleMode === 'share'" class="font-medium text-brand">
              占比尺度：当年度该热词成果数 / 当年度总成果数
            </span>
          </div>

          <div
            v-if="selectedItems.length > 0"
            class="flex flex-wrap items-center gap-1.5"
            role="group"
            aria-label="已选热词交互图例"
          >
            <button
              v-for="item in selectedItems"
              :key="`pill-${item.keyword}`"
              type="button"
              :aria-pressed="!isKeywordHidden(item.keyword)"
              :title="isKeywordHidden(item.keyword) ? '点击恢复显示该曲线' : '点击暂时隐藏该曲线'"
              :class="[
                'inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-2.5 py-1 text-[12px] font-medium leading-tight transition-all',
                isKeywordHidden(item.keyword)
                  ? 'border-hairline bg-subtle/60 text-ink-muted opacity-60'
                  : hoveredKeyword === item.keyword
                    ? 'border-brand/45 bg-brand-soft/65 text-ink shadow-2xs'
                    : 'border-hairline bg-canvas/70 text-ink hover:border-border-strong hover:bg-subtle/70',
              ]"
              @click="toggleLegendVisibility(item.keyword)"
              @mouseenter="hoveredKeyword = item.keyword"
              @mouseleave="hoveredKeyword = null"
            >
              <span
                class="inline-block h-2.5 w-2.5 shrink-0 rounded-full"
                :style="{
                  backgroundColor: isKeywordHidden(item.keyword)
                    ? '#9fb0a9'
                    : colorForKeyword(item.keyword),
                }"
              />
              <span :class="['break-words text-left', isKeywordHidden(item.keyword) ? 'line-through' : '']">
                {{ item.display_label }}
              </span>
              <EyeOff v-if="isKeywordHidden(item.keyword)" class="h-3 w-3 shrink-0 text-ink-muted" />
              <Eye v-else class="h-3 w-3 shrink-0 text-ink-muted/60" />
            </button>
          </div>
          <div v-else class="text-[12px] text-ink-muted">
            尚未勾选对比热词，请在左侧榜单中勾选 1–{{ MAX_SELECTED }} 项。
          </div>
        </div>

        <!-- Chart Area -->
        <div v-if="visibleSelectedItems.length > 0 && chartOption" class="flex-1">
          <EChartPanel
            :option="chartOption"
            :highlighted-series-name="highlightedSeriesName"
            height="23.5rem"
            aria-label="研究热词年度趋势对比折线图"
            @chart-click="onChartClick"
          />
        </div>
        <div
          v-else
          class="flex h-[23.5rem] flex-col items-center justify-center rounded-[var(--radius-sm)] border border-dashed border-border-strong bg-canvas/50 px-6 text-center"
        >
          <p class="m-0 text-[13.5px] font-medium text-ink">
            {{ selectedItems.length > 0 ? '已选热词曲线均处于隐藏状态' : '请在左侧榜单勾选 1–8 个热词进行年度趋势对比' }}
          </p>
          <p class="mt-1 mb-3 text-[12px] text-ink-secondary">
            支持综合热度、年度飙升、最新热点三种视角及对数刻度同屏比较
          </p>
          <button type="button" class="btn-secondary btn-sm" @click="selectTop6">
            恢复默认前 6 项
          </button>
        </div>
      </div>
    </div>

    <!-- 3. Complete Scrollable Data Details Table -->
    <details class="mt-4 border-t border-hairline pt-3.5" open>
      <summary class="flex cursor-pointer items-center justify-between gap-2 text-[12.5px] font-medium text-ink-secondary select-none hover:text-ink">
        <span>完整热词洞察明细（共 {{ result.items.length }} 项 · 点击任意行直达成果检索）</span>
        <span class="font-normal text-ink-muted">数值列采用等宽对齐</span>
      </summary>

      <div class="mt-3 max-h-[360px] overflow-auto rounded-[var(--radius-sm)] border border-hairline">
        <table class="w-full border-collapse text-left text-[12.5px]">
          <thead class="sticky top-0 z-10 border-b border-hairline bg-subtle text-[12px] text-ink-secondary">
            <tr>
              <th class="py-2.5 pr-3 pl-3.5 font-medium whitespace-nowrap">排名</th>
              <th class="py-2.5 pr-4 font-medium">研究热词</th>
              <th class="py-2.5 pr-4 font-medium whitespace-nowrap">趋势态势</th>
              <th class="py-2.5 pr-4 text-right font-medium whitespace-nowrap">累计成果数</th>
              <th class="py-2.5 pr-4 text-right font-medium whitespace-nowrap">
                最新年{{ result.items[0]?.latest_year ? `（${result.items[0].latest_year}）` : '' }}
              </th>
              <th class="py-2.5 pr-4 text-right font-medium whitespace-nowrap">上年成果数</th>
              <th class="py-2.5 pr-4 text-right font-medium whitespace-nowrap">同比变化</th>
              <th class="py-2.5 pr-3.5 text-right font-medium whitespace-nowrap">最新年占比</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-hairline/70 bg-surface">
            <tr
              v-for="item in result.items"
              :key="`tbl-${item.keyword}`"
              class="group cursor-pointer transition-colors hover:bg-brand-soft/35"
              @click="drillDownKeyword(item)"
            >
              <td class="py-2 pr-3 pl-3.5 font-mono text-[12px] text-ink-muted tabular-nums">
                #{{ item.rank }}
              </td>
              <td class="py-2 pr-4">
                <div class="flex items-center gap-1.5">
                  <span
                    v-if="isKeywordSelected(item.keyword)"
                    class="inline-block h-2 w-2 shrink-0 rounded-full"
                    :style="{ backgroundColor: colorForKeyword(item.keyword) }"
                  />
                  <span class="font-medium text-brand group-hover:underline">
                    {{ item.display_label }}
                  </span>
                  <ArrowUpRight
                    class="h-3.5 w-3.5 shrink-0 text-brand opacity-0 transition-opacity group-hover:opacity-100"
                  />
                </div>
              </td>
              <td class="py-2 pr-4 whitespace-nowrap">
                <span :class="[trendBadgeMeta(item).cls, 'h-[20px] px-2 text-[11px] tabular-nums']">
                  {{ trendBadgeMeta(item).text }}
                </span>
              </td>
              <td class="py-2 pr-4 text-right font-medium text-ink tabular-nums">
                {{ formatNumber(item.total_count) }}
              </td>
              <td class="py-2 pr-4 text-right text-ink tabular-nums">
                {{ formatNumber(item.latest_count) }}
              </td>
              <td class="py-2 pr-4 text-right text-ink-secondary tabular-nums">
                {{ item.prev_year !== null ? formatNumber(item.prev_count) : '—' }}
              </td>
              <td
                :class="[
                  'py-2 pr-4 text-right font-medium tabular-nums',
                  item.prev_year === null
                    ? 'text-ink-secondary'
                    : item.trend_tag === 'surging' || item.trend_tag === 'rising'
                      ? 'text-sem-success'
                      : item.trend_tag === 'cooling'
                        ? 'text-sem-warn'
                        : item.trend_tag === 'emerging'
                          ? 'text-brand'
                          : 'text-ink-secondary',
                ]"
              >
                {{ formatYoyCell(item) }}
              </td>
              <td class="py-2 pr-3.5 text-right text-ink-secondary tabular-nums">
                {{ formatPercent(item.latest_share) }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </details>
  </section>
</template>
