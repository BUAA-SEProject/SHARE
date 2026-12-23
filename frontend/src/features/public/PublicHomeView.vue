<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  BadgeCheck,
  BookOpen,
  ChevronLeft,
  ChevronRight,
  Info,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Users,
  X,
} from '@lucide/vue'
import EntityPicker from './components/EntityPicker.vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import { useScopeStore, parseDataScope } from '../../shared/scope'
import {
  defaultSearchForm,
  buildSearchQuery,
  searchFormErrors,
} from './public-query'
import type { SearchFormState } from './public-query'
import {
  PublicApiError,
  searchAchievements,
  searchScholars,
} from './public-api'
import { isCursorError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  achievementTypeOrder,
  dataScopeLabels,
  explanationRows,
  formatDateTime,
  formatGroupedOrganizations,
  formatNumber,
  formatScholarAffiliations,
  formatShortVersion,
  formatSourceName,
  formatYear,
  missingFieldLabels,
  organizationRoleLabels,
  rolesForAchievementType,
  sortLabels,
  type SortMode,
} from './public-format'
import type {
  AchievementSearchResult,
  AchievementSummary,
  AchievementType,
  DataScope,
  OrganizationRole,
  ScholarSearchResult,
  ScholarSummary,
  SearchQuery,
} from './public-types'

type SearchMode = 'achievement' | 'scholar'

const route = useRoute()
const router = useRouter()
const scopeStore = useScopeStore()

const form = reactive<SearchFormState>(defaultSearchForm())
const activeMode = ref<SearchMode>('achievement')
const achievementResult = ref<AchievementSearchResult | null>(null)
const scholarResult = ref<ScholarSearchResult | null>(null)
const lastQuery = ref<SearchQuery | null>(null)
const cursorHistory = ref<Array<string | null>>([null])
const loading = ref(false)
const hasSearched = ref(false)
const validationError = ref('')
const loadError = ref<PublicApiError | null>(null)
const resultRegion = ref<HTMLElement | null>(null)
const filtersOpenMobile = ref(false)
const initialEntityLabels = ref<Record<string, string>>({})
let loadSequence = 0

const scopeChoices: DataScope[] = ['real', 'simulated', 'mixed']
const pageSizeChoices = [10, 20, 50]
const sortChoices: SortMode[] = ['relevance', 'time']
const modeChoices: Array<{ value: SearchMode; label: string }> = [
  { value: 'achievement', label: '成果检索' },
  { value: 'scholar', label: '学者检索' },
]

const roleOptions = computed<OrganizationRole[]>(() =>
  form.mode === 'achievement' && form.types.length === 1
    ? rolesForAchievementType(form.types[0])
    : [],
)
const roleDisabled = computed(() => form.mode !== 'achievement' || roleOptions.value.length === 0)
const currentResult = computed<AchievementSearchResult | ScholarSearchResult | null>(() =>
  activeMode.value === 'achievement' ? achievementResult.value : scholarResult.value,
)
const pageNumber = computed(() => cursorHistory.value.length)
const currentQueryKey = computed(() => {
  if (searchFormErrors(form).length) return ''
  return JSON.stringify(buildSearchQuery(form))
})
const activeQueryKey = computed(() => (lastQuery.value ? JSON.stringify(lastQuery.value) : ''))
const filtersDirty = computed(
  () =>
    hasSearched.value &&
    currentQueryKey.value !== '' &&
    currentQueryKey.value !== activeQueryKey.value,
)
const activeFilterCount = computed(() => {
  let count = 0
  if (form.types.length) count += form.types.length
  if (form.yearFrom !== null || form.yearTo !== null) count += 1
  if (form.topicIds.length) count += form.topicIds.length
  if (form.organizationIds.length) count += form.organizationIds.length
  if (form.organizationRole) count += 1
  return count
})

const selectedRoleNote = computed(() =>
  form.mode === 'scholar'
    ? '学者按人员署名机构过滤。'
    : roleDisabled.value
      ? '单选一种成果类型时可指定机构角色。'
      : '',
)

function scopeLabel(scope: string): string {
  return dataScopeLabels[scope as DataScope] ?? scope
}

function sortExplanationText(): string {
  return activeMode.value === 'achievement' ? '成果排序依据' : '学者排序依据'
}

function sortedFilters() {
  return form.types.slice().sort().join('|')
}

watch(sortedFilters, () => {
  if (form.organizationRole && !roleOptions.value.includes(form.organizationRole)) {
    form.organizationRole = ''
  }
})

// Sync global topbar ScopeSwitch -> Home form & re-run
watch(
  () => scopeStore.dataScope,
  (next) => {
    if (form.dataScope !== next) {
      form.dataScope = next
      if (hasSearched.value && !loading.value) {
        void startNewSearch()
      }
    }
  },
)

