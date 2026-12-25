<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { onClickOutside } from '@vueuse/core'
import { RotateCcw, SlidersHorizontal, X } from '@lucide/vue'
import type {
  ChordMode,
  EgoColorMode,
  EgoLayoutMode,
  LabelDensityMode,
  TeamColorMode,
} from './graph-pipeline'
import type { CollaborationTeamGranularity } from '../public-types'

export type TuningPanelMode = 'supergraph' | 'team-detail' | 'ego' | 'path'

const props = defineProps<{
  open: boolean
  mode: TuningPanelMode
  isCustomized: boolean

  // Level 0 (Team Super-Graph)
  granularity: CollaborationTeamGranularity
  minTeamSize: number
  maxDisplayTeams: number
  maxDisplayTeamsUpper: number
  teamMinEdgeWeight: number
  teamBackboneOnly: boolean
  teamColorMode: TeamColorMode
  defaultTeamColorBy: 'topic' | 'org'

  // Level 1 (Team Detail)
  teamDetailLimit: number
  detailMinEdgeWeight: number
  detailBackboneOnly: boolean
  highlightBridges: boolean
  detailColorMode: 'community' | 'org'

  // Ego Lens
  egoLimit: number
  egoMinEdgeWeight: number
  egoChordMode: ChordMode
  egoLayoutMode: EgoLayoutMode
  egoColorMode: EgoColorMode

  // Path Lens
  pathMaxHops: number
  showPathContext: boolean
  pathContextLimit: number

  // Shared Visual Appearance (persisted in localStorage)
  nodeScale: number
  labelDensityMode: LabelDensityMode
}>()

const emit = defineEmits<{
  'update:open': [open: boolean]
  resetDefaults: []

  'update:granularity': [value: CollaborationTeamGranularity]
  'update:minTeamSize': [value: number]
  'update:maxDisplayTeams': [value: number]
  'update:teamMinEdgeWeight': [value: number]
  'update:teamBackboneOnly': [value: boolean]
  'update:teamColorMode': [value: TeamColorMode]

  'update:teamDetailLimit': [value: number]
  'update:detailMinEdgeWeight': [value: number]
  'update:detailBackboneOnly': [value: boolean]
  'update:highlightBridges': [value: boolean]
  'update:detailColorMode': [value: 'community' | 'org']

  'update:egoLimit': [value: number]
  'update:egoMinEdgeWeight': [value: number]
  'update:egoChordMode': [value: ChordMode]
  'update:egoLayoutMode': [value: EgoLayoutMode]
  'update:egoColorMode': [value: EgoColorMode]

  'update:pathMaxHops': [value: number]
  'update:showPathContext': [value: boolean]
  'update:pathContextLimit': [value: number]

  'update:nodeScale': [value: number]
  'update:labelDensityMode': [value: LabelDensityMode]
}>()

const containerRef = ref<HTMLElement | null>(null)

const GRANULARITY_OPTIONS: ReadonlyArray<{
  key: CollaborationTeamGranularity
  label: string
}> = [
  { key: 'coarse', label: '学院级大团' },
  { key: 'standard', label: '标准课题组' },
  { key: 'fine', label: '精细小组' },
]

const TEAM_SIZE_TICKS = [2, 5, 10, 20] as const
const EGO_LIMIT_TICKS = [15, 30, 60, 100] as const
const DETAIL_LIMIT_TICKS = [40, 80, 120, 200] as const
const PATH_HOPS = [1, 2, 3, 4, 5, 6] as const

const CHORD_MODE_OPTIONS: ReadonlyArray<{ key: ChordMode; label: string }> = [
  { key: 'backbone', label: '仅骨干弦边' },
  { key: 'all', label: '全部弦边' },
  { key: 'hidden', label: '隐藏弦边' },
]

const LABEL_DENSITY_OPTIONS: ReadonlyArray<{ key: LabelDensityMode; label: string }> = [
  { key: 'sparse', label: '稀疏' },
  { key: 'balanced', label: '适中' },
  { key: 'dense', label: '详细' },
]

onClickOutside(containerRef, () => {
  if (props.open) emit('update:open', false)
})

function onWindowKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && props.open) {
    event.stopPropagation()
    emit('update:open', false)
  }
}

onMounted(() => {
  window.addEventListener('keydown', onWindowKeydown, true)
})

onUnmounted(() => {
  window.removeEventListener('keydown', onWindowKeydown, true)
})

function parseRange(event: Event): number {
  return Number((event.target as HTMLInputElement).value)
}
</script>

