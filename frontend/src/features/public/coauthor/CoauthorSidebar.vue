<script lang="ts">
export type TeamDirectorySort = 'size' | 'papers' | 'bridge'
</script>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import {
  ArrowLeft,
  ArrowRight,
  ArrowUpDown,
  ChevronRight,
  ExternalLink,
  FileText,
  GitBranch,
  Loader2,
  Network,
  RefreshCw,
  Search,
  Sparkles,
  Target,
  X,
} from '@lucide/vue'
import ScholarPicker from '../components/ScholarPicker.vue'
import {
  CROSS_ORG_COLOR,
  MINOR_CLUSTER_COLOR,
  SAME_ORG_COLOR,
  type EgoColorMode,
  type EgoGraphStats,
} from './graph-core'
import { isViewRebuildingError, type PublicApiError } from '../public-errors'
import { formatNumber } from '../public-format'
import type {
  CollaborationTeamDetail,
  CollaborationTeamSummary,
  CollaborationTeams,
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

const PAGE_SIZE = 40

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
  egoLimit: number
  egoColorMode: EgoColorMode
  egoCommunityColors: Record<string, string>
  egoLoading: boolean
  egoError: PublicApiError | null

  // Path lens
  fromSelection: ScholarSelection | null
  toSelection: ScholarSelection | null
  maxHops: number
  directPath: DirectCollaborationPath | null
  pathLoading: boolean
  pathError: PublicApiError | null
  focusedHopIndex: number | null
  pathSuggestions: PathSuggestionItem[]

  // Landscape Level 0 (Team Super-Graph)
  popularOrgs: Array<{ id: string; name: string }>
  activeOrgId: string | null
  teamsData: CollaborationTeams | null
  allTeams: CollaborationTeamSummary[]
  teamColorById: Record<string, string>
  visibleTeamIdSet: ReadonlySet<string>
  matchedTeamIds: string[] | null
  teamSearchQuery: string
  teamSearchLoading: boolean
  teamSortBy: TeamDirectorySort
  activeCategoryKey: string | null
  activeCategoryLabel: string
  teamsLoading: boolean
  teamsError: PublicApiError | null

  // Landscape Level 1 (Team Internal Drill-Down)
  activeTeamId: string | null
  teamDetail: CollaborationTeamDetail | null
  teamDetailColorById: Record<string, string>
  teamDetailLoading: boolean
  teamDetailError: PublicApiError | null
  highlightBridges: boolean
}>()

const emit = defineEmits<{
  'update:centerSelection': [value: ScholarSelection | null]
  focusScholar: [scholar: ScholarSelection]
  'update:egoLimit': [limit: number]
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
  'update:maxHops': [hops: number]
  runPath: []
  runSuggestedPath: [pair: { from: ScholarSelection; to: ScholarSelection }]
  toggleHop: [hopIndex: number]
  relaxFiltersAndRetryPath: []
  expandHopsAndRetryPath: []

  selectOrgChip: [org: { id: string | null; label: string }]
  'update:teamSearchQuery': [q: string]
  'update:teamSortBy': [sort: TeamDirectorySort]
  clearCategoryFilter: []
  selectTeam: [teamId: string]
  openTeamDetail: [teamId: string]
  exitTeamDetail: []
  retryTeams: []
  retryTeamDetail: []
  'update:highlightBridges': [value: boolean]
}>()

const HOPS_OPTIONS: ReadonlyArray<number> = [1, 2, 3, 4, 5, 6]

const SORT_OPTIONS: ReadonlyArray<{ key: TeamDirectorySort; label: string }> = [
  { key: 'size', label: '按规模' },
  { key: 'papers', label: '按论文' },
  { key: 'bridge', label: '按跨团连接' },
]

// ==================== Ego Computed ====================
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
  const sameOrg = Boolean(
    normalizedCenterAff.value && affKey && affKey === normalizedCenterAff.value,
  )
  return sameOrg ? SAME_ORG_COLOR : CROSS_ORG_COLOR
}

// ==================== Path Computed ====================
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

// ==================== Level 0 Team Directory Computed ====================
const teamPageCount = ref(1)