// Sync Home form dataScope -> global ScopeSwitch
watch(
  () => form.dataScope,
  (next) => {
    if (scopeStore.dataScope !== next) {
      scopeStore.setScope(next)
    }
  },
)

function applyRouteQueryToForm(): boolean {
  let changed = false
  const rawQ = Array.isArray(route.query.q) ? route.query.q[0] : route.query.q
  if (typeof rawQ === 'string' && rawQ !== form.q) {
    form.q = rawQ
    changed = true
  }
  const rawScope = parseDataScope(
    Array.isArray(route.query.data_scope) ? route.query.data_scope[0] : route.query.data_scope,
  )
  if (rawScope && rawScope !== form.dataScope) {
    form.dataScope = rawScope
    scopeStore.setScope(rawScope)
    changed = true
  } else if (!rawScope && scopeStore.dataScope !== form.dataScope) {
    form.dataScope = scopeStore.dataScope
    changed = true
  }
  const rawOrg = Array.isArray(route.query.organization_id)
    ? route.query.organization_id[0]
    : route.query.organization_id
  const rawOrgName = Array.isArray(route.query.organization_name)
    ? route.query.organization_name[0]
    : route.query.organization_name
  if (typeof rawOrg === 'string' && rawOrg && !form.organizationIds.includes(rawOrg)) {
    form.organizationIds = [rawOrg]
    if (typeof rawOrgName === 'string' && rawOrgName) {
      initialEntityLabels.value = { ...initialEntityLabels.value, [rawOrg]: rawOrgName }
    }
    changed = true
  }
  const rawTopic = Array.isArray(route.query.topic_id)
    ? route.query.topic_id[0]
    : route.query.topic_id
  const rawTopicName = Array.isArray(route.query.topic_name)
    ? route.query.topic_name[0]
    : route.query.topic_name
  if (typeof rawTopic === 'string' && rawTopic && !form.topicIds.includes(rawTopic)) {
    form.topicIds = [rawTopic]
    if (typeof rawTopicName === 'string' && rawTopicName) {
      initialEntityLabels.value = { ...initialEntityLabels.value, [rawTopic]: rawTopicName }
    }
    changed = true
  }
  const rawType = Array.isArray(route.query.type) ? route.query.type[0] : route.query.type
  if (
    rawType &&
    (['paper', 'patent', 'project', 'award'] as string[]).includes(rawType) &&
    !form.types.includes(rawType as AchievementType)
  ) {
    form.types = [rawType as AchievementType]
    changed = true
  }
  const rawMode = Array.isArray(route.query.mode) ? route.query.mode[0] : route.query.mode
  if ((rawMode === 'achievement' || rawMode === 'scholar') && form.mode !== rawMode) {
    form.mode = rawMode
    changed = true
  }
  return changed
}

watch(
  () => route.query,
  () => {
    if (route.name !== 'public-home') return
    if (applyRouteQueryToForm() && hasSearched.value) {
      void startNewSearch()
    }
  },
)

function setYear(field: 'yearFrom' | 'yearTo', event: Event) {
  const input = event.target as HTMLInputElement
  const raw = input.value.trim()
  form[field] = raw === '' ? null : Number(raw)
}

function setPageSize(event: Event) {
  const input = event.target as HTMLSelectElement
  form.pageSize = Number(input.value)
}

function normalizeSearchForm() {
  form.q = form.q.slice(0, 200)
  if (form.mode === 'scholar') form.organizationRole = ''
}

async function loadPage(cursor: string | null): Promise<boolean> {
  if (!lastQuery.value) return false
  const sequence = ++loadSequence
  loading.value = true
  loadError.value = null
  try {
    const query: SearchQuery = cursor
      ? { ...lastQuery.value, cursor }
      : { ...lastQuery.value }
    if (activeMode.value === 'achievement') {
      const result = await searchAchievements(query)
      if (sequence !== loadSequence) return false
      achievementResult.value = result
      scholarResult.value = null
    } else {
      const result = await searchScholars(query)
      if (sequence !== loadSequence) return false
      scholarResult.value = result
      achievementResult.value = null
    }
    return true
  } catch (cause) {
    if (sequence !== loadSequence) return false
    loadError.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
    return false
  } finally {
    if (sequence === loadSequence) loading.value = false
  }
}

async function startNewSearch() {
  if (loading.value) return
  normalizeSearchForm()
  const errors = searchFormErrors(form)
  validationError.value = errors.join(' ')
  if (errors.length) return
  const query = buildSearchQuery(form)
  activeMode.value = query.mode
  lastQuery.value = query
  hasSearched.value = true
  cursorHistory.value = [null]
  achievementResult.value = null
  scholarResult.value = null
  loadError.value = null
  await loadPage(null)
}

