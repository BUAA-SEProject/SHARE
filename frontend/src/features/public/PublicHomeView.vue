<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { useDebounceFn } from '@vueuse/core'
import {
  ArrowLeft,
  BadgeCheck,
  BookOpen,
  ChevronLeft,
  ChevronRight,
  Loader2,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Users,
  X,
} from '@lucide/vue'
import EntityPicker from './components/EntityPicker.vue'
import HomePortalSection from './components/HomePortalSection.vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import LoadingBar from '../../shared/ui/LoadingBar.vue'

const SlideDrawer = defineAsyncComponent(() => import('../../shared/ui/SlideDrawer.vue'))
import { useScopeStore } from '../../shared/scope'
import {
  defaultSearchForm,
  buildSearchQuery,
  searchFormErrors,
} from './public-query'
import type { SearchFormState } from './public-query'
import {
  PublicApiError,
  loadTopicCatalog,
  searchAchievements,
  searchOrganizations,
  searchScholars,
} from './public-api'
import { isCursorError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  achievementTypeOrder,
  formatBilingualScholarName,
  formatGroupedOrganizations,
  formatNumber,
  formatScholarAffiliations,
  formatYear,
  organizationRoleLabels,
  rolesForAchievementType,
  shortUuid,
  type SortMode,
} from './public-format'
import type {
  AchievementSearchResult,
  AchievementSummary,
  AchievementType,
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
const entityLabels = ref<Record<string, string>>({})
let loadSequence = 0
let activeSearchController: AbortController | null = null

function cancelActiveSearch() {
  activeSearchController?.abort()
  activeSearchController = null
  loadSequence += 1
  loading.value = false
}

const pageSizeChoices = [10, 20, 50]
const sortChoices: SortMode[] = ['relevance', 'time']
const modeChoices: Array<{ value: SearchMode; label: string }> = [
  { value: 'achievement', label: '成果' },
  { value: 'scholar', label: '学者' },
]

function sortOptionLabel(sort: SortMode): string {
  if (form.mode === 'scholar') {
    return sort === 'relevance' ? '相关性优先' : '近期活跃优先'
  }
  return sort === 'relevance' ? '相关性优先' : '年份最新'
}

const roleOptions = computed<OrganizationRole[]>(() =>
  form.mode === 'achievement' && form.types.length === 1
    ? rolesForAchievementType(form.types[0])
    : [],
)
const showOrgRoleFilter = computed(
  () =>
    form.mode === 'achievement' &&
    form.organizationIds.length > 0 &&
    roleOptions.value.length > 1,
)
const currentResult = computed<AchievementSearchResult | ScholarSearchResult | null>(() =>
  activeMode.value === 'achievement' ? achievementResult.value : scholarResult.value,
)
const pageNumber = computed(() => cursorHistory.value.length)
const currentQueryKey = computed(() => {
  if (searchFormErrors(form).length) return ''
  return JSON.stringify(buildSearchQuery(form))
})
const activeQueryKey = computed(() => (lastQuery.value ? JSON.stringify(lastQuery.value) : ''))
const activeFilterCount = computed(() => {
  let count = 0
  if (form.types.length) count += form.types.length
  if (form.yearFrom !== null || form.yearTo !== null) count += 1
  if (form.topicIds.length) count += form.topicIds.length
  if (form.organizationIds.length) count += form.organizationIds.length
  if (form.organizationRole) count += 1
  return count
})
const hasAnyCriteria = computed(() => Boolean(form.q.trim()) || activeFilterCount.value > 0)

function firstQueryText(val: unknown): string {
  if (Array.isArray(val)) return typeof val[0] === 'string' ? val[0].trim() : ''
  return typeof val === 'string' ? val.trim() : ''
}

/**
 * 门户探索态判定（严格对齐规格书 2.2）：
 * 无 q、无 type/types、无 year_from/year_to、无 topic_id/topic_ids、
 * 无 organization_id/organization_ids、无 mode=scholar、且无 browse=1 时进入门户探索态。
 */
const isPortalMode = computed(() => {
  const q = route.query
  if (firstQueryText(q.q)) return false
  if (firstQueryText(q.type) || firstQueryText(q.types)) return false
  if (firstQueryText(q.year_from) || firstQueryText(q.year_to)) return false
  if (firstQueryText(q.topic_id) || firstQueryText(q.topic_ids)) return false
  if (firstQueryText(q.organization_id) || firstQueryText(q.organization_ids)) return false
  if (firstQueryText(q.organization_role)) return false
  if (firstQueryText(q.mode) === 'scholar') return false
  if (firstQueryText(q.browse) === '1') return false
  return true
})

function backToPortal() {
  void router.push({ name: 'public-home', query: {} })
}

function mergeEntityLabels(labels: Record<string, string>) {
  entityLabels.value = { ...entityLabels.value, ...labels }
}

function labelForEntity(id: string): string {
  return entityLabels.value[id] ?? shortUuid(id)
}

function sortedFilters() {
  return form.types.slice().sort().join('|')
}

let suppressAutoSearch = false

const scheduleFacetSearch = useDebounceFn(() => {
  if (!hasSearched.value || suppressAutoSearch) return
  if (searchFormErrors(form).length) return
  if (currentQueryKey.value === activeQueryKey.value) return
  void startNewSearch()
}, 120)

const scheduleYearSearch = useDebounceFn(() => {
  if (!hasSearched.value || suppressAutoSearch) return
  const errors = searchFormErrors(form)
  if (errors.length) {
    validationError.value = errors.join(' ')
    return
  }
  validationError.value = ''
  if (currentQueryKey.value === activeQueryKey.value) return
  void startNewSearch()
}, 450)

watch(sortedFilters, () => {
  if (form.organizationRole && !roleOptions.value.includes(form.organizationRole)) {
    form.organizationRole = ''
  }
})

watch(
  () => form.organizationIds.length,
  (len) => {
    if (len === 0 && form.organizationRole) {
      form.organizationRole = ''
    }
  },
)

watch(
  () => [
    sortedFilters(),
    form.topicIds.join('|'),
    form.organizationIds.join('|'),
    form.organizationRole,
    form.sort,
    form.pageSize,
  ],
  () => {
    if (!hasSearched.value || suppressAutoSearch) return
    scheduleFacetSearch()
  },
)

watch(
  () => [form.yearFrom, form.yearTo],
  () => {
    if (!hasSearched.value || suppressAutoSearch) return
    validationError.value = ''
    scheduleYearSearch()
  },
)

function applyRouteQueryToForm(): boolean {
  let changed = false
  form.dataScope = 'real'
  scopeStore.setScope('real')

  const rawQ = Array.isArray(route.query.q) ? route.query.q[0] : route.query.q
  const nextQ = typeof rawQ === 'string' ? rawQ : ''
  if (nextQ !== form.q) {
    form.q = nextQ
    changed = true
  }

  const rawMode = Array.isArray(route.query.mode) ? route.query.mode[0] : route.query.mode
  const nextMode: SearchMode = rawMode === 'scholar' ? 'scholar' : 'achievement'
  if (form.mode !== nextMode) {
    form.mode = nextMode
    changed = true
  }

  const rawOrg = Array.isArray(route.query.organization_id)
    ? route.query.organization_id[0]
    : route.query.organization_id
  const rawOrgsMulti = Array.isArray(route.query.organization_ids)
    ? route.query.organization_ids[0]
    : route.query.organization_ids
  const rawOrgName = Array.isArray(route.query.organization_name)
    ? route.query.organization_name[0]
    : route.query.organization_name
  const nextOrgs =
    typeof rawOrgsMulti === 'string' && rawOrgsMulti
      ? rawOrgsMulti.split(',').filter(Boolean)
      : typeof rawOrg === 'string' && rawOrg
        ? [rawOrg]
        : []
  if (form.organizationIds.join(',') !== nextOrgs.join(',')) {
    form.organizationIds = nextOrgs
    changed = true
  }
  if (typeof rawOrg === 'string' && rawOrg && typeof rawOrgName === 'string' && rawOrgName) {
    entityLabels.value = { ...entityLabels.value, [rawOrg]: rawOrgName }
  }

  const rawTopic = Array.isArray(route.query.topic_id)
    ? route.query.topic_id[0]
    : route.query.topic_id
  const rawTopicsMulti = Array.isArray(route.query.topic_ids)
    ? route.query.topic_ids[0]
    : route.query.topic_ids
  const rawTopicName = Array.isArray(route.query.topic_name)
    ? route.query.topic_name[0]
    : route.query.topic_name
  const nextTopics =
    typeof rawTopicsMulti === 'string' && rawTopicsMulti
      ? rawTopicsMulti.split(',').filter(Boolean)
      : typeof rawTopic === 'string' && rawTopic
        ? [rawTopic]
        : []
  if (form.topicIds.join(',') !== nextTopics.join(',')) {
    form.topicIds = nextTopics
    changed = true
  }
  if (typeof rawTopic === 'string' && rawTopic && typeof rawTopicName === 'string' && rawTopicName) {
    entityLabels.value = { ...entityLabels.value, [rawTopic]: rawTopicName }
  }

  const rawType = Array.isArray(route.query.type) ? route.query.type[0] : route.query.type
  const rawTypesMulti = Array.isArray(route.query.types) ? route.query.types[0] : route.query.types
  const validTypes = new Set<string>(['paper', 'patent', 'project', 'award'])
  const nextTypes: AchievementType[] =
    typeof rawTypesMulti === 'string' && rawTypesMulti
      ? (rawTypesMulti.split(',').filter((t) => validTypes.has(t)) as AchievementType[])
      : typeof rawType === 'string' && validTypes.has(rawType)
        ? [rawType as AchievementType]
        : []
  if (form.types.join(',') !== nextTypes.join(',')) {
    form.types = nextTypes
    changed = true
  }

  const rawYearFrom = Array.isArray(route.query.year_from)
    ? route.query.year_from[0]
    : route.query.year_from
  const nextYearFrom = typeof rawYearFrom === 'string' && /^\d{4}$/.test(rawYearFrom) ? Number(rawYearFrom) : null
  if (form.yearFrom !== nextYearFrom) {
    form.yearFrom = nextYearFrom
    changed = true
  }
  const rawYearTo = Array.isArray(route.query.year_to) ? route.query.year_to[0] : route.query.year_to
  const nextYearTo = typeof rawYearTo === 'string' && /^\d{4}$/.test(rawYearTo) ? Number(rawYearTo) : null
  if (form.yearTo !== nextYearTo) {
    form.yearTo = nextYearTo
    changed = true
  }

  const rawOrgRole = Array.isArray(route.query.organization_role)
    ? route.query.organization_role[0]
    : route.query.organization_role
  const nextOrgRole = typeof rawOrgRole === 'string' ? (rawOrgRole as OrganizationRole | '') : ''
  if (form.organizationRole !== nextOrgRole) {
    form.organizationRole = nextOrgRole
    changed = true
  }

  const rawSort = Array.isArray(route.query.sort) ? route.query.sort[0] : route.query.sort
  const nextSort: SortMode = rawSort === 'relevance' || rawSort === 'time' ? rawSort : 'relevance'
  if (form.sort !== nextSort) {
    form.sort = nextSort
    changed = true
  }

  const rawPageSize = Array.isArray(route.query.page_size)
    ? route.query.page_size[0]
    : route.query.page_size
  const parsedSize = Number(rawPageSize)
  const nextPageSize = pageSizeChoices.includes(parsedSize) ? parsedSize : 20
  if (form.pageSize !== nextPageSize) {
    form.pageSize = nextPageSize
    changed = true
  }

  return changed
}

watch(
  () => route.query,
  () => {
    if (route.name !== 'public-home') return
    suppressAutoSearch = true
    const changed = applyRouteQueryToForm()
    suppressAutoSearch = false
    if (isPortalMode.value) {
      cancelActiveSearch()
      hasSearched.value = false
      validationError.value = ''
      loadError.value = null
      filtersOpenMobile.value = false
      return
    }
    void resolveMissingEntityLabels()
    if (!hasSearched.value || changed) {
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
  form.q = form.q.trim().slice(0, 200)
  form.dataScope = 'real'
  if (form.mode === 'scholar') form.organizationRole = ''
}

async function loadPage(cursor: string | null): Promise<boolean> {
  if (!lastQuery.value) return false
  activeSearchController?.abort()
  const controller = new AbortController()
  activeSearchController = controller
  const sequence = ++loadSequence
  loading.value = true
  loadError.value = null
  try {
    const query: SearchQuery = cursor ? { ...lastQuery.value, cursor } : { ...lastQuery.value }
    if (activeMode.value === 'achievement') {
      const result = await searchAchievements(query, controller.signal)
      if (controller.signal.aborted || sequence !== loadSequence) return false
      achievementResult.value = result
      scholarResult.value = null
    } else {
      const result = await searchScholars(query, controller.signal)
      if (controller.signal.aborted || sequence !== loadSequence) return false
      scholarResult.value = result
      achievementResult.value = null
    }
    return true
  } catch (cause) {
    if (controller.signal.aborted || sequence !== loadSequence) return false
    loadError.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
    return false
  } finally {
    if (activeSearchController === controller) activeSearchController = null
    if (sequence === loadSequence) loading.value = false
  }
}

async function startNewSearch() {
  normalizeSearchForm()
  const errors = searchFormErrors(form)
  validationError.value = errors.join(' ')
  if (errors.length) return
  const query = buildSearchQuery(form)
  const modeChanged = activeMode.value !== query.mode
  activeMode.value = query.mode
  lastQuery.value = query
  hasSearched.value = true
  cursorHistory.value = [null]
  if (modeChanged) {
    achievementResult.value = null
    scholarResult.value = null
  }
  loadError.value = null

  const nextQuery: Record<string, string> = {}
  if (form.q.trim()) nextQuery.q = form.q.trim()
  if (form.mode !== 'achievement') nextQuery.mode = form.mode
  if (form.types.length === 1) nextQuery.type = form.types[0]
  else if (form.types.length > 1) nextQuery.types = form.types.join(',')
  if (form.yearFrom !== null) nextQuery.year_from = String(form.yearFrom)
  if (form.yearTo !== null) nextQuery.year_to = String(form.yearTo)
  if (form.organizationIds.length === 1) {
    nextQuery.organization_id = form.organizationIds[0]
    const orgName = entityLabels.value[form.organizationIds[0]]
    if (orgName) nextQuery.organization_name = orgName
  } else if (form.organizationIds.length > 1) {
    nextQuery.organization_ids = form.organizationIds.join(',')
  }
  if (form.topicIds.length === 1) {
    nextQuery.topic_id = form.topicIds[0]
    const topicName = entityLabels.value[form.topicIds[0]]
    if (topicName) nextQuery.topic_name = topicName
  } else if (form.topicIds.length > 1) {
    nextQuery.topic_ids = form.topicIds.join(',')
  }
  if (form.organizationRole) nextQuery.organization_role = form.organizationRole
  if (form.sort !== 'relevance') nextQuery.sort = form.sort
  if (form.pageSize !== 20) nextQuery.page_size = String(form.pageSize)
  if (
    !nextQuery.q &&
    !nextQuery.type &&
    !nextQuery.types &&
    !nextQuery.year_from &&
    !nextQuery.year_to &&
    !nextQuery.organization_id &&
    !nextQuery.organization_ids &&
    !nextQuery.topic_id &&
    !nextQuery.topic_ids &&
    !nextQuery.organization_role &&
    nextQuery.mode !== 'scholar'
  ) {
    nextQuery.browse = '1'
  }
  void router.replace({ name: 'public-home', query: nextQuery })
  await loadPage(null)
}

async function switchMode(mode: SearchMode) {
  if (form.mode === mode) return
  suppressAutoSearch = true
  form.mode = mode
  if (mode === 'scholar') {
    form.types = []
    form.organizationRole = ''
  }
  suppressAutoSearch = false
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

async function resetFilters() {
  const preservedMode = form.mode
  suppressAutoSearch = true
  Object.assign(form, defaultSearchForm(), { mode: preservedMode })
  scopeStore.setScope('real')
  validationError.value = ''
  loadError.value = null
  suppressAutoSearch = false
  await startNewSearch()
}

function handleQueryInput() {
  validationError.value = ''
  if (form.q.trim() === '' && lastQuery.value && lastQuery.value.q !== '') {
    void startNewSearch()
  }
}

function removeTypeFilter(t: AchievementType) {
  form.types = form.types.filter((x) => x !== t)
}

function removeTopicFilter(id: string) {
  form.topicIds = form.topicIds.filter((x) => x !== id)
}

function removeOrgFilter(id: string) {
  form.organizationIds = form.organizationIds.filter((x) => x !== id)
}

function clearYears() {
  form.yearFrom = null
  form.yearTo = null
}

function organizationSummary(roles: Record<string, unknown>[]): string {
  return formatGroupedOrganizations(roles, 5, true)
}

function authorLine(summary: AchievementSummary): string {
  const list = summary.authors_display
  if (!list.length) return ''
  return list.length > 8 ? `${list.slice(0, 8).join('、')} 等 ${list.length} 位作者` : list.join('、')
}

function representativeTitle(item: Record<string, unknown>): string {
  return typeof item.title === 'string' ? item.title : '相关成果'
}

function representativePath(item: Record<string, unknown>): string | null {
  return typeof item.id === 'string' ? `/works/${encodeURIComponent(item.id)}` : null
}

function typeLabel(type: string): string {
  return achievementTypeLabels[type as keyof typeof achievementTypeLabels] ?? type
}

function scholarSummaryAffiliation(summary: ScholarSummary): string {
  return formatScholarAffiliations(summary.source_affiliation_and_years)
}

const totalPagesEstimate = computed(() => {
  const total = currentResult.value?.total ?? 0
  if (!total) return 1
  return Math.max(1, Math.ceil(total / form.pageSize))
})

async function resolveMissingEntityLabels() {
  const missingOrgs = form.organizationIds.filter((id) => !entityLabels.value[id])
  const missingTopics = form.topicIds.filter((id) => !entityLabels.value[id])
  const tasks: Promise<void>[] = []
  if (missingOrgs.length) {
    tasks.push(
      searchOrganizations('', 50)
        .then((page) => {
          const next = { ...entityLabels.value }
          let changed = false
          for (const org of page.items) {
            if (missingOrgs.includes(org.id) && next[org.id] !== org.name) {
              next[org.id] = org.name
              changed = true
            }
          }
          if (changed) entityLabels.value = next
        })
        .catch(() => undefined),
    )
  }
  if (missingTopics.length) {
    tasks.push(
      loadTopicCatalog()
        .then((list) => {
          const next = { ...entityLabels.value }
          let changed = false
          for (const topic of list) {
            if (missingTopics.includes(topic.id) && next[topic.id] !== topic.name) {
              next[topic.id] = topic.name
              changed = true
            }
          }
          if (changed) entityLabels.value = next
        })
        .catch(() => undefined),
    )
  }
  await Promise.all(tasks)
}

onMounted(() => {
  suppressAutoSearch = true
  applyRouteQueryToForm()
  suppressAutoSearch = false
  if (!isPortalMode.value) {
    void resolveMissingEntityLabels()
    void startNewSearch()
  }
})

onBeforeUnmount(() => {
  cancelActiveSearch()
})
</script>

<template>
  <HomePortalSection v-if="isPortalMode" />

  <form
    v-else
    class="space-y-3.5"
    aria-label="学术检索"
    @submit.prevent="startNewSearch"
  >
    <!-- Workspace Breadcrumb / Back to Portal Entry -->
    <div class="flex items-center justify-between gap-2">
      <button
        type="button"
        class="btn-ghost btn-sm -ml-2 text-[12.5px] font-medium text-ink-secondary hover:text-brand"
        @click="backToPortal"
      >
        <ArrowLeft class="h-3.5 w-3.5" />
        <span>返回首页概览</span>
      </button>
    </div>
    <!-- Single-row Clean Academic Search Bar -->
    <div class="flex flex-col gap-2 md:flex-row md:items-center">
      <div
        class="inline-flex shrink-0 rounded-[var(--radius-sm)] border border-hairline bg-surface p-0.5"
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
            'inline-flex h-[32px] cursor-pointer items-center gap-1.5 rounded-[4px] px-3.5 text-[13px] font-medium leading-none transition-colors',
            form.mode === choice.value
              ? 'bg-brand text-white'
              : 'text-ink-secondary hover:text-ink',
          ]"
          @click="switchMode(choice.value)"
        >
          <BookOpen v-if="choice.value === 'achievement'" class="h-3.5 w-3.5" />
          <Users v-else class="h-3.5 w-3.5" />
          <span>{{ choice.label }}</span>
        </button>
      </div>

      <div class="relative flex-1">
        <label class="sr-only" for="public-search-input">
          {{ form.mode === 'scholar' ? '搜索学者姓名、别名或研究方向' : '搜索论文、专利、项目、获奖或 DOI' }}
        </label>
        <Search
          class="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-ink-muted"
        />
        <input
          id="public-search-input"
          v-model="form.q"
          name="q"
          type="search"
          maxlength="200"
          autocomplete="off"
          :placeholder="
            form.mode === 'scholar'
              ? '搜索学者姓名、机构或研究方向…'
              : '搜索题名、关键词、作者、DOI 或专利号…'
          "
          class="field-input h-[38px] pl-9 pr-3 text-[13.5px]"
          @input="handleQueryInput"
        />
      </div>

      <div class="flex shrink-0 items-center gap-2">
        <button class="btn-primary h-[38px] px-5" type="submit" :disabled="loading">
          {{ loading ? '检索中…' : '检索' }}
        </button>
        <button
          v-if="hasAnyCriteria"
          class="btn-ghost h-[38px] px-2.5 text-[12.5px]"
          type="button"
          :disabled="loading"
          @click="resetFilters"
        >
          <RotateCcw class="h-3.5 w-3.5" />
          <span>重置</span>
        </button>
        <button
          type="button"
          class="btn-secondary h-[38px] lg:hidden"
          :aria-expanded="filtersOpenMobile"
          @click="filtersOpenMobile = !filtersOpenMobile"
        >
          <SlidersHorizontal class="h-3.5 w-3.5" />
          <span>筛选</span>
          <span v-if="activeFilterCount" class="tag tag-brand px-1.5 text-[11px]">
            {{ activeFilterCount }}
          </span>
        </button>
      </div>
    </div>

    <p
      v-if="validationError"
      class="m-0 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3 py-2 text-[12.5px] text-sem-danger"
      role="alert"
    >
      {{ validationError }}
    </p>

    <!-- 2-Column Academic Workspace -->
    <div class="grid grid-cols-1 gap-6 lg:grid-cols-[232px_minmax(0,1fr)]">
      <!-- Desktop Left Facet Sidebar -->
      <aside
        class="hidden space-y-4 pt-1 lg:sticky lg:top-[64px] lg:block lg:self-start"
        aria-label="筛选条件"
      >
        <div class="flex items-center justify-between">
          <span class="flex items-center gap-1.5 text-[12px] font-semibold tracking-wide text-ink-muted">
            <SlidersHorizontal class="h-3.5 w-3.5" />
            <span>筛选</span>
          </span>
          <button
            v-if="activeFilterCount > 0"
            type="button"
            class="cursor-pointer border-0 bg-transparent p-0 text-[12px] font-medium text-brand hover:underline"
            @click="resetFilters"
          >
            清空筛选
          </button>
        </div>

        <!-- Achievement Types -->
        <fieldset v-if="form.mode === 'achievement'" class="m-0 border-0 p-0">
          <legend class="mb-1.5 text-[12.5px] font-medium text-ink">成果类型</legend>
          <div class="grid grid-cols-2 gap-1.5">
            <label
              v-for="type in achievementTypeOrder"
              :key="type"
              :class="[
                'flex h-[32px] cursor-pointer items-center gap-2 rounded-[var(--radius-sm)] border px-2.5 text-[12.5px] leading-none transition-colors',
                form.types.includes(type)
                  ? 'border-brand/40 bg-brand-soft font-medium text-brand-ink'
                  : 'border-hairline bg-surface text-ink-secondary hover:border-border-strong hover:text-ink',
              ]"
            >
              <input
                v-model="form.types"
                :name="`type-${type}`"
                type="checkbox"
                :value="type"
                class="m-0 h-3.5 w-3.5 shrink-0 accent-brand"
              />
              <span>{{ achievementTypeLabels[type] }}</span>
            </label>
          </div>
        </fieldset>

        <!-- Year Range -->
        <div class="space-y-1.5">
          <span class="block text-[12.5px] font-medium text-ink">年份</span>
          <div class="grid grid-cols-[1fr_auto_1fr] items-center gap-1.5">
            <input
              id="public-year-from"
              name="year_from"
              type="number"
              inputmode="numeric"
              min="1900"
              max="2030"
              placeholder="起始年"
              aria-label="起始年份"
              class="field-input tabular-nums"
              :value="form.yearFrom ?? ''"
              @input="setYear('yearFrom', $event)"
            />
            <span class="text-ink-muted">—</span>
            <input
              id="public-year-to"
              name="year_to"
              type="number"
              inputmode="numeric"
              min="1900"
              max="2030"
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
          label="学科领域"
          placeholder="搜索中英文学科…"
          :initial-labels="entityLabels"
          @labels-change="mergeEntityLabels"
        />

        <!-- Organization Facet -->
        <EntityPicker
          v-model="form.organizationIds"
          kind="organizations"
          :label="form.mode === 'scholar' ? '所属机构' : '机构'"
          placeholder="搜索高校或科研院所…"
          :initial-labels="entityLabels"
          @labels-change="mergeEntityLabels"
        />

        <!-- Conditional Organization Role (only when applicable) -->
        <div v-if="showOrgRoleFilter" class="space-y-1">
          <label for="public-organization-role" class="block text-[12.5px] font-medium text-ink">
            机构角色
          </label>
          <select
            id="public-organization-role"
            v-model="form.organizationRole"
            name="organization_role"
            class="field-select"
          >
            <option value="">全部角色</option>
            <option v-for="role in roleOptions" :key="role" :value="role">
              {{ organizationRoleLabels[role] }}
            </option>
          </select>
        </div>

        <button
          v-if="false"
          class="btn-primary w-full lg:hidden"
          type="button"
          @click="filtersOpenMobile = false"
        >
          完成筛选
        </button>
      </aside>

      <!-- Mobile Filter SlideDrawer -->
      <SlideDrawer :open="filtersOpenMobile" title="筛选条件" width="md" @close="filtersOpenMobile = false">
        <div class="space-y-4">
          <fieldset v-if="form.mode === 'achievement'" class="m-0 border-0 p-0">
            <legend class="mb-1.5 text-[12.5px] font-medium text-ink">成果类型</legend>
            <div class="grid grid-cols-2 gap-1.5">
              <label
                v-for="type in achievementTypeOrder"
                :key="`m-${type}`"
                :class="[
                  'flex h-[32px] cursor-pointer items-center gap-2 rounded-[var(--radius-sm)] border px-2.5 text-[12.5px] leading-none transition-colors',
                  form.types.includes(type)
                    ? 'border-brand/40 bg-brand-soft font-medium text-brand-ink'
                    : 'border-hairline bg-surface text-ink-secondary',
                ]"
              >
                <input
                  v-model="form.types"
                  :name="`m-type-${type}`"
                  type="checkbox"
                  :value="type"
                  class="m-0 h-3.5 w-3.5 shrink-0 accent-brand"
                />
                <span>{{ achievementTypeLabels[type] }}</span>
              </label>
            </div>
          </fieldset>

          <div class="space-y-1.5">
            <span class="block text-[12.5px] font-medium text-ink">年份</span>
            <div class="grid grid-cols-[1fr_auto_1fr] items-center gap-1.5">
              <input
                type="number"
                inputmode="numeric"
                min="1900"
                max="2030"
                placeholder="起始年"
                class="field-input tabular-nums"
                :value="form.yearFrom ?? ''"
                @input="setYear('yearFrom', $event)"
              />
              <span class="text-ink-muted">—</span>
              <input
                type="number"
                inputmode="numeric"
                min="1900"
                max="2030"
                placeholder="结束年"
                class="field-input tabular-nums"
                :value="form.yearTo ?? ''"
                @input="setYear('yearTo', $event)"
              />
            </div>
          </div>

          <EntityPicker
            v-model="form.topicIds"
            kind="topics"
            label="学科领域"
            placeholder="搜索中英文学科…"
            :initial-labels="entityLabels"
            @labels-change="mergeEntityLabels"
          />

          <EntityPicker
            v-model="form.organizationIds"
            kind="organizations"
            :label="form.mode === 'scholar' ? '所属机构' : '机构'"
            placeholder="搜索高校或科研院所…"
            :initial-labels="entityLabels"
            @labels-change="mergeEntityLabels"
          />

          <div class="flex gap-2 pt-2">
            <button
              v-if="activeFilterCount > 0"
              type="button"
              class="btn-secondary flex-1 justify-center"
              @click="resetFilters"
            >
              清空
            </button>
            <button
              type="button"
              class="btn-primary flex-1 justify-center"
              @click="filtersOpenMobile = false"
            >
              完成筛选
            </button>
          </div>
        </div>
      </SlideDrawer>

      <!-- Right Main Results Surface -->
      <div
        ref="resultRegion"
        class="min-w-0 rounded-[var(--radius-md)] border border-hairline bg-surface px-5 py-4"
        aria-live="polite"
      >
        <!-- Error State -->
        <div
          v-if="loadError"
          class="rounded-[var(--radius-md)] border border-sem-danger/30 bg-sem-danger-bg p-5"
          role="alert"
        >
          <h2 class="m-0 text-[15px] font-semibold text-sem-danger">检索未完成</h2>
          <p class="mt-1 mb-0 text-[13px] text-sem-danger">{{ userFacingError(loadError) }}</p>
          <p v-if="isCursorError(loadError)" class="mt-1 mb-0 text-[12px] text-ink-secondary">
            分页状态已过期，点击下方按钮重新加载。
          </p>
          <button class="btn-primary btn-sm mt-3" type="button" @click="startNewSearch">
            重新检索
          </button>
        </div>

        <!-- Initial Skeleton -->
        <div v-else-if="loading && !currentResult" class="space-y-3" role="status">
          <div class="h-7 w-48 animate-pulse rounded bg-subtle" />
          <div
            v-for="n in 6"
            :key="n"
            class="space-y-2 border-b border-hairline py-3.5"
          >
            <div class="h-3.5 w-24 animate-pulse rounded bg-subtle" />
            <div class="h-5 w-4/5 animate-pulse rounded bg-subtle" />
            <div class="h-3.5 w-1/2 animate-pulse rounded bg-subtle" />
          </div>
        </div>

        <!-- Results Loaded -->
        <template v-else-if="currentResult">
          <!-- Clean Results Header: Count on Left, Sort + Page Size on Right -->
          <div class="relative flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
            <div class="flex flex-wrap items-center gap-2">
              <span class="text-[13.5px] text-ink-secondary tabular-nums">
                共 <strong class="font-semibold text-ink">{{ formatNumber(currentResult.total) }}</strong>
                {{ activeMode === 'achievement' ? '项成果' : '位学者' }}
              </span>
              <span
                v-if="loading"
                class="inline-flex items-center gap-1 text-[12px] font-medium text-brand"
                role="status"
              >
                <Loader2 class="h-3 w-3 animate-spin" />
                <span>更新中…</span>
              </span>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <label for="public-sort" class="sr-only">排序方式</label>
              <select
                id="public-sort"
                v-model="form.sort"
                name="sort"
                aria-label="排序方式"
                class="field-select h-[30px] w-auto min-w-[116px] py-0 text-[12.5px]"
              >
                <option v-for="sort in sortChoices" :key="sort" :value="sort">
                  {{ sortOptionLabel(sort) }}
                </option>
              </select>

              <label for="public-page-size" class="sr-only">每页条数</label>
              <select
                id="public-page-size"
                name="page_size"
                aria-label="每页条数"
                :value="form.pageSize"
                class="field-select h-[30px] w-auto min-w-[84px] py-0 text-[12.5px] tabular-nums"
                @change="setPageSize"
              >
                <option v-for="size in pageSizeChoices" :key="size" :value="size">
                  {{ size }} 条/页
                </option>
              </select>
            </div>
            <LoadingBar
              :active="loading"
              label="正在更新检索结果"
              class="absolute inset-x-0 -bottom-[1px]"
            />
          </div>

          <!-- Unified Active Filter Chips (types, years, topics, orgs, role) -->
          <div
            v-if="activeFilterCount > 0"
            class="mt-2.5 flex flex-wrap items-center gap-1.5 text-[12px]"
          >
            <span
              v-for="t in form.types"
              :key="`type-${t}`"
              class="inline-flex h-6 items-center gap-1 rounded bg-brand-soft px-2 font-medium leading-none text-brand-ink"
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
              class="inline-flex h-6 items-center gap-1 rounded bg-brand-soft px-2 font-medium leading-none text-brand-ink tabular-nums"
            >
              {{ form.yearFrom ?? '不限' }}–{{ form.yearTo ?? '不限' }}
              <button
                type="button"
                class="cursor-pointer border-0 bg-transparent p-0 text-brand-ink/70 hover:text-brand-ink"
                aria-label="清除年份"
                @click="clearYears"
              >
                <X class="h-3 w-3" />
              </button>
            </span>

            <span
              v-for="tid in form.topicIds"
              :key="`topic-${tid}`"
              class="inline-flex h-6 items-center gap-1 rounded bg-brand-soft px-2 font-medium leading-none text-brand-ink"
            >
              {{ labelForEntity(tid) }}
              <button
                type="button"
                class="cursor-pointer border-0 bg-transparent p-0 text-brand-ink/70 hover:text-brand-ink"
                :aria-label="`移除领域 ${labelForEntity(tid)}`"
                @click="removeTopicFilter(tid)"
              >
                <X class="h-3 w-3" />
              </button>
            </span>

            <span
              v-for="oid in form.organizationIds"
              :key="`org-${oid}`"
              class="inline-flex h-6 items-center gap-1 rounded bg-brand-soft px-2 font-medium leading-none text-brand-ink"
            >
              {{ labelForEntity(oid) }}
              <button
                type="button"
                class="cursor-pointer border-0 bg-transparent p-0 text-brand-ink/70 hover:text-brand-ink"
                :aria-label="`移除机构 ${labelForEntity(oid)}`"
                @click="removeOrgFilter(oid)"
              >
                <X class="h-3 w-3" />
              </button>
            </span>

            <span
              v-if="form.organizationRole"
              class="inline-flex h-6 items-center gap-1 rounded bg-brand-soft px-2 font-medium leading-none text-brand-ink"
            >
              {{ organizationRoleLabels[form.organizationRole] }}
              <button
                type="button"
                class="cursor-pointer border-0 bg-transparent p-0 text-brand-ink/70 hover:text-brand-ink"
                aria-label="清除机构角色"
                @click="form.organizationRole = ''"
              >
                <X class="h-3 w-3" />
              </button>
            </span>
          </div>

          <!-- Achievement Editorial List -->
          <div
            v-if="activeMode === 'achievement' && achievementResult && achievementResult.results.length"
            :class="[
              'divide-y divide-hairline transition-opacity duration-150',
              loading ? 'opacity-60' : 'opacity-100',
            ]"
            aria-label="成果检索结果"
          >
            <article
              v-for="item in achievementResult.results"
              :key="item.id"
              class="public-result-card group py-3.5 first:pt-3"
            >
              <div class="mb-1 flex flex-wrap items-center gap-2 text-[12px]">
                <span class="tag tag-brand">{{ typeLabel(item.type) }}</span>
                <span class="font-mono text-[12px] text-ink-muted tabular-nums">
                  {{ formatYear(item.statistical_year) }}
                </span>
              </div>

              <h3 class="m-0 text-[15.5px] font-semibold leading-snug text-ink">
                <RouterLink
                  :to="{ name: 'work-detail', params: { id: item.id } }"
                  class="text-ink no-underline transition-colors hover:text-brand hover:underline"
                >
                  {{ item.title }}
                </RouterLink>
              </h3>

              <p v-if="authorLine(item)" class="mt-1 mb-0 text-[13px] text-ink-secondary">
                {{ authorLine(item) }}
              </p>

              <p
                v-if="item.organization_roles.length"
                class="mt-0.5 mb-0 text-[12.5px] text-ink-muted"
              >
                {{ organizationSummary(item.organization_roles) }}
              </p>
            </article>
          </div>

          <!-- Scholar Editorial List -->
          <div
            v-else-if="activeMode === 'scholar' && scholarResult && scholarResult.results.length"
            :class="[
              'divide-y divide-hairline transition-opacity duration-150',
              loading ? 'opacity-60' : 'opacity-100',
            ]"
            aria-label="学者检索结果"
          >
            <article
              v-for="item in scholarResult.results"
              :key="item.id"
              class="public-result-card group py-3.5 first:pt-3"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <h3 class="m-0 text-[15.5px] font-semibold leading-snug text-ink">
                    <RouterLink
                      :to="{ name: 'scholar-detail', params: { id: item.id } }"
                      class="text-ink no-underline transition-colors hover:text-brand hover:underline"
                    >
                      <span>{{ formatBilingualScholarName(item.name, item.aliases).primary }}</span>
                      <span
                        v-if="formatBilingualScholarName(item.name, item.aliases).secondary"
                        class="ml-1.5 text-[13px] font-normal text-ink-muted"
                      >
                        {{ formatBilingualScholarName(item.name, item.aliases).secondary }}
                      </span>
                    </RouterLink>
                  </h3>
                  <span v-if="item.claim_state === 'claimed'" class="tag tag-success">
                    <BadgeCheck class="h-3 w-3" />
                    <span>已认证</span>
                  </span>
                </div>

                <RouterLink
                  :to="{
                    name: 'coauthor',
                    query: { scholar_id: item.id, scholar_name: item.name },
                  }"
                  class="text-[12.5px] font-medium text-brand no-underline hover:underline"
                >
                  合作网络 →
                </RouterLink>
              </div>

              <p v-if="scholarSummaryAffiliation(item)" class="mt-1 mb-0 text-[13px] text-ink-secondary">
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
                    v-if="representativePath(achievement)"
                    :to="representativePath(achievement) ?? { name: 'public-home' }"
                    class="text-ink-secondary underline-offset-2 hover:text-brand hover:underline"
                  >
                    {{ representativeTitle(achievement) }}
                  </RouterLink>
                  <span v-else>{{ representativeTitle(achievement) }}</span>
                  <span v-if="index + 1 < item.representative_achievements.length">；</span>
                </span>
              </p>
            </article>
          </div>

          <!-- Clean Empty State -->
          <EmptyState
            v-else
            title="未找到匹配结果"
            description="试试调整关键词，或放宽年份、机构与学科筛选。"
          >
            <template #actions>
              <button
                class="btn-secondary btn-sm"
                type="button"
                :disabled="loading"
                @click="resetFilters"
              >
                清空筛选
              </button>
            </template>
          </EmptyState>

          <!-- Clean Pagination Bar -->
          <div
            v-if="currentResult.results.length || pageNumber > 1"
            class="mt-2 flex flex-wrap items-center justify-between gap-3 border-t border-hairline pt-3"
          >
            <span class="text-[12.5px] text-ink-muted tabular-nums">
              第 {{ pageNumber }} / {{ formatNumber(totalPagesEstimate) }} 页
            </span>

            <div class="flex items-center gap-2">
              <button
                v-if="pageNumber > 2"
                class="btn-ghost btn-sm"
                type="button"
                :disabled="loading"
                @click="firstPage"
              >
                首页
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
        </template>
      </div>
    </div>
  </form>
</template>