watch(
  () => [props.teamSearchQuery, props.teamSortBy, props.allTeams.length, props.activeOrgId] as const,
  () => {
    teamPageCount.value = 1
  },
)

const trimmedTeamSearch = computed(() => props.teamSearchQuery.trim())

const filteredSortedTeams = computed<CollaborationTeamSummary[]>(() => {
  const query = trimmedTeamSearch.value.toLowerCase()
  const matchedSet = props.matchedTeamIds ? new Set(props.matchedTeamIds) : null

  let pool = props.allTeams
  if (query) {
    pool = pool.filter((team) => {
      if (matchedSet?.has(team.team_id)) return true
      if (team.title.toLowerCase().includes(query)) return true
      if (team.primary_topic?.name.toLowerCase().includes(query)) return true
      if (team.primary_org?.name.toLowerCase().includes(query)) return true
      return team.leaders.some(
        (leader) =>
          leader.name.toLowerCase().includes(query) ||
          (leader.affiliation ?? '').toLowerCase().includes(query),
      )
    })
  }

  return [...pool].sort((a, b) => {
    if (matchedSet) {
      const aMatch = matchedSet.has(a.team_id) ? 1 : 0
      const bMatch = matchedSet.has(b.team_id) ? 1 : 0
      if (bMatch !== aMatch) return bMatch - aMatch
    }
    if (props.teamSortBy === 'papers') {
      if (b.paper_count !== a.paper_count) return b.paper_count - a.paper_count
      if (b.member_count !== a.member_count) return b.member_count - a.member_count
    } else if (props.teamSortBy === 'bridge') {
      if (b.bridge_degree !== a.bridge_degree) return b.bridge_degree - a.bridge_degree
      if (b.member_count !== a.member_count) return b.member_count - a.member_count
    } else {
      if (b.member_count !== a.member_count) return b.member_count - a.member_count
      if (b.paper_count !== a.paper_count) return b.paper_count - a.paper_count
    }
    return a.team_id.localeCompare(b.team_id)
  })
})

const visibleDirectoryTeams = computed(() =>
  filteredSortedTeams.value.slice(0, teamPageCount.value * PAGE_SIZE),
)

const remainingDirectoryCount = computed(() =>
  Math.max(0, filteredSortedTeams.value.length - visibleDirectoryTeams.value.length),
)

function loadMoreTeams() {
  teamPageCount.value += 1
}

// ==================== Level 1 Team Members Directory ====================
const memberSearchQuery = ref('')
const onlyBridgeMembers = ref(false)
const memberPageCount = ref(1)

watch(
  () => props.activeTeamId,
  () => {
    memberSearchQuery.value = ''
    onlyBridgeMembers.value = false
    memberPageCount.value = 1
  },
)

watch([memberSearchQuery, onlyBridgeMembers], () => {
  memberPageCount.value = 1
})

const bridgeMemberCount = computed(
  () => (props.teamDetail?.nodes ?? []).filter((n) => n.bridge_teams.length > 0).length,
)

const sortedTeamMembers = computed(() => {
  const nodes = props.teamDetail?.nodes ?? []
  return [...nodes].sort((a, b) => {
    if (a.is_leader !== b.is_leader) return a.is_leader ? -1 : 1
    if (b.degree !== a.degree) return b.degree - a.degree
    if (b.paper_count !== a.paper_count) return b.paper_count - a.paper_count
    return a.name.localeCompare(b.name)
  })
})

const filteredTeamMembers = computed(() => {
  const q = memberSearchQuery.value.trim().toLowerCase()
  const onlyBridge = onlyBridgeMembers.value
  if (!q && !onlyBridge) return sortedTeamMembers.value
  return sortedTeamMembers.value.filter((node) => {
    if (onlyBridge && node.bridge_teams.length === 0) return false
    if (!q) return true
    if (node.name.toLowerCase().includes(q)) return true
    if ((node.affiliation ?? '').toLowerCase().includes(q)) return true
    return node.bridge_teams.some((bt) => bt.title.toLowerCase().includes(q))
  })
})

