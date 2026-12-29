<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useResizeObserver } from '@vueuse/core'
import { AlertTriangle, Loader2, Minus, Plus, RotateCcw } from '@lucide/vue'
import Sigma from 'sigma'
import { NodeBorderProgram } from '@sigma/node-border'
import type Graph from 'graphology'
import type {
  NodeHoverDrawingFunction,
  NodeLabelDrawingFunction,
  NodeProgramType,
} from 'sigma/rendering'
import type { Settings } from 'sigma/settings'
import type { EdgeDisplayData, NodeDisplayData } from 'sigma/types'
import LoadingBar from '../../../shared/ui/LoadingBar.vue'
import {
  BRIDGE_HIGHLIGHT_COLOR,
  CENTER_NODE_COLOR,
  CROSS_ORG_COLOR,
  SAME_ORG_COLOR,
  formatConciseTeamLabel,
  type BackboneMode,
  type ChordMode,
  type CoauthorEdgeAttrs,
  type CoauthorNodeAttrs,
  type EgoColorMode,
  type LabelDensityMode,
  type TeamColorMode,
} from './graph-core'

export interface EdgeClickPayload {
  sourceId: string
  targetId: string
  sourceName: string
  targetName: string
  weight: number
  hopIndex?: number
  isTeamEdge?: boolean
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
    // Open Continuous Real-Time WebGL Controls across all lenses
    minTeamSize?: number | null
    maxDisplayTeams?: number | null
    minEdgeWeight?: number
    backboneOnly?: boolean
    chordMode?: ChordMode
    colorBy?: TeamColorMode | EgoColorMode | null
    activeCategoryKey?: string | null
    nodeScale?: number
    labelDensityMode?: LabelDensityMode
    highlightBridges?: boolean
    pinnedNodeIds?: string[]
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
    minTeamSize: null,
    maxDisplayTeams: null,
    minEdgeWeight: 1,
    backboneOnly: false,
    chordMode: 'backbone',
    colorBy: null,
    activeCategoryKey: null,
    nodeScale: 1,
    labelDensityMode: 'balanced',
    highlightBridges: false,
    pinnedNodeIds: () => [],
  },
)

