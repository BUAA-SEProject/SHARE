<script setup lang="ts">
import { computed } from 'vue'
import type { KeywordTrendTag } from '../public-types'

const props = withDefaults(
  defineProps<{
    values: number[]
    width?: number
    height?: number
    trend?: KeywordTrendTag
    color?: string
    strokeWidth?: number
    showArea?: boolean
    showEndDot?: boolean
  }>(),
  {
    width: 68,
    height: 22,
    trend: 'steady',
    color: undefined,
    strokeWidth: 1.65,
    showArea: true,
    showEndDot: true,
  },
)

const resolvedColor = computed(() => {
  if (props.color) return props.color
  switch (props.trend) {
    case 'surging':
    case 'emerging':
      return '#0f5142'
    case 'rising':
      return '#157347'
    case 'cooling':
      return '#9a5b00'
    case 'steady':
    default:
      return '#4a5954'
  }
})

const coordinates = computed<Array<{ x: number; y: number }>>(() => {
  const list = props.values.filter((v) => Number.isFinite(v))
  const padX = 3
  const padY = 3.5
  const innerW = Math.max(4, props.width - padX * 2)
  const innerH = Math.max(4, props.height - padY * 2)
  const bottomY = props.height - padY

  if (list.length === 0) {
    return [
      { x: padX, y: bottomY },
      { x: props.width - padX, y: bottomY },
    ]
  }

  const maxVal = Math.max(...list)
  const minVal = Math.min(0, ...list)
  const span = maxVal - minVal

  if (list.length === 1) {
    const y = maxVal > 0 ? padY + innerH * 0.45 : bottomY
    return [
      { x: padX, y },
      { x: props.width - padX, y },
    ]
  }

  return list.map((val, idx) => {
    const x = Number((padX + (idx / (list.length - 1)) * innerW).toFixed(2))
    const ratio = span > 0 ? (val - minVal) / span : 0
    const y = Number((padY + (1 - ratio) * innerH).toFixed(2))
    return { x, y }
  })
})

const linePath = computed(() => {
  const pts = coordinates.value
  if (!pts.length) return ''
  return pts.map((pt, idx) => `${idx === 0 ? 'M' : 'L'}${pt.x},${pt.y}`).join(' ')
})

const areaPath = computed(() => {
  const pts = coordinates.value
  if (pts.length < 2) return ''
  const bottomY = Number((props.height - 2.5).toFixed(2))
  const first = pts[0]!
  const last = pts[pts.length - 1]!
  return `${linePath.value} L${last.x},${bottomY} L${first.x},${bottomY} Z`
})

const endPoint = computed(() => {
  const pts = coordinates.value
  return pts.length ? pts[pts.length - 1]! : null
})
</script>

<template>
  <svg
    :width="width"
    :height="height"
    :viewBox="`0 0 ${width} ${height}`"
    class="shrink-0 overflow-visible select-none"
    aria-hidden="true"
  >
    <path
      v-if="showArea && areaPath"
      :d="areaPath"
      :fill="resolvedColor"
      fill-opacity="0.11"
    />
    <path
      v-if="linePath"
      :d="linePath"
      fill="none"
      :stroke="resolvedColor"
      :stroke-width="strokeWidth"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
    <circle
      v-if="showEndDot && endPoint && values.length > 0"
      :cx="endPoint.x"
      :cy="endPoint.y"
      r="2"
      :fill="resolvedColor"
    />
  </svg>
</template>
