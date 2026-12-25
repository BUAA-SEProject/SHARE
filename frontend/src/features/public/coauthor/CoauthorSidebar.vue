<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import {
  ArrowRight,
  ArrowUpDown,
  ExternalLink,
  FileText,
  GitBranch,
  RefreshCw,
  Search,
} from '@lucide/vue'
import ScholarPicker from '../components/ScholarPicker.vue'
import {
  CROSS_ORG_COLOR,
  MINOR_CLUSTER_COLOR,
  SAME_ORG_COLOR,
  type BackboneMode,
  type CommunitySummary,
  type EgoColorMode,
  type EgoGraphStats,
} from './graph-pipeline'
import { isViewRebuildingError, type PublicApiError } from '../public-errors'
import type {
  CollaborationOverview,
  CollaborationOverviewNode,
  DirectCollaborationPath,
  ScholarCollaborationGraph,
  ScholarSelection,
} from '../public-types'
import type { CoauthorLens } from './CoauthorScopeBar.vue'

export interface PathSuggestionItem {
  from: ScholarSelection
  to: ScholarSelection
  label: string
}

const props = defineProps<{
  lens: CoauthorLens
  hasActiveScope: boolean
  selectedNodeId: string | null
  highlightedNodeId: string | null

  // Ego lens
  centerSelection: ScholarSelection | null
  featuredScholars: ScholarSelection[]
  egoGraph: ScholarCollaborationGraph | null
  egoStats: EgoGraphStats | null
  egoLimit: 30 | 60
  egoColorMode: EgoColorMode
  egoCommunityColors: Record<string, string>
  egoLoading: boolean
  egoError: PublicApiError | null

  // Path lens
  fromSelection: ScholarSelection | null
  toSelection: ScholarSelection | null
  maxHops: 3 | 4 | 6
  directPath: DirectCollaborationPath | null
  pathLoading: boolean
  pathError: PublicApiError | null
  focusedHopIndex: number | null
  pathSuggestions: PathSuggestionItem[]

  // Landscape lens
  backboneMode: BackboneMode
  popularOrgs: Array<{ id: string; name: string }>
  activeOrgId: string | null
  overviewGraph: CollaborationOverview | null
  overviewCommunities: CommunitySummary[]
  strictVisibleIds?: ReadonlySet<string>
  focusedCommunityId: number | null
  overviewLoading: boolean
  overviewError: PublicApiError | null
}>()

const emit = defineEmits<{
  'update:centerSelection': [value: ScholarSelection | null]
  focusScholar: [scholar: ScholarSelection]
  'update:egoLimit': [limit: 30 | 60]
  'update:egoColorMode': [mode: EgoColorMode]
  retryEgo: []
  hoverNode: [nodeId: string | null]
  selectNode: [nodeId: string]
  openEdgeEvidence: [
    payload: {
      sourceId: string
      sourceName: string
      targetId: string
      targetName: string
      weight: number
      hopIndex?: number
    },
  ]

  'update:fromSelection': [value: ScholarSelection | null]
  'update:toSelection': [value: ScholarSelection | null]
  swapEndpoints: []
  'update:maxHops': [hops: 3 | 4 | 6]
  runPath: []
  runSuggestedPath: [pair: { from: ScholarSelection; to: ScholarSelection }]
  toggleHop: [hopIndex: number]
  relaxFiltersAndRetryPath: []
  expandHopsAndRetryPath: []

  'update:backboneMode': [mode: BackboneMode]
  selectOrgChip: [org: { id: string | null; label: string }]
  toggleCommunity: [communityId: number]
  clearCommunityFocus: []
  retryOverview: []
}>()

const BACKBONE_OPTIONS: ReadonlyArray<{
  key: BackboneMode
  label: string
  hint: string
}> = [
  { key: 'core', label: '核心骨干', hint: '保留研究团队连通骨架与 ≥2 篇强合作边' },
  { key: 'strict', label: '紧密搭档', hint: '仅显示 ≥2 篇长期稳定合作关系' },
  { key: 'all', label: '全部连线', hint: '展示切片内全部诱导合著关系（≥1 篇）' },
]

