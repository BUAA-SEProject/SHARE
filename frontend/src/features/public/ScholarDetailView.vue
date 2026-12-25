<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  ArrowLeft,
  BadgeCheck,
  FileEdit,
  GitMerge,
  Network,
  ScrollText,
  ShieldAlert,
  ShieldCheck,
  UserCheck,
  Users,
} from '@lucide/vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import LoadingBar from '../../shared/ui/LoadingBar.vue'
import { useScopeStore } from '../../shared/scope'
import { useConsoleSession } from '../console/session'
import {
  PublicApiError,
  getScholar,
  getScholarCollaboration,
  loadTopicCatalog,
  searchScholarAchievements,
} from './public-api'
import { isCursorError, isNotFoundError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  achievementTypeOrder,
  formatBilingualScholarName,
  formatGroupedOrganizations,
  formatNumber,
  formatYear,
} from './public-format'
import type {
  AchievementSummary,
  AchievementType,
  DataScope,
  ScholarCollaborationGraph,
  ScholarDetailResponse,
  SearchQuery,
  TopicOption,
} from './public-types'

const route = useRoute()
const router = useRouter()
const scopeStore = useScopeStore()
const consoleSession = useConsoleSession()

const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const response = ref<ScholarDetailResponse | null>(null)
const topics = ref<TopicOption[]>([])
const topCollaborators = ref<ScholarCollaborationGraph['collaborators']>([])
const collaboratorCount = ref(0)
const collaboratorHasMore = ref(false)
const workFilter = ref('')

const achievements = ref<AchievementSummary[]>([])
const achievementsLoading = ref(false)
const achievementsLoadingMore = ref(false)
const achievementsError = ref<PublicApiError | null>(null)
const overallAchievementsTotal = ref<number | null>(null)
const achievementsTotal = ref(0)
const achievementsNextCursor = ref<string | null>(null)
const activeType = ref<AchievementType | ''>('')
let scholarRequest = 0
let achievementRequest = 0
let scholarAbortController: AbortController | null = null
let achievementAbortController: AbortController | null = null

function resolveScope(value: unknown): DataScope {
  if (value === 'simulated' || value === 'mixed' || value === 'real') return value
  return scopeStore.dataScope
}

const scholarId = computed(() => String(route.params.id ?? ''))
const dataScope = computed(() => resolveScope(route.query.data_scope))
const scholar = computed(() => response.value?.scholar ?? null)
const topicsById = computed(() => new Map(topics.value.map((topic) => [topic.id, topic])))
const scholarTopics = computed(() =>
  (scholar.value?.topic_ids ?? [])
    .map((id) => {
      const topic = topicsById.value.get(id)
      return topic ? { id, name: topic.name } : null
    })
    .filter((t): t is { id: string; name: string } => t !== null),
)

const typeChoices: Array<{ value: AchievementType | ''; label: string }> = [
  { value: '', label: '全部' },
  ...achievementTypeOrder.map((type) => ({ value: type, label: achievementTypeLabels[type] })),
]

const personalAffiliations = computed(() => {
  const direct = scholar.value?.affiliations ?? []
  return direct.map((item) => {
    const span =
      item.year_from && item.year_to
        ? item.year_from === item.year_to
          ? `${item.year_from} 年`
          : `${item.year_from}–${item.year_to} 年`
        : item.year_from
          ? `${item.year_from} 年起`
          : ''
    return {
      id: item.organization_id,
      name: item.name,
      tooltip: span ? `收录成果年份：${span}` : undefined,
    }
  })
})

const filteredAchievements = computed(() => {
  const needle = workFilter.value.trim().toLowerCase()
  if (!needle) return achievements.value
  return achievements.value.filter((item) => {
    const yearMatch = item.statistical_year ? String(item.statistical_year).includes(needle) : false
    const titleMatch = item.title.toLowerCase().includes(needle)
    const authorMatch = item.authors_display.some((a) => a.toLowerCase().includes(needle))
    return yearMatch || titleMatch || authorMatch
  })
})

function goBack() {
  if (window.history.length > 1) {
    router.back()
  } else {
    void router.push({ name: 'public-home', query: { mode: 'scholar' } })
  }
}

