<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useResizeObserver } from '@vueuse/core'
import { Loader2, Minus, Plus, RotateCcw } from '@lucide/vue'
import * as echarts from 'echarts/core'
import { BarChart, LineChart } from 'echarts/charts'
import {
  GridComponent,
  LegendComponent,
  TitleComponent,
  TooltipComponent,
} from 'echarts/components'
import { CanvasRenderer } from 'echarts/renderers'
import type { EChartsCoreOption as EChartsOption } from 'echarts/core'
import LoadingBar from '../../../shared/ui/LoadingBar.vue'

echarts.use([
  BarChart,
  LineChart,
  GridComponent,
  LegendComponent,
  TitleComponent,
  TooltipComponent,
  CanvasRenderer,
])

const props = withDefaults(
  defineProps<{
    option: EChartsOption | null
    height?: string
    empty?: boolean
    emptyText?: string
    loading?: boolean
    ariaLabel?: string
    showZoomControls?: boolean
    zoomPosition?: 'top-right' | 'bottom-right'
    highlightedSeriesName?: string | null
  }>(),
  {
    height: '22rem',
    empty: false,
    emptyText: '暂无可展示的数据',
    loading: false,
    ariaLabel: '数据图表',
    showZoomControls: false,
    zoomPosition: 'bottom-right',
    highlightedSeriesName: null,
  },
)

const emit = defineEmits<{ chartClick: [payload: unknown] }>()
const chartEl = ref<HTMLDivElement | null>(null)
let chart: echarts.ECharts | null = null
let pendingResizeFrame: number | null = null

function render() {
  if (!chart) return
  if (props.empty || !props.option) {
    chart.clear()
    return
  }
  chart.setOption(props.option, { notMerge: true })
}

function zoomBy(factor: number) {
  if (!chart || !props.option || props.empty) return
  const current = chart.getOption() as { series?: Array<{ zoom?: number }> }
  const currentZoom = current.series?.[0]?.zoom ?? 1
  const nextZoom = Math.min(5, Math.max(0.35, Number((currentZoom * factor).toFixed(2))))
  chart.setOption({ series: [{ zoom: nextZoom }] })
}

function resetView() {
  if (!chart || !props.option || props.empty) return
  chart.setOption(props.option, { notMerge: true })
}

useResizeObserver(chartEl, () => {
  if (pendingResizeFrame !== null) return
  pendingResizeFrame = requestAnimationFrame(() => {
    pendingResizeFrame = null
    chart?.resize()
  })
})

onMounted(() => {
  if (!chartEl.value) return
  chart = echarts.init(chartEl.value)
  chart.on('click', (params) => emit('chartClick', params))
  render()
})

watch(() => [props.option, props.empty], render, { flush: 'post' })

watch(
  () => props.highlightedSeriesName,
  (nextName, prevName) => {
    if (!chart || props.empty || !props.option) return
    if (prevName) {
      chart.dispatchAction({ type: 'downplay', seriesName: prevName })
    } else {
      chart.dispatchAction({ type: 'downplay' })
    }
    if (nextName) {
      chart.dispatchAction({ type: 'highlight', seriesName: nextName })
    }
  },
)

onBeforeUnmount(() => {
  if (pendingResizeFrame !== null) {
    cancelAnimationFrame(pendingResizeFrame)
    pendingResizeFrame = null
  }
  chart?.dispose()
  chart = null
})
</script>

<template>
  <div
    class="relative w-full overflow-hidden rounded-[var(--radius-md)] bg-surface"
    :style="{ height }"
  >
    <div
      v-if="showZoomControls && !loading && !empty && option"
      :class="[
        'absolute z-20 flex items-center gap-1 rounded-[var(--radius-sm)] border border-hairline bg-surface/95 p-1 shadow-[var(--shadow-float)] backdrop-blur',
        zoomPosition === 'bottom-right' ? 'right-4 bottom-4' : 'top-3 right-3',
      ]"
      role="group"
      aria-label="画布缩放控制"
    >
      <button
        type="button"
        title="放大画布"
        aria-label="放大画布"
        class="btn-ghost h-7 w-7 p-0 text-ink"
        @click="zoomBy(1.25)"
      >
        <Plus class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="缩小画布"
        aria-label="缩小画布"
        class="btn-ghost h-7 w-7 p-0 text-ink"
        @click="zoomBy(0.8)"
      >
        <Minus class="h-3.5 w-3.5" />
      </button>
      <span class="h-4 w-px bg-hairline" aria-hidden="true" />
      <button
        type="button"
        title="重置视图"
        aria-label="重置视图"
        class="btn-ghost h-7 px-2 text-[12px] text-ink-secondary"
        @click="resetView"
      >
        <RotateCcw class="h-3 w-3" />
        <span>重置</span>
      </button>
    </div>

    <div
      ref="chartEl"
      :class="['h-full w-full', empty ? 'invisible' : 'visible']"
      role="img"
      :aria-label="ariaLabel"
    />

    <LoadingBar
      :active="loading"
      label="正在加载图表"
      class="absolute inset-x-0 top-0 z-30"
    />

    <div
      v-if="loading || empty"
      class="absolute inset-0 flex items-center justify-center bg-canvas/90 px-6 text-center text-[13.5px] text-ink-secondary"
      :role="loading ? 'status' : undefined"
    >
      <span v-if="loading" class="inline-flex items-center gap-2 font-medium text-brand">
        <Loader2 class="h-4 w-4 animate-spin" />
        <span>正在加载图表…</span>
      </span>
      <template v-else>{{ emptyText }}</template>
    </div>
  </div>
</template>