const HOPS_OPTIONS: ReadonlyArray<3 | 4 | 6> = [3, 4, 6]

const activeBackboneHint = computed(
  () => BACKBONE_OPTIONS.find((item) => item.key === props.backboneMode)?.hint ?? '',
)

// Ego collaborators sorted by collaboration_count DESC
const sortedCollaborators = computed(() => {
  const list = props.egoGraph?.collaborators ?? []
  return [...list].sort((a, b) => b.collaboration_count - a.collaboration_count)
})

const normalizedCenterAff = computed(() =>
  (props.egoGraph?.center_scholar.affiliation ?? '').trim().toLowerCase().replace(/\s+/g, ' '),
)

function collaboratorDotColor(scholarId: string, affiliation?: string | null): string {
  if (props.egoColorMode === 'community') {
    return props.egoCommunityColors[scholarId] ?? MINOR_CLUSTER_COLOR
  }
  const affKey = (affiliation ?? '').trim().toLowerCase().replace(/\s+/g, ' ')
  const sameOrg = Boolean(normalizedCenterAff.value && affKey && affKey === normalizedCenterAff.value)
  return sameOrg ? SAME_ORG_COLOR : CROSS_ORG_COLOR
}

// Path endpoint validation & node name lookup
const isSameEndpoint = computed(
  () =>
    Boolean(
      props.fromSelection &&
        props.toSelection &&
        props.fromSelection.id === props.toSelection.id,
    ),
)

const canRunPath = computed(
  () =>
    Boolean(props.fromSelection && props.toSelection) &&
    !isSameEndpoint.value &&
    !props.pathLoading,
)

const pathNodeNameById = computed(() => {
  const map = new Map<string, string>()
  for (const node of props.directPath?.path_nodes ?? []) {
    map.set(node.scholar_id, node.name)
  }
  return map
})

function pathScholarName(id: string): string {
  return pathNodeNameById.value.get(id) ?? id.slice(0, 8)
}

// Landscape hub scholars (filtered to focused community if active)
const communityColorByNodeId = computed(() => {
  const map = new Map<string, string>()
  for (const comm of props.overviewCommunities) {
    for (const id of comm.nodeIds) {
      map.set(id, comm.color)
    }
  }
  return map
})

const hubScholars = computed<CollaborationOverviewNode[]>(() => {
  const nodes = props.overviewGraph?.nodes ?? []
  if (!nodes.length) return []
  let pool = nodes
  if (props.backboneMode === 'strict' && props.strictVisibleIds) {
    pool = pool.filter((n) => props.strictVisibleIds!.has(n.id))
  }
  if (props.focusedCommunityId !== null) {
    const focused = props.overviewCommunities.find((c) => c.id === props.focusedCommunityId)
    if (focused) {
      const idSet = new Set(focused.nodeIds)
      pool = pool.filter((n) => idSet.has(n.id))
    }
  }
  return [...pool]
    .sort((a, b) => b.degree - a.degree || b.paper_count - a.paper_count || a.name.localeCompare(b.name))
    .slice(0, 12)
})

function onCenterPickerChange(val: ScholarSelection | null) {
  emit('update:centerSelection', val)
  if (val) {
    emit('focusScholar', val)
  }
}

function isRowHighlighted(id: string): boolean {
  return props.highlightedNodeId === id || props.selectedNodeId === id
}
</script>

