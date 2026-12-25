<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useResizeObserver } from '@vueuse/core'
import { AlertTriangle, Loader2, Minus, Plus, RotateCcw } from '@lucide/vue'
import Sigma from 'sigma'
import { NodeBorderProgram } from '@sigma/node-border'
import type Graph from 'graphology'
import type { NodeProgramType } from 'sigma/rendering'
import type { Settings } from 'sigma/settings'
import type { EdgeDisplayData, NodeDisplayData } from 'sigma/types'
import LoadingBar from '../../../shared/ui/LoadingBar.vue'
import type {
  BackboneMode,
  CoauthorEdgeAttrs,
  CoauthorNodeAttrs,
} from './graph-pipeline'

export interface EdgeClickPayload {
  sourceId: string
  targetId: string
  sourceName: string
  targetName: string
  weight: number
  hopIndex?: number
}

const props = withDefaults(
  defineProps<{
    graph: Graph<CoauthorNodeAttrs, CoauthorEdgeAttrs> | null
    loading?: boolean
    empty?: boolean
    emptyText?: string
    selectedNodeId?: string | null
    highlightedNodeId?: string | null
    focusedCommunityId?: number | null
    backboneMode?: BackboneMode
    focusedHopIndex?: number | null
    renderEdgeLabels?: boolean
    ariaLabel?: string
    height?: string
  }>(),
  {
    loading: false,
    empty: false,
    emptyText: '暂无可展示的合作网络数据',
    selectedNodeId: null,
    highlightedNodeId: null,
    focusedCommunityId: null,
    backboneMode: 'all',
    focusedHopIndex: null,
    renderEdgeLabels: false,
    ariaLabel: '学者合作关系网络图谱',
    height: undefined,
  },
)

const emit = defineEmits<{
  nodeClick: [nodeId: string]
  nodeDblclick: [nodeId: string]
  nodeHover: [nodeId: string | null]
  edgeClick: [payload: EdgeClickPayload]
  stageClick: []
}>()

const wrapperEl = ref<HTMLDivElement | null>(null)
const stageEl = ref<HTMLDivElement | null>(null)
const tooltipEl = ref<HTMLDivElement | null>(null)

const webglError = ref<string | null>(null)
const hoveredNodeId = ref<string | null>(null)
const hoveredEdgeKey = ref<string | null>(null)
const isDraggingNode = ref(false)
const pointerX = ref(0)
const pointerY = ref(0)
const clampedLeft = ref(12)
const clampedTop = ref(12)

let sigmaInstance: Sigma<CoauthorNodeAttrs, CoauthorEdgeAttrs> | null = null

// Drag state (prevents false clickNode/clickStage when drag distance > 4px)
let draggedNodeId: string | null = null
let dragStartViewportPos: { x: number; y: number } | null = null
let didDragExceedThreshold = false
let suppressClickUntil = 0

// Precomputed O(1) lookup sets for WebGL reducers (ZERO graph.neighbors() calls per frame)
const visibleEdgeKeys = new Set<string>()
const visibleNodeIds = new Set<string>()
const activeNodeIds = new Set<string>()
const activeEdgeKeys = new Set<string>()
let hasActiveFocus = false
let focalPrimaryNodeId: string | null = null
let hideDenseNonBackboneChords = false

const LABEL_FONT = 'Inter, -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif'