const emit = defineEmits<{
  nodeClick: [nodeId: string]
  nodeDblclick: [nodeId: string]
  nodeDoubleClick: [nodeId: string]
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
const interactionRevision = ref(0)

// Plain non-reactive pointer & box dimensions (ZERO synchronous DOM layout reads on mousemove)
let rawPointerX = 0
let rawPointerY = 0
let cachedWrapperWidth = 0
let cachedWrapperHeight = 0
let cachedTooltipWidth = 264
let cachedTooltipHeight = 102

// Coalesce parent sidebar nodeHover emits to at most 1 per animation frame
let pendingNodeHoverEmitFrame: number | null = null
let pendingNodeHoverValue: string | null = null
let lastEmittedNodeHover: string | null = null
let pendingResizeFrame: number | null = null

let sigmaInstance: Sigma<CoauthorNodeAttrs, CoauthorEdgeAttrs> | null = null

// Drag state (prevents false clickNode/clickStage when drag distance > 4px)
let draggedNodeId: string | null = null
let dragStartViewportPos: { x: number; y: number } | null = null
let didDragExceedThreshold = false
let suppressClickUntil = 0

type ActiveFocusKind = 'none' | 'node' | 'edge' | 'hop' | 'community' | 'category'

// Precomputed O(1) lookup sets for WebGL reducers (ZERO graph.neighbors() calls per frame)
const visibleEdgeKeys = new Set<string>()
const visibleNodeIds = new Set<string>()
// Deliberate spotlight sets (selected node / category / community / hop — dims unrelated nodes)
const activeNodeIds = new Set<string>()
const activeEdgeKeys = new Set<string>()
// Additive hover sets (pointer & sidebar hover — NEVER dims background, eliminating full-screen strobe)
const hoverNodeIds = new Set<string>()
const hoverEdgeKeys = new Set<string>()
let hasActiveFocus = false
let activeFocusKind: ActiveFocusKind = 'none'
let focalPrimaryNodeId: string | null = null
let hoverPrimaryNodeId: string | null = null
let clampedNodeScale = 1
let visibleBridgeScholarCount = 0
let visibleTeamCount = 0
let autoDensityScale = 1
let isTeamSuperGraph = false
let lastIndexedVisibleSignature = ''
let lastLabelSignature = ''

const pinnedNodeSet = computed<ReadonlySet<string>>(() => new Set(props.pinnedNodeIds ?? []))

const softenedColorCache = new Map<string, string>()

function softenHexColor(hex: string): string {
  const cached = softenedColorCache.get(hex)
  if (cached) return cached
  const cleaned = hex.replace('#', '')
  if (cleaned.length !== 6) return '#b9c6c1'
  const num = Number.parseInt(cleaned, 16)
  if (!Number.isFinite(num)) return '#b9c6c1'
  const r1 = (num >> 16) & 255
  const g1 = (num >> 8) & 255
  const b1 = num & 255
  // Blend 42% original mineral hue + 58% soft mist slate (#d6dfdc)
  const r = Math.round(r1 * 0.42 + 214 * 0.58)
  const g = Math.round(g1 * 0.42 + 223 * 0.58)
  const b = Math.round(b1 * 0.42 + 220 * 0.58)
  const result = `#${[r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('')}`
  softenedColorCache.set(hex, result)
  return result
}

function clampNodeScaleValue(raw?: number | null): number {
  const val = Number.isFinite(raw) ? (raw ?? 1) : 1
  return Math.min(1.6, Math.max(0.6, val))
}

function resolveNodeBaseColor(data: CoauthorNodeAttrs): string {
  const mode = props.colorBy
  if (data.kind === 'team') {
    const effective =
      !mode || mode === 'auto' || mode === 'community'
        ? (data.defaultColorBy ?? 'org')
        : mode
    if (effective === 'topic') return data.topicColor ?? data.color
    if (effective === 'bridge') return data.bridgeColor ?? data.color
    return data.orgColor ?? data.color
  }

  if (data.role === 'center' || data.role === 'path') {
    return CENTER_NODE_COLOR
  }
  if (mode === 'org') {
    if (data.sameOrg !== undefined) {
      return data.sameOrg ? SAME_ORG_COLOR : CROSS_ORG_COLOR
    }
    return data.orgColor ?? data.color
  }
  if (mode === 'community') {
    return data.communityColor ?? data.color
  }
  return data.color
}

function matchesCategoryKey(data: CoauthorNodeAttrs, key: string): boolean {
  const mode = props.colorBy
  if (data.kind === 'team') {
    const effective =
      !mode || mode === 'auto' || mode === 'community'
        ? (data.defaultColorBy ?? 'org')
        : mode
    if (effective === 'topic') return data.topicKey === key
    if (effective === 'bridge') return data.bridgeKey === key
    return data.orgKey === key
  }

  if (mode === 'org') {
    if (data.orgKey !== undefined) return data.orgKey === key
    if (data.sameOrg !== undefined) {
      return key === (data.sameOrg ? 'same-org' : 'cross-org')
    }
  }
  return (
    data.communityKey === key ||
    String(data.communityId) === key ||
    data.orgKey === key ||
    data.topicKey === key
  )
}

function computeLabelSettings(
  mode: LabelDensityMode,
  order: number,
  superGraph: boolean,
  densityScale: number,
): {
  labelDensity: number
  labelGridCellSize: number
  labelRenderedSizeThreshold: number
} {
  if (superGraph) {
    if (mode === 'sparse') {
      return {
        labelDensity: 0.035,
        labelGridCellSize: 270,
        labelRenderedSizeThreshold: Math.max(2.1, Number((9.0 * densityScale).toFixed(2))),
      }
    }
    if (mode === 'dense') {
      return {
        labelDensity: 0.18,
        labelGridCellSize: 120,
        labelRenderedSizeThreshold: Math.max(1.75, Number((4.2 * densityScale).toFixed(2))),
      }
    }
    return {
      labelDensity: 0.07,
      labelGridCellSize: 195,
      labelRenderedSizeThreshold: Math.max(1.95, Number((6.8 * densityScale).toFixed(2))),
    }
  }

  const tier = order <= 45 ? 'compact' : order <= 180 ? 'medium' : 'macro'

  if (mode === 'sparse') {
    if (tier === 'compact') {
      return { labelDensity: 0.06, labelGridCellSize: 140, labelRenderedSizeThreshold: 7.2 }
    }
    if (tier === 'medium') {
      return { labelDensity: 0.04, labelGridCellSize: 180, labelRenderedSizeThreshold: 8.2 }
    }
    return { labelDensity: 0.025, labelGridCellSize: 220, labelRenderedSizeThreshold: 9.6 }
  }

  if (mode === 'dense') {
    if (tier === 'compact') {
      return { labelDensity: 0.45, labelGridCellSize: 56, labelRenderedSizeThreshold: 2.0 }
    }
    if (tier === 'medium') {
      return { labelDensity: 0.24, labelGridCellSize: 76, labelRenderedSizeThreshold: 3.0 }
    }
    return { labelDensity: 0.16, labelGridCellSize: 96, labelRenderedSizeThreshold: 3.4 }
  }

  // 'balanced' (default)
  if (tier === 'compact') {
    return { labelDensity: 0.14, labelGridCellSize: 84, labelRenderedSizeThreshold: 4.4 }
  }
  if (tier === 'medium') {
    return { labelDensity: 0.09, labelGridCellSize: 118, labelRenderedSizeThreshold: 5.4 }
  }
  return { labelDensity: 0.055, labelGridCellSize: 164, labelRenderedSizeThreshold: 7.2 }
}

function applyLabelDensitySettings(sigma: Sigma<CoauthorNodeAttrs, CoauthorEdgeAttrs>) {
  const order = props.graph?.order ?? 0
  const next = computeLabelSettings(
    props.labelDensityMode ?? 'balanced',
    order,
    isTeamSuperGraph,
    autoDensityScale,
  )
  if (sigma.getSetting('labelDensity') !== next.labelDensity) {
    sigma.setSetting('labelDensity', next.labelDensity)
  }
  if (sigma.getSetting('labelGridCellSize') !== next.labelGridCellSize) {
    sigma.setSetting('labelGridCellSize', next.labelGridCellSize)
  }
  if (sigma.getSetting('labelRenderedSizeThreshold') !== next.labelRenderedSizeThreshold) {
    sigma.setSetting('labelRenderedSizeThreshold', next.labelRenderedSizeThreshold)
  }
}

const LABEL_FONT = 'Inter, -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif'

const drawHaloNodeLabel: NodeLabelDrawingFunction<CoauthorNodeAttrs, CoauthorEdgeAttrs> = (
  ctx,
  data,
  settings,
) => {
  if (!data.label) return
  const size = settings.labelSize
  const font = settings.labelFont
  const weight = settings.labelWeight
  const color = settings.labelColor.attribute
    ? ((data as Record<string, unknown>)[settings.labelColor.attribute] as string | undefined) ||
      settings.labelColor.color ||
      '#111816'
    : settings.labelColor.color || '#111816'

  const x = data.x + data.size + 3
  const y = data.y + size / 3

  ctx.font = `${weight} ${size}px ${font}`
  ctx.save()
  ctx.lineJoin = 'round'
  ctx.miterLimit = 2
  ctx.lineWidth = 3.5
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.94)'
  ctx.strokeText(data.label, x, y)
  ctx.restore()

  ctx.fillStyle = color
  ctx.fillText(data.label, x, y)
}

/**
 * Calm hover renderer: draws a crisp soft halo ring + haloed label instead of
 * Sigma v3's jarring bright white drop-shadow hover rectangle.
 */
const drawSubtleNodeHover: NodeHoverDrawingFunction<CoauthorNodeAttrs, CoauthorEdgeAttrs> = (
  ctx,
  data,
  settings,
) => {
  ctx.save()
  ctx.beginPath()
  ctx.arc(data.x, data.y, data.size + 3.5, 0, Math.PI * 2)
  ctx.strokeStyle = 'rgba(15, 81, 66, 0.24)'
  ctx.lineWidth = 2.5
  ctx.stroke()
  ctx.restore()

  drawHaloNodeLabel(ctx, data, settings)
}

function cancelPendingNodeHoverEmit() {
  if (pendingNodeHoverEmitFrame !== null) {
    cancelAnimationFrame(pendingNodeHoverEmitFrame)
    pendingNodeHoverEmitFrame = null
  }
}

function scheduleNodeHoverEmit(nodeId: string | null) {
  pendingNodeHoverValue = nodeId
  if (pendingNodeHoverEmitFrame !== null) return
  pendingNodeHoverEmitFrame = requestAnimationFrame(() => {
    pendingNodeHoverEmitFrame = null
    if (pendingNodeHoverValue !== lastEmittedNodeHover) {
      lastEmittedNodeHover = pendingNodeHoverValue
      emit('nodeHover', pendingNodeHoverValue)
    }
  })
}

