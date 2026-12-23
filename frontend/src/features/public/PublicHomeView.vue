<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import EntityPicker from './components/EntityPicker.vue'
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
  DataScope,
  OrganizationRole,
  ScholarSearchResult,
  ScholarSummary,
  SearchQuery,
} from './public-types'

type SearchMode = 'achievement' | 'scholar'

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
  () => hasSearched.value && currentQueryKey.value !== '' && currentQueryKey.value !== activeQueryKey.value,
)
const selectedRoleNote = computed(() =>
  form.mode === 'scholar'
    ? '学者机构过滤按人员署名机构关系，不使用成果机构角色。'
    : roleDisabled.value
      ? '指定机构角色时只能保留一个成果类型；当前由成果类型自动判定。'
      : '',
)

function scopeLabel(scope: string): string {
  return dataScopeLabels[scope as DataScope] ?? scope
}

function sortExplanationText(): string {
  if (activeMode.value === 'achievement') return '成果排序依据'
  return '学者排序依据'
}

function sortedFilters() {
  return form.types.slice().sort().join('|')
}

watch(sortedFilters, () => {
  if (form.organizationRole && !roleOptions.value.includes(form.organizationRole)) {
    form.organizationRole = ''
  }
})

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
  requestAnimationFrame(() => resultRegion.value?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }))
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
    requestAnimationFrame(() => resultRegion.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }))
  }
}

async function previousPage() {
  if (cursorHistory.value.length <= 1 || loading.value) return
  const targetCursor = cursorHistory.value[cursorHistory.value.length - 2] ?? null
  const success = await loadPage(targetCursor)
  if (success) {
    cursorHistory.value = cursorHistory.value.slice(0, -1)
    requestAnimationFrame(() => resultRegion.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }))
  }
}

async function firstPage() {
  if (cursorHistory.value.length <= 1 || loading.value) return
  const success = await loadPage(null)
  if (success) {
    cursorHistory.value = [null]
    requestAnimationFrame(() => resultRegion.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }))
  }
}

function inferScholarScope(item: ScholarSummary, resultScope: string): 'real' | 'simulated' | null {
  if (resultScope === 'real' || resultScope === 'simulated') return resultScope
  if (/^Demo\s+\d+/i.test(item.name)) return 'simulated'
  if (item.source_affiliation_and_years.some((entry) => /Demo Synthetic/i.test(entry))) return 'simulated'
  return 'real'
}

async function resetFilters() {
  Object.assign(form, defaultSearchForm())
  validationError.value = ''
  loadError.value = null
  await startNewSearch()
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
  void startNewSearch()
})
</script>