function recomputeInteractionSets() {
  visibleEdgeKeys.clear()
  visibleNodeIds.clear()
  activeNodeIds.clear()
  activeEdgeKeys.clear()
  hasActiveFocus = false
  focalPrimaryNodeId = null
  hideDenseNonBackboneChords = false

  const graph = props.graph
  if (!graph) return

  let chordCount = 0
  graph.forEachEdge((_k, attrs) => {
    if (attrs.kind === 'chord') chordCount += 1
  })
  hideDenseNonBackboneChords = chordCount > 90

  const mode: BackboneMode = props.backboneMode ?? 'all'

  // 1. Precompute backbone visibility sets
  if (mode === 'all') {
    graph.forEachNode((nodeId) => {
      visibleNodeIds.add(nodeId)
    })
    graph.forEachEdge((edgeKey) => {
      visibleEdgeKeys.add(edgeKey)
    })
  } else if (mode === 'core') {
    graph.forEachNode((nodeId) => {
      visibleNodeIds.add(nodeId)
    })
    graph.forEachEdge((edgeKey, attrs) => {
      if (attrs.inBackboneCore) {
        visibleEdgeKeys.add(edgeKey)
      }
    })
  } else {
    // 'strict': hide edges with weight < 2 and hide nodes with 0 remaining visible edges
    graph.forEachEdge((edgeKey, attrs, source, target) => {
      if (attrs.weight >= 2) {
        visibleEdgeKeys.add(edgeKey)
        visibleNodeIds.add(source)
        visibleNodeIds.add(target)
      }
    })
  }

  // 2. Precompute active focus sets in O(deg) / O(V + E) once per state transition
  const hoveredFocalNode = hoveredNodeId.value ?? props.highlightedNodeId ?? null

  // Priority 1a: active pointer / sidebar node hover
  if (
    hoveredFocalNode &&
    graph.hasNode(hoveredFocalNode) &&
    visibleNodeIds.has(hoveredFocalNode)
  ) {
    focalPrimaryNodeId = hoveredFocalNode
    activeNodeIds.add(hoveredFocalNode)
    graph.forEachEdge(hoveredFocalNode, (edgeKey, _attrs, source, target) => {
      if (visibleEdgeKeys.has(edgeKey)) {
        activeEdgeKeys.add(edgeKey)
        if (visibleNodeIds.has(source)) activeNodeIds.add(source)
        if (visibleNodeIds.has(target)) activeNodeIds.add(target)
      }
    })
    hasActiveFocus = activeNodeIds.size > 0 || activeEdgeKeys.size > 0
    if (hasActiveFocus) return
  }

  // Priority 1b: active pointer edge hover
  if (
    hoveredEdgeKey.value &&
    graph.hasEdge(hoveredEdgeKey.value) &&
    visibleEdgeKeys.has(hoveredEdgeKey.value)
  ) {
    activeEdgeKeys.add(hoveredEdgeKey.value)
    const [source, target] = graph.extremities(hoveredEdgeKey.value)
    if (visibleNodeIds.has(source)) activeNodeIds.add(source)
    if (visibleNodeIds.has(target)) activeNodeIds.add(target)
    hasActiveFocus = activeNodeIds.size > 0 || activeEdgeKeys.size > 0
    if (hasActiveFocus) return
  }

  // Priority 2: focused path hop
  if (props.focusedHopIndex !== null && props.focusedHopIndex !== undefined) {
    graph.forEachEdge((edgeKey, attrs, source, target) => {
      if (attrs.hopIndex === props.focusedHopIndex && visibleEdgeKeys.has(edgeKey)) {
        activeEdgeKeys.add(edgeKey)
        if (visibleNodeIds.has(source)) activeNodeIds.add(source)
        if (visibleNodeIds.has(target)) activeNodeIds.add(target)
      }
    })
    hasActiveFocus = activeNodeIds.size > 0 || activeEdgeKeys.size > 0
    if (hasActiveFocus) return
  }

  // Priority 3: selected node
  if (
    props.selectedNodeId &&
    graph.hasNode(props.selectedNodeId) &&
    visibleNodeIds.has(props.selectedNodeId)
  ) {
    focalPrimaryNodeId = props.selectedNodeId
    activeNodeIds.add(props.selectedNodeId)
    graph.forEachEdge(props.selectedNodeId, (edgeKey, _attrs, source, target) => {
      if (visibleEdgeKeys.has(edgeKey)) {
        activeEdgeKeys.add(edgeKey)
        if (visibleNodeIds.has(source)) activeNodeIds.add(source)
        if (visibleNodeIds.has(target)) activeNodeIds.add(target)
      }
    })
    hasActiveFocus = activeNodeIds.size > 0 || activeEdgeKeys.size > 0
    if (hasActiveFocus) return
  }

  // Priority 4: focused community
  if (props.focusedCommunityId !== null && props.focusedCommunityId !== undefined) {
    graph.forEachNode((nodeId, attrs) => {
      if (attrs.communityId === props.focusedCommunityId && visibleNodeIds.has(nodeId)) {
        activeNodeIds.add(nodeId)
      }
    })
    graph.forEachEdge((edgeKey, _attrs, source, target) => {
      if (
        visibleEdgeKeys.has(edgeKey) &&
        activeNodeIds.has(source) &&
        activeNodeIds.has(target)
      ) {
        activeEdgeKeys.add(edgeKey)
      }
    })
    hasActiveFocus = activeNodeIds.size > 0 || activeEdgeKeys.size > 0
  }
}