function recomputeHoverSets() {
  hoverNodeIds.clear()
  hoverEdgeKeys.clear()
  hoverPrimaryNodeId = null

  const graph = props.graph
  if (!graph) return

  const hoveredFocalNode = hoveredNodeId.value ?? props.highlightedNodeId ?? null
  if (
    hoveredFocalNode &&
    graph.hasNode(hoveredFocalNode) &&
    visibleNodeIds.has(hoveredFocalNode)
  ) {
    hoverPrimaryNodeId = hoveredFocalNode
    hoverNodeIds.add(hoveredFocalNode)
    graph.forEachEdge(hoveredFocalNode, (edgeKey, _attrs, source, target) => {
      if (visibleEdgeKeys.has(edgeKey)) {
        hoverEdgeKeys.add(edgeKey)
        if (visibleNodeIds.has(source)) hoverNodeIds.add(source)
        if (visibleNodeIds.has(target)) hoverNodeIds.add(target)
      }
    })
  } else if (
    hoveredEdgeKey.value &&
    graph.hasEdge(hoveredEdgeKey.value) &&
    visibleEdgeKeys.has(hoveredEdgeKey.value)
  ) {
    hoverEdgeKeys.add(hoveredEdgeKey.value)
    const [source, target] = graph.extremities(hoveredEdgeKey.value)
    if (visibleNodeIds.has(source)) hoverNodeIds.add(source)
    if (visibleNodeIds.has(target)) hoverNodeIds.add(target)
  }
}