<template>
  <aside
    class="flex min-h-0 w-full flex-col overflow-hidden bg-surface lg:h-full lg:w-[348px] lg:shrink-0"
    aria-label="合作网络控制与分析侧栏"
  >
    <!-- ==================== LENS 1: EGO ==================== -->
    <template v-if="lens === 'ego'">
      <div class="shrink-0 space-y-2.5 border-b border-hairline bg-surface p-3.5">
        <ScholarPicker
          :model-value="centerSelection"
          scope="real"
          label="中心学者"
          placeholder="输入学者中文或英文姓名…"
          @update:model-value="onCenterPickerChange"
        />

        <!-- Featured scholar quick chips (4 max) -->
        <div v-if="featuredScholars.length" class="flex flex-wrap items-center gap-1.5">
          <span class="text-[11px] text-ink-muted">推荐：</span>
          <button
            v-for="scholar in featuredScholars.slice(0, 4)"
            :key="scholar.id"
            type="button"
            :class="[
              'cursor-pointer rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11.5px] transition-colors',
              centerSelection?.id === scholar.id
                ? 'border-brand/40 bg-brand-soft font-medium text-brand-ink'
                : 'border-hairline bg-canvas text-ink-secondary hover:border-brand/35 hover:text-brand',
            ]"
            @click="emit('focusScholar', scholar)"
          >
            {{ scholar.name }}
          </button>
        </div>

        <!-- Inline Limit + Color Mode Controls -->
        <div class="flex items-center justify-between gap-2 pt-0.5 text-[11.5px]">
          <div class="flex items-center gap-1.5">
            <span class="text-ink-muted">人数</span>
            <div class="inline-flex rounded-[var(--radius-xs)] border border-hairline bg-subtle p-0.5 tabular-nums">
              <button
                v-for="limit in ([30, 60] as const)"
                :key="limit"
                type="button"
                :class="[
                  'cursor-pointer rounded-[3px] px-2 py-0.5 text-[11px] font-medium transition-colors',
                  egoLimit === limit
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:egoLimit', limit)"
              >
                {{ limit }}人
              </button>
            </div>
          </div>

          <div class="flex items-center gap-1.5">
            <span class="text-ink-muted">着色</span>
            <div class="inline-flex rounded-[var(--radius-xs)] border border-hairline bg-subtle p-0.5">
              <button
                type="button"
                :class="[
                  'cursor-pointer rounded-[3px] px-2 py-0.5 text-[11px] font-medium transition-colors',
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
                  'cursor-pointer rounded-[3px] px-2 py-0.5 text-[11px] font-medium transition-colors',
                  egoColorMode === 'community'
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:egoColorMode', 'community')"
              >
                按子团队
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Scrollable Center Summary + Collaborators -->
      <div class="min-h-0 flex-1 overflow-y-auto p-3.5">
        <div
          v-if="egoError"
          class="mb-3 rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-3 text-[12.5px] text-sem-danger"
          role="alert"
        >
          <p class="m-0">
            {{
              isViewRebuildingError(egoError)
                ? '合著关系视图正在重建，请稍后重试。'
                : egoError.message
            }}
          </p>
          <button
            type="button"
            class="btn-secondary btn-sm mt-2"
            @click="emit('retryEgo')"
          >
            <RefreshCw class="h-3 w-3" />
            <span>重试查询</span>
          </button>
        </div>

        <template v-if="egoGraph">
          <!-- Center Scholar Card -->
          <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas/75 p-3">
            <div class="flex items-start justify-between gap-2">
              <div class="min-w-0">
                <div class="truncate text-[14px] font-semibold text-ink">
                  {{ egoGraph.center_scholar.name }}
                </div>
                <div
                  v-if="egoGraph.center_scholar.affiliation"
                  class="mt-0.5 line-clamp-2 text-[11.5px] leading-snug text-ink-secondary"
                >
                  {{ egoGraph.center_scholar.affiliation }}
                </div>
              </div>
              <RouterLink
                class="btn-secondary btn-sm h-7 shrink-0 px-2 text-[11.5px]"
                :to="`/scholars/${egoGraph.center_scholar.scholar_id}`"
              >
                <span>主页</span>
                <ExternalLink class="h-3 w-3" />
              </RouterLink>
            </div>
            <div
              v-if="egoStats"
              class="mt-2 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 border-t border-hairline/80 pt-2 text-[11.5px] text-ink-muted tabular-nums"
            >
              <span>合作者 <strong class="font-medium text-ink">{{ egoStats.collaboratorCount }}</strong> 位</span>
              <span>互连边 <strong class="font-medium text-ink">{{ egoStats.chordEdgeCount }}</strong> 条</span>
              <span v-if="egoColorMode === 'org'">
                同机构 {{ egoStats.sameOrgCount }} · 跨机构 {{ egoStats.crossOrgCount }}
              </span>
            </div>
          </div>

          <!-- Collaborator List -->
          <div class="mt-3 flex items-center justify-between text-[11.5px] font-medium text-ink-muted">
            <span>合作学者清单（按合著篇数降序）</span>
            <span class="tabular-nums">{{ sortedCollaborators.length }} 人</span>
          </div>

          <div v-if="sortedCollaborators.length" class="mt-1.5 space-y-1">
            <div
              v-for="col in sortedCollaborators"
              :key="col.scholar_id"
              :class="[
                'flex items-center justify-between gap-2 rounded-[var(--radius-sm)] px-2 py-2 transition-colors',
                isRowHighlighted(col.scholar_id)
                  ? 'bg-brand-soft/65 ring-1 ring-inset ring-brand/25'
                  : 'hover:bg-subtle/75',
              ]"
              @mouseenter="emit('hoverNode', col.scholar_id)"
              @mouseleave="emit('hoverNode', null)"
            >
              <div class="flex min-w-0 items-start gap-2">
                <span
                  class="mt-1.5 h-2 w-2 shrink-0 rounded-full"
                  :style="{ backgroundColor: collaboratorDotColor(col.scholar_id, col.affiliation) }"
                  aria-hidden="true"
                />
                <div class="min-w-0">
                  <button
                    type="button"
                    class="block max-w-full cursor-pointer truncate border-0 bg-transparent p-0 text-left text-[13px] font-semibold text-ink hover:text-brand"
                    :title="`以 ${col.name} 为中心展开合作圈`"
                    @click="emit('focusScholar', { id: col.scholar_id, name: col.name })"
                  >
                    {{ col.name }}
                  </button>
                  <div class="truncate text-[11px] text-ink-muted">
                    <template v-if="col.affiliation">{{ col.affiliation }}</template>
                    <template v-if="col.affiliation && col.latest_year"> · </template>
                    <template v-if="col.latest_year">{{ col.latest_year }} 年</template>
                    <template v-if="!col.affiliation && !col.latest_year">暂无机构信息</template>
                  </div>
                </div>
              </div>

              <button
                type="button"
                class="tag tag-brand shrink-0 cursor-pointer border-0 px-2 tabular-nums transition-opacity hover:opacity-85"
                title="查看共同署名论文"
                @click="
                  emit('openEdgeEvidence', {
                    sourceId: egoGraph.center_scholar.scholar_id,
                    sourceName: egoGraph.center_scholar.name,
                    targetId: col.scholar_id,
                    targetName: col.name,
                    weight: col.collaboration_count,
                  })
                "
              >
                {{ col.collaboration_count }} 篇
              </button>
            </div>
          </div>

          <p v-else class="mt-6 text-center text-[12.5px] text-ink-muted">
            当前筛选条件下暂无合作者记录。
          </p>
        </template>

        <div v-else-if="!egoLoading && !egoError" class="py-10 text-center text-[12.5px] text-ink-muted">
          请在上方搜索或选择一位中心学者以展开合作圈。
        </div>
      </div>
    </template>

    <!-- ==================== LENS 2: PATH ==================== -->
    <template v-else-if="lens === 'path'">
      <div class="shrink-0 space-y-2.5 border-b border-hairline bg-surface p-3.5">
        <div class="space-y-2">
          <ScholarPicker
            :model-value="fromSelection"
            scope="real"
            label="起点学者"
            placeholder="搜索起点学者…"
            @update:model-value="emit('update:fromSelection', $event)"
          />

          <div class="flex items-center justify-between">
            <span class="text-[11px] text-ink-muted">双向最短合作路径检索</span>
            <button
              type="button"
              class="btn-ghost h-6 px-2 text-[11.5px] text-ink-secondary hover:text-brand"
              title="互换起终点"
              @click="emit('swapEndpoints')"
            >
              <ArrowUpDown class="h-3 w-3" aria-hidden="true" />
              <span>互换</span>
            </button>
          </div>

          <ScholarPicker
            :model-value="toSelection"
            scope="real"
            label="终点学者"
            placeholder="搜索终点学者…"
            @update:model-value="emit('update:toSelection', $event)"
          />
        </div>

        <p v-if="isSameEndpoint" class="m-0 text-[11.5px] text-sem-warn">
          起点与终点不能为同一位学者。
        </p>

        <div class="flex items-center justify-between gap-2 pt-0.5">
          <div class="flex items-center gap-1.5">
            <span class="text-[11.5px] text-ink-muted">最大跳数</span>
            <div class="inline-flex rounded-[var(--radius-xs)] border border-hairline bg-subtle p-0.5 tabular-nums">
              <button
                v-for="hop in HOPS_OPTIONS"
                :key="hop"
                type="button"
                :class="[
                  'cursor-pointer rounded-[3px] px-2 py-0.5 text-[11.5px] font-medium transition-colors',
                  maxHops === hop
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="emit('update:maxHops', hop)"
              >
                {{ hop }} 跳
              </button>
            </div>
          </div>

          <button
            type="button"
            class="btn-primary btn-sm h-[30px] px-3 text-[12px]"
            :disabled="!canRunPath"
            @click="emit('runPath')"
          >
            <Search class="h-3.5 w-3.5" aria-hidden="true" />
            <span>{{ pathLoading ? '查找中…' : '查找关联路径' }}</span>
          </button>
        </div>
      </div>

      <!-- Scrollable Path Timeline / Suggestions -->
      <div class="min-h-0 flex-1 overflow-y-auto p-3.5">
        <div
          v-if="pathError"
          class="mb-3 rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-3 text-[12.5px] text-sem-danger"
          role="alert"
        >
          <p class="m-0">
            {{
              isViewRebuildingError(pathError)
                ? '合著关系视图正在重建，请稍后重试。'
                : pathError.message
            }}
          </p>
          <button type="button" class="btn-secondary btn-sm mt-2" @click="emit('runPath')">
            <RefreshCw class="h-3 w-3" />
            <span>重试查询</span>
          </button>
        </div>

        <!-- Found Path: Hop-by-Hop Verification Timeline -->
        <template v-if="directPath?.found">
          <div class="flex items-center justify-between gap-2 pb-2.5">
            <span class="tag tag-brand tabular-nums">
              <GitBranch class="h-3 w-3" aria-hidden="true" />
              <span>
                {{
                  directPath.hops === 1
                    ? '直接合作'
                    : `${directPath.hops ?? directPath.path_edges.length} 步关联 · ${directPath.path_nodes.length} 位学者`
                }}
              </span>
            </span>
            <span class="text-[11px] text-ink-muted">点击跳段高亮对应边</span>
          </div>

          <ol class="relative m-0 list-none space-y-2.5 p-0">
            <li
              v-for="(edge, idx) in directPath.path_edges"
              :key="`${edge.source_id}-${edge.target_id}-${idx}`"
              :class="[
                'rounded-[var(--radius-sm)] border transition-colors',
                focusedHopIndex === idx
                  ? 'border-brand/45 bg-brand-soft/45'
                  : 'border-hairline bg-canvas/65 hover:border-border-strong',
              ]"
            >
              <div class="flex items-center justify-between gap-2 px-3 py-2">
                <button
                  type="button"
                  class="min-w-0 flex-1 cursor-pointer border-0 bg-transparent p-0 text-left"
                  @click="emit('toggleHop', idx)"
                >
                  <div class="text-[10.5px] font-semibold tracking-wide text-brand uppercase">
                    第 {{ idx + 1 }} 跳
                  </div>
                  <div class="mt-0.5 truncate text-[12.5px] font-semibold text-ink">
                    {{ pathScholarName(edge.source_id) }}
                    <span class="mx-1 font-normal text-ink-muted">↔</span>
                    {{ pathScholarName(edge.target_id) }}
                  </div>
                </button>
                <button
                  type="button"
                  class="tag tag-brand shrink-0 cursor-pointer border-0 px-2 tabular-nums hover:opacity-85"
                  title="在证据抽屉中查看本跳论文"
                  @click="
                    emit('openEdgeEvidence', {
                      sourceId: edge.source_id,
                      sourceName: pathScholarName(edge.source_id),
                      targetId: edge.target_id,
                      targetName: pathScholarName(edge.target_id),
                      weight: edge.weight,
                      hopIndex: idx,
                    })
                  "
                >
                  {{ edge.weight }} 篇
                </button>
              </div>

              <!-- Direct coauthored paper evidence list -->
              <div
                v-if="edge.evidence.length"
                class="space-y-1.5 border-t border-hairline/80 bg-surface/80 px-3 py-2"
              >
                <div
                  v-for="ev in edge.evidence.slice(0, 3)"
                  :key="ev.achievement_id"
                  class="flex items-start gap-1.5 text-[12px] leading-snug"
                >
                  <FileText class="mt-0.5 h-3 w-3 shrink-0 text-ink-muted" aria-hidden="true" />
                  <div class="min-w-0 flex-1">
                    <RouterLink
                      :to="`/works/${ev.achievement_id}`"
                      class="line-clamp-2 font-medium text-ink no-underline hover:text-brand hover:underline"
                    >
                      {{ ev.title }}
                    </RouterLink>
                  </div>
                  <span
                    v-if="ev.statistical_year"
                    class="shrink-0 font-mono text-[11px] text-ink-muted tabular-nums"
                  >
                    {{ ev.statistical_year }}
                  </span>
                </div>
                <div
                  v-if="edge.evidence.length > 3 || edge.weight > 3"
                  class="text-[11px] text-ink-muted tabular-nums"
                >
                  查看全部 {{ edge.weight }} 篇（点击上方篇数）
                </div>
              </div>
            </li>
          </ol>
        </template>

        <!-- Not Found State -->
        <div
          v-else-if="directPath && !directPath.found"
          class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5"
        >
          <div class="text-[13px] font-semibold text-ink">
            当前筛选条件下未找到 {{ maxHops }} 跳以内的合著路径
          </div>
          <p class="mt-1 mb-0 text-[12px] leading-relaxed text-ink-secondary">
            可能受限于年份、学科或机构切片，或两位学者之间需要更长的学术关联链路。
          </p>
          <div class="mt-3 flex flex-wrap items-center gap-2">
            <button
              v-if="hasActiveScope"
              type="button"
              class="btn-primary btn-sm"
              @click="emit('relaxFiltersAndRetryPath')"
            >
              放宽筛选重试
            </button>
            <button
              v-if="maxHops < 6"
              type="button"
              class="btn-secondary btn-sm"
              @click="emit('expandHopsAndRetryPath')"
            >
              扩展至 6 跳
            </button>
          </div>
        </div>

        <!-- Initial Unqueried State: Quick Path Suggestions -->
        <div v-else-if="!pathLoading" class="space-y-3">
          <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas/75 p-3">
            <div class="text-[12.5px] font-semibold text-ink">探索两位学者的最短合著链</div>
            <p class="mt-1 mb-0 text-[11.5px] leading-relaxed text-ink-secondary">
              支持 1–6 跳全库双向搜索，逐跳列出共同署名论文并核验合作关系。
            </p>
          </div>

          <div v-if="pathSuggestions.length" class="space-y-1.5">
            <div class="text-[11.5px] font-medium text-ink-muted">一键快速试查</div>
            <button
              v-for="(item, idx) in pathSuggestions"
              :key="`${item.from.id}-${item.to.id}-${idx}`"
              type="button"
              class="flex w-full cursor-pointer flex-col gap-1 rounded-[var(--radius-sm)] border border-hairline bg-surface px-3 py-2 text-left transition-colors hover:border-brand/40 hover:bg-brand-soft/35"
              @click="emit('runSuggestedPath', { from: item.from, to: item.to })"
            >
              <div class="flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
                <span class="truncate">{{ item.from.name }}</span>
                <ArrowRight class="h-3 w-3 shrink-0 text-brand" aria-hidden="true" />
                <span class="truncate">{{ item.to.name }}</span>
              </div>
              <span class="text-[11px] text-ink-muted">{{ item.label }}</span>
            </button>
          </div>
        </div>
      </div>
    </template>

    <!-- ==================== LENS 3: LANDSCAPE ==================== -->
    <template v-else>
      <div class="shrink-0 space-y-3 border-b border-hairline bg-surface p-3.5">
        <!-- Backbone Noise-Reduction Switch -->
        <div class="space-y-1.5">
          <div class="flex items-center justify-between">
            <span class="text-[12px] font-medium text-ink-secondary">图谱降噪层级</span>
            <span class="text-[11px] text-ink-muted">实时切换</span>
          </div>
          <div
            class="grid grid-cols-3 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
            role="radiogroup"
            aria-label="骨干降噪模式"
          >
            <button
              v-for="opt in BACKBONE_OPTIONS"
              :key="opt.key"
              type="button"
              role="radio"
              :aria-checked="backboneMode === opt.key"
              :class="[
                'cursor-pointer rounded-[4px] py-1 text-[12px] font-medium transition-colors',
                backboneMode === opt.key
                  ? 'bg-surface text-brand shadow-xs'
                  : 'text-ink-secondary hover:text-ink',
              ]"
              @click="emit('update:backboneMode', opt.key)"
            >
              {{ opt.label }}
            </button>
          </div>
          <p class="m-0 text-[11px] text-ink-muted">{{ activeBackboneHint }}</p>
        </div>

        <!-- Popular Institution Quick Chips (Unified orgId Filter) -->
        <div v-if="popularOrgs.length" class="space-y-1.5">
          <div class="text-[11.5px] font-medium text-ink-secondary">热门机构快捷切换</div>
          <div class="flex flex-wrap gap-1.5">
            <button
              type="button"
              :class="[
                'cursor-pointer rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11.5px] transition-colors',
                activeOrgId === null
                  ? 'border-brand/40 bg-brand-soft font-medium text-brand-ink'
                  : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
              ]"
              @click="emit('selectOrgChip', { id: null, label: '' })"
            >
              全部机构
            </button>
            <button
              v-for="org in popularOrgs"
              :key="org.id"
              type="button"
              :title="org.name"
              :class="[
                'max-w-[144px] cursor-pointer truncate rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11.5px] transition-colors',
                activeOrgId === org.id
                  ? 'border-brand/40 bg-brand-soft font-medium text-brand-ink'
                  : 'border-hairline bg-canvas text-ink-secondary hover:border-brand/35 hover:text-brand',
              ]"
              @click="emit('selectOrgChip', { id: org.id, label: org.name })"
            >
              {{ org.name }}
            </button>
          </div>
        </div>
      </div>

      <!-- Scrollable Louvain Research Communities + Top Hub Scholars -->
      <div class="min-h-0 flex-1 overflow-y-auto p-3.5">
        <div
          v-if="overviewError"
          class="mb-3 rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-3 text-[12.5px] text-sem-danger"
          role="alert"
        >
          <p class="m-0">
            {{
              isViewRebuildingError(overviewError)
                ? '合作网络概览正在同步更新，请稍后重试。'
                : overviewError.message
            }}
          </p>
          <button
            type="button"
            class="btn-secondary btn-sm mt-2"
            @click="emit('retryOverview')"
          >
            <RefreshCw class="h-3 w-3" />
            <span>重试加载</span>
          </button>
        </div>

        <template v-if="overviewCommunities.length">
          <div class="flex items-center justify-between gap-2">
            <span class="text-[12px] font-semibold text-ink tabular-nums">
              识别出 {{ overviewCommunities.length }} 个研究团队
            </span>
            <button
              v-if="focusedCommunityId !== null"
              type="button"
              class="cursor-pointer border-0 bg-transparent p-0 text-[11.5px] font-medium text-brand hover:underline"
              @click="emit('clearCommunityFocus')"
            >
              查看全部
            </button>
          </div>

          <div class="mt-2 space-y-1">
            <button
              v-for="comm in overviewCommunities"
              :key="comm.id"
              type="button"
              :class="[
                'flex w-full cursor-pointer items-center justify-between gap-2 rounded-[var(--radius-sm)] border px-2.5 py-2 text-left transition-colors',
                focusedCommunityId === comm.id
                  ? 'border-brand/45 bg-brand-soft/65'
                  : 'border-transparent hover:border-hairline hover:bg-subtle/75',
              ]"
              @click="emit('toggleCommunity', comm.id)"
            >
              <div class="flex min-w-0 items-center gap-2">
                <span
                  class="h-2.5 w-2.5 shrink-0 rounded-full"
                  :style="{ backgroundColor: comm.color }"
                  aria-hidden="true"
                />
                <span class="truncate text-[12.5px] font-medium text-ink" :title="comm.title">
                  {{ comm.title }}
                </span>
              </div>
              <span class="shrink-0 text-[11px] text-ink-muted tabular-nums">
                {{ comm.memberCount }} 人 · {{ comm.edgeCount }} 边
              </span>
            </button>
          </div>

          <!-- Top Hub Scholars -->
          <div v-if="hubScholars.length" class="mt-4 border-t border-hairline pt-3.5">
            <div class="flex items-center justify-between text-[11.5px] font-medium text-ink-muted">
              <span>{{ focusedCommunityId !== null ? '团队核心成员' : '当前切片核心枢纽学者' }}</span>
              <span class="tabular-nums">Top {{ hubScholars.length }}</span>
            </div>

            <div class="mt-1.5 space-y-1">
              <button
                v-for="node in hubScholars"
                :key="node.id"
                type="button"
                :class="[
                  'flex w-full cursor-pointer items-center justify-between gap-2 rounded-[var(--radius-sm)] px-2 py-1.5 text-left transition-colors',
                  isRowHighlighted(node.id)
                    ? 'bg-brand-soft/65 ring-1 ring-inset ring-brand/25'
                    : 'hover:bg-subtle/75',
                ]"
                @mouseenter="emit('hoverNode', node.id)"
                @mouseleave="emit('hoverNode', null)"
                @click="emit('selectNode', node.id)"
              >
                <div class="flex min-w-0 items-start gap-2">
                  <span
                    class="mt-1.5 h-2 w-2 shrink-0 rounded-full"
                    :style="{ backgroundColor: communityColorByNodeId.get(node.id) ?? MINOR_CLUSTER_COLOR }"
                    aria-hidden="true"
                  />
                  <div class="min-w-0">
                    <div class="truncate text-[12.5px] font-semibold text-ink">{{ node.name }}</div>
                    <div v-if="node.affiliation" class="truncate text-[11px] text-ink-muted">
                      {{ node.affiliation }}
                    </div>
                  </div>
                </div>
                <span class="shrink-0 text-[11px] text-ink-muted tabular-nums">
                  {{ node.degree }} 邻 · {{ node.paper_count }} 篇
                </span>
              </button>
            </div>
          </div>
        </template>

        <div
          v-else-if="!overviewLoading && !overviewError"
          class="py-10 text-center text-[12.5px] text-ink-muted"
        >
          当前切片暂无可展示的合作团队，请尝试调整年份、学科或机构筛选。
        </div>
      </div>
    </template>
  </aside>
</template>