function reduceNode(
  node: string,
  data: CoauthorNodeAttrs,
): Partial<NodeDisplayData> & { borderColor?: string; borderSize?: number } {
  if (!visibleNodeIds.has(node)) {
    return {
      ...data,
      hidden: true,
      forceLabel: false,
      highlighted: false,
    }
  }

  const isSelected = props.selectedNodeId === node
  const isPointerOrSidebarFocal =
    hoveredNodeId.value === node || props.highlightedNodeId === node

  if (!hasActiveFocus) {
    if (isSelected || isPointerOrSidebarFocal) {
      return {
        ...data,
        size: data.size * 1.1,
        borderColor: '#0b3f33',
        highlighted: true,
        forceLabel: true,
        zIndex: 30,
      }
    }
    return data
  }

  if (activeNodeIds.has(node)) {
    const isPrimary = isSelected || isPointerOrSidebarFocal || focalPrimaryNodeId === node
    return {
      ...data,
      size: isPrimary ? data.size * 1.12 : data.size,
      borderColor: isPrimary ? '#0b3f33' : '#ffffff',
      highlighted: isPrimary,
      forceLabel: isPrimary || activeNodeIds.size <= 10 ? true : data.forceLabel,
      zIndex: isPrimary ? 30 : 20,
    }
  }

  return {
    ...data,
    color: '#dce3e0',
    borderColor: '#eef2f0',
    label: null,
    forceLabel: false,
    highlighted: false,
    zIndex: 0,
  }
}

function reduceEdge(
  edge: string,
  data: CoauthorEdgeAttrs,
): Partial<EdgeDisplayData> {
  if (!visibleEdgeKeys.has(edge)) {
    return {
      ...data,
      hidden: true,
      forceLabel: false,
    }
  }

  if (!hasActiveFocus) {
    if (hideDenseNonBackboneChords && data.kind === 'chord' && !data.inBackboneCore) {
      return {
        ...data,
        hidden: true,
        forceLabel: false,
      }
    }
    return data
  }

  if (activeEdgeKeys.has(edge)) {
    const isDirectHover = hoveredEdgeKey.value === edge
    return {
      ...data,
      color: isDirectHover || data.kind === 'path' ? '#0f5142' : '#266b59',
      size: Math.max(1.75, data.size * (isDirectHover ? 1.4 : 1.22)),
      forceLabel: Boolean(data.label),
      zIndex: 25,
    }
  }

  if (hideDenseNonBackboneChords && data.kind === 'chord' && !data.inBackboneCore) {
    return {
      ...data,
      hidden: true,
      forceLabel: false,
    }
  }

  return {
    ...data,
    color: '#eaeff0',
    size: Math.min(data.size, 0.75),
    label: '',
    forceLabel: false,
    zIndex: 0,
  }
}

function refreshReducers() {
  recomputeInteractionSets()
  sigmaInstance?.refresh({ skipIndexation: true })
}

function updateTooltipPosition(x: number, y: number) {
  pointerX.value = x
  pointerY.value = y
  clampTooltipIntoBounds()
}