function claimLink(id: string, dispute = false) {
  const name = scholar.value ? formatBilingualScholarName(scholar.value.name, scholar.value.aliases).primary : ''
  return {
    path: '/console/claims/new',
    query: {
      scholar_id: id,
      ...(name ? { scholar_name: name } : {}),
      ...(dispute ? { mode: 'dispute' } : {}),
    },
  }
}

function typeLabel(type: string): string {
  return achievementTypeLabels[type as AchievementType] ?? type
}

function organizationSummary(roles: Record<string, unknown>[]): string {
  return formatGroupedOrganizations(roles, 5, true)
}

function formatWorkAuthors(authors: string[]): Array<{ name: string; isSelf: boolean }> {
  const selfName = scholar.value?.name?.trim().toLowerCase() ?? ''
  const aliases = new Set(
    [selfName, ...(scholar.value?.aliases ?? []).map((a) => a.trim().toLowerCase())].filter(Boolean),
  )
  return authors.slice(0, 10).map((name) => ({
    name,
    isSelf: aliases.has(name.trim().toLowerCase()),
  }))
}

async function loadTopics() {
  try {
    topics.value = await loadTopicCatalog()
  } catch {
    // Non-blocking
  }
}

async function loadCollaboratorsPreview(id: string, sequence: number, signal?: AbortSignal) {
  try {
    const res = await getScholarCollaboration(id, { limit: 12 }, signal)
    if (signal?.aborted || sequence !== scholarRequest) return
    collaboratorHasMore.value = res.collaborators.length > 10
    collaboratorCount.value = Math.min(res.collaborators.length, 10)
    topCollaborators.value = res.collaborators.slice(0, 6)
  } catch {
    if (signal?.aborted) return
    if (sequence === scholarRequest) {
      topCollaborators.value = []
      collaboratorCount.value = 0
      collaboratorHasMore.value = false
    }
  }
}

async function loadAchievements(reset: boolean, externalSignal?: AbortSignal) {
  if (!scholarId.value) return
  if (!reset && !achievementsNextCursor.value) return
  if (!externalSignal) {
    achievementAbortController?.abort()
    achievementAbortController = new AbortController()
  }
  const signal = externalSignal ?? achievementAbortController?.signal
  const sequence = ++achievementRequest
  if (reset) {
    achievementsLoading.value = true
    achievementsError.value = null
    achievements.value = []
    achievementsTotal.value = 0
    achievementsNextCursor.value = null
  } else {
    achievementsLoadingMore.value = true
    achievementsError.value = null
  }
  const query: SearchQuery = {
    mode: 'achievement',
    q: '',
    data_scope: dataScope.value,
    sort: 'time',
    page_size: 20,
  }
  if (activeType.value) query.types = [activeType.value]
  if (!reset && achievementsNextCursor.value) query.cursor = achievementsNextCursor.value
  try {
    const page = await searchScholarAchievements(scholarId.value, query, signal)
    if (signal?.aborted || sequence !== achievementRequest) return
    achievements.value = reset ? page.results : [...achievements.value, ...page.results]
    achievementsTotal.value = page.total
    if (activeType.value === '') {
      overallAchievementsTotal.value = page.total
    }
    achievementsNextCursor.value = page.next_cursor
  } catch (cause) {
    if (signal?.aborted || sequence !== achievementRequest) return
    achievementsError.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
  } finally {
    if (sequence === achievementRequest) {
      achievementsLoading.value = false
      achievementsLoadingMore.value = false
    }
  }
}

async function load() {
  scholarAbortController?.abort()
  achievementAbortController?.abort()
  const controller = new AbortController()
  scholarAbortController = controller
  const sequence = ++scholarRequest
  const currentId = scholarId.value
  loading.value = true
  error.value = null
  response.value = null
  activeType.value = ''
  workFilter.value = ''
  achievementsError.value = null
  achievements.value = []
  overallAchievementsTotal.value = null
  achievementsTotal.value = 0
  achievementsNextCursor.value = null
  topCollaborators.value = []
  collaboratorCount.value = 0
  collaboratorHasMore.value = false
  try {
    // 并行拉取学者详情、领域目录、Top 合作者预览与首屏成果，彻底消除串行瀑布。
    void loadTopics()
    const collabPromise = loadCollaboratorsPreview(currentId, sequence, controller.signal)
    const worksPromise = loadAchievements(true, controller.signal)
    const next = await getScholar(currentId, dataScope.value, controller.signal)
    if (controller.signal.aborted || sequence !== scholarRequest) return
    response.value = next
    if (next.kind === 'detail' && next.scholar) {
      await Promise.allSettled([collabPromise, worksPromise])
    } else {
      controller.abort()
    }
  } catch (cause) {
    if (controller.signal.aborted || sequence !== scholarRequest) return
    response.value = null
    error.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
  } finally {
    if (sequence === scholarRequest) loading.value = false
  }
}