function recomputeInteractionSets() {
  visibleEdgeKeys.clear()
  visibleNodeIds.clear()
  activeNodeIds.clear()
  activeEdgeKeys.clear()
  hoverNodeIds.clear()
  hoverEdgeKeys.clear()
  hasActiveFocus = false
  activeFocusKind = 'none'
  focalPrimaryNodeId = null
  hoverPrimaryNodeId = null
  clampedNodeScale = clampNodeScaleValue(props.nodeScale)
  visibleBridgeScholarCount = 0
  visibleTeamCount = 0
  autoDensityScale = 1
  isTeamSuperGraph = false

  const graph = props.graph
  if (!graph) {
    interactionRevision.value += 1
    return
  }

  const pinned = pinnedNodeSet.value
  const mode: BackboneMode = props.backboneMode ?? 'all'
  const minTeamSize =
    props.minTeamSize !== null &&
    props.minTeamSize !== undefined &&
    Number.isFinite(props.minTeamSize)
      ? props.minTeamSize
      : null
  const maxDisplayTeams =
    props.maxDisplayTeams !== null &&
    props.maxDisplayTeams !== undefined &&
    Number.isFinite(props.maxDisplayTeams)
      ? props.maxDisplayTeams
      : null
  const minEdgeWeight = Math.max(
    1,
    Number.isFinite(props.minEdgeWeight) ? (props.minEdgeWeight ?? 1) : 1,
  )
  const chordMode: ChordMode = props.chordMode ?? 'backbone'
  const requireBackbone = Boolean(props.backboneOnly) || mode === 'core'

  // 1. Precompute visible node & edge sets
  if (mode === 'strict') {
    const strictThreshold = Math.max(2, minEdgeWeight)
    graph.forEachEdge((edgeKey, attrs, source, target) => {
      if (attrs.kind !== 'path') {
        if (attrs.weight < strictThreshold) return
        if (props.backboneOnly && !(attrs.inBackbone ?? attrs.inBackboneCore)) return
        if (attrs.kind === 'chord') {
          if (chordMode === 'hidden') return
          if (chordMode === 'backbone' && !(attrs.inBackbone ?? attrs.inBackboneCore)) return
        }
      }
      visibleEdgeKeys.add(edgeKey)
      visibleNodeIds.add(source)
      visibleNodeIds.add(target)
    })
    for (const pinnedId of pinned) {
      if (graph.hasNode(pinnedId)) visibleNodeIds.add(pinnedId)
    }
    graph.forEachNode((nodeId, attrs) => {
      if (attrs.kind === 'team') {
        isTeamSuperGraph = true
      }
      if (visibleNodeIds.has(nodeId)) {
        if (attrs.isBridgeScholar) {
          visibleBridgeScholarCount += 1
        }
        if (attrs.kind === 'team') {
          visibleTeamCount += 1
        }
      }
    })
  } else {
    graph.forEachNode((nodeId, attrs) => {
      if (attrs.kind === 'team') {
        isTeamSuperGraph = true
        const isProtected =
          pinned.has(nodeId) ||
          props.selectedNodeId === nodeId ||
          props.highlightedNodeId === nodeId
        if (!isProtected) {
          if (minTeamSize !== null && (attrs.memberCount ?? 0) < minTeamSize) {
            return
          }
          if (maxDisplayTeams !== null && (attrs.rankIndex ?? 0) >= maxDisplayTeams) {
            return
          }
        }
        visibleTeamCount += 1
      }
      visibleNodeIds.add(nodeId)
      if (attrs.isBridgeScholar) {
        visibleBridgeScholarCount += 1
      }
    })

    graph.forEachEdge((edgeKey, attrs, source, target) => {
      if (!visibleNodeIds.has(source) || !visibleNodeIds.has(target)) return

      // Path lens shortest-path spine edges remain visible regardless of minEdgeWeight / backboneOnly
      if (attrs.kind === 'path') {
        visibleEdgeKeys.add(edgeKey)
        return
      }

      if (attrs.weight < minEdgeWeight) return

      if (attrs.kind === 'chord') {
        if (chordMode === 'hidden') return
        if (chordMode === 'backbone' && !(attrs.inBackbone ?? attrs.inBackboneCore)) {
          return
        }
      }

      if (requireBackbone) {
        const inBackbone =
          mode === 'core' && !props.backboneOnly
            ? attrs.inBackboneCore
            : (attrs.inBackbone ?? attrs.inBackboneCore)
        if (!inBackbone) return
      }

      visibleEdgeKeys.add(edgeKey)
    })
  }

  autoDensityScale =
    visibleTeamCount > 0
      ? Math.max(0.38, Math.min(0.95, Math.sqrt(145 / Math.max(visibleTeamCount, 1))))
      : 1.0

  // Clear stale hovered IDs if a filter change hid the hovered node or edge
  if (hoveredNodeId.value && !visibleNodeIds.has(hoveredNodeId.value)) {
    hoveredNodeId.value = null
  }
  if (hoveredEdgeKey.value && !visibleEdgeKeys.has(hoveredEdgeKey.value)) {
    hoveredEdgeKey.value = null
  }

  // 2. Additive Hover Overlay (pointer & sidebar hover — NEVER dims background nodes)
  recomputeHoverSets()

  // 3. Deliberate Spotlight Sets (click selection / hop / community / category legend ONLY)
  // Priority 1: focused path hop
  if (props.focusedHopIndex !== null && props.focusedHopIndex !== undefined) {
    graph.forEachEdge((edgeKey, attrs, source, target) => {
      if (attrs.hopIndex === props.focusedHopIndex && visibleEdgeKeys.has(edgeKey)) {
        activeEdgeKeys.add(edgeKey)
        if (visibleNodeIds.has(source)) activeNodeIds.add(source)
        if (visibleNodeIds.has(target)) activeNodeIds.add(target)
      }
    })
    hasActiveFocus = activeNodeIds.size > 0 || activeEdgeKeys.size > 0
    if (hasActiveFocus) {
      activeFocusKind = 'hop'
      interactionRevision.value += 1
      return
    }
  }

  // Priority 2: selected node (deliberate click)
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
    if (hasActiveFocus) {
      activeFocusKind = 'node'
      interactionRevision.value += 1
      return
    }
  }

  // Priority 3: focused community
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
    if (hasActiveFocus) {
      activeFocusKind = 'community'
      interactionRevision.value += 1
      return
    }
  }

  // Priority 4: active category legend filter (topic / org / bridge / sub-community)
  if (props.activeCategoryKey) {
    const targetKey = props.activeCategoryKey
    graph.forEachNode((nodeId, attrs) => {
      if (!visibleNodeIds.has(nodeId)) return
      if (matchesCategoryKey(attrs, targetKey) || pinned.has(nodeId)) {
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
    hasActiveFocus = true
    activeFocusKind = 'category'
  }

  interactionRevision.value += 1
}

function reduceNode(
  node: string,
  data: CoauthorNodeAttrs,
): Partial<NodeDisplayData> & { borderColor?: string; borderSize?: number } {
  if (!visibleNodeIds.has(node)) {
    return {
      x: data.x,
      y: data.y,
      size: 0,
      label: null,
      color: data.color,
      hidden: true,
      forceLabel: false,
      highlighted: false,
    }
  }

  const isTeam = data.kind === 'team'
  const baseColor = resolveNodeBaseColor(data)
  const rawBaseSize = data.baseSize ?? data.size
  const scaledSize = isTeam
    ? Math.max(1.9, rawBaseSize * autoDensityScale * clampedNodeScale)
    : rawBaseSize * clampedNodeScale
  const focalProminentSize = isTeam
    ? Math.max(scaledSize * 1.16, 5.2)
    : scaledSize * 1.14
  const conciseLabel = isTeam
    ? (data.shortLabel ?? formatConciseTeamLabel(data.label))
    : data.label
  const fullLabel = isTeam ? (data.fullTitle ?? data.label) : data.label

  const pinned = pinnedNodeSet.value
  const isPinned = pinned.has(node)
  const isSelected = props.selectedNodeId === node
  const isPointerOrSidebarFocal =
    hoverPrimaryNodeId === node || hoveredNodeId.value === node || props.highlightedNodeId === node
  const isHoverNeighbor = !isPointerOrSidebarFocal && hoverNodeIds.has(node)
  const bridgeEmphasis = Boolean(props.highlightBridges) && !isTeam

  let displayColor = baseColor
  let displayBorderColor = data.borderColor
  let displayBorderSize = data.borderSize
  let displaySize = scaledSize
  let displayForceLabel = isTeam ? false : data.forceLabel
  let displayZIndex = data.zIndex ?? 4

  if (bridgeEmphasis) {
    if (data.isBridgeScholar) {
      displayBorderColor = BRIDGE_HIGHLIGHT_COLOR
      displayBorderSize = Math.max(displayBorderSize ?? 0.14, 0.24)
      displaySize = scaledSize * 1.14
      displayZIndex = Math.max(displayZIndex, 14)
      if (visibleBridgeScholarCount <= 18) {
        displayForceLabel = true
      }
    } else if (data.role !== 'center' && data.role !== 'path') {
      displayColor = softenHexColor(baseColor)
      displaySize = scaledSize * 0.92
      displayZIndex = Math.min(displayZIndex, 2)
    }
  }

  if (isPinned) {
    displayBorderColor = '#0b3f33'
    displayBorderSize = Math.max(displayBorderSize ?? 0.14, 0.24)
    displaySize = Math.max(
      displaySize,
      isTeam ? Math.max(scaledSize * 1.12, 5.2) : scaledSize * 1.12,
    )
    displayZIndex = Math.max(displayZIndex, 24)
    if (pinned.size <= 16) {
      displayForceLabel = true
    }
  }

  if (!hasActiveFocus) {
    if (isSelected || isPointerOrSidebarFocal) {
      return {
        ...data,
        label: fullLabel,
        color: baseColor,
        size: focalProminentSize,
        borderColor: '#0b3f33',
        borderSize: Math.max(displayBorderSize ?? 0.16, 0.22),
        highlighted: true,
        forceLabel: true,
        zIndex: 32,
      }
    }
    if (isHoverNeighbor) {
      return {
        ...data,
        label: conciseLabel,
        color: baseColor,
        size: isTeam ? Math.max(displaySize, 2.8) : displaySize,
        borderColor: '#1d5e4e',
        borderSize: Math.max(displayBorderSize ?? 0.12, 0.18),
        highlighted: false,
        forceLabel: hoverNodeIds.size <= 8 ? true : displayForceLabel,
        zIndex: 22,
      }
    }
    if (
      displayLabelChanged(data, conciseLabel) ||
      displayColor !== data.color ||
      displaySize !== data.size ||
      displayBorderColor !== data.borderColor ||
      displayBorderSize !== data.borderSize ||
      displayForceLabel !== data.forceLabel ||
      displayZIndex !== (data.zIndex ?? 4)
    ) {
      return {
        ...data,
        label: conciseLabel,
        color: displayColor,
        size: displaySize,
        borderColor: displayBorderColor,
        borderSize: displayBorderSize,
        forceLabel: displayForceLabel,
        zIndex: displayZIndex,
      }
    }
    return data
  }

  if (isPointerOrSidebarFocal) {
    return {
      ...data,
      label: fullLabel,
      color: baseColor,
      size: focalProminentSize,
      borderColor: '#0b3f33',
      borderSize: Math.max(displayBorderSize ?? 0.16, 0.22),
      highlighted: true,
      forceLabel: true,
      zIndex: 32,
    }
  }

  if (activeNodeIds.has(node)) {
    const isPrimary = isSelected || focalPrimaryNodeId === node
    if (activeFocusKind === 'category' || activeFocusKind === 'community') {
      return {
        ...data,
        label: isPrimary ? fullLabel : conciseLabel,
        color: isPrimary ? baseColor : displayColor,
        size: isPrimary ? focalProminentSize : displaySize,
        borderColor: isPrimary ? '#0b3f33' : displayBorderColor,
        borderSize: isPrimary ? Math.max(displayBorderSize ?? 0.16, 0.22) : displayBorderSize,
        highlighted: isPrimary,
        forceLabel: isPrimary || activeNodeIds.size <= 10 ? true : displayForceLabel,
        zIndex: isPrimary ? 30 : Math.max(displayZIndex, 18),
      }
    }

    const neighborSize = isTeam ? Math.max(displaySize, 2.8) : displaySize
    return {
      ...data,
      label: isPrimary ? fullLabel : conciseLabel,
      color: baseColor,
      size: isPrimary ? focalProminentSize : neighborSize,
      borderColor: isPrimary
        ? '#0b3f33'
        : bridgeEmphasis && data.isBridgeScholar
          ? BRIDGE_HIGHLIGHT_COLOR
          : isPinned
            ? '#0b3f33'
            : '#ffffff',
      borderSize: isPrimary ? Math.max(displayBorderSize ?? 0.16, 0.22) : displayBorderSize,
      highlighted: isPrimary,
      forceLabel: isPrimary || activeNodeIds.size <= 10 ? true : displayForceLabel,
      zIndex: isPrimary ? 30 : 20,
    }
  }

  return {
    ...data,
    size: isTeam ? Math.max(1.75, scaledSize * 0.92) : scaledSize * 0.94,
    color: '#dce3e0',
    borderColor: '#eef2f0',
    label: null,
    forceLabel: false,
    highlighted: false,
    zIndex: 0,
  }
}

function displayLabelChanged(data: CoauthorNodeAttrs, nextLabel: string): boolean {
  return data.label !== nextLabel
}

function reduceEdge(
  edge: string,
  data: CoauthorEdgeAttrs,
): Partial<EdgeDisplayData> {
  if (!visibleEdgeKeys.has(edge)) {
    return {
      size: 0,
      color: data.color,
      hidden: true,
      forceLabel: false,
    }
  }

  const isHoveredEdge = hoverEdgeKeys.has(edge)
  const isDirectHover = hoveredEdgeKey.value === edge

  if (isHoveredEdge) {
    if (data.isTeamEdge) {
      const teamNorm = Math.min(1, Math.max(0, (data.size - 0.35) / 1.5))
      const baseSpotlightWidth = 1.6 + teamNorm * (2.6 - 1.6)
      return {
        ...data,
        color: '#0f5142',
        size: Number(
          (isDirectHover
            ? Math.min(3.0, baseSpotlightWidth * 1.12)
            : baseSpotlightWidth
          ).toFixed(2),
        ),
        forceLabel: Boolean(data.label),
        zIndex: 28,
      }
    }
    return {
      ...data,
      color: isDirectHover || data.kind === 'path' ? '#0f5142' : '#1f6a57',
      size: Math.max(1.65, data.size * (isDirectHover ? 1.38 : 1.2)),
      forceLabel: Boolean(data.label),
      zIndex: 28,
    }
  }

  if (!hasActiveFocus) {
    return data
  }

  if (activeEdgeKeys.has(edge)) {
    if (activeFocusKind === 'category' || activeFocusKind === 'community') {
      if (data.isTeamEdge) {
        return {
          ...data,
          color: (data.inBackbone ?? data.inBackboneCore)
            ? 'rgba(38, 107, 89, 0.5)'
            : 'rgba(74, 108, 99, 0.26)',
          size: Math.min(1.9, Math.max(0.7, data.size * 1.22)),
          forceLabel: Boolean(data.label),
          zIndex: 16,
        }
      }
      return {
        ...data,
        color: (data.inBackbone ?? data.inBackboneCore) ? '#6f8b81' : '#9bb0a8',
        size: Math.max(0.85, data.size * 1.06),
        forceLabel: Boolean(data.label),
        zIndex: 16,
      }
    }
    if (data.isTeamEdge) {
      const teamNorm = Math.min(1, Math.max(0, (data.size - 0.35) / 1.5))
      const baseSpotlightWidth = 1.6 + teamNorm * (2.8 - 1.6)
      return {
        ...data,
        color: '#0f5142',
        size: Number(baseSpotlightWidth.toFixed(2)),
        forceLabel: Boolean(data.label),
        zIndex: 25,
      }
    }
    return {
      ...data,
      color: data.kind === 'path' ? '#0f5142' : '#266b59',
      size: Math.max(1.75, data.size * 1.22),
      forceLabel: Boolean(data.label),
      zIndex: 25,
    }
  }

  if (data.isTeamEdge) {
    return {
      ...data,
      color: 'rgba(160, 174, 169, 0.05)',
      size: Math.min(data.size, 0.45),
      label: '',
      forceLabel: false,
      zIndex: 0,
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

function refreshHoverFast() {
  const dirtyNodesSet = new Set<string>(hoverNodeIds)
  const dirtyEdgesSet = new Set<string>(hoverEdgeKeys)
  recomputeHoverSets()
  for (const id of hoverNodeIds) dirtyNodesSet.add(id)
  for (const key of hoverEdgeKeys) dirtyEdgesSet.add(key)

  if (!sigmaInstance) return
  const dirtyNodes: string[] = []
  for (const id of dirtyNodesSet) {
    if (visibleNodeIds.has(id)) dirtyNodes.push(id)
  }
  const dirtyEdges: string[] = []
  for (const key of dirtyEdgesSet) {
    if (visibleEdgeKeys.has(key)) dirtyEdges.push(key)
  }
  if (dirtyNodes.length === 0 && dirtyEdges.length === 0) return

  try {
    sigmaInstance.refresh({
      partialGraph: {
        nodes: dirtyNodes,
        edges: dirtyEdges,
      },
      skipIndexation: true,
      schedule: true,
    })
  } catch {
    sigmaInstance.refresh({ skipIndexation: false, schedule: true })
  }
}

function refreshReducers() {
  recomputeInteractionSets()
  if (!sigmaInstance) return
  const nextVisibleSignature = `${visibleNodeIds.size}:${visibleTeamCount}:${clampedNodeScale}`
  const nextLabelSignature = `${props.labelDensityMode ?? 'balanced'}:${nextVisibleSignature}`
  if (nextLabelSignature !== lastLabelSignature) {
    lastLabelSignature = nextLabelSignature
    applyLabelDensitySettings(sigmaInstance)
  }
  const skipIndexation = nextVisibleSignature === lastIndexedVisibleSignature
  lastIndexedVisibleSignature = nextVisibleSignature
  sigmaInstance.refresh({ skipIndexation, schedule: true })
}

function updateTooltipPosition(x: number, y: number) {
  rawPointerX = x
  rawPointerY = y
  if (!showTooltip.value) return
  pointerX.value = x
  pointerY.value = y
  clampTooltipIntoBounds()
}

function clampTooltipIntoBounds(measureTooltip = false) {
  const container = wrapperEl.value
  if (!container) return
  if (!cachedWrapperWidth || !cachedWrapperHeight) {
    cachedWrapperWidth = container.clientWidth
    cachedWrapperHeight = container.clientHeight
  }
  if (measureTooltip && tooltipEl.value) {
    cachedTooltipWidth = tooltipEl.value.offsetWidth || 264
    cachedTooltipHeight = tooltipEl.value.offsetHeight || 102
  }
  const cw = cachedWrapperWidth
  const ch = cachedWrapperHeight
  const tw = cachedTooltipWidth
  const th = cachedTooltipHeight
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
  void interactionRevision.value
  const id = hoveredNodeId.value
  if (!id || !props.graph || !props.graph.hasNode(id) || !visibleNodeIds.has(id)) {
    return null
  }
  return props.graph.getNodeAttributes(id)
})

const hoveredNodeDisplayColor = computed<string>(() => {
  void interactionRevision.value
  const attrs = hoveredNodeAttrs.value
  if (!attrs) return CENTER_NODE_COLOR
  return resolveNodeBaseColor(attrs)
})

const hoveredTeamSubtitle = computed<string>(() => {
  const attrs = hoveredNodeAttrs.value
  if (!attrs || attrs.kind !== 'team') return ''
  const parts: string[] = []
  if (attrs.topicLabel && attrs.topicLabel !== '未分类学科') {
    parts.push(attrs.topicLabel)
  }
  if (attrs.orgLabel && attrs.orgLabel !== '未署名机构') {
    parts.push(attrs.orgLabel)
  }
  return parts.join(' · ') || attrs.topicLabel || attrs.orgLabel || ''
})

const hoveredBridgeSummary = computed<string>(() => {
  const attrs = hoveredNodeAttrs.value
  if (!attrs || attrs.kind === 'team' || !attrs.isBridgeScholar) return ''
  const count = attrs.bridgeTeamCount ?? attrs.bridgeTeamTitles?.length ?? 0
  const titles = (attrs.bridgeTeamTitles ?? []).filter(Boolean)
  if (!titles.length) {
    return `对接 ${count} 个外部研究团队`
  }
  const preview = titles.slice(0, 3).join('、')
  return titles.length > 3
    ? `对接外部团队 ${count} 个：${preview} 等`
    : `对接外部团队 ${count} 个：${preview}`
})

const hoveredEdgeAttrs = computed<CoauthorEdgeAttrs | null>(() => {
  void interactionRevision.value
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
    clampTooltipIntoBounds(true)
  })
})

function killSigma() {
  cancelPendingNodeHoverEmit()
  if (hoveredNodeId.value !== null || lastEmittedNodeHover !== null) {
    hoveredNodeId.value = null
    lastEmittedNodeHover = null
    pendingNodeHoverValue = null
    emit('nodeHover', null)
  }
  hoveredEdgeKey.value = null
  draggedNodeId = null
  dragStartViewportPos = null
  didDragExceedThreshold = false
  isDraggingNode.value = false
  lastLabelSignature = ''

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

  const labelSettings = computeLabelSettings(
    props.labelDensityMode ?? 'balanced',
    props.graph.order,
    isTeamSuperGraph,
    autoDensityScale,
  )
  lastIndexedVisibleSignature = `${visibleNodeIds.size}:${visibleTeamCount}:${clampedNodeScale}`
  lastLabelSignature = `${props.labelDensityMode ?? 'balanced'}:${lastIndexedVisibleSignature}`

  const settings: Partial<Settings<CoauthorNodeAttrs, CoauthorEdgeAttrs>> = {
    defaultNodeType: 'border',
    nodeProgramClasses: {
      border: borderProgram,
    },
    defaultNodeColor: '#0f5142',
    defaultEdgeColor: '#c8d3cf',
    minEdgeThickness: 0.35,
    enableEdgeEvents: true,
    renderLabels: true,
    renderEdgeLabels: props.renderEdgeLabels,
    defaultDrawNodeLabel: drawHaloNodeLabel,
    defaultDrawNodeHover: drawSubtleNodeHover,
    labelFont: LABEL_FONT,
    labelSize: 12,
    labelWeight: '500',
    labelColor: { color: '#111816' },
    labelDensity: labelSettings.labelDensity,
    labelGridCellSize: labelSettings.labelGridCellSize,
    labelRenderedSizeThreshold: labelSettings.labelRenderedSizeThreshold,
    edgeLabelFont: LABEL_FONT,
    edgeLabelSize: 11,
    edgeLabelWeight: '600',
    edgeLabelColor: { color: '#0f5142' },
    stagePadding: 44,
    minCameraRatio: 0.04,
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

    const clearPointerHover = () => {
      if (hoveredNodeId.value === null && hoveredEdgeKey.value === null) return
      if (hoveredNodeId.value !== null) {
        hoveredNodeId.value = null
        scheduleNodeHoverEmit(null)
      }
      hoveredEdgeKey.value = null
      refreshHoverFast()
    }

    // Immediate O(deg) additive hover via Sigma partialGraph refresh (< 0.1 ms, zero stuck state)
    sigma.on('enterNode', ({ node, event }) => {
      if (!visibleNodeIds.has(node) || isDraggingNode.value) return
      rawPointerX = event.x
      rawPointerY = event.y
      if (hoveredNodeId.value === node) {
        updateTooltipPosition(event.x, event.y)
        return
      }
      hoveredEdgeKey.value = null
      hoveredNodeId.value = node
      pointerX.value = rawPointerX
      pointerY.value = rawPointerY
      clampTooltipIntoBounds()
      scheduleNodeHoverEmit(node)
      refreshHoverFast()
    })

    sigma.on('leaveNode', ({ node }) => {
      if (hoveredNodeId.value !== node) return
      hoveredNodeId.value = null
      scheduleNodeHoverEmit(null)
      refreshHoverFast()
    })

    sigma.on('enterEdge', ({ edge, event }) => {
      if (!visibleEdgeKeys.has(edge) || isDraggingNode.value || hoveredNodeId.value !== null) return
      rawPointerX = event.x
      rawPointerY = event.y
      if (hoveredEdgeKey.value === edge) {
        updateTooltipPosition(event.x, event.y)
        return
      }
      hoveredEdgeKey.value = edge
      pointerX.value = rawPointerX
      pointerY.value = rawPointerY
      clampTooltipIntoBounds()
      refreshHoverFast()
    })

    sigma.on('leaveEdge', ({ edge }) => {
      if (hoveredEdgeKey.value !== edge) return
      hoveredEdgeKey.value = null
      refreshHoverFast()
    })

    sigma.on('downStage', () => {
      clearPointerHover()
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
        clearPointerHover()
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
      clearPointerHover()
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
      emit('nodeDoubleClick', node)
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
        isTeamEdge: attrs.isTeamEdge,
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

function getFramedNodeCoords(nodeId: string): { x: number; y: number } | null {
  if (!sigmaInstance || !props.graph || !props.graph.hasNode(nodeId)) return null
  const display = sigmaInstance.getNodeDisplayData(nodeId)
  if (display && Number.isFinite(display.x) && Number.isFinite(display.y)) {
    return { x: display.x, y: display.y }
  }
  const attrs = props.graph.getNodeAttributes(nodeId)
  const vp = sigmaInstance.graphToViewport({ x: attrs.x, y: attrs.y })
  const framed = sigmaInstance.viewportToFramedGraph(vp)
  if (Number.isFinite(framed.x) && Number.isFinite(framed.y)) {
    return framed
  }
  return null
}

function focusNodes(nodeIds: string[]) {
  if (!sigmaInstance || !props.graph || nodeIds.length === 0) return
  const graph = props.graph

  // Ensure visibility sets reflect any synchronous prop updates (e.g. pinnedNodeIds)
  if (nodeIds.some((id) => graph.hasNode(id) && !visibleNodeIds.has(id))) {
    refreshReducers()
  }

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
    const pos = getFramedNodeCoords(id)
    if (!pos) continue
    if (pos.x < minX) minX = pos.x
    if (pos.x > maxX) maxX = pos.x
    if (pos.y < minY) minY = pos.y
    if (pos.y > maxY) maxY = pos.y
    count += 1
  }

  if (count === 0) return

  const cx = (minX + maxX) / 2
  const cy = (minY + maxY) / 2

  if (count === 1) {
    const targetId = targetIds[0]!
    const isTeamTarget = graph.getNodeAttribute(targetId, 'kind') === 'team'
    if (isTeamTarget) {
      const currentRatio = sigmaInstance.getCamera().getState().ratio
      const teamRatio = Number.isFinite(currentRatio)
        ? Math.max(0.22, Math.min(currentRatio, 0.36))
        : 0.36
      void sigmaInstance.getCamera().animate({ x: cx, y: cy, ratio: teamRatio }, { duration: 360 })
      return
    }
    const singleRatio =
      graph.order > 120
        ? Math.max(0.1, Math.min(0.24, 3.2 / Math.sqrt(graph.order)))
        : 0.26
    void sigmaInstance.getCamera().animate({ x: cx, y: cy, ratio: singleRatio }, { duration: 360 })
    return
  }

  const dims = sigmaInstance.getDimensions()
  const aspect = dims.width > 0 && dims.height > 0 ? dims.width / dims.height : 1
  const spanX = (maxX - minX) / Math.max(1, Math.min(1.6, aspect))
  const spanY = maxY - minY
  const paddedSpan = Math.max(spanX, spanY) * 1.48 + 0.08
  const ratio = Math.min(1.12, Math.max(0.1, paddedSpan))

  void sigmaInstance.getCamera().animate({ x: cx, y: cy, ratio }, { duration: 360 })
}

function focusNode(id: string) {
  if (!id) return
  focusNodes([id])
}

function fitVisible() {
  if (!sigmaInstance || !props.graph) return
  recomputeInteractionSets()
  if (visibleNodeIds.size === 0 || visibleNodeIds.size >= props.graph.order) {
    resetView()
    return
  }
  focusNodes(Array.from(visibleNodeIds))
}

defineExpose({
  zoomIn,
  zoomOut,
  resetView,
  focusNode,
  focusNodes,
  fitVisible,
})

function cancelPendingResize() {
  if (pendingResizeFrame !== null) {
    cancelAnimationFrame(pendingResizeFrame)
    pendingResizeFrame = null
  }
}

useResizeObserver(stageEl, (entries) => {
  const rect = entries[0]?.contentRect
  if (rect) {
    cachedWrapperWidth = rect.width
    cachedWrapperHeight = rect.height
  }
  if (pendingResizeFrame !== null) return
  pendingResizeFrame = requestAnimationFrame(() => {
    pendingResizeFrame = null
    sigmaInstance?.resize()
  })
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
  () => props.labelDensityMode,
  () => {
    lastLabelSignature = ''
    if (sigmaInstance) {
      applyLabelDensitySettings(sigmaInstance)
    }
  },
)

watch(
  () => props.highlightedNodeId,
  (nextId, prevId) => {
    const graph = props.graph
    if (!graph) return
    const isTeamFilteredOut = (id: string | null | undefined): boolean => {
      if (!id || !graph.hasNode(id)) return false
      const attrs = graph.getNodeAttributes(id)
      if (attrs.kind !== 'team') return false
      if (pinnedNodeSet.value.has(id) || props.selectedNodeId === id) return false
      const minSize =
        props.minTeamSize !== null &&
        props.minTeamSize !== undefined &&
        Number.isFinite(props.minTeamSize)
          ? props.minTeamSize
          : null
      const maxTeams =
        props.maxDisplayTeams !== null &&
        props.maxDisplayTeams !== undefined &&
        Number.isFinite(props.maxDisplayTeams)
          ? props.maxDisplayTeams
          : null
      return (
        (minSize !== null && (attrs.memberCount ?? 0) < minSize) ||
        (maxTeams !== null && (attrs.rankIndex ?? 0) >= maxTeams)
      )
    }
    if (
      (Boolean(nextId) && graph.hasNode(nextId!) && !visibleNodeIds.has(nextId!)) ||
      isTeamFilteredOut(prevId)
    ) {
      refreshReducers()
      return
    }
    refreshHoverFast()
  },
)

watch(
  () =>
    [
      props.selectedNodeId,
      props.focusedCommunityId,
      props.backboneMode,
      props.focusedHopIndex,
      props.minTeamSize,
      props.maxDisplayTeams,
      props.minEdgeWeight,
      props.backboneOnly,
      props.chordMode,
      props.colorBy,
      props.activeCategoryKey,
      props.nodeScale,
      props.highlightBridges,
      props.pinnedNodeIds,
    ] as const,
  () => {
    refreshReducers()
  },
)

onBeforeUnmount(() => {
  cancelPendingResize()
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

    <!-- Crisp Clamped HTML Tooltip (GPU-composited translate3d for 120 FPS tracking) -->
    <div
      v-if="showTooltip"
      ref="tooltipEl"
      class="pointer-events-none absolute top-0 left-0 z-30 max-w-[292px] rounded-[var(--radius-md)] border border-hairline bg-surface/96 px-3 py-2.5 text-left shadow-[var(--shadow-float)] backdrop-blur-sm will-change-transform"
      :style="{
        transform: `translate3d(${clampedLeft}px, ${clampedTop}px, 0)`,
      }"
      role="tooltip"
    >
      <!-- Level 0: Team Bubble Tooltip -->
      <template v-if="hoveredNodeAttrs && hoveredNodeAttrs.kind === 'team'">
        <div class="flex items-center gap-2">
          <span
            class="h-2.5 w-2.5 shrink-0 rounded-full ring-2 ring-surface"
            :style="{ backgroundColor: hoveredNodeDisplayColor }"
          />
          <span class="truncate text-[13px] font-semibold text-ink">
            {{ hoveredNodeAttrs.fullTitle ?? hoveredNodeAttrs.label }}
          </span>
          <span class="tag tag-brand ml-auto h-[18px] shrink-0 px-1.5 text-[10.5px]">
            团队
          </span>
        </div>

        <p
          v-if="hoveredTeamSubtitle"
          class="mt-1 mb-0 line-clamp-2 text-[11.5px] leading-snug text-ink-secondary"
        >
          {{ hoveredTeamSubtitle }}
        </p>

        <div class="mt-1.5 text-[11.5px] text-ink-secondary tabular-nums">
          <strong class="font-semibold text-ink">{{ hoveredNodeAttrs.memberCount ?? 0 }}</strong> 位学者
          <span class="mx-1 text-ink-muted">·</span>
          <strong class="font-semibold text-ink">{{ hoveredNodeAttrs.paperCount ?? 0 }}</strong> 篇合著
          <span class="mx-1 text-ink-muted">·</span>
          <strong class="font-semibold text-ink">{{ hoveredNodeAttrs.bridgeDegree ?? 0 }}</strong> 个跨团连接
        </div>

        <div class="mt-1.5 border-t border-hairline/80 pt-1 text-[10.5px] text-ink-muted">
          单击查看详情 · 双击展开内部网络
        </div>
      </template>

      <!-- Level 1 / Ego / Path: Scholar Node Tooltip -->
      <template v-else-if="hoveredNodeAttrs">
        <div class="flex items-center gap-2">
          <span
            class="h-2.5 w-2.5 shrink-0 rounded-full ring-2 ring-surface"
            :style="{ backgroundColor: hoveredNodeDisplayColor }"
          />
          <span class="truncate text-[13px] font-semibold text-ink">
            {{ hoveredNodeAttrs.fullTitle ?? hoveredNodeAttrs.label }}
          </span>
          <span
            v-if="hoveredNodeAttrs.role === 'center'"
            class="tag tag-brand ml-auto h-[18px] shrink-0 px-1.5 text-[10.5px]"
          >
            核心
          </span>
          <span
            v-else-if="hoveredNodeAttrs.role === 'path'"
            class="tag tag-brand ml-auto h-[18px] shrink-0 px-1.5 text-[10.5px]"
          >
            路径
          </span>
          <span
            v-else-if="hoveredNodeAttrs.isLeader"
            class="tag tag-brand ml-auto h-[18px] shrink-0 px-1.5 text-[10.5px]"
          >
            带头人
          </span>
          <span
            v-else-if="hoveredNodeAttrs.isBridgeScholar"
            class="ml-auto inline-flex h-[18px] shrink-0 items-center rounded-[var(--radius-xs)] border border-amber-700/25 bg-amber-50 px-1.5 text-[10.5px] font-medium text-amber-800"
          >
            跨团桥梁
          </span>
        </div>

        <p
          v-if="hoveredNodeAttrs.affiliation"
          class="mt-1 mb-0 line-clamp-2 text-[11.5px] leading-snug text-ink-secondary"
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

        <p
          v-if="hoveredBridgeSummary"
          class="mt-1.5 mb-0 line-clamp-2 rounded-[var(--radius-xs)] bg-amber-50/80 px-2 py-1 text-[11px] leading-snug text-amber-900"
        >
          {{ hoveredBridgeSummary }}
        </p>

        <div class="mt-1.5 border-t border-hairline/80 pt-1 text-[10.5px] text-ink-muted">
          单击检视 · 双击展开合作圈
        </div>
      </template>

      <!-- Edge Tooltip (Cross-Team vs Individual Scholar Coauthorship) -->
      <template v-else-if="hoveredEdgeAttrs">
        <div class="text-[12.5px] font-semibold leading-snug text-ink">
          {{ hoveredEdgeAttrs.sourceName }}
          <span class="mx-1 font-normal text-ink-muted">↔</span>
          {{ hoveredEdgeAttrs.targetName }}
        </div>
        <template v-if="hoveredEdgeAttrs.isTeamEdge">
          <div class="mt-1 text-[11.5px] text-ink-secondary tabular-nums">
            跨团队合著 <strong class="font-semibold text-brand">{{ hoveredEdgeAttrs.weight }}</strong> 篇（单击查看论文证据）
          </div>
        </template>
        <template v-else>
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
          已加载 {{ graph.order }} 个节点 · {{ graph.size }} 条合作关系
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
        <span>正在构建合作网络图谱…</span>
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