function clampTooltipIntoBounds() {
  const container = wrapperEl.value
  if (!container) return
  const cw = container.clientWidth
  const ch = container.clientHeight
  const tw = tooltipEl.value?.offsetWidth ?? 248
  const th = tooltipEl.value?.offsetHeight ?? 94
  const pad = 12
  const offset = 14

  let nextLeft = pointerX.value + offset
  let nextTop = pointerY.value + offset

  if (nextLeft + tw + pad > cw) {
    nextLeft = pointerX.value - tw - offset
  }
  if (nextTop + th + pad > ch) {
    nextTop = pointerY.value - th - offset
  }

  clampedLeft.value = Math.max(pad, Math.min(Math.max(pad, cw - tw - pad), nextLeft))
  clampedTop.value = Math.max(pad, Math.min(Math.max(pad, ch - th - pad), nextTop))
}

const hoveredNodeAttrs = computed<CoauthorNodeAttrs | null>(() => {
  const id = hoveredNodeId.value
  if (!id || !props.graph || !props.graph.hasNode(id) || !visibleNodeIds.has(id)) {
    return null
  }
  return props.graph.getNodeAttributes(id)
})

const hoveredEdgeAttrs = computed<CoauthorEdgeAttrs | null>(() => {
  if (hoveredNodeAttrs.value) return null
  const key = hoveredEdgeKey.value
  if (!key || !props.graph || !props.graph.hasEdge(key) || !visibleEdgeKeys.has(key)) {
    return null
  }
  return props.graph.getEdgeAttributes(key)
})

const showTooltip = computed(() => {
  return (
    !props.loading &&
    !props.empty &&
    !webglError.value &&
    !isDraggingNode.value &&
    (hoveredNodeAttrs.value !== null || hoveredEdgeAttrs.value !== null)
  )
})

const stageCursorClass = computed(() => {
  if (isDraggingNode.value) return 'cursor-grabbing'
  if (hoveredNodeAttrs.value || hoveredEdgeAttrs.value) return 'cursor-pointer'
  return 'cursor-grab'
})

watch([hoveredNodeAttrs, hoveredEdgeAttrs], () => {
  void nextTick(() => {
    clampTooltipIntoBounds()
  })
})

function killSigma() {
  if (hoveredNodeId.value !== null) {
    hoveredNodeId.value = null
    emit('nodeHover', null)
  }
  hoveredEdgeKey.value = null
  draggedNodeId = null
  dragStartViewportPos = null
  didDragExceedThreshold = false
  isDraggingNode.value = false

  if (sigmaInstance) {
    sigmaInstance.kill()
    sigmaInstance = null
  }
}