const visibleTeamMembers = computed(() =>
  filteredTeamMembers.value.slice(0, memberPageCount.value * PAGE_SIZE),
)

const remainingTeamMembersCount = computed(() =>
  Math.max(0, filteredTeamMembers.value.length - visibleTeamMembers.value.length),
)

function loadMoreTeamMembers() {
  memberPageCount.value += 1
}

// ==================== Helpers ====================
function onCenterPickerChange(val: ScholarSelection | null) {
  emit('update:centerSelection', val)
  if (val) {
    emit('focusScholar', val)
  }
}

function isRowHighlighted(id: string): boolean {
  return props.highlightedNodeId === id || props.selectedNodeId === id
}

function onEgoLimitRangeInput(event: Event) {
  emit('update:egoLimit', Number((event.target as HTMLInputElement).value))
}
</script>

<template>
  <aside
    class="flex min-h-0 w-full flex-col overflow-hidden bg-surface lg:h-full lg:w-[356px] lg:shrink-0"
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

        <!-- Featured scholar quick chips -->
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

        <!-- Continuous Collaborator Limit Slider + Color Mode -->
        <div class="space-y-2 pt-0.5 text-[11.5px]">
          <div class="flex items-center gap-2">
            <span class="shrink-0 text-ink-muted">合作者上限</span>
            <input
              type="range"
              min="10"
              max="100"
              step="5"
              :value="egoLimit"
              aria-label="合作者人数上限"
              class="h-1.5 min-w-0 flex-1 cursor-pointer accent-brand"
              @input="onEgoLimitRangeInput"
            />
            <span class="w-10 shrink-0 text-right font-semibold text-brand tabular-nums">
              {{ egoLimit }}人
            </span>
          </div>

          <div class="flex items-center justify-between gap-2">
            <span class="text-ink-muted">着色维度</span>
            <div class="inline-flex rounded-[var(--radius-xs)] border border-hairline bg-subtle p-0.5">
              <button
                type="button"
                :class="[
                  'cursor-pointer rounded-[3px] px-2.5 py-0.5 text-[11px] font-medium transition-colors',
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
                  'cursor-pointer rounded-[3px] px-2.5 py-0.5 text-[11px] font-medium transition-colors',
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

        <div class="space-y-2 pt-0.5">
          <div class="flex items-center justify-between gap-2">
            <span class="shrink-0 text-[11.5px] text-ink-muted">最大跳数</span>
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
                {{ hop }}
              </button>
            </div>
          </div>

          <button
            type="button"
            class="btn-primary btn-sm h-[32px] w-full justify-center px-3 text-[12px]"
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

    <!-- ==================== LENS 3: LANDSCAPE — LEVEL 1 TEAM MEMBERS DIRECTORY ==================== -->
    <template v-else-if="activeTeamId !== null">
      <div class="shrink-0 space-y-2.5 border-b border-hairline bg-surface p-3.5">
        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1.5 border-0 bg-transparent p-0 text-[12px] font-medium text-brand hover:underline"
          @click="emit('exitTeamDetail')"
        >
          <ArrowLeft class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span>
            返回全部 {{ formatNumber(teamsData?.total_teams ?? allTeams.length) }} 个团队超图
          </span>
        </button>

        <!-- Current Team Summary -->
        <div
          v-if="teamDetail"
          class="rounded-[var(--radius-sm)] border border-hairline bg-canvas/75 p-2.5"
        >
          <div class="text-[13.5px] font-semibold leading-snug text-ink">
            {{ teamDetail.team.title }}
          </div>
          <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-ink-secondary">
            <span v-if="teamDetail.team.primary_topic" class="tag tag-brand h-[18px] px-1.5 text-[10.5px]">
              {{ teamDetail.team.primary_topic.name }}
            </span>
            <span v-if="teamDetail.team.primary_org" class="truncate text-ink-muted">
              {{ teamDetail.team.primary_org.name }}
            </span>
          </div>
          <div class="mt-1.5 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 border-t border-hairline/80 pt-1.5 text-[11px] text-ink-muted tabular-nums">
            <span><strong class="font-medium text-ink">{{ formatNumber(teamDetail.team.member_count) }}</strong> 位成员</span>
            <span><strong class="font-medium text-ink">{{ formatNumber(teamDetail.team.paper_count) }}</strong> 篇合著</span>
            <span><strong class="font-medium text-ink">{{ formatNumber(teamDetail.team.bridge_degree) }}</strong> 跨团连接</span>
          </div>
          <div
            v-if="teamDetail.truncated"
            class="mt-1.5 rounded bg-subtle px-2 py-1 text-[10.5px] text-ink-secondary tabular-nums"
          >
            已展示核心 {{ formatNumber(teamDetail.displayed_members) }} / {{ formatNumber(teamDetail.team.member_count) }} 位成员
          </div>
        </div>

        <!-- Member Search + Bridge Filter -->
        <div class="relative">
          <Search
            class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-ink-muted"
            aria-hidden="true"
          />
          <input
            v-model="memberSearchQuery"
            type="text"
            placeholder="筛选团队成员姓名、机构或外部团队…"
            aria-label="筛选团队成员"
            class="field-input h-8 min-h-8 pr-7 pl-8 text-[12px]"
          />
          <button
            v-if="memberSearchQuery"
            type="button"
            aria-label="清空成员搜索"
            class="absolute top-1/2 right-1.5 inline-flex h-5 w-5 -translate-y-1/2 cursor-pointer items-center justify-center rounded text-ink-muted hover:text-ink"
            @click="memberSearchQuery = ''"
          >
            <X class="h-3 w-3" />
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
          <button
            type="button"
            :class="[
              'inline-flex cursor-pointer items-center gap-1 rounded-[var(--radius-xs)] border px-2 py-0.5 font-medium transition-colors',
              highlightBridges
                ? 'border-amber-700/35 bg-amber-50 text-amber-900'
                : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
            ]"
            @click="emit('update:highlightBridges', !highlightBridges)"
          >
            <Sparkles class="h-3 w-3" aria-hidden="true" />
            <span>画布高亮桥梁成员</span>
          </button>
          <button
            v-if="bridgeMemberCount > 0"
            type="button"
            :class="[
              'inline-flex cursor-pointer items-center gap-1 rounded-[var(--radius-xs)] border px-2 py-0.5 font-medium tabular-nums transition-colors',
              onlyBridgeMembers
                ? 'border-brand/40 bg-brand-soft text-brand-ink'
                : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
            ]"
            @click="onlyBridgeMembers = !onlyBridgeMembers"
          >
            <span>仅看桥梁 ({{ bridgeMemberCount }})</span>
          </button>
        </div>
      </div>

      <!-- Scrollable Members List -->
      <div class="min-h-0 flex-1 overflow-y-auto p-3.5">
        <div
          v-if="teamDetailError"
          class="mb-3 rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-3 text-[12.5px] text-sem-danger"
          role="alert"
        >
          <p class="m-0">
            {{
              isViewRebuildingError(teamDetailError)
                ? '团队网络视图正在重建，请稍后重试。'
                : teamDetailError.message
            }}
          </p>
          <button
            type="button"
            class="btn-secondary btn-sm mt-2"
            @click="emit('retryTeamDetail')"
          >
            <RefreshCw class="h-3 w-3" />
            <span>重试加载</span>
          </button>
        </div>

        <div
          v-else-if="teamDetailLoading && !teamDetail"
          class="flex items-center justify-center gap-2 py-10 text-[12.5px] text-ink-muted"
          role="status"
        >
          <Loader2 class="h-4 w-4 animate-spin text-brand" />
          <span>正在加载团队成员网络…</span>
        </div>

        <template v-else-if="teamDetail">
          <div class="mb-2 flex items-center justify-between text-[11.5px] font-medium text-ink-muted tabular-nums">
            <span>团队成员目录</span>
            <span>{{ filteredTeamMembers.length }} / {{ teamDetail.nodes.length }} 人</span>
          </div>

          <div v-if="visibleTeamMembers.length" class="space-y-1">
            <div
              v-for="member in visibleTeamMembers"
              :key="member.id"
              :class="[
                'flex items-center justify-between gap-2 rounded-[var(--radius-sm)] px-2 py-2 transition-colors',
                isRowHighlighted(member.id)
                  ? 'bg-brand-soft/65 ring-1 ring-inset ring-brand/25'
                  : 'hover:bg-subtle/75',
              ]"
              @mouseenter="emit('hoverNode', member.id)"
              @mouseleave="emit('hoverNode', null)"
            >
              <button
                type="button"
                class="flex min-w-0 flex-1 cursor-pointer items-start gap-2 border-0 bg-transparent p-0 text-left"
                @click="emit('selectNode', member.id)"
                @dblclick="emit('focusScholar', { id: member.id, name: member.name })"
              >
                <span
                  class="mt-1.5 h-2 w-2 shrink-0 rounded-full"
                  :style="{ backgroundColor: teamDetailColorById[member.id] ?? MINOR_CLUSTER_COLOR }"
                  aria-hidden="true"
                />
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1">
                    <span class="truncate text-[12.5px] font-semibold text-ink">
                      {{ member.name }}
                    </span>
                    <span
                      v-if="member.is_leader"
                      class="tag tag-brand h-[17px] px-1.5 text-[10px]"
                    >
                      带头人
                    </span>
                    <span
                      v-if="member.bridge_teams.length > 0"
                      role="button"
                      tabindex="0"
                      title="点击在画布高亮对外桥梁成员"
                      class="inline-flex h-[17px] cursor-pointer items-center gap-0.5 rounded-[var(--radius-xs)] border border-amber-700/25 bg-amber-50 px-1.5 text-[10px] font-medium text-amber-900 hover:bg-amber-100"
                      @click.stop="emit('update:highlightBridges', true)"
                      @keydown.enter.stop="emit('update:highlightBridges', true)"
                    >
                      <Network class="h-2.5 w-2.5" aria-hidden="true" />
                      <span>跨团 {{ member.bridge_teams.length }}</span>
                    </span>
                  </div>
                  <div class="mt-0.5 truncate text-[11px] text-ink-muted tabular-nums">
                    <template v-if="member.affiliation">{{ member.affiliation }} · </template>
                    内部连接 {{ member.degree }} 人 · {{ member.paper_count }} 篇
                  </div>
                </div>
              </button>

              <button
                type="button"
                class="btn-ghost h-7 w-7 shrink-0 p-0 text-ink-muted hover:text-brand"
                :title="`展开 ${member.name} 的个人合作圈`"
                :aria-label="`展开 ${member.name} 的个人合作圈`"
                @click="emit('focusScholar', { id: member.id, name: member.name })"
              >
                <Target class="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            </div>

            <div v-if="remainingTeamMembersCount > 0" class="pt-2 text-center">
              <button
                type="button"
                class="btn-secondary btn-sm w-full justify-center text-[11.5px] tabular-nums"
                @click="loadMoreTeamMembers"
              >
                加载更多（剩余 {{ formatNumber(remainingTeamMembersCount) }} 位成员）
              </button>
            </div>
          </div>

          <p v-else class="py-8 text-center text-[12px] text-ink-muted">
            没有符合筛选条件的团队成员。
          </p>
        </template>
      </div>
    </template>

    <!-- ==================== LENS 3: LANDSCAPE — LEVEL 0 FULL TEAM DIRECTORY ==================== -->
    <template v-else>
      <div class="shrink-0 space-y-2.5 border-b border-hairline bg-surface p-3.5">
        <!-- Full-library Team & Member Search Input -->
        <div class="relative">
          <Search
            class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-ink-muted"
            aria-hidden="true"
          />
          <input
            :value="teamSearchQuery"
            type="text"
            maxlength="100"
            placeholder="搜索团队、带头人、任意成员、学科或机构…"
            aria-label="搜索研究团队或任意成员"
            class="field-input h-8.5 min-h-8.5 pr-8 pl-8 text-[12px]"
            @input="emit('update:teamSearchQuery', ($event.target as HTMLInputElement).value)"
          />
          <Loader2
            v-if="teamSearchLoading"
            class="absolute top-1/2 right-2.5 h-3.5 w-3.5 -translate-y-1/2 animate-spin text-brand"
            aria-label="正在全库检索团队"
          />
          <button
            v-else-if="teamSearchQuery"
            type="button"
            aria-label="清空团队搜索"
            class="absolute top-1/2 right-1.5 inline-flex h-5 w-5 -translate-y-1/2 cursor-pointer items-center justify-center rounded text-ink-muted hover:text-ink"
            @click="emit('update:teamSearchQuery', '')"
          >
            <X class="h-3 w-3" />
          </button>
        </div>

        <!-- Sort Selector -->
        <div class="flex items-center justify-between gap-2">
          <span class="text-[11.5px] font-medium text-ink-muted">目录排序</span>
          <div
            class="inline-flex rounded-[var(--radius-xs)] border border-hairline bg-subtle p-0.5"
            role="radiogroup"
            aria-label="团队目录排序方式"
          >
            <button
              v-for="opt in SORT_OPTIONS"
              :key="opt.key"
              type="button"
              role="radio"
              :aria-checked="teamSortBy === opt.key"
              :class="[
                'cursor-pointer rounded-[3px] px-2 py-0.5 text-[11px] font-medium transition-colors',
                teamSortBy === opt.key
                  ? 'bg-surface text-brand shadow-xs'
                  : 'text-ink-secondary hover:text-ink',
              ]"
              @click="emit('update:teamSortBy', opt.key)"
            >
              {{ opt.label }}
            </button>
          </div>
        </div>

        <!-- Popular Institution Quick Chips -->
        <div v-if="popularOrgs.length" class="space-y-1">
          <div class="text-[11px] font-medium text-ink-muted">热门机构快捷切换</div>
          <div class="flex flex-wrap gap-1">
            <button
              type="button"
              :class="[
                'cursor-pointer rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11px] transition-colors',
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
                'max-w-[144px] cursor-pointer truncate rounded-[var(--radius-xs)] border px-2 py-0.5 text-[11px] transition-colors',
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

      <!-- Scrollable Full Team Directory -->
      <div class="min-h-0 flex-1 overflow-y-auto p-3.5">
        <div
          v-if="teamsError"
          class="mb-3 rounded-[var(--radius-sm)] border border-sem-danger/30 bg-sem-danger-bg p-3 text-[12.5px] text-sem-danger"
          role="alert"
        >
          <p class="m-0">
            {{
              isViewRebuildingError(teamsError)
                ? '团队超图视图正在同步更新，请稍后重试。'
                : teamsError.message
            }}
          </p>
          <button
            type="button"
            class="btn-secondary btn-sm mt-2"
            @click="emit('retryTeams')"
          >
            <RefreshCw class="h-3 w-3" />
            <span>重试加载</span>
          </button>
        </div>

        <!-- Active Legend Category Pill -->
        <div
          v-if="activeCategoryKey"
          class="mb-2.5 flex items-center justify-between gap-2 rounded-[var(--radius-sm)] border border-brand/30 bg-brand-soft/60 px-2.5 py-1.5 text-[11.5px] text-brand-ink"
        >
          <span class="truncate">图例聚焦：<strong>{{ activeCategoryLabel }}</strong></span>
          <button
            type="button"
            class="shrink-0 cursor-pointer border-0 bg-transparent p-0 text-[11px] font-medium text-brand hover:underline"
            @click="emit('clearCategoryFilter')"
          >
            恢复全部
          </button>
        </div>

        <!-- Directory Status Bar -->
        <div
          v-if="teamsData || allTeams.length"
          class="mb-2 flex items-center justify-between gap-2 text-[11.5px] tabular-nums"
        >
          <span v-if="trimmedTeamSearch" class="font-medium text-brand">
            命中 {{ formatNumber(filteredSortedTeams.length) }} 个团队
          </span>
          <span v-else class="font-semibold text-ink">
            全量团队目录（{{ formatNumber(teamsData?.total_teams ?? allTeams.length) }}）
          </span>
          <span class="text-[11px] text-ink-muted">
            画布显示 {{ formatNumber(visibleTeamIdSet.size) }}
          </span>
        </div>

        <!-- Paginated Team Rows -->
        <div v-if="visibleDirectoryTeams.length" class="space-y-1">
          <div
            v-for="team in visibleDirectoryTeams"
            :key="team.team_id"
            :class="[
              'group flex items-center gap-1.5 rounded-[var(--radius-sm)] border px-2 py-2 transition-colors',
              isRowHighlighted(team.team_id)
                ? 'border-brand/35 bg-brand-soft/65'
                : 'border-transparent hover:border-hairline hover:bg-subtle/75',
            ]"
            @mouseenter="emit('hoverNode', team.team_id)"
            @mouseleave="emit('hoverNode', null)"
          >
            <button
              type="button"
              class="flex min-w-0 flex-1 cursor-pointer items-start gap-2 border-0 bg-transparent p-0 text-left"
              :title="`单击定位 ${team.title}，双击展开团队内部网络`"
              @click="emit('selectTeam', team.team_id)"
              @dblclick="emit('openTeamDetail', team.team_id)"
            >
              <span
                class="mt-1.5 h-2.5 w-2.5 shrink-0 rounded-full"
                :style="{ backgroundColor: teamColorById[team.team_id] ?? MINOR_CLUSTER_COLOR }"
                aria-hidden="true"
              />
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5">
                  <span class="truncate text-[12.5px] font-semibold text-ink">
                    {{ team.title }}
                  </span>
                  <span
                    v-if="!visibleTeamIdSet.has(team.team_id)"
                    class="shrink-0 rounded bg-subtle px-1 py-0 text-[10px] text-ink-muted"
                    title="当前画布阈值已折叠，点击自动置顶并飞镜定位"
                  >
                    已折叠
                  </span>
                </div>
                <div class="mt-0.5 truncate text-[11px] text-ink-secondary">
                  <template v-if="team.primary_topic">{{ team.primary_topic.name }}</template>
                  <template v-if="team.primary_topic && team.primary_org"> · </template>
                  <template v-if="team.primary_org">{{ team.primary_org.name }}</template>
                  <template v-if="!team.primary_topic && !team.primary_org">多学科协作团队</template>
                </div>
                <div class="mt-0.5 text-[10.5px] text-ink-muted tabular-nums">
                  {{ formatNumber(team.member_count) }} 人 ·
                  {{ formatNumber(team.paper_count) }} 篇 ·
                  {{ formatNumber(team.bridge_degree) }} 跨团
                </div>
              </div>
            </button>

            <button
              type="button"
              class="btn-ghost h-7 w-7 shrink-0 p-0 text-ink-muted hover:bg-surface hover:text-brand"
              :title="`展开 ${team.title} 内部学者网络`"
              :aria-label="`展开 ${team.title} 内部学者网络`"
              @click.stop="emit('openTeamDetail', team.team_id)"
            >
              <ChevronRight class="h-4 w-4" aria-hidden="true" />
            </button>
          </div>

          <!-- Load More Button -->
          <div v-if="remainingDirectoryCount > 0" class="pt-2 text-center">
            <button
              type="button"
              class="btn-secondary btn-sm w-full justify-center text-[11.5px] tabular-nums"
              @click="loadMoreTeams"
            >
              加载更多（剩余 {{ formatNumber(remainingDirectoryCount) }} 个团队）
            </button>
          </div>
        </div>

        <div
          v-else-if="teamsLoading"
          class="flex items-center justify-center gap-2 py-10 text-[12.5px] text-ink-muted"
          role="status"
        >
          <Loader2 class="h-4 w-4 animate-spin text-brand" />
          <span>正在加载研究团队超图…</span>
        </div>

        <p
          v-else-if="!teamsError && trimmedTeamSearch"
          class="py-8 text-center text-[12.5px] text-ink-muted"
        >
          未找到与「{{ trimmedTeamSearch }}」匹配的研究团队或成员。
        </p>

        <p v-else-if="!teamsError" class="py-8 text-center text-[12.5px] text-ink-muted">
          当前筛选切片暂无达到成团条件的合作团队。
        </p>
      </div>
    </template>
  </aside>
</template>