async function switchMode(mode: SearchMode) {
  if (loading.value || form.mode === mode) return
  form.mode = mode
  if (mode === 'scholar') {
    form.types = []
    form.organizationRole = ''
  }
  await startNewSearch()
}

async function nextPage() {
  const cursor = currentResult.value?.next_cursor
  if (!cursor || loading.value) return
  const success = await loadPage(cursor)
  if (success) {
    cursorHistory.value = [...cursorHistory.value, cursor]
    requestAnimationFrame(() =>
      resultRegion.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }),
    )
  }
}

async function previousPage() {
  if (cursorHistory.value.length <= 1 || loading.value) return
  const targetCursor = cursorHistory.value[cursorHistory.value.length - 2] ?? null
  const success = await loadPage(targetCursor)
  if (success) {
    cursorHistory.value = cursorHistory.value.slice(0, -1)
    requestAnimationFrame(() =>
      resultRegion.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }),
    )
  }
}

async function firstPage() {
  if (cursorHistory.value.length <= 1 || loading.value) return
  const success = await loadPage(null)
  if (success) {
    cursorHistory.value = [null]
    requestAnimationFrame(() =>
      resultRegion.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }),
    )
  }
}

function inferScholarScope(
  item: ScholarSummary,
  resultScope: string,
): 'real' | 'simulated' | null {
  if (resultScope === 'real' || resultScope === 'simulated') return resultScope
  if (/^Demo\s+\d+/i.test(item.name)) return 'simulated'
  if (item.source_affiliation_and_years.some((entry) => /Demo Synthetic/i.test(entry))) {
    return 'simulated'
  }
  return 'real'
}

async function resetFilters() {
  Object.assign(form, defaultSearchForm())
  scopeStore.setScope('real')
  validationError.value = ''
  loadError.value = null
  if (Object.keys(route.query).length) {
    await router.replace({ name: 'public-home', query: {} })
  }
  await startNewSearch()
}

function removeTypeFilter(t: AchievementType) {
  form.types = form.types.filter((x) => x !== t)
  void startNewSearch()
}

function clearYears() {
  form.yearFrom = null
  form.yearTo = null
  void startNewSearch()
}

function detailQuery(scope: string) {
  return { data_scope: scope }
}

function organizationSummary(roles: Record<string, unknown>[]): string {
  return formatGroupedOrganizations(roles)
}

function authorLine(summary: AchievementSummary): string {
  return summary.authors_display.length ? summary.authors_display.join('、') : '未提供作者署名'
}

function representativeTitle(item: Record<string, unknown>): string {
  return typeof item.title === 'string' ? item.title : '相关成果'
}

function representativePath(item: Record<string, unknown>, scope: string): string | null {
  return typeof item.id === 'string'
    ? `/works/${encodeURIComponent(item.id)}?data_scope=${encodeURIComponent(scope)}`
    : null
}

function typeLabel(type: string): string {
  return achievementTypeLabels[type as keyof typeof achievementTypeLabels] ?? type
}

function scholarSummaryAffiliation(summary: ScholarSummary): string {
  return formatScholarAffiliations(summary.source_affiliation_and_years)
}

function missingFieldsNote(fields: string[]): string {
  const labels = missingFieldLabels(fields)
  return labels.length ? `字段缺失：${labels.join('、')}` : ''
}

onMounted(() => {
  applyRouteQueryToForm()
  void startNewSearch()
})
</script>

