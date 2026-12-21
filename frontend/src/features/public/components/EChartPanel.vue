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
  }>(),
  {
    height: '22rem',
    empty: false,
    emptyText: '暂无可展示的数据',
    loading: false,
    ariaLabel: '数据图表',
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
