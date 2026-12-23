<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import * as echarts from 'echarts'
import type { EChartsOption } from 'echarts'

const props = withDefaults(
  defineProps<{
    option: EChartsOption | null
    height?: string
    empty?: boolean
    emptyText?: string
    loading?: boolean
    ariaLabel?: string
    showZoomControls?: boolean
  }>(),
  {
    height: '22rem',
    empty: false,
    emptyText: '暂无可展示的数据',
    loading: false,
    ariaLabel: '数据图表',
    showZoomControls: false,
  },
)

const emit = defineEmits<{ chartClick: [payload: unknown] }>()
const chartEl = ref<HTMLDivElement | null>(null)
let chart: echarts.ECharts | null = null
let resizeObserver: ResizeObserver | null = null

function resize() {
  chart?.resize()
}

function render() {
  if (!chart) return
  if (!props.option) {
    chart.clear()
    return
  }
  chart.setOption(props.option, { notMerge: true })
}

function zoomBy(factor: number) {
  if (!chart || !props.option) return
  const current = chart.getOption() as { series?: Array<{ zoom?: number }> }
  const currentZoom = current.series?.[0]?.zoom ?? 1
  const nextZoom = Math.min(5, Math.max(0.35, Number((currentZoom * factor).toFixed(2))))
  chart.setOption({ series: [{ zoom: nextZoom }] })
}

function resetView() {
  if (!chart || !props.option) return
  chart.setOption(props.option, { notMerge: true })
}

onMounted(() => {
  if (!chartEl.value) return
  chart = echarts.init(chartEl.value)
  chart.on('click', (params) => emit('chartClick', params))
  render()
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(resize)
    resizeObserver.observe(chartEl.value)
  } else {
    window.addEventListener('resize', resize)
  }
})

watch(() => props.option, render, { flush: 'post' })

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
  window.removeEventListener('resize', resize)
  chart?.dispose()
  chart = null
})
</script>

<template>
  <div class="public-chart-frame" :style="{ height }">
    <div v-if="showZoomControls && !loading && !empty && option" class="public-chart-toolbar" role="group" aria-label="画布缩放控制">
      <button type="button" title="放大画布" aria-label="放大画布" @click="zoomBy(1.25)">＋</button>
      <button type="button" title="缩小画布" aria-label="缩小画布" @click="zoomBy(0.8)">－</button>
      <button type="button" title="重置视图" @click="resetView">重置</button>
    </div>
    <div ref="chartEl" class="public-chart" role="img" :aria-label="ariaLabel" />
    <div
      v-if="loading || empty"
      class="public-chart-overlay"
      :role="loading ? 'status' : undefined"
    >
      {{ loading ? '正在加载图表…' : emptyText }}
    </div>
  </div>
</template>