<template>
  <section class="public-hero">
    <div class="public-hero-copy">
      <span class="public-hero-eyebrow">学术发现 · SHARE</span>
      <h1>从公开成果出发，找到可信的学术连接</h1>
      <p>
        检索论文、专利、项目与获奖，浏览公开学者门户；每一次结果均附带数据范围、
        查询快照与排序说明，真实数据与模拟数据明确区分。
      </p>
      <div class="public-meta-strip">
        <span class="public-badge public-badge--real">真实数据</span>
        <span class="public-badge public-badge--simulated">模拟数据</span>
        <span class="public-badge public-badge--mixed">混合浏览</span>
        <span>公开检索无需登录</span>
      </div>
    </div>
  </section>

  <form class="public-card public-stack" aria-label="公开检索条件" @submit.prevent="startNewSearch">
    <div class="public-section-heading">
      <div>
        <h2>公开检索</h2>
        <p class="public-small">选择成果或学者，输入 DOI、题名、姓名或关键词；留空可直接浏览。</p>
      </div>
      <div class="public-segmented" role="group" aria-label="检索模式">
        <button
          v-for="choice in modeChoices"
          :key="choice.value"
          type="button"
          :class="{ 'is-active': form.mode === choice.value }"
          :aria-pressed="form.mode === choice.value"
          :disabled="loading"
          @click="switchMode(choice.value)"
        >
          {{ choice.label }}
        </button>
      </div>
    </div>

    <div class="public-search-bar">
      <label class="public-field" for="public-search-q">
        <span>{{ form.mode === 'scholar' ? '学者姓名、别名或关键词' : '关键词、题名或 DOI' }}</span>
      </label>
      <div class="public-search-row">
        <input
          id="public-search-q"
          v-model="form.q"
          type="search"
          maxlength="200"
          autocomplete="off"
          :placeholder="form.mode === 'scholar' ? '例如：Robillard、Demo 000001' : '输入 DOI、题名或关键词；留空为浏览全部'"
          @input="validationError = ''"
        />
        <div class="public-actions">
          <button class="public-button" type="submit" :disabled="loading">
            {{ loading ? '检索中…' : '开始检索' }}
          </button>
          <button class="public-button-secondary" type="button" :disabled="loading" @click="resetFilters">
            清除条件
          </button>
        </div>
      </div>
      <span class="public-label-note">关键词最长 200 字符；支持精确 DOI、题名及学者姓名匹配。</span>
    </div>

    <p v-if="validationError" class="public-error" role="alert">{{ validationError }}</p>
    <p v-if="filtersDirty" class="public-alert public-alert--warning" role="status">
      筛选条件已修改，点击“开始检索”刷新结果；当前列表仍对应上一次查询。
    </p>

    <div class="public-filter-grid public-filter-grid--4">
      <fieldset v-if="form.mode === 'achievement'" class="public-field" style="grid-column: 1 / -1">
        <legend class="public-sr-only">成果类型</legend>
        <span>成果类型</span>
        <div class="public-chip-group">
          <label v-for="type in achievementTypeOrder" :key="type" class="public-choice">
            <input v-model="form.types" type="checkbox" :value="type" />
            <span>{{ achievementTypeLabels[type] }}</span>
          </label>
        </div>
        <span class="public-label-note">多选时取并集；全不选表示浏览全部四类成果。</span>
      </fieldset>

      <div class="public-field">
        <label for="public-data-scope">数据范围</label>
        <select id="public-data-scope" v-model="form.dataScope">
          <option v-for="scope in scopeChoices" :key="scope" :value="scope">{{ dataScopeLabels[scope] }}</option>
        </select>
        <span class="public-label-note">模拟数据需显式选择。</span>
      </div>

      <div class="public-field">
        <label for="public-sort">排序方式</label>
        <select id="public-sort" v-model="form.sort">
          <option v-for="sort in sortChoices" :key="sort" :value="sort">{{ sortLabels[sort] }}</option>
        </select>
        <span class="public-label-note">可展开结果区查看排序依据。</span>
      </div>

      <div class="public-field">
        <label for="public-year-from">起始年份</label>
        <input
          id="public-year-from"
          type="number"
          inputmode="numeric"
          min="1000"
          max="9999"
          placeholder="不限制"
          :value="form.yearFrom ?? ''"
          @input="setYear('yearFrom', $event)"
        />
      </div>

      <div class="public-field">
        <label for="public-year-to">结束年份</label>
        <input
          id="public-year-to"
          type="number"
          inputmode="numeric"
          min="1000"
          max="9999"
          placeholder="不限制"
          :value="form.yearTo ?? ''"
          @input="setYear('yearTo', $event)"
        />
      </div>

      <div class="public-field">
        <label for="public-page-size">每页条数</label>
        <select id="public-page-size" :value="form.pageSize" @change="setPageSize">
          <option v-for="size in pageSizeChoices" :key="size" :value="size">{{ size }} 条</option>
        </select>
        <span class="public-label-note">单页最多展示 50 条。</span>
      </div>

      <div v-if="form.mode === 'achievement'" class="public-field">
        <label for="public-organization-role">成果机构角色</label>
        <select
          id="public-organization-role"
          v-model="form.organizationRole"
          :disabled="roleDisabled"
        >
          <option value="">由成果类型自动判定</option>
          <option v-for="role in roleOptions" :key="role" :value="role">
            {{ organizationRoleLabels[role] }}
          </option>
        </select>
        <span v-if="selectedRoleNote" class="public-label-note">{{ selectedRoleNote }}</span>
      </div>

      <EntityPicker
        v-model="form.topicIds"
        kind="topics"
        label="领域（可选）"
        hint="多选取并集，最多 20 项。"
        placeholder="搜索主题或学科名称"
      />

      <EntityPicker
        v-model="form.organizationIds"
        kind="organizations"
        :label="form.mode === 'scholar' ? '人员署名机构（可选）' : '成果机构（可选）'"
        :hint="form.mode === 'scholar' ? '按人员历史署名机构过滤。' : '按成果关联机构过滤。'"
        placeholder="搜索已确认机构名称"
      />
    </div>
  </form>

  <section
    v-if="loadError"
    ref="resultRegion"
    class="public-card public-error"
    role="alert"
    aria-live="assertive"
  >
    <h2>检索未完成</h2>
    <p>{{ userFacingError(loadError) }}</p>
    <p v-if="isCursorError(loadError)" class="public-small">
      查询快照已失效或参数已变化，请重新执行一次检索以获取新的游标。
    </p>
    <div class="public-actions">
      <button class="public-button" type="button" @click="startNewSearch">重新检索</button>
    </div>
  </section>

  <section v-else-if="loading && !currentResult" class="public-loading" role="status">
    正在检索公开数据…
  </section>

  <section
    v-else-if="currentResult"
    ref="resultRegion"
    class="public-stack"
    aria-live="polite"
  >
    <div class="public-card public-stack">
      <div class="public-section-heading">
        <div>
          <h2>{{ activeMode === 'achievement' ? '成果结果' : '学者结果' }}</h2>
          <p class="public-small">
            共 {{ formatNumber(currentResult.total) }} 条 · 第 {{ pageNumber }} 页 · 每页
            {{ currentResult.page_size }} 条
          </p>
        </div>
        <div class="public-meta-strip">
          <span class="public-badge" :class="`public-badge--${currentResult.data_scope}`">
            {{ scopeLabel(currentResult.data_scope) }}
          </span>
          <span>真实 {{ formatNumber(currentResult.real_count) }}</span>
          <span>模拟 {{ formatNumber(currentResult.simulated_count) }}</span>
          <span :title="`完整数据版本：v${currentResult.data_version}`">数据版本 {{ formatShortVersion(currentResult.data_version) }}</span>
        </div>
      </div>

      <p
        v-if="currentResult.visibility_adjusted"
        class="public-alert public-alert--warning"
        role="status"
      >
        部分已下架条目已隐藏：本页有 {{ currentResult.removed_in_page }} 项已下架，总数按查询时刻计算。
      </p>

      <div class="public-snapshot">
        <span>查询快照有效期至 <time :datetime="currentResult.expires_at">{{ formatDateTime(currentResult.expires_at) }}</time></span>
        <span>统计截止 <time :datetime="currentResult.cutoff_at">{{ formatDateTime(currentResult.cutoff_at) }}</time></span>
        <span>生成于 {{ formatDateTime(currentResult.generated_at) }}</span>
      </div>

      <div class="public-grid" style="align-items: start">
        <details class="public-sort-box">
          <summary>{{ sortExplanationText() }}</summary>
          <dl v-if="explanationRows(currentResult.sort_explanation, activeMode).length" class="public-kv">
            <template v-for="row in explanationRows(currentResult.sort_explanation, activeMode)" :key="row.key">
              <dt>{{ row.label }}</dt>
              <dd>{{ row.text }}</dd>
            </template>
          </dl>
          <p v-else class="public-small">服务端未返回额外排序解释。</p>
        </details>

        <details class="public-sort-box">
          <summary>生效筛选</summary>
          <dl v-if="explanationRows(currentResult.applied_filters, activeMode).length" class="public-kv">
            <template v-for="row in explanationRows(currentResult.applied_filters, activeMode)" :key="row.key">
              <dt>{{ row.label }}</dt>
              <dd>{{ row.text }}</dd>
            </template>
          </dl>
          <p v-else class="public-small">本次查询没有附加筛选。</p>
        </details>
      </div>
    </div>

    <div
      v-if="activeMode === 'achievement' && achievementResult"
      class="public-result-list"
      aria-label="成果检索结果"
    >
      <article
        v-for="item in achievementResult.results"
        :key="item.id"
        class="public-result-card"
      >
        <div class="public-result-header">
          <h3 class="public-result-title">
            <RouterLink
              :to="{ name: 'work-detail', params: { id: item.id }, query: detailQuery(achievementResult.data_scope) }"
            >
              {{ item.title }}
            </RouterLink>
          </h3>
          <div class="public-meta-strip">
            <span class="public-badge">{{ typeLabel(item.type) }}</span>
            <span class="public-badge" :class="`public-badge--${item.data_scope}`">{{ scopeLabel(item.data_scope) }}</span>
            <span>{{ formatYear(item.statistical_year) }}</span>
          </div>
        </div>
        <p class="public-result-authors">{{ authorLine(item) }}</p>
        <p v-if="item.organization_roles.length" class="public-small">
          {{ organizationSummary(item.organization_roles) }}
        </p>
        <div class="public-tags">
          <span v-if="item.confirmed_scholar_ids.length" class="public-tag">
            已确认学者 {{ item.confirmed_scholar_ids.length }} 位
          </span>
          <span
            v-for="source in item.source_names"
            :key="source"
            class="public-tag"
            :title="source"
          >
            {{ formatSourceName(source) }}
          </span>
          <span v-if="missingFieldsNote(item.missing_fields)" class="public-tag">
            {{ missingFieldsNote(item.missing_fields) }}
          </span>
        </div>
      </article>
    </div>

    <div
      v-else-if="activeMode === 'scholar' && scholarResult"
      class="public-result-list"
      aria-label="学者检索结果"
    >
      <article v-for="item in scholarResult.results" :key="item.id" class="public-result-card">
        <div class="public-result-header">
          <h3 class="public-result-title">
            <RouterLink
              :to="{ name: 'scholar-detail', params: { id: item.id }, query: detailQuery(scholarResult.data_scope) }"
              :title="`学者标识：${item.id}`"
            >
              {{ item.name }}
            </RouterLink>
          </h3>
          <div class="public-meta-strip">
            <span
              v-if="inferScholarScope(item, scholarResult.data_scope)"
              class="public-badge"
              :class="`public-badge--${inferScholarScope(item, scholarResult.data_scope)}`"
            >
              {{ scopeLabel(inferScholarScope(item, scholarResult.data_scope)!) }}
            </span>
            <span class="public-badge" :class="item.claim_state === 'claimed' ? 'public-badge--success' : 'public-badge--muted'">
              {{ item.claim_state === 'claimed' ? '已认领门户' : '待认领门户' }}
            </span>
          </div>
        </div>
        <p class="public-result-authors">{{ scholarSummaryAffiliation(item) }}</p>
        <p v-if="item.representative_achievements.length" class="public-small">
          代表成果：
          <span v-for="(achievement, index) in item.representative_achievements" :key="String(achievement.id ?? index)">
            <RouterLink
              v-if="representativePath(achievement, scholarResult.data_scope)"
              :to="representativePath(achievement, scholarResult.data_scope) ?? { name: 'public-home' }"
            >
              {{ representativeTitle(achievement) }}
            </RouterLink>
            <span v-else>{{ representativeTitle(achievement) }}</span>
            <span v-if="index + 1 < item.representative_achievements.length">；</span>
          </span>
        </p>
        <div v-if="missingFieldsNote(item.missing_fields)" class="public-tags">
          <span class="public-tag">{{ missingFieldsNote(item.missing_fields) }}</span>
        </div>
      </article>
    </div>

    <div v-if="loading" class="public-small" role="status">正在加载当前页…</div>

    <div v-if="!currentResult.results.length" class="public-empty">
      <strong>没有符合当前条件的公开结果</strong>
      <p>可以放宽年份或数据范围，或清除筛选条件后重新检索。</p>
      <button class="public-button-secondary" type="button" :disabled="loading" @click="resetFilters">
        清除全部条件
      </button>
    </div>

    <div class="public-pager">
      <span class="public-pager-info">
        第 {{ pageNumber }} 页 · 本页 {{ currentResult.results.length }} 条 · 共
        {{ formatNumber(currentResult.total) }} 条
      </span>
      <div class="public-actions">
        <button
          v-if="pageNumber > 2"
          class="public-button-ghost"
          type="button"
          :disabled="loading"
          @click="firstPage"
        >
          回到第 1 页
        </button>
        <button
          class="public-button-secondary"
          type="button"
          :disabled="loading || pageNumber <= 1"
          @click="previousPage"
        >
          上一页
        </button>
        <button
          class="public-button-secondary"
          type="button"
          :disabled="loading || !currentResult.next_cursor"
          @click="nextPage"
        >
          下一页
        </button>
      </div>
    </div>
    <p class="public-small">
      翻页保持在同一查询快照内；修改筛选条件后点击“开始检索”可建立新快照。
    </p>
  </section>

  <section v-else-if="hasSearched" class="public-empty">
    <strong>当前没有可展示的数据</strong>
    <p>请调整检索条件或数据范围后重试。</p>
  </section>
</template>