<template>
  <div ref="containerRef" class="relative inline-flex flex-col items-end">
    <!-- Compact Trigger Button -->
    <button
      type="button"
      :aria-expanded="open"
      aria-haspopup="dialog"
      :class="[
        'inline-flex h-[32px] cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border px-2.5 text-[12px] font-medium shadow-xs backdrop-blur transition-colors',
        open || isCustomized
          ? 'border-brand/45 bg-surface/96 text-brand-ink'
          : 'border-hairline bg-surface/94 text-ink-secondary hover:border-border-strong hover:text-ink',
      ]"
      @click="emit('update:open', !open)"
    >
      <SlidersHorizontal class="h-3.5 w-3.5 shrink-0 text-brand" aria-hidden="true" />
      <span>图谱参数调优</span>
      <span
        v-if="isCustomized"
        class="h-1.5 w-1.5 rounded-full bg-brand"
        title="已调整非默认参数"
        aria-hidden="true"
      />
    </button>

    <!-- Floating Popover Drawer -->
    <div
      v-if="open"
      class="mt-1.5 flex max-h-[min(500px,calc(100vh-268px))] w-[332px] max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface/98 shadow-[var(--shadow-float)] backdrop-blur"
      role="dialog"
      aria-label="图谱参数调优面板"
    >
      <!-- Header -->
      <div class="flex shrink-0 items-center justify-between gap-2 border-b border-hairline px-3.5 py-2.5">
        <div class="flex items-center gap-1.5">
          <SlidersHorizontal class="h-3.5 w-3.5 text-brand" aria-hidden="true" />
          <span class="text-[12.5px] font-semibold text-ink">图谱参数调优</span>
        </div>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="btn-ghost h-6 px-2 text-[11.5px] text-ink-secondary hover:text-brand disabled:opacity-45"
            :disabled="!isCustomized"
            @click="emit('resetDefaults')"
          >
            <RotateCcw class="h-3 w-3" aria-hidden="true" />
            <span>恢复默认</span>
          </button>
          <button
            type="button"
            aria-label="关闭参数调优面板"
            class="btn-ghost h-6 w-6 p-0 text-ink-muted hover:text-ink"
            @click="emit('update:open', false)"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <!-- Scrollable Controls Body -->
      <div class="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-contain px-3.5 py-3 text-[12px]">
        <!-- ==================== LEVEL 0: TEAM SUPER-GRAPH ==================== -->
        <template v-if="mode === 'supergraph'">
          <!-- Clustering Granularity -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between">
              <span class="font-medium text-ink">聚类粒度</span>
              <span class="text-[10.5px] text-ink-muted">后端重新聚类</span>
            </div>
            <div class="grid grid-cols-3 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5">
              <button
                v-for="opt in GRANULARITY_OPTIONS"
                :key="opt.key"
                type="button"
                :class="[
                  'cursor-pointer rounded-[4px] py-1 text-[11.5px] font-medium transition-colors',
                  granularity === opt.key
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:granularity', opt.key)"
              >
                {{ opt.label }}
              </button>
            </div>
          </div>

          <!-- Min Team Size -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">最小团队人数</span>
              <span class="font-semibold text-brand">≥ {{ minTeamSize }} 人</span>
            </div>
            <input
              type="range"
              min="2"
              max="50"
              step="1"
              :value="minTeamSize"
              aria-label="最小团队人数"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:minTeamSize', parseRange($event))"
            />
            <div class="flex items-center justify-between gap-1">
              <span class="text-[10.5px] text-ink-muted">快捷刻度：</span>
              <div class="flex items-center gap-1 tabular-nums">
                <button
                  v-for="tick in TEAM_SIZE_TICKS"
                  :key="tick"
                  type="button"
                  :class="[
                    'cursor-pointer rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11px] font-medium transition-colors',
                    minTeamSize === tick
                      ? 'border-brand/40 bg-brand-soft text-brand-ink'
                      : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
                  ]"
                  @click="emit('update:minTeamSize', tick)"
                >
                  {{ tick }}人
                </button>
              </div>
            </div>
          </div>

          <!-- Max Display Teams -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">画布团队上限</span>
              <span class="font-semibold text-brand">{{ maxDisplayTeams }} 个</span>
            </div>
            <input
              type="range"
              min="50"
              :max="Math.max(2000, maxDisplayTeamsUpper)"
              step="50"
              :value="maxDisplayTeams"
              aria-label="画布团队上限"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:maxDisplayTeams', parseRange($event))"
            />
            <div class="flex justify-between text-[10.5px] text-ink-muted tabular-nums">
              <span>50</span>
              <span>600</span>
              <span>1200</span>
              <span>{{ Math.max(2000, maxDisplayTeamsUpper) }}</span>
            </div>
          </div>

          <!-- Min Cross-Team Edge Weight -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">最小跨团合著篇数</span>
              <span class="font-semibold text-brand">≥ {{ teamMinEdgeWeight }} 篇</span>
            </div>
            <input
              type="range"
              min="1"
              max="20"
              step="1"
              :value="teamMinEdgeWeight"
              aria-label="最小跨团合著篇数"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:teamMinEdgeWeight', parseRange($event))"
            />
          </div>

          <!-- Backbone Only Toggle -->
          <label class="flex cursor-pointer items-center justify-between gap-2">
            <div>
              <div class="font-medium text-ink">仅保留连通骨干 (MSF)</div>
              <div class="text-[10.5px] text-ink-muted">隐藏非骨干冗余跨团连线</div>
            </div>
            <input
              type="checkbox"
              :checked="teamBackboneOnly"
              class="h-4 w-4 cursor-pointer rounded accent-brand"
              @change="emit('update:teamBackboneOnly', ($event.target as HTMLInputElement).checked)"
            />
          </label>

          <!-- Color Dimension -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between">
              <span class="font-medium text-ink">着色维度</span>
              <span class="text-[10.5px] text-ink-muted">
                当前默认：{{ defaultTeamColorBy === 'topic' ? '主学科' : '主机构' }}
              </span>
            </div>
            <div class="grid grid-cols-2 gap-1">
              <button
                v-for="opt in ([
                  { key: 'auto', label: '智能默认' },
                  { key: 'topic', label: '按主学科' },
                  { key: 'org', label: '按主机构' },
                  { key: 'bridge', label: '按桥梁度' },
                ] as const)"
                :key="opt.key"
                type="button"
                :class="[
                  'cursor-pointer rounded-[var(--radius-xs)] border px-2.5 py-1 text-[11.5px] font-medium transition-colors',
                  teamColorMode === opt.key
                    ? 'border-brand/45 bg-brand-soft text-brand-ink'
                    : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
                ]"
                @click="emit('update:teamColorMode', opt.key)"
              >
                {{ opt.label }}
              </button>
            </div>
          </div>
        </template>

        <!-- ==================== LEVEL 1: TEAM DETAIL ==================== -->
        <template v-else-if="mode === 'team-detail'">
          <!-- Displayed Member Limit -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">展示成员上限</span>
              <span class="font-semibold text-brand">{{ teamDetailLimit }} 人</span>
            </div>
            <input
              type="range"
              min="20"
              max="200"
              step="10"
              :value="teamDetailLimit"
              aria-label="展示成员上限"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:teamDetailLimit', parseRange($event))"
            />
            <div class="flex items-center justify-between gap-1">
              <span class="text-[10.5px] text-ink-muted">防抖重拉：</span>
              <div class="flex items-center gap-1 tabular-nums">
                <button
                  v-for="tick in DETAIL_LIMIT_TICKS"
                  :key="tick"
                  type="button"
                  :class="[
                    'cursor-pointer rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11px] font-medium transition-colors',
                    teamDetailLimit === tick
                      ? 'border-brand/40 bg-brand-soft text-brand-ink'
                      : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
                  ]"
                  @click="emit('update:teamDetailLimit', tick)"
                >
                  {{ tick }}人
                </button>
              </div>
            </div>
          </div>

          <!-- Min Edge Weight -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">最小合著篇数</span>
              <span class="font-semibold text-brand">≥ {{ detailMinEdgeWeight }} 篇</span>
            </div>
            <input
              type="range"
              min="1"
              max="15"
              step="1"
              :value="detailMinEdgeWeight"
              aria-label="最小合著篇数"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:detailMinEdgeWeight', parseRange($event))"
            />
          </div>

          <!-- Backbone Toggle -->
          <label class="flex cursor-pointer items-center justify-between gap-2">
            <div>
              <div class="font-medium text-ink">仅保留骨干骨架</div>
              <div class="text-[10.5px] text-ink-muted">保留最大生成树核心合著骨架</div>
            </div>
            <input
              type="checkbox"
              :checked="detailBackboneOnly"
              class="h-4 w-4 cursor-pointer rounded accent-brand"
              @change="emit('update:detailBackboneOnly', ($event.target as HTMLInputElement).checked)"
            />
          </label>

          <!-- Highlight Bridges Toggle -->
          <label class="flex cursor-pointer items-center justify-between gap-2">
            <div>
              <div class="font-medium text-ink">高亮对外桥梁成员</div>
              <div class="text-[10.5px] text-ink-muted">突出展示对接外部团队的接口学者</div>
            </div>
            <input
              type="checkbox"
              :checked="highlightBridges"
              class="h-4 w-4 cursor-pointer rounded accent-brand"
              @change="emit('update:highlightBridges', ($event.target as HTMLInputElement).checked)"
            />
          </label>

          <!-- Detail Color Mode -->
          <div class="space-y-1.5">
            <span class="font-medium text-ink">着色维度</span>
            <div class="grid grid-cols-2 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5">
              <button
                type="button"
                :class="[
                  'cursor-pointer rounded-[4px] py-1 text-[11.5px] font-medium transition-colors',
                  detailColorMode === 'community'
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:detailColorMode', 'community')"
              >
                按内部子群
              </button>
              <button
                type="button"
                :class="[
                  'cursor-pointer rounded-[4px] py-1 text-[11.5px] font-medium transition-colors',
                  detailColorMode === 'org'
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:detailColorMode', 'org')"
              >
                按所属机构
              </button>
            </div>
          </div>
        </template>

        <!-- ==================== EGO LENS ==================== -->
        <template v-else-if="mode === 'ego'">
          <!-- Collaborator Limit -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">合作者人数上限</span>
              <span class="font-semibold text-brand">{{ egoLimit }} 人</span>
            </div>
            <input
              type="range"
              min="10"
              max="100"
              step="5"
              :value="egoLimit"
              aria-label="合作者人数上限"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:egoLimit', parseRange($event))"
            />
            <div class="flex items-center justify-between gap-1">
              <span class="text-[10.5px] text-ink-muted">快捷刻度：</span>
              <div class="flex items-center gap-1 tabular-nums">
                <button
                  v-for="tick in EGO_LIMIT_TICKS"
                  :key="tick"
                  type="button"
                  :class="[
                    'cursor-pointer rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11px] font-medium transition-colors',
                    egoLimit === tick
                      ? 'border-brand/40 bg-brand-soft text-brand-ink'
                      : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
                  ]"
                  @click="emit('update:egoLimit', tick)"
                >
                  {{ tick }}人
                </button>
              </div>
            </div>
          </div>

          <!-- Min Edge Weight -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">最小合著篇数</span>
              <span class="font-semibold text-brand">≥ {{ egoMinEdgeWeight }} 篇</span>
            </div>
            <input
              type="range"
              min="1"
              max="20"
              step="1"
              :value="egoMinEdgeWeight"
              aria-label="最小合著篇数"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:egoMinEdgeWeight', parseRange($event))"
            />
          </div>

          <!-- Chord Mode -->
          <div class="space-y-1.5">
            <span class="font-medium text-ink">互连弦边模式</span>
            <div class="grid grid-cols-3 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5">
              <button
                v-for="opt in CHORD_MODE_OPTIONS"
                :key="opt.key"
                type="button"
                :class="[
                  'cursor-pointer rounded-[4px] py-1 text-[11px] font-medium transition-colors',
                  egoChordMode === opt.key
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:egoChordMode', opt.key)"
              >
                {{ opt.label }}
              </button>
            </div>
          </div>

          <!-- Layout & Color -->
          <div class="grid grid-cols-2 gap-2">
            <div class="space-y-1">
              <span class="text-[11.5px] font-medium text-ink">布局方式</span>
              <div class="grid grid-cols-2 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5">
                <button
                  type="button"
                  :class="[
                    'cursor-pointer rounded-[4px] py-1 text-[11px] font-medium transition-colors',
                    egoLayoutMode === 'cluster'
                      ? 'bg-surface text-brand shadow-xs'
                      : 'text-ink-secondary hover:text-ink',
                  ]"
                  @click="emit('update:egoLayoutMode', 'cluster')"
                >
                  星团
                </button>
                <button
                  type="button"
                  :class="[
                    'cursor-pointer rounded-[4px] py-1 text-[11px] font-medium transition-colors',
                    egoLayoutMode === 'orbit'
                      ? 'bg-surface text-brand shadow-xs'
                      : 'text-ink-secondary hover:text-ink',
                  ]"
                  @click="emit('update:egoLayoutMode', 'orbit')"
                >
                  同心
                </button>
              </div>
            </div>

            <div class="space-y-1">
              <span class="text-[11.5px] font-medium text-ink">着色维度</span>
              <div class="grid grid-cols-2 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5">
                <button
                  type="button"
                  :class="[
                    'cursor-pointer rounded-[4px] py-1 text-[11px] font-medium transition-colors',
                    egoColorMode === 'org'
                      ? 'bg-surface text-brand shadow-xs'
                      : 'text-ink-secondary hover:text-ink',
                  ]"
                  @click="emit('update:egoColorMode', 'org')"
                >
                  按机构
                </button>
                <button
                  type="button"
                  :class="[
                    'cursor-pointer rounded-[4px] py-1 text-[11px] font-medium transition-colors',
                    egoColorMode === 'community'
                      ? 'bg-surface text-brand shadow-xs'
                      : 'text-ink-secondary hover:text-ink',
                  ]"
                  @click="emit('update:egoColorMode', 'community')"
                >
                  按子团
                </button>
              </div>
            </div>
          </div>
        </template>

        <!-- ==================== PATH LENS ==================== -->
        <template v-else>
          <!-- Continuous Max Hops 1-6 -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">最大跳数</span>
              <span class="font-semibold text-brand">{{ pathMaxHops }} 跳</span>
            </div>
            <input
              type="range"
              min="1"
              max="6"
              step="1"
              :value="pathMaxHops"
              aria-label="最大跳数"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:pathMaxHops', parseRange($event))"
            />
            <div class="grid grid-cols-6 gap-1 tabular-nums">
              <button
                v-for="hop in PATH_HOPS"
                :key="hop"
                type="button"
                :class="[
                  'cursor-pointer rounded-[var(--radius-xs)] border py-0.5 text-[11px] font-medium transition-colors',
                  pathMaxHops === hop
                    ? 'border-brand/45 bg-brand-soft text-brand-ink'
                    : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
                ]"
                @click="emit('update:pathMaxHops', hop)"
              >
                {{ hop }}
              </button>
            </div>
          </div>

          <!-- Show Path Context Toggle -->
          <label class="flex cursor-pointer items-center justify-between gap-2">
            <div>
              <div class="font-medium text-ink">显示沿途关联圈</div>
              <div class="text-[10.5px] text-ink-muted">展开路径节点周边的合作学者语境</div>
            </div>
            <input
              type="checkbox"
              :checked="showPathContext"
              class="h-4 w-4 cursor-pointer rounded accent-brand"
              @change="emit('update:showPathContext', ($event.target as HTMLInputElement).checked)"
            />
          </label>

          <!-- Context Collaborators Per Node -->
          <div v-if="showPathContext" class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">每节点扩展合作者数</span>
              <span class="font-semibold text-brand">{{ pathContextLimit }} 人</span>
            </div>
            <input
              type="range"
              min="3"
              max="15"
              step="1"
              :value="pathContextLimit"
              aria-label="每节点扩展合作者数"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:pathContextLimit', parseRange($event))"
            />
          </div>
        </template>

        <!-- ==================== SHARED VISUAL APPEARANCE ==================== -->
        <div class="space-y-3 border-t border-hairline pt-3">
          <div class="text-[11px] font-semibold tracking-wide text-ink-muted uppercase">
            画布外观（跨视角记住偏好）
          </div>

          <!-- Node Scale -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between tabular-nums">
              <span class="font-medium text-ink">节点缩放</span>
              <span class="font-semibold text-brand">{{ nodeScale.toFixed(2) }}×</span>
            </div>
            <input
              type="range"
              min="0.6"
              max="1.6"
              step="0.05"
              :value="nodeScale"
              aria-label="节点缩放倍率"
              class="h-1.5 w-full cursor-pointer accent-brand"
              @input="emit('update:nodeScale', parseRange($event))"
            />
            <div class="flex justify-between text-[10.5px] text-ink-muted tabular-nums">
              <span>0.6×</span>
              <span>1.0×</span>
              <span>1.6×</span>
            </div>
          </div>

          <!-- Label Density -->
          <div class="space-y-1.5">
            <span class="font-medium text-ink">标签密度</span>
            <div class="grid grid-cols-3 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5">
              <button
                v-for="opt in LABEL_DENSITY_OPTIONS"
                :key="opt.key"
                type="button"
                :class="[
                  'cursor-pointer rounded-[4px] py-1 text-[11.5px] font-medium transition-colors',
                  labelDensityMode === opt.key
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:labelDensityMode', opt.key)"
              >
                {{ opt.label }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