function mountSigma() {
  killSigma()
  webglError.value = null

  if (!stageEl.value || !props.graph || props.empty || props.graph.order === 0) {
    recomputeInteractionSets()
    return
  }

  recomputeInteractionSets()

  const borderProgram = NodeBorderProgram as unknown as NodeProgramType<
    CoauthorNodeAttrs,
    CoauthorEdgeAttrs
  >

  const isCompactGraph = props.graph.order <= 45

  const settings: Partial<Settings<CoauthorNodeAttrs, CoauthorEdgeAttrs>> = {
    defaultNodeType: 'border',
    nodeProgramClasses: {
      border: borderProgram,
    },
    defaultNodeColor: '#0f5142',
    defaultEdgeColor: '#c8d3cf',
    enableEdgeEvents: true,
    renderLabels: true,
    renderEdgeLabels: props.renderEdgeLabels,
    labelFont: LABEL_FONT,
    labelSize: 12,
    labelWeight: '500',
    labelColor: { color: '#111816' },
    labelDensity: isCompactGraph ? 0.14 : 0.055,
    labelGridCellSize: isCompactGraph ? 84 : 164,
    labelRenderedSizeThreshold: isCompactGraph ? 4.4 : 7.8,
    edgeLabelFont: LABEL_FONT,
    edgeLabelSize: 11,
    edgeLabelWeight: '600',
    edgeLabelColor: { color: '#0f5142' },
    stagePadding: 38,
    minCameraRatio: 0.12,
    maxCameraRatio: 3.5,
    zIndex: true,
    allowInvalidContainer: true,
    nodeReducer: reduceNode,
    edgeReducer: reduceEdge,
  }

  try {
    const sigma = new Sigma<CoauthorNodeAttrs, CoauthorEdgeAttrs>(
      props.graph,
      stageEl.value,
      settings,
    )
    sigmaInstance = sigma

    // Hover & Tooltip events
    sigma.on('enterNode', ({ node, event }) => {
      if (!visibleNodeIds.has(node)) return
      hoveredNodeId.value = node
      updateTooltipPosition(event.x, event.y)
      emit('nodeHover', node)
      refreshReducers()
    })

    sigma.on('leaveNode', ({ node }) => {
      if (hoveredNodeId.value === node) {
        hoveredNodeId.value = null
        emit('nodeHover', null)
        refreshReducers()
      }
    })

    sigma.on('enterEdge', ({ edge, event }) => {
      if (!visibleEdgeKeys.has(edge)) return
      hoveredEdgeKey.value = edge
      updateTooltipPosition(event.x, event.y)
      refreshReducers()
    })

    sigma.on('leaveEdge', ({ edge }) => {
      if (hoveredEdgeKey.value === edge) {
        hoveredEdgeKey.value = null
        refreshReducers()
      }
    })

    // Node Dragging (suppresses camera pan & suppresses clickNode if drag distance > 4px)
    sigma.on('downNode', ({ node, event }) => {
      if (!props.graph || !visibleNodeIds.has(node)) return
      if (props.graph.getNodeAttribute(node, 'fixed')) return
      draggedNodeId = node
      dragStartViewportPos = { x: event.x, y: event.y }
      didDragExceedThreshold = false
    })

    const mouseCaptor = sigma.getMouseCaptor()

    mouseCaptor.on('mousemovebody', (coords) => {
      updateTooltipPosition(coords.x, coords.y)
      if (!draggedNodeId || !dragStartViewportPos || !props.graph) return

      const dist = Math.hypot(
        coords.x - dragStartViewportPos.x,
        coords.y - dragStartViewportPos.y,
      )
      if (!didDragExceedThreshold) {
        if (dist <= 4) return
        didDragExceedThreshold = true
        isDraggingNode.value = true
        if (!sigma.getCustomBBox()) {
          sigma.setCustomBBox(sigma.getBBox())
        }
      }

      const graphPos = sigma.viewportToGraph(coords)
      props.graph.setNodeAttribute(draggedNodeId, 'x', graphPos.x)
      props.graph.setNodeAttribute(draggedNodeId, 'y', graphPos.y)

      coords.preventSigmaDefault()
      coords.original.preventDefault()
      coords.original.stopPropagation()
    })

    const finishDrag = () => {
      if (!draggedNodeId) return
      if (didDragExceedThreshold) {
        suppressClickUntil = performance.now() + 140
      }
      draggedNodeId = null
      dragStartViewportPos = null
      didDragExceedThreshold = false
      isDraggingNode.value = false
    }

    mouseCaptor.on('mouseup', finishDrag)
    mouseCaptor.on('mouseleave', () => {
      finishDrag()
      if (hoveredNodeId.value !== null || hoveredEdgeKey.value !== null) {
        if (hoveredNodeId.value !== null) {
          hoveredNodeId.value = null
          emit('nodeHover', null)
        }
        hoveredEdgeKey.value = null
        refreshReducers()
      }
    })

    // Click & Double-Click interaction events
    sigma.on('clickNode', ({ node }) => {
      if (didDragExceedThreshold || performance.now() < suppressClickUntil) {
        didDragExceedThreshold = false
        return
      }
      if (!visibleNodeIds.has(node)) return
      emit('nodeClick', node)
    })

    sigma.on('doubleClickNode', ({ node, preventSigmaDefault }) => {
      preventSigmaDefault()
      if (!visibleNodeIds.has(node)) return
      emit('nodeDblclick', node)
    })

    sigma.on('clickEdge', ({ edge }) => {
      if (didDragExceedThreshold || performance.now() < suppressClickUntil) {
        didDragExceedThreshold = false
        return
      }
      if (!props.graph || !props.graph.hasEdge(edge) || !visibleEdgeKeys.has(edge)) return
      const attrs = props.graph.getEdgeAttributes(edge)
      emit('edgeClick', {
        sourceId: attrs.sourceId,
        targetId: attrs.targetId,
        sourceName: attrs.sourceName,
        targetName: attrs.targetName,
        weight: attrs.weight,
        hopIndex: attrs.hopIndex,
      })
    })

    sigma.on('clickStage', () => {
      if (didDragExceedThreshold || performance.now() < suppressClickUntil) {
        didDragExceedThreshold = false
        return
      }
      emit('stageClick')
    })
  } catch (err) {
    killSigma()
    webglError.value =
      err instanceof Error ? err.message : '当前浏览器环境无法初始化 WebGL 图谱渲染上下文'
  }
}

