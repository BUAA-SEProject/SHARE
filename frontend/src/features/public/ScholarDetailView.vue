<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  ArrowLeft,
  BadgeCheck,
  BarChart3,
  FileEdit,
  GitMerge,
  Network,
  ScrollText,
  ShieldAlert,
  ShieldCheck,
  UserCheck,
} from '@lucide/vue'
import CopyChip from '../../shared/ui/CopyChip.vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import { useScopeStore } from '../../shared/scope'
import { useConsoleSession } from '../console/session'
import {
  PublicApiError,
  getScholar,
  loadTopicCatalog,
  searchScholarAchievements,
} from './public-api'
import { isCursorError, isNotFoundError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  achievementTypeOrder,
  dataScopeLabels,
  formatDateTime,
  formatGroupedOrganizations,
  formatNumber,
  formatSourceName,
  formatYear,
  missingFieldLabels,
  shortUuid,
  topicSystemLabels,
} from './public-format'
import type {
  AchievementSummary,
  AchievementType,
  DataScope,
  ScholarDetailResponse,
  SearchQuery,
  TopicOption,
} from './public-types'

const route = useRoute()
const scopeStore = useScopeStore()
const consoleSession = useConsoleSession()

const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const response = ref<ScholarDetailResponse | null>(null)
const topics = ref<TopicOption[]>([])
const topicsLoading = ref(false)
const topicsError = ref('')

const achievements = ref<AchievementSummary[]>([])
const achievementsLoading = ref(false)
const achievementsLoadingMore = ref(false)
const achievementsError = ref<PublicApiError | null>(null)
const achievementsTotal = ref(0)
const achievementsNextCursor = ref<string | null>(null)
const removedInLoadedPages = ref(0)
const activeType = ref<AchievementType | ''>('')
let scholarRequest = 0
let achievementRequest = 0

function resolveScope(value: unknown): DataScope {
  if (value === 'simulated' || value === 'mixed' || value === 'real') return value
  return scopeStore.dataScope
}

const scholarId = computed(() => String(route.params.id ?? ''))
const dataScope = computed(() => resolveScope(route.query.data_scope))
const scholar = computed(() => response.value?.scholar ?? null)
const topicsById = computed(() => new Map(topics.value.map((topic) => [topic.id, topic])))
const scholarTopics = computed(() =>
  (scholar.value?.topic_ids ?? []).map((id) => {
    const topic = topicsById.value.get(id)
    return {
      id,
      name: topic?.name ?? shortUuid(id),
      meta: topic ? `${topicSystemLabels[topic.system]} · ${topic.code}` : '领域名称暂不可用',
    }
  }),
)
const typeChoices: Array<{ value: AchievementType | ''; label: string }> = [
  { value: '', label: '全部' },
  ...achievementTypeOrder.map((type) => ({ value: type, label: achievementTypeLabels[type] })),
]
const visibilityAdjusted = computed(() => removedInLoadedPages.value > 0)
const knownAffiliations = computed(() => {
  const seen = new Set<string>()
  const names: string[] = []
  for (const item of achievements.value) {
    for (const role of item.organization_roles ?? []) {
      const orgName = typeof role.name === 'string' ? role.name.trim() : ''
      if (orgName && !seen.has(orgName)) {
        seen.add(orgName)
        names.push(orgName)
      }
    }
  }
  return names
})

function claimLink(id: string) {
  return { path: '/console/claims/new', query: { scholar_id: id } }
}

function missingFieldsNote(fields: string[]): string {
  const labels = missingFieldLabels(fields)
  return labels.length ? `字段缺失：${labels.join('、')}` : ''
}

function typeLabel(type: string): string {
  return achievementTypeLabels[type as AchievementType] ?? type
}

function scopeLabel(scope: string): string {
  return dataScopeLabels[scope as DataScope] ?? scope
}

function organizationSummary(roles: Record<string, unknown>[]): string {
  return formatGroupedOrganizations(roles)
}