function changeType(type: AchievementType | '') {
  if (activeType.value === type || achievementsLoading.value) return
  activeType.value = type
  void loadAchievements(true)
}

function retryAchievements() {
  void loadAchievements(!achievementsNextCursor.value || isCursorError(achievementsError.value))
}

watch([scholarId, dataScope], () => void load(), { immediate: true })

onBeforeUnmount(() => {
  scholarAbortController?.abort()
  achievementAbortController?.abort()
})
</script>

<template>
  <div class="mx-auto max-w-[1180px] space-y-4">
    <!-- Smart Back Breadcrumb -->
    <nav class="flex items-center gap-2 text-[12.5px] text-ink-muted" aria-label="面包屑">
      <button
        type="button"
        class="inline-flex cursor-pointer items-center gap-1 border-0 bg-transparent p-0 text-[12.5px] text-ink-secondary hover:text-brand"
        @click="goBack"
      >
        <ArrowLeft class="h-3.5 w-3.5" />
        <span>返回</span>
      </button>
      <span aria-hidden="true">/</span>
      <span>学者主页</span>
    </nav>

    <div
      v-if="loading"
      class="space-y-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-6"
      role="status"
    >
      <div class="h-7 w-1/3 animate-pulse rounded bg-subtle" />
      <div class="h-4 w-2/3 animate-pulse rounded bg-subtle" />
    </div>

    <section
      v-else-if="error"
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-8 text-center"
      role="alert"
    >
      <template v-if="isNotFoundError(error)">
        <h1 class="m-0 text-[19px] font-semibold text-ink">未找到该学者主页</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">该学者可能已合并、隐藏或链接有误。</p>
        <div class="mt-5">
          <RouterLink class="btn-secondary" :to="{ name: 'public-home', query: { mode: 'scholar' } }">
            返回学者检索
          </RouterLink>
        </div>
      </template>
      <template v-else>
        <h1 class="m-0 text-[18px] font-semibold text-sem-danger">学者主页加载失败</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">{{ userFacingError(error) }}</p>
        <div class="mt-4 flex justify-center gap-2">
          <button class="btn-primary" type="button" @click="load">重试</button>
          <RouterLink class="btn-secondary" :to="{ name: 'public-home' }">返回首页</RouterLink>
        </div>
      </template>
    </section>

    <template v-else-if="response">
      <!-- Merged Scholar Notice -->
      <section
        v-if="response.kind === 'merged'"
        class="rounded-[var(--radius-md)] border border-sem-info/30 bg-surface p-6"
      >
        <span class="tag tag-info">已合并</span>
        <h1 class="mt-2 mb-0 text-[19px] font-semibold text-ink">该学者主页已合并</h1>
        <p class="mt-2 mb-4 text-[13.5px] text-ink-secondary" role="status">
          {{ response.public_message || '请前往合并后的学者主页查看完整成果。' }}
        </p>
        <div class="flex flex-wrap gap-2 border-t border-hairline pt-4">
          <RouterLink
            v-for="replacement in response.replacement_ids"
            :key="replacement"
            class="btn-primary btn-sm"
            :to="{ name: 'scholar-detail', params: { id: replacement } }"
          >
            前往合并后的主页
          </RouterLink>
        </div>
      </section>

      <!-- Scholar Profile Layout -->
      <template v-else-if="scholar">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-[minmax(0,1fr)_300px]">
          <div class="min-w-0 space-y-5">
            <!-- Compact Profile Hero -->
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface">
              <div class="px-6 py-5">
                <div class="flex flex-wrap items-start justify-between gap-3">
                  <div class="min-w-0">
                    <div class="flex flex-wrap items-baseline gap-2">
                      <h1 class="m-0 text-[24px] font-semibold tracking-tight text-ink">
                        {{ formatBilingualScholarName(scholar.name, scholar.aliases).primary }}
                      </h1>
                      <span
                        v-if="formatBilingualScholarName(scholar.name, scholar.aliases).secondary"
                        class="text-[15px] font-normal text-ink-muted"
                      >
                        {{ formatBilingualScholarName(scholar.name, scholar.aliases).secondary }}
                      </span>
                      <span v-if="scholar.claim_state === 'claimed'" class="tag tag-success">
                        <BadgeCheck class="h-3 w-3" />
                        <span>已认证</span>
                      </span>
                    </div>

                    <p
                      v-if="formatBilingualScholarName(scholar.name, scholar.aliases).remainingAliases.length"
                      class="mt-1 mb-0 text-[13px] text-ink-muted"
                    >
                      {{ formatBilingualScholarName(scholar.name, scholar.aliases).remainingAliases.join(' · ') }}
                    </p>
                  </div>

                  <div class="flex shrink-0 flex-wrap items-center gap-2">
                    <RouterLink
                      class="btn-primary btn-sm"
                      :to="{
                        name: 'coauthor',
                        query: { scholar_id: scholar.id, scholar_name: scholar.name },
                      }"
                    >
                      <Network class="h-3.5 w-3.5" />
                      <span>合作网络</span>
                    </RouterLink>
                    <RouterLink
                      v-if="scholar.claim_state !== 'claimed'"
                      class="btn-secondary btn-sm"
                      :to="claimLink(scholar.id)"
                    >
                      <UserCheck class="h-3.5 w-3.5" />
                      <span>认领主页</span>
                    </RouterLink>
                  </div>
                </div>

                <!-- Affiliations -->
                <div
                  v-if="personalAffiliations.length"
                  class="mt-3 flex flex-wrap gap-1.5"
                  aria-label="所属机构"
                >
                  <component
                    :is="org.id ? RouterLink : 'span'"
                    v-for="org in personalAffiliations.slice(0, 6)"
                    :key="org.id ?? org.name"
                    :title="org.tooltip"
                    v-bind="
                      org.id
                        ? { to: { name: 'public-home', query: { organization_id: org.id, organization_name: org.name } } }
                        : {}
                    "
                    class="rounded-[var(--radius-xs)] border border-hairline bg-canvas px-2 py-0.5 text-[12px] text-ink-secondary no-underline hover:border-brand/40 hover:text-brand"
                  >
                    {{ org.name }}
                  </component>
                </div>

                <!-- Compact Profile Stats Strip -->
                <div class="mt-4 flex flex-wrap items-center gap-5 border-t border-hairline/70 pt-3.5 text-[13px]">
                  <div class="flex items-baseline gap-1.5">
                    <span class="text-[18px] font-semibold text-brand tabular-nums">
                      {{ formatNumber(overallAchievementsTotal ?? achievementsTotal) }}
                    </span>
                    <span class="text-[12.5px] text-ink-muted">项成果</span>
                  </div>
                  <div v-if="collaboratorCount > 0" class="flex items-baseline gap-1.5">
                    <span class="text-[18px] font-semibold text-ink tabular-nums">
                      {{ collaboratorCount }}{{ collaboratorHasMore ? '+' : '' }}
                    </span>
                    <span class="text-[12.5px] text-ink-muted">位合作者</span>
                  </div>
                </div>
              </div>

              <!-- Only render Bio / Topics if actually populated -->
              <div
                v-if="scholar.biography || scholarTopics.length"
                class="space-y-3 border-t border-hairline px-6 py-4"
              >
                <p v-if="scholar.biography" class="m-0 text-[13.5px] leading-relaxed text-ink-secondary">
                  {{ scholar.biography }}
                </p>

                <div v-if="scholarTopics.length" class="flex flex-wrap gap-1.5">
                  <RouterLink
                    v-for="topic in scholarTopics"
                    :key="topic.id"
                    :to="{ name: 'public-home', query: { topic_id: topic.id, topic_name: topic.name } }"
                    class="tag tag-neutral no-underline hover:bg-brand-soft hover:text-brand-ink"
                  >
                    {{ topic.name }}
                  </RouterLink>
                </div>
              </div>
            </section>

            <!-- Scholar Achievements Stream -->
            <section class="relative overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
              <LoadingBar
                :active="achievementsLoading || achievementsLoadingMore"
                label="正在加载学者成果"
                class="absolute inset-x-0 top-0"
              />
              <div class="mb-4 flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
                <div class="flex items-baseline gap-2">
                  <h2 class="m-0 text-[15px] font-semibold text-ink">学术成果</h2>
                  <span class="text-[12.5px] text-ink-muted tabular-nums">
                    {{ formatNumber(achievementsTotal) }} 项
                  </span>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  <input
                    v-if="achievements.length > 3"
                    v-model="workFilter"
                    type="search"
                    placeholder="页内筛选题名/年份…"
                    aria-label="页内筛选该学者成果"
                    class="field-input h-[30px] w-[170px] text-[12px]"
                  />
                  <div
                    class="inline-flex rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
                    role="group"
                    aria-label="按成果类型筛选"
                  >
                    <button
                      v-for="choice in typeChoices"
                      :key="choice.value || 'all'"
                      type="button"
                      :aria-pressed="activeType === choice.value"
                      :disabled="achievementsLoading"
                      :class="[
                        'cursor-pointer rounded-[4px] px-2.5 py-1 text-[12px] font-medium transition-colors',
                        activeType === choice.value
                          ? 'bg-surface text-brand shadow-xs'
                          : 'text-ink-secondary hover:text-ink',
                      ]"
                      @click="changeType(choice.value)"
                    >
                      {{ choice.label }}
                    </button>
                  </div>
                </div>
              </div>

              <div v-if="achievementsLoading" class="space-y-3" role="status">
                <div v-for="n in 3" :key="n" class="h-16 animate-pulse rounded bg-subtle" />
              </div>

              <div
                v-else-if="achievementsError"
                class="rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg p-4 text-[13px] text-sem-danger"
                role="alert"
              >
                <p class="m-0">{{ userFacingError(achievementsError) }}</p>
                <button class="btn-primary btn-sm mt-2.5" type="button" @click="retryAchievements">
                  重试
                </button>
              </div>

              <template v-else>
                <div v-if="filteredAchievements.length" class="divide-y divide-hairline">
                  <article
                    v-for="item in filteredAchievements"
                    :key="item.id"
                    class="public-result-card py-3.5 first:pt-0"
                  >
                    <div class="mb-1 flex flex-wrap items-center gap-2 text-[12px]">
                      <span class="tag tag-brand">{{ typeLabel(item.type) }}</span>
                      <span class="font-mono text-ink-muted tabular-nums">
                        {{ formatYear(item.statistical_year) }}
                      </span>
                    </div>

                    <h3 class="m-0 text-[15px] font-semibold leading-snug text-ink">
                      <RouterLink
                        :to="{ name: 'work-detail', params: { id: item.id } }"
                        class="text-ink no-underline hover:text-brand hover:underline"
                      >
                        {{ item.title }}
                      </RouterLink>
                    </h3>

                    <p v-if="item.authors_display.length" class="mt-1 mb-0 text-[13px] text-ink-secondary">
                      <template
                        v-for="(author, aIdx) in formatWorkAuthors(item.authors_display)"
                        :key="`${item.id}-a-${aIdx}`"
                      >
                        <strong v-if="author.isSelf" class="font-semibold text-ink">{{ author.name }}</strong>
                        <span v-else>{{ author.name }}</span>
                        <span v-if="aIdx + 1 < Math.min(10, item.authors_display.length)">、</span>
                      </template>
                      <span v-if="item.authors_display.length > 10" class="text-ink-muted">
                        等 {{ item.authors_display.length }} 位作者
                      </span>
                    </p>

                    <p
                      v-if="item.organization_roles.length"
                      class="mt-0.5 mb-0 text-[12px] text-ink-muted"
                    >
                      {{ organizationSummary(item.organization_roles) }}
                    </p>
                  </article>
                </div>

                <EmptyState
                  v-else-if="!achievementsNextCursor"
                  title="暂无该类型成果"
                  description="可切换上方类型查看该学者的其他成果。"
                />

                <div
                  v-if="achievementsNextCursor"
                  class="mt-4 flex items-center justify-between border-t border-hairline pt-3"
                >
                  <span class="text-[12.5px] text-ink-muted tabular-nums">
                    已显示 {{ achievements.length }} / {{ formatNumber(achievementsTotal) }}
                  </span>
                  <button
                    class="btn-secondary btn-sm"
                    type="button"
                    :disabled="achievementsLoadingMore"
                    @click="loadAchievements(false)"
                  >
                    {{ achievementsLoadingMore ? '加载中…' : '加载更多' }}
                  </button>
                </div>
              </template>
            </section>
          </div>

          <!-- Sticky Right Sidebar: Top Collaborators + Compact Actions -->
          <aside class="space-y-4 lg:sticky lg:top-[68px] lg:self-start">
            <section
              v-if="topCollaborators.length"
              class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4"
            >
              <div class="mb-2.5 flex items-center justify-between">
                <h2 class="m-0 flex items-center gap-1.5 text-[13.5px] font-semibold text-ink">
                  <Users class="h-3.5 w-3.5 text-brand" />
                  <span>高频合作者</span>
                </h2>
                <RouterLink
                  :to="{ name: 'coauthor', query: { scholar_id: scholar.id, scholar_name: scholar.name } }"
                  class="text-[12px] font-medium text-brand no-underline hover:underline"
                >
                  展开图谱
                </RouterLink>
              </div>
              <div class="divide-y divide-hairline/70">
                <RouterLink
                  v-for="col in topCollaborators"
                  :key="col.scholar_id"
                  :to="{ name: 'scholar-detail', params: { id: col.scholar_id } }"
                  class="flex items-center justify-between gap-2 py-2 no-underline transition-colors first:pt-0 last:pb-0 hover:text-brand"
                >
                  <div class="min-w-0">
                    <div class="truncate text-[13px] font-medium text-ink">{{ col.name }}</div>
                    <div v-if="col.affiliation" class="truncate text-[11.5px] text-ink-muted">
                      {{ col.affiliation }}
                    </div>
                  </div>
                  <span class="shrink-0 font-mono text-[11.5px] text-brand tabular-nums">
                    {{ col.collaboration_count }} 篇
                  </span>
                </RouterLink>
              </div>
            </section>

            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-2.5 text-[13.5px] font-semibold text-ink">门户服务</h2>
              <div class="grid gap-1.5">
                <RouterLink
                  v-if="scholar.claim_state === 'claimed'"
                  class="btn-secondary w-full justify-start"
                  :to="claimLink(scholar.id, true)"
                >
                  <UserCheck class="h-3.5 w-3.5 text-ink-muted" />
                  <span>归属申诉</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{ name: 'console-submissions', query: { tab: 'privacy', scholar_id: scholar.id } }"
                >
                  <ShieldAlert class="h-3.5 w-3.5 text-ink-muted" />
                  <span>信息异议与撤下</span>
                </RouterLink>
              </div>
            </section>

            <section
              v-if="consoleSession.isAdmin"
              class="rounded-[var(--radius-md)] border border-brand/30 bg-brand-soft/45 p-4"
            >
              <h2 class="m-0 mb-2.5 flex items-center gap-1.5 text-[13px] font-semibold text-brand-ink">
                <ShieldCheck class="h-4 w-4" />
                <span>管理员操作</span>
              </h2>
              <div class="grid grid-cols-2 gap-1.5">
                <RouterLink
                  class="btn-secondary btn-sm justify-start"
                  :to="{
                    path: '/console/admin/governance',
                    query: { action: 'merge', target_type: 'scholar', target_id: scholar.id },
                  }"
                >
                  <GitMerge class="h-3 w-3" />
                  <span>合并学者</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary btn-sm justify-start"
                  :to="{
                    path: '/console/admin/governance',
                    query: { action: 'override', target_type: 'scholar', target_id: scholar.id },
                  }"
                >
                  <FileEdit class="h-3 w-3" />
                  <span>字段覆写</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary btn-sm justify-start"
                  :to="{ path: '/console/admin/audit', query: { target_id: scholar.id } }"
                >
                  <ScrollText class="h-3 w-3" />
                  <span>审计记录</span>
                </RouterLink>
              </div>
            </section>
          </aside>
        </div>
      </template>

      <EmptyState v-else title="主页暂不可用" description="请稍后重试。" />
    </template>
  </div>
</template>