function zoomIn() {
  if (!sigmaInstance) return
  void sigmaInstance.getCamera().animatedZoom({ duration: 220 })
}

function zoomOut() {
  if (!sigmaInstance) return
  void sigmaInstance.getCamera().animatedUnzoom({ duration: 220 })
}

function resetView() {
  if (!sigmaInstance) return
  sigmaInstance.setCustomBBox(null)
  sigmaInstance.refresh({ skipIndexation: false })
  void sigmaInstance.getCamera().animatedReset({ duration: 280 })
}

function focusNodes(nodeIds: string[]) {
  if (!sigmaInstance || !props.graph || nodeIds.length === 0) return
  const graph = props.graph
  let targetIds = nodeIds.filter((id) => graph.hasNode(id) && visibleNodeIds.has(id))
  if (targetIds.length === 0) {
    targetIds = nodeIds.filter((id) => graph.hasNode(id))
  }
  if (targetIds.length === 0) return

  let minX = Number.POSITIVE_INFINITY
  let maxX = Number.NEGATIVE_INFINITY
  let minY = Number.POSITIVE_INFINITY
  let maxY = Number.NEGATIVE_INFINITY
  let count = 0

  for (const id of targetIds) {
    const display = sigmaInstance.getNodeDisplayData(id)
    if (!display) continue
    if (display.x < minX) minX = display.x
    if (display.x > maxX) maxX = display.x
    if (display.y < minY) minY = display.y
    if (display.y > maxY) maxY = display.y
    count += 1
  }

  if (count === 0) return

  const cx = (minX + maxX) / 2
  const cy = (minY + maxY) / 2

  if (count === 1) {
    void sigmaInstance.getCamera().animate({ x: cx, y: cy, ratio: 0.26 }, { duration: 360 })
    return
  }

  const dims = sigmaInstance.getDimensions()
  const aspect = dims.width > 0 && dims.height > 0 ? dims.width / dims.height : 1
  const spanX = (maxX - minX) / Math.max(1, Math.min(1.6, aspect))
  const spanY = maxY - minY
  const paddedSpan = Math.max(spanX, spanY) * 1.48 + 0.08
  const ratio = Math.min(1.12, Math.max(0.18, paddedSpan))

  void sigmaInstance.getCamera().animate({ x: cx, y: cy, ratio }, { duration: 360 })
}

defineExpose({
  zoomIn,
  zoomOut,
  resetView,
  focusNodes,
})

useResizeObserver(stageEl, () => {
  sigmaInstance?.resize()
})

onMounted(() => {
  mountSigma()
})

watch(
  () => [props.graph, props.empty] as const,
  () => {
    mountSigma()
  },
  { flush: 'post' },
)

watch(
  () => props.renderEdgeLabels,
  (enabled) => {
    sigmaInstance?.setSetting('renderEdgeLabels', Boolean(enabled))
  },
)

watch(
  () =>
    [
      props.selectedNodeId,
      props.highlightedNodeId,
      props.focusedCommunityId,
      props.backboneMode,
      props.focusedHopIndex,
    ] as const,
  () => {
    refreshReducers()
  },
)

onBeforeUnmount(() => {
  killSigma()
})
</script>