<template>
  <div class="space-y-4">
    <!-- Compact Editorial Search Bar (Zero Hero Bloat) -->
    <form
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-3 shadow-xs"
      aria-label="公开检索条件"
      @submit.prevent="startNewSearch"
    >
      <div class="flex flex-col gap-2.5 md:flex-row md:items-center">
        <!-- Mode Switch -->
        <div
          class="inline-flex shrink-0 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
          role="group"
          aria-label="检索模式"
        >
          <button
            v-for="choice in modeChoices"
            :key="choice.value"
            type="button"
            :aria-pressed="form.mode === choice.value"
            :disabled="loading"
            :class="[
              'inline-flex cursor-pointer items-center gap-1.5 rounded-[4px] px-3 py-1.5 text-[13px] font-medium transition-colors',
              form.mode === choice.value
                ? 'bg-surface text-brand shadow-xs'
                : 'text-ink-secondary hover:text-ink',
            ]"
            @click="switchMode(choice.value)"
          >
            <BookOpen v-if="choice.value === 'achievement'" class="h-3.5 w-3.5" />
            <Users v-else class="h-3.5 w-3.5" />
            <span>{{ choice.label }}</span>
          </button>
        </div>

        <!-- Primary Search Input -->
        <div class="relative flex-1">
          <label class="sr-only" for="public-search-q">
            {{ form.mode === 'scholar' ? '学者姓名、别名或关键词' : '关键词、题名或 DOI' }}
          </label>
          <Search
            class="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-ink-muted"
          />
          <input
            id="public-search-q"
            v-model="form.q"
            type="search"
            maxlength="200"
            autocomplete="off"
            :placeholder="
              form.mode === 'scholar'
                ? '输入学者姓名、别名或关键词（如 Robillard、林知远）…'
                : '输入题名、关键词、DOI、专利号或项目批准号；留空浏览全部…'
            "
            class="field-input h-9 pl-9 pr-3 text-[13.5px]"
            @input="validationError = ''"
          />
        </div>

        <!-- Submit & Reset -->
        <div class="flex shrink-0 items-center gap-2">
          <button class="btn-primary h-9 px-4" type="submit" :disabled="loading">
            {{ loading ? '检索中…' : '开始检索' }}
          </button>
          <button
            class="btn-secondary h-9"
            type="button"
            :disabled="loading"
            @click="resetFilters"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            <span>清除条件</span>
          </button>
          <button
            type="button"
            class="btn-secondary h-9 lg:hidden"
            :aria-expanded="filtersOpenMobile"
            @click="filtersOpenMobile = !filtersOpenMobile"
          >
            <SlidersHorizontal class="h-3.5 w-3.5" />
            <span>筛选</span>
            <span v-if="activeFilterCount" class="tag tag-brand px-1.5 py-0 text-[11px]">
              {{ activeFilterCount }}
            </span>
          </button>
        </div>
      </div>

      <p
        v-if="validationError"
        class="mt-2.5 mb-0 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3 py-2 text-[12.5px] text-sem-danger"
        role="alert"
      >
        {{ validationError }}
      </p>
      <p
        v-if="filtersDirty"
        class="mt-2.5 mb-0 flex items-center justify-between gap-2 rounded-[var(--radius-sm)] border border-sem-warn/25 bg-sem-warn-bg px-3 py-1.5 text-[12.5px] text-sem-warn"
        role="status"
      >
        <span>筛选条件已修改，点击“开始检索”应用最新条件。</span>
        <button type="submit" class="btn-secondary btn-sm">立即刷新</button>
      </p>

      <!-- Main Split Workspace: Left Facet Sidebar (260px) + Right Academic Result Stream -->
      <div class="mt-4 grid grid-cols-1 gap-6 border-t border-hairline pt-4 lg:grid-cols-[256px_minmax(0,1fr)]">
        <!-- Left Facet Sidebar -->
        <aside
          :class="[
            'space-y-4 lg:sticky lg:top-[68px] lg:block lg:self-start lg:border-r lg:border-hairline lg:pr-5',
            filtersOpenMobile ? 'block' : 'hidden',
          ]"
          aria-label="筛选分面"
        >
          <div class="flex items-center justify-between">
            <span class="flex items-center gap-1.5 text-[12px] font-semibold tracking-wide text-ink-muted uppercase">
              <SlidersHorizontal class="h-3.5 w-3.5" />
              <span>分面筛选</span>
            </span>
            <button
              v-if="activeFilterCount > 0"
              type="button"
              class="cursor-pointer border-0 bg-transparent p-0 text-[12px] font-medium text-brand hover:underline"
              @click="resetFilters"
            >
              重置
            </button>
          </div>

          <!-- Achievement Types -->
          <fieldset v-if="form.mode === 'achievement'" class="m-0 border-0 p-0">
            <legend class="mb-2 text-[12.5px] font-medium text-ink">成果类型</legend>
            <div class="grid grid-cols-2 gap-1.5">
              <label
                v-for="type in achievementTypeOrder"
                :key="type"
                :class="[
                  'flex cursor-pointer items-center gap-2 rounded-[var(--radius-sm)] border px-2.5 py-1.5 text-[12.5px] transition-colors',
                  form.types.includes(type)
                    ? 'border-brand/40 bg-brand-soft font-medium text-brand-ink'
                    : 'border-hairline bg-canvas/60 text-ink-secondary hover:border-border-strong hover:text-ink',
                ]"
              >
                <input
                  v-model="form.types"
                  type="checkbox"
                  :value="type"
                  class="accent-brand"
                />
                <span>{{ achievementTypeLabels[type] }}</span>
              </label>
            </div>
          </fieldset>

          <!-- Year Range -->
          <div class="space-y-1.5">
            <span class="block text-[12.5px] font-medium text-ink">发表 / 统计年份</span>
            <div class="grid grid-cols-[1fr_auto_1fr] items-center gap-1.5">
              <input
                id="public-year-from"
                type="number"
                inputmode="numeric"
                min="1000"
                max="9999"
                placeholder="起始年"
                aria-label="起始年份"
                class="field-input tabular-nums"
                :value="form.yearFrom ?? ''"
                @input="setYear('yearFrom', $event)"
              />
              <span class="text-ink-muted">—</span>
              <input
                id="public-year-to"
                type="number"
                inputmode="numeric"
                min="1000"
                max="9999"
                placeholder="结束年"
                aria-label="结束年份"
                class="field-input tabular-nums"
                :value="form.yearTo ?? ''"
                @input="setYear('yearTo', $event)"
              />
            </div>
          </div>

          <!-- Topic Facet -->
          <EntityPicker
            v-model="form.topicIds"
            kind="topics"
            label="领域（可选）"
            placeholder="搜索主题或学科…"
            :initial-labels="initialEntityLabels"
          />

          <!-- Organization Facet -->
          <EntityPicker
            v-model="form.organizationIds"
            kind="organizations"
            :label="form.mode === 'scholar' ? '人员署名机构（可选）' : '成果机构（可选）'"
            placeholder="搜索机构名称…"
            :initial-labels="initialEntityLabels"
          />

          <!-- Organization Role (contextual) -->
          <div v-if="form.mode === 'achievement'" class="space-y-1">
            <label for="public-organization-role" class="block text-[12.5px] font-medium text-ink">
              成果机构角色
            </label>
            <select
              id="public-organization-role"
              v-model="form.organizationRole"
              :disabled="roleDisabled"
              class="field-select"
            >
              <option value="">由成果类型自动判定</option>
              <option v-for="role in roleOptions" :key="role" :value="role">
                {{ organizationRoleLabels[role] }}
              </option>
            </select>
            <span v-if="selectedRoleNote" class="block text-[11.5px] text-ink-muted">
              {{ selectedRoleNote }}
            </span>
          </div>

          <!-- Data Scope & Sort & Page Size -->
          <div class="space-y-3 border-t border-hairline pt-3">
            <div class="space-y-1">
              <label for="public-data-scope" class="block text-[12.5px] font-medium text-ink">
                数据范围
              </label>
              <select id="public-data-scope" v-model="form.dataScope" class="field-select">
                <option v-for="scope in scopeChoices" :key="scope" :value="scope">
                  {{ dataScopeLabels[scope] }}
                </option>
              </select>
            </div>

            <div class="grid grid-cols-2 gap-2">
              <div class="space-y-1">
                <label for="public-sort" class="block text-[12.5px] font-medium text-ink">
                  排序方式
                </label>
                <select id="public-sort" v-model="form.sort" class="field-select">
                  <option v-for="sort in sortChoices" :key="sort" :value="sort">
                    {{ sortLabels[sort] }}
                  </option>
                </select>
              </div>
              <div class="space-y-1">
                <label for="public-page-size" class="block text-[12.5px] font-medium text-ink">
                  每页条数
                </label>
                <select
                  id="public-page-size"
                  :value="form.pageSize"
                  class="field-select tabular-nums"
                  @change="setPageSize"
                >
                  <option v-for="size in pageSizeChoices" :key="size" :value="size">
                    {{ size }} 条
                  </option>
                </select>
              </div>
            </div>
          </div>

          <button class="btn-primary w-full" type="submit" :disabled="loading">
            应用筛选
          </button>
        </aside>

        <!-- Right Main Result Stream -->
        <div ref="resultRegion" class="min-w-0 space-y-3" aria-live="polite">
          <!-- Error State -->
          <div
            v-if="loadError"
            class="rounded-[var(--radius-md)] border border-sem-danger/30 bg-sem-danger-bg p-5"
            role="alert"
          >
            <h2 class="m-0 text-[15px] font-semibold text-sem-danger">检索未完成</h2>
            <p class="mt-1 mb-0 text-[13px] text-sem-danger">{{ userFacingError(loadError) }}</p>
            <p v-if="isCursorError(loadError)" class="mt-1 mb-0 text-[12px] text-ink-secondary">
              查询快照已失效或参数已变化，请重新执行一次检索以获取新的游标。
            </p>
            <button class="btn-primary btn-sm mt-3" type="button" @click="startNewSearch">
              重新检索
            </button>
          </div>

          <!-- Initial Loading Skeleton -->
          <div v-else-if="loading && !currentResult" class="space-y-3" role="status">
            <div class="h-8 w-64 animate-pulse rounded bg-subtle" />
            <div
              v-for="n in 5"
              :key="n"
              class="space-y-2 border-b border-hairline py-3.5"
            >
              <div class="h-3.5 w-32 animate-pulse rounded bg-subtle" />
              <div class="h-5 w-4/5 animate-pulse rounded bg-subtle" />
              <div class="h-3.5 w-1/2 animate-pulse rounded bg-subtle" />
            </div>
          </div>

          <!-- Results Loaded -->
          <template v-else-if="currentResult">
            <!-- Slim Summary Header -->
            <div class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-2.5">
              <div class="flex flex-wrap items-baseline gap-2">
                <h2 class="m-0 text-[15px] font-semibold text-ink">
                  {{ activeMode === 'achievement' ? '成果结果' : '学者结果' }}
                </h2>
                <span class="text-[12.5px] text-ink-secondary tabular-nums">
                  共 <strong class="font-semibold text-ink">{{ formatNumber(currentResult.total) }}</strong> 条 ·
                  第 {{ pageNumber }} 页 · 每页 {{ currentResult.page_size }} 条
                </span>
              </div>

              <div class="public-meta-strip flex flex-wrap items-center gap-2 text-[12px] text-ink-muted">
                <span
                  :class="[
                    'tag',
                    currentResult.data_scope === 'real'
                      ? 'public-badge--real tag-success'
                      : currentResult.data_scope === 'simulated'
                        ? 'public-badge--simulated tag-warn'
                        : 'public-badge--mixed tag-info',
                  ]"
                >
                  {{ scopeLabel(currentResult.data_scope) }}
                </span>
                <span class="tabular-nums">真实 {{ formatNumber(currentResult.real_count) }}</span>
                <span aria-hidden="true">·</span>
                <span class="tabular-nums">模拟 {{ formatNumber(currentResult.simulated_count) }}</span>
                <span
                  class="hidden font-mono text-[11.5px] sm:inline"
                  :title="`完整数据版本：v${currentResult.data_version}`"
                >
                  {{ formatShortVersion(currentResult.data_version) }}
                </span>
              </div>
            </div>

            <!-- Active Filter Chips + Compact Disclosures -->
            <div class="flex flex-wrap items-center justify-between gap-2 text-[12px]">
              <div class="flex flex-wrap items-center gap-1.5">
                <span
                  v-for="t in form.types"
                  :key="t"
                  class="inline-flex items-center gap-1 rounded bg-brand-soft px-2 py-0.5 font-medium text-brand-ink"
                >
                  {{ achievementTypeLabels[t] }}
                  <button
                    type="button"
                    class="cursor-pointer border-0 bg-transparent p-0 text-brand-ink/70 hover:text-brand-ink"
                    :aria-label="`移除 ${achievementTypeLabels[t]}`"
                    @click="removeTypeFilter(t)"
                  >
                    <X class="h-3 w-3" />
                  </button>
                </span>
                <span
                  v-if="form.yearFrom !== null || form.yearTo !== null"
                  class="inline-flex items-center gap-1 rounded bg-brand-soft px-2 py-0.5 font-medium text-brand-ink tabular-nums"
                >
                  年份：{{ form.yearFrom ?? '不限' }}–{{ form.yearTo ?? '不限' }}
                  <button
                    type="button"
                    class="cursor-pointer border-0 bg-transparent p-0 text-brand-ink/70 hover:text-brand-ink"
                    aria-label="清除年份范围"
                    @click="clearYears"
                  >
                    <X class="h-3 w-3" />
                  </button>
                </span>
                <span class="text-ink-muted">
                  快照有效至 {{ formatDateTime(currentResult.expires_at) }} · 截止
                  {{ formatDateTime(currentResult.cutoff_at) }}
                </span>
              </div>

              <div class="flex flex-wrap items-center gap-2">
                <details class="public-sort-box group relative">
                  <summary
                    class="inline-flex cursor-pointer list-none items-center gap-1 rounded border border-hairline bg-canvas px-2 py-0.5 text-[11.5px] font-medium text-ink-secondary hover:border-border-strong hover:text-ink"
                  >
                    <Info class="h-3 w-3" />
                    <span>{{ sortExplanationText() }}</span>
                  </summary>
                  <div
                    class="mt-1.5 rounded-[var(--radius-md)] border border-hairline bg-surface p-3 text-[12px] shadow-xs lg:absolute lg:right-0 lg:z-20 lg:w-[360px] lg:shadow-[var(--shadow-float)]"
                  >
                    <dl
                      v-if="explanationRows(currentResult.sort_explanation, activeMode).length"
                      class="m-0 grid grid-cols-[88px_1fr] gap-x-2 gap-y-1.5"
                    >
                      <template
                        v-for="row in explanationRows(currentResult.sort_explanation, activeMode)"
                        :key="row.key"
                      >
                        <dt class="font-medium text-ink-muted">{{ row.label }}</dt>
                        <dd class="m-0 text-ink">{{ row.text }}</dd>
                      </template>
                    </dl>
                    <p v-else class="m-0 text-ink-muted">服务端未返回额外排序解释。</p>
                  </div>
                </details>

                <details class="group relative">
                  <summary
                    class="inline-flex cursor-pointer list-none items-center gap-1 rounded border border-hairline bg-canvas px-2 py-0.5 text-[11.5px] font-medium text-ink-secondary hover:border-border-strong hover:text-ink"
                  >
                    <span>生效筛选</span>
                  </summary>
                  <div
                    class="mt-1.5 rounded-[var(--radius-md)] border border-hairline bg-surface p-3 text-[12px] shadow-xs lg:absolute lg:right-0 lg:z-20 lg:w-[320px] lg:shadow-[var(--shadow-float)]"
                  >
                    <dl
                      v-if="explanationRows(currentResult.applied_filters, activeMode).length"
                      class="m-0 grid grid-cols-[88px_1fr] gap-x-2 gap-y-1.5"
                    >
                      <template
                        v-for="row in explanationRows(currentResult.applied_filters, activeMode)"
                        :key="row.key"
                      >
                        <dt class="font-medium text-ink-muted">{{ row.label }}</dt>
                        <dd class="m-0 text-ink">{{ row.text }}</dd>
                      </template>
                    </dl>
                    <p v-else class="m-0 text-ink-muted">本次查询没有附加筛选。</p>
                  </div>
                </details>
              </div>
            </div>

            <p
              v-if="currentResult.visibility_adjusted"
              class="m-0 rounded-[var(--radius-sm)] border border-sem-warn/25 bg-sem-warn-bg px-3 py-2 text-[12.5px] text-sem-warn"
              role="status"
            >
              部分已下架条目已隐藏：本页有 {{ currentResult.removed_in_page }} 项已下架，总数按查询时刻计算。
            </p>

            <!-- Achievement Editorial Index List -->
            <div
              v-if="activeMode === 'achievement' && achievementResult && achievementResult.results.length"
              class="divide-y divide-hairline"
              aria-label="成果检索结果"
            >
              <article
                v-for="item in achievementResult.results"
                :key="item.id"
                class="public-result-card group py-3.5 first:pt-1"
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
                  <span class="font-mono text-[12px] text-ink-muted tabular-nums">
                    {{ formatYear(item.statistical_year) }}
                  </span>
                  <span
                    v-if="item.confirmed_scholar_ids.length"
                    class="text-ink-muted tabular-nums"
                  >
                    · 已确认学者 {{ item.confirmed_scholar_ids.length }} 位
                  </span>
                </div>

                <h3 class="m-0 text-[15.5px] font-semibold leading-snug text-ink">
                  <RouterLink
                    :to="{
                      name: 'work-detail',
                      params: { id: item.id },
                      query: detailQuery(achievementResult.data_scope),
                    }"
                    class="text-ink no-underline transition-colors hover:text-brand hover:underline"
                  >
                    {{ item.title }}
                  </RouterLink>
                </h3>

                <p class="mt-1 mb-0 text-[13px] text-ink-secondary">
                  {{ authorLine(item) }}
                </p>

                <p
                  v-if="item.organization_roles.length"
                  class="mt-0.5 mb-0 text-[12.5px] text-ink-muted"
                >
                  {{ organizationSummary(item.organization_roles) }}
                </p>

                <div
                  v-if="item.source_names.length || missingFieldsNote(item.missing_fields)"
                  class="mt-2 flex flex-wrap items-center gap-1.5"
                >
                  <span
                    v-for="source in item.source_names"
                    :key="source"
                    class="rounded bg-subtle px-2 py-0.5 text-[11.5px] text-ink-secondary"
                    :title="source"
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

            <!-- Scholar Editorial Index List -->
            <div
              v-else-if="activeMode === 'scholar' && scholarResult && scholarResult.results.length"
              class="divide-y divide-hairline"
              aria-label="学者检索结果"
            >
              <article
                v-for="item in scholarResult.results"
                :key="item.id"
                class="public-result-card group py-3.5 first:pt-1"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-2">
                    <h3 class="m-0 text-[15.5px] font-semibold leading-snug text-ink">
                      <RouterLink
                        :to="{
                          name: 'scholar-detail',
                          params: { id: item.id },
                          query: detailQuery(scholarResult.data_scope),
                        }"
                        :title="`学者标识：${item.id}`"
                        class="text-ink no-underline transition-colors hover:text-brand hover:underline"
                      >
                        {{ item.name }}
                      </RouterLink>
                    </h3>
                    <span
                      v-if="item.claim_state === 'claimed'"
                      class="tag tag-success"
                    >
                      <BadgeCheck class="h-3 w-3" />
                      <span>已认领门户</span>
                    </span>
                    <span v-else class="tag tag-neutral">待认领门户</span>
                    <span
                      v-if="inferScholarScope(item, scholarResult.data_scope)"
                      :class="[
                        'tag',
                        inferScholarScope(item, scholarResult.data_scope) === 'real'
                          ? 'tag-success'
                          : 'tag-warn',
                      ]"
                    >
                      {{ scopeLabel(inferScholarScope(item, scholarResult.data_scope)!) }}
                    </span>
                  </div>

                  <RouterLink
                    :to="{
                      name: 'coauthor',
                      query: {
                        data_scope: scholarResult.data_scope,
                        scholar_id: item.id,
                        scholar_name: item.name,
                      },
                    }"
                    class="text-[12px] font-medium text-brand no-underline hover:underline"
                  >
                    合作网络 →
                  </RouterLink>
                </div>

                <p class="mt-1 mb-0 text-[13px] text-ink-secondary">
                  {{ scholarSummaryAffiliation(item) }}
                </p>

                <p
                  v-if="item.representative_achievements.length"
                  class="mt-1.5 mb-0 text-[12.5px] text-ink-muted"
                >
                  <span class="font-medium text-ink-secondary">代表成果：</span>
                  <span
                    v-for="(achievement, index) in item.representative_achievements"
                    :key="String(achievement.id ?? index)"
                  >
                    <RouterLink
                      v-if="representativePath(achievement, scholarResult.data_scope)"
                      :to="
                        representativePath(achievement, scholarResult.data_scope) ?? {
                          name: 'public-home',
                        }
                      "
                      class="text-ink-secondary underline-offset-2 hover:text-brand hover:underline"
                    >
                      {{ representativeTitle(achievement) }}
                    </RouterLink>
                    <span v-else>{{ representativeTitle(achievement) }}</span>
                    <span v-if="index + 1 < item.representative_achievements.length">；</span>
                  </span>
                </p>

                <div v-if="missingFieldsNote(item.missing_fields)" class="mt-1.5">
                  <span class="rounded bg-sem-warn-bg px-2 py-0.5 text-[11.5px] text-sem-warn">
                    {{ missingFieldsNote(item.missing_fields) }}
                  </span>
                </div>
              </article>
            </div>

            <!-- Empty Result -->
            <EmptyState
              v-else
              title="没有符合当前条件的公开结果"
              description="可以放宽年份范围、切换全局数据口径，或清除筛选条件后重新检索。"
            >
              <template #actions>
                <button
                  class="btn-secondary"
                  type="button"
                  :disabled="loading"
                  @click="resetFilters"
                >
                  清除全部条件
                </button>
              </template>
            </EmptyState>

            <div v-if="loading" class="text-[12.5px] text-ink-muted" role="status">
              正在加载当前页…
            </div>

            <!-- Clean Pagination Bar -->
            <div class="flex flex-wrap items-center justify-between gap-3 border-t border-hairline pt-3">
              <span class="text-[12.5px] text-ink-muted tabular-nums">
                第 {{ pageNumber }} 页 · 本页 {{ currentResult.results.length }} 条 · 共
                {{ formatNumber(currentResult.total) }} 条
              </span>

              <div class="flex items-center gap-2">
                <button
                  v-if="pageNumber > 2"
                  class="btn-ghost btn-sm"
                  type="button"
                  :disabled="loading"
                  @click="firstPage"
                >
                  回到第 1 页
                </button>
                <button
                  v-if="pageNumber > 1"
                  class="btn-secondary btn-sm"
                  type="button"
                  :disabled="loading"
                  @click="previousPage"
                >
                  <ChevronLeft class="h-3.5 w-3.5" />
                  <span>上一页</span>
                </button>
                <button
                  class="btn-secondary btn-sm"
                  type="button"
                  :disabled="loading || !currentResult.next_cursor"
                  @click="nextPage"
                >
                  <span>下一页</span>
                  <ChevronRight class="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
            <p class="m-0 text-[11.5px] text-ink-muted">
              游标只支持在同一查询快照内向后翻页；修改筛选条件后点击“开始检索”可建立新快照。
            </p>
          </template>
        </div>
      </div>
    </form>
  </div>
</template>