async function loadTopics() {
  topicsLoading.value = true
  topicsError.value = ''
  try {
    topics.value = await loadTopicCatalog()
  } catch (cause) {
    topicsError.value = userFacingError(cause, '领域字典暂不可用。')
  } finally {
    topicsLoading.value = false
  }
}

async function loadAchievements(reset: boolean) {
  if (!scholarId.value) return
  if (!reset && !achievementsNextCursor.value) return
  const sequence = ++achievementRequest
  if (reset) {
    achievementsLoading.value = true
    achievementsError.value = null
    achievements.value = []
    achievementsTotal.value = 0
    achievementsNextCursor.value = null
    removedInLoadedPages.value = 0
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
    const page = await searchScholarAchievements(scholarId.value, query)
    if (sequence !== achievementRequest) return
    achievements.value = reset ? page.results : [...achievements.value, ...page.results]
    achievementsTotal.value = page.total
    achievementsNextCursor.value = page.next_cursor
    removedInLoadedPages.value += page.removed_in_page
  } catch (cause) {
    if (sequence !== achievementRequest) return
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
  const sequence = ++scholarRequest
  loading.value = true
  error.value = null
  response.value = null
  activeType.value = ''
  achievementsError.value = null
  achievements.value = []
  achievementsTotal.value = 0
  achievementsNextCursor.value = null
  removedInLoadedPages.value = 0
  topics.value = []
  topicsError.value = ''
  try {
    const next = await getScholar(scholarId.value, dataScope.value)
    if (sequence !== scholarRequest) return
    response.value = next
    if (next.kind === 'detail' && next.scholar) {
      void loadTopics()
      await loadAchievements(true)
    }
  } catch (cause) {
    if (sequence !== scholarRequest) return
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
</script>

<template>
  <div class="mx-auto max-w-[1220px] space-y-5">
    <!-- Breadcrumb -->
    <nav class="flex items-center gap-2 text-[12.5px] text-ink-muted" aria-label="面包屑">
      <RouterLink
        :to="{ name: 'public-home', query: { data_scope: dataScope } }"
        class="inline-flex items-center gap-1 text-ink-secondary no-underline hover:text-brand"
      >
        <ArrowLeft class="h-3.5 w-3.5" />
        <span>返回公开检索</span>
      </RouterLink>
      <span aria-hidden="true">/</span>
      <span>学者门户</span>
    </nav>

    <div
      v-if="loading"
      class="space-y-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-6"
      role="status"
    >
      <div class="h-4 w-32 animate-pulse rounded bg-subtle" />
      <div class="h-7 w-1/3 animate-pulse rounded bg-subtle" />
      <div class="h-4 w-2/3 animate-pulse rounded bg-subtle" />
    </div>

    <section
      v-else-if="error"
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-8 text-center"
      role="alert"
    >
      <template v-if="isNotFoundError(error)">
        <h1 class="m-0 text-[20px] font-semibold text-ink">该学者公开门户不可见或不存在</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">
          公开门户只展示当前公开可读的学者实体。
        </p>
        <div class="mt-5">
          <RouterLink class="btn-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
        </div>
      </template>
      <template v-else>
        <h1 class="m-0 text-[18px] font-semibold text-sem-danger">学者门户暂不可用</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">{{ userFacingError(error) }}</p>
        <div class="mt-4 flex justify-center gap-2">
          <button class="btn-primary" type="button" @click="load">重试</button>
          <RouterLink class="btn-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
        </div>
      </template>
    </section>

    <template v-else-if="response">
      <!-- Merged Scholar Notice -->
      <section
        v-if="response.kind === 'merged'"
        class="rounded-[var(--radius-md)] border border-sem-info/30 bg-surface p-6"
      >
        <div class="mb-2 flex items-center gap-2">
          <span class="tag tag-info">已合并</span>
          <CopyChip :value="scholarId" :display="shortUuid(scholarId)" compact />
        </div>
        <h1 class="m-0 text-[20px] font-semibold text-ink">该学者门户已合并更正</h1>
        <p class="mt-2 mb-4 text-[13.5px] text-ink-secondary" role="status">
          {{ response.public_message || '该标识已不是当前规范学者门户，请查看保留门户。' }}
        </p>
        <div class="space-y-2 border-t border-hairline pt-4">
          <h2 class="m-0 text-[13px] font-semibold text-ink-muted">请前往以下规范门户</h2>
          <ul class="m-0 list-none space-y-2 p-0">
            <li
              v-for="replacement in response.replacement_ids"
              :key="replacement"
              class="flex flex-wrap items-center gap-2"
            >
              <RouterLink
                class="btn-primary btn-sm"
                :to="{
                  name: 'scholar-detail',
                  params: { id: replacement },
                  query: { data_scope: dataScope },
                }"
              >
                查看规范学者门户 {{ shortUuid(replacement) }}
              </RouterLink>
              <CopyChip :value="replacement" compact />
            </li>
          </ul>
        </div>
      </section>

      <!-- Scholar 68 / 32 Profile Layout -->
      <template v-else-if="scholar">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-[minmax(0,1fr)_320px]">
          <div class="min-w-0 space-y-5">
            <!-- Profile Header & Bio -->
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface">
              <div class="border-b border-hairline px-6 py-5">
                <div class="mb-2 flex flex-wrap items-center gap-2">
                  <span
                    :class="[
                      'tag',
                      scholar.claim_state === 'claimed' ? 'tag-success' : 'tag-neutral',
                    ]"
                  >
                    <BadgeCheck v-if="scholar.claim_state === 'claimed'" class="h-3 w-3" />
                    <span>{{ scholar.claim_state === 'claimed' ? '门户已认领' : '门户待认领' }}</span>
                  </span>
                  <span
                    :class="[
                      'tag',
                      dataScope === 'real' ? 'tag-success' : 'tag-warn',
                    ]"
                  >
                    {{ dataScopeLabels[dataScope] }}
                  </span>
                  <span class="text-[12px] text-ink-muted tabular-nums">
                    更新于 {{ formatDateTime(scholar.public_updated_at) }}
                  </span>
                </div>

                <h1 class="m-0 text-[24px] font-semibold tracking-tight text-ink">
                  {{ scholar.name }}
                </h1>

                <p v-if="scholar.aliases.length" class="mt-1.5 mb-0 text-[13.5px] text-ink-secondary">
                  别名：{{ scholar.aliases.join('、') }}
                </p>

                <div
                  v-if="knownAffiliations.length"
                  class="mt-3 flex flex-wrap gap-1.5"
                  aria-label="关联公开机构"
                >
                  <span
                    v-for="org in knownAffiliations.slice(0, 6)"
                    :key="org"
                    class="rounded-[var(--radius-xs)] border border-hairline bg-canvas px-2 py-0.5 text-[12px] text-ink-secondary"
                  >
                    {{ org }}
                  </span>
                </div>

                <div class="mt-4 flex flex-wrap items-center gap-2">
                  <RouterLink class="btn-primary" :to="claimLink(scholar.id)">
                    <UserCheck class="h-4 w-4" />
                    <span>认领此门户</span>
                  </RouterLink>
                  <RouterLink
                    class="btn-secondary"
                    :to="{
                      name: 'coauthor',
                      query: { data_scope: dataScope, scholar_id: scholar.id, scholar_name: scholar.name },
                    }"
                  >
                    <Network class="h-4 w-4" />
                    <span>在合作网络中查看</span>
                  </RouterLink>
                </div>
              </div>

              <div class="grid gap-4 px-6 py-4">
                <div>
                  <h2 class="m-0 mb-1 text-[13px] font-semibold text-ink-muted">公开简介</h2>
                  <p class="m-0 text-[13.5px] leading-relaxed text-ink">
                    {{ scholar.biography || '该学者暂未公开简介。' }}
                  </p>
                </div>

                <div class="border-t border-hairline/70 pt-3">
                  <h2 class="m-0 mb-2 text-[13px] font-semibold text-ink-muted">公开领域</h2>
                  <p v-if="topicsLoading" class="m-0 text-[12.5px] text-ink-muted">正在加载领域名称…</p>
                  <p v-else-if="topicsError" class="m-0 text-[12.5px] text-ink-muted">
                    {{ topicsError }}
                  </p>
                  <div v-if="scholarTopics.length" class="flex flex-wrap gap-1.5">
                    <RouterLink
                      v-for="topic in scholarTopics"
                      :key="topic.id"
                      :to="{ name: 'public-home', query: { topic_id: topic.id, data_scope: dataScope } }"
                      class="tag tag-neutral no-underline hover:bg-brand-soft hover:text-brand-ink"
                      :title="topic.meta"
                    >
                      {{ topic.name }}
                    </RouterLink>
                  </div>
                  <p v-else class="m-0 text-[12.5px] text-ink-muted">该学者暂未公开领域分类。</p>
                </div>
              </div>
            </section>

            <!-- Scholar Achievements Stream -->
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
              <div class="mb-4 flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
                <div>
                  <h2 class="m-0 text-[15px] font-semibold text-ink">公开成果</h2>
                  <p class="mt-0.5 mb-0 text-[12.5px] text-ink-muted tabular-nums">
                    共 {{ formatNumber(achievementsTotal) }} 项已确认关联的公开成果
                  </p>
                </div>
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

              <p
                v-if="visibilityAdjusted"
                class="mb-3 rounded-[var(--radius-sm)] border border-sem-warn/25 bg-sem-warn-bg px-3 py-2 text-[12.5px] text-sem-warn"
                role="status"
              >
                部分已下架条目已隐藏：已加载页中累计隐藏 {{ removedInLoadedPages }} 项，总数按查询时刻计算。
              </p>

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
                  重试加载
                </button>
              </div>

              <template v-else>
                <div v-if="achievements.length" class="divide-y divide-hairline">
                  <article
                    v-for="item in achievements"
                    :key="item.id"
                    class="public-result-card py-3.5 first:pt-0"
                  >
                    <div class="mb-1 flex flex-wrap items-center gap-1.5 text-[12px]">
                      <span class="tag tag-brand">{{ typeLabel(item.type) }}</span>
                      <span
                        :class="[
                          'tag',
                          item.data_scope === 'real' ? 'tag-success' : 'tag-warn',
                        ]"
                      >
                        {{ scopeLabel(item.data_scope) }}
                      </span>
                      <span class="font-mono text-ink-muted tabular-nums">
                        {{ formatYear(item.statistical_year) }}
                      </span>
                    </div>

                    <h3 class="m-0 text-[15px] font-semibold leading-snug text-ink">
                      <RouterLink
                        :to="{
                          name: 'work-detail',
                          params: { id: item.id },
                          query: { data_scope: dataScope },
                        }"
                        class="text-ink no-underline hover:text-brand hover:underline"
                      >
                        {{ item.title }}
                      </RouterLink>
                    </h3>

                    <p class="mt-1 mb-0 text-[13px] text-ink-secondary">
                      {{ item.authors_display.length ? item.authors_display.join('、') : '未提供作者署名' }}
                    </p>
                    <p
                      v-if="item.organization_roles.length"
                      class="mt-0.5 mb-0 text-[12px] text-ink-muted"
                    >
                      {{ organizationSummary(item.organization_roles) }}
                    </p>
                    <div
                      v-if="item.source_names.length || missingFieldsNote(item.missing_fields)"
                      class="mt-2 flex flex-wrap gap-1.5"
                    >
                      <span
                        v-for="source in item.source_names"
                        :key="source"
                        class="rounded bg-subtle px-2 py-0.5 text-[11.5px] text-ink-secondary"
                      >
                        {{ formatSourceName(source) }}
                      </span>
                      <span
                        v-if="missingFieldsNote(item.missing_fields)"
                        class="rounded bg-sem-warn-bg px-2 py-0.5 text-[11.5px] text-sem-warn"
                      >
                        {{ missingFieldsNote(item.missing_fields) }}
                      </span>
                    </div>
                  </article>
                </div>

                <EmptyState
                  v-else-if="!achievementsNextCursor"
                  title="暂无可展示的公开成果"
                  description="该学者在当前类型与数据范围下没有已确认关联的公开成果。"
                />

                <div
                  v-if="achievements.length || achievementsNextCursor"
                  class="mt-4 flex flex-wrap items-center justify-between gap-2 border-t border-hairline pt-3"
                >
                  <span class="text-[12.5px] text-ink-muted tabular-nums">
                    已加载 {{ achievements.length }} 项 · 共 {{ formatNumber(achievementsTotal) }} 项
                  </span>
                  <button
                    v-if="achievementsNextCursor"
                    class="btn-secondary btn-sm"
                    type="button"
                    :disabled="achievementsLoadingMore"
                    @click="loadAchievements(false)"
                  >
                    {{ achievementsLoadingMore ? '正在加载…' : '加载更多' }}
                  </button>
                </div>
              </template>
            </section>
          </div>

          <!-- Sticky Right Sidebar (320px) -->
          <aside class="space-y-4 lg:sticky lg:top-[68px] lg:self-start">
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-3 text-[13.5px] font-semibold text-ink">门户信息</h2>
              <dl class="m-0 space-y-2.5 text-[13px]">
                <div class="flex items-center justify-between gap-2">
                  <dt class="text-ink-muted">学者标识</dt>
                  <dd class="m-0">
                    <CopyChip
                      :value="scholar.id"
                      :display="shortUuid(scholar.id)"
                      label="学者标识已复制"
                      compact
                    />
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 border-t border-hairline/70 pt-2">
                  <dt class="text-ink-muted">认领状态</dt>
                  <dd class="m-0 font-medium text-ink">
                    {{ scholar.claim_state === 'claimed' ? '已认领' : '待认领' }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 border-t border-hairline/70 pt-2">
                  <dt class="text-ink-muted">公开成果</dt>
                  <dd class="m-0 font-semibold text-ink tabular-nums">
                    {{ formatNumber(achievementsTotal) }} 项
                  </dd>
                </div>
                <div
                  v-if="knownAffiliations.length"
                  class="space-y-1 border-t border-hairline/70 pt-2"
                >
                  <dt class="text-ink-muted">署名机构</dt>
                  <dd class="m-0 text-[12.5px] text-ink-secondary">
                    {{ knownAffiliations.slice(0, 3).join('、') }}
                  </dd>
                </div>
              </dl>
            </section>

            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-2.5 text-[13.5px] font-semibold text-ink">相关操作</h2>
              <div class="grid gap-2">
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{
                    name: 'console-submissions',
                    query: { tab: 'privacy', scholar_id: scholar.id },
                  }"
                >
                  <ShieldAlert class="h-3.5 w-3.5 text-ink-muted" />
                  <span>提交个人信息异议</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{ name: 'stats', query: { data_scope: dataScope } }"
                >
                  <BarChart3 class="h-3.5 w-3.5 text-ink-muted" />
                  <span>查看统计洞察</span>
                </RouterLink>
              </div>
            </section>

            <section
              v-if="consoleSession.isAdmin"
              class="rounded-[var(--radius-md)] border border-brand/30 bg-brand-soft/45 p-4"
            >
              <h2 class="m-0 mb-2.5 flex items-center gap-1.5 text-[13px] font-semibold text-brand-ink">
                <ShieldCheck class="h-4 w-4" />
                <span>管理员就地治理</span>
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

      <EmptyState v-else title="门户不可用" description="服务端返回了空的学者门户。" />
    </template>
  </div>
</template>