<template>
  <div
    ref="wrapperEl"
    class="sigma-editorial-canvas relative h-full min-h-[26rem] w-full overflow-hidden rounded-[var(--radius-md)] select-none"
    :style="height ? { height } : undefined"
  >
    <!-- WebGL Stage Container -->
    <div
      ref="stageEl"
      :class="[
        'h-full w-full',
        stageCursorClass,
        empty || webglError ? 'invisible' : 'visible',
      ]"
      role="application"
      :aria-label="ariaLabel"
    />

    <!-- Top Indeterminate Loading Bar -->
    <LoadingBar
      :active="loading"
      label="正在计算与渲染合作网络图谱"
      class="absolute inset-x-0 top-0 z-30"
    />

    <!-- HUD Slots for CoauthorView Badges, Legend & Inspector -->
    <div
      v-if="$slots['hud-top-left']"
      class="pointer-events-none absolute top-3.5 left-3.5 z-20 max-w-[calc(100%-1.75rem)]"
    >
      <div class="pointer-events-auto">
        <slot name="hud-top-left" />
      </div>
    </div>

    <div
      v-if="$slots['hud-top-right']"
      class="pointer-events-none absolute top-3.5 right-3.5 z-20 max-w-[calc(100%-1.75rem)]"
    >
      <div class="pointer-events-auto">
        <slot name="hud-top-right" />
      </div>
    </div>

    <div
      v-if="$slots['hud-bottom-left']"
      class="pointer-events-none absolute bottom-3.5 left-3.5 z-20 max-w-[calc(100%-11rem)]"
    >
      <div class="pointer-events-auto">
        <slot name="hud-bottom-left" />
      </div>
    </div>

    <!-- Bottom-Right Floating Zoom Toolbar -->
    <div
      v-if="!webglError && !empty && graph && graph.order > 0"
      class="absolute right-4 bottom-4 z-20 flex items-center gap-1 rounded-[var(--radius-sm)] border border-hairline bg-surface/95 p-1 shadow-[var(--shadow-float)] backdrop-blur"
      role="group"
      aria-label="图谱画布缩放控制"
    >
      <button
        type="button"
        title="放大图谱"
        aria-label="放大图谱"
        class="btn-ghost h-7 w-7 p-0 text-ink"
        @click="zoomIn"
      >
        <Plus class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="缩小图谱"
        aria-label="缩小图谱"
        class="btn-ghost h-7 w-7 p-0 text-ink"
        @click="zoomOut"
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

    <!-- Crisp Clamped HTML Tooltip -->
    <div
      v-if="showTooltip"
      ref="tooltipEl"
      class="pointer-events-none absolute z-30 max-w-[272px] rounded-[var(--radius-md)] border border-hairline bg-surface/96 px-3 py-2.5 text-left shadow-[var(--shadow-float)] backdrop-blur-sm transition-opacity duration-75"
      :style="{
        left: `${clampedLeft}px`,
        top: `${clampedTop}px`,
      }"
      role="tooltip"
    >
      <template v-if="hoveredNodeAttrs">
        <div class="flex items-center gap-2">
          <span
            class="h-2.5 w-2.5 shrink-0 rounded-full ring-2 ring-surface"
            :style="{ backgroundColor: hoveredNodeAttrs.color }"
          />
          <span class="truncate text-[13px] font-semibold text-ink">
            {{ hoveredNodeAttrs.label }}
          </span>
          <span
            v-if="hoveredNodeAttrs.role === 'center'"
            class="tag tag-brand ml-auto h-[18px] px-1.5 text-[10.5px]"
          >
            核心
          </span>
          <span
            v-else-if="hoveredNodeAttrs.role === 'path'"
            class="tag tag-brand ml-auto h-[18px] px-1.5 text-[10.5px]"
          >
            路径
          </span>
        </div>

        <p
          v-if="hoveredNodeAttrs.affiliation"
          class="mt-1 line-clamp-2 text-[11.5px] leading-snug text-ink-secondary"
        >
          {{ hoveredNodeAttrs.affiliation }}
        </p>

        <div class="mt-1.5 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 text-[11.5px] text-ink-secondary tabular-nums">
          <span v-if="hoveredNodeAttrs.weightToCenter !== undefined">
            合作 <strong class="font-semibold text-ink">{{ hoveredNodeAttrs.weightToCenter }}</strong> 篇
          </span>
          <span>
            连接 <strong class="font-semibold text-ink">{{ hoveredNodeAttrs.degree }}</strong> 人
          </span>
          <span v-if="hoveredNodeAttrs.paperCount !== undefined">
            成果 <strong class="font-semibold text-ink">{{ hoveredNodeAttrs.paperCount }}</strong> 篇
          </span>
        </div>

        <div class="mt-1.5 border-t border-hairline/80 pt-1 text-[10.5px] text-ink-muted">
          单击检视 · 双击展开合作圈
        </div>
      </template>

      <template v-else-if="hoveredEdgeAttrs">
        <div class="text-[12.5px] font-semibold leading-snug text-ink">
          {{ hoveredEdgeAttrs.sourceName }}
          <span class="mx-1 font-normal text-ink-muted">↔</span>
          {{ hoveredEdgeAttrs.targetName }}
        </div>
        <div class="mt-1 flex items-center gap-2 text-[11.5px] text-ink-secondary tabular-nums">
          <span>
            共同合作 <strong class="font-semibold text-brand">{{ hoveredEdgeAttrs.weight }}</strong> 篇
          </span>
          <span
            v-if="hoveredEdgeAttrs.hopIndex !== undefined"
            class="tag tag-brand h-[18px] px-1.5 text-[10.5px]"
          >
            第 {{ hoveredEdgeAttrs.hopIndex + 1 }} 跳
          </span>
        </div>
        <div class="mt-1.5 border-t border-hairline/80 pt-1 text-[10.5px] text-ink-muted">
          单击查看论文证据
        </div>
      </template>
    </div>

    <!-- Custom Overlay Slot -->
    <div
      v-if="$slots.overlay"
      class="pointer-events-none absolute inset-0 z-25"
    >
      <slot name="overlay" />
    </div>

    <!-- WebGL Context Fallback Card -->
    <div
      v-if="webglError"
      class="absolute inset-0 z-30 flex items-center justify-center bg-canvas/94 px-6"
      role="alert"
    >
      <div class="max-w-sm rounded-[var(--radius-md)] border border-hairline bg-surface p-5 text-center shadow-[var(--shadow-float)]">
        <div class="mx-auto flex h-9 w-9 items-center justify-center rounded-full bg-sem-warn-bg text-sem-warn">
          <AlertTriangle class="h-4 w-4" />
        </div>
        <h3 class="mt-2.5 text-[14px] font-semibold text-ink">
          无法启动 WebGL 图谱画布
        </h3>
        <p class="mt-1 text-[12.5px] leading-relaxed text-ink-secondary">
          当前浏览器或显卡环境未开启 WebGL 硬件加速，您仍可通过侧栏列表检视学者与合作统计。
        </p>
        <p
          v-if="graph"
          class="mt-2.5 text-[11.5px] text-ink-muted tabular-nums"
        >
          已加载 {{ graph.order }} 位学者 · {{ graph.size }} 条合作关系
        </p>
      </div>
    </div>

    <!-- Loading / Empty State Backdrop (when no custom overlay replaces empty state) -->
    <div
      v-else-if="loading && (!graph || graph.order === 0)"
      class="absolute inset-0 z-20 flex items-center justify-center bg-canvas/85 px-6 text-center text-[13.5px] text-ink-secondary"
      role="status"
    >
      <span class="inline-flex items-center gap-2 font-medium text-brand">
        <Loader2 class="h-4 w-4 animate-spin" />
        <span>正在构建学者合作网络…</span>
      </span>
    </div>

    <div
      v-else-if="(empty || !graph || graph.order === 0) && !$slots.overlay"
      class="absolute inset-0 z-20 flex items-center justify-center bg-canvas/75 px-6 text-center text-[13.5px] text-ink-secondary"
    >
      {{ emptyText }}
    </div>
  </div>
</template>

<style scoped>
.sigma-editorial-canvas {
  background-color: #f8faf9;
  background-image: radial-gradient(#d7dfdc 1px, transparent 1px);
  background-size: 20px 20px;
}
</style>
