<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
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
  return value === 'simulated' || value === 'mixed' ? value : 'real'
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
const copiedScholarId = ref(false)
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

async function copyScholarId() {
  if (!scholar.value) return
  try {
    await navigator.clipboard.writeText(scholar.value.id)
    copiedScholarId.value = true
    window.setTimeout(() => { copiedScholarId.value = false }, 1800)
  } catch {
    // 忽略剪贴板权限拒绝
  }
}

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
  <div class="public-stack">
    <nav class="public-meta-strip" aria-label="面包屑">
      <RouterLink :to="{ name: 'public-home' }">公开检索</RouterLink>
      <span aria-hidden="true">/</span>
      <span>学者门户</span>
    </nav>

    <section v-if="loading" class="public-loading" role="status">正在读取公开学者门户…</section>

    <section v-else-if="error" class="public-card public-stack" role="alert">
      <div v-if="isNotFoundError(error)" class="public-empty">
        <h1>该学者公开门户不可见或不存在</h1>
        <p>公开门户只展示当前公开可读的学者实体。</p>
        <RouterLink class="public-button-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
      </div>
      <template v-else>
        <h1>学者门户暂不可用</h1>
        <p class="public-error">{{ userFacingError(error) }}</p>
        <div class="public-actions">
          <button class="public-button" type="button" @click="load">重试</button>
          <RouterLink class="public-button-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
        </div>
      </template>
    </section>

    <template v-else-if="response">
      <section v-if="response.kind === 'merged'" class="public-card public-stack">
        <div class="public-inline">
          <span class="public-badge public-badge--mixed">已合并</span>
          <span class="public-badge">学者 {{ shortUuid(scholarId) }}</span>
        </div>
        <h1>该学者门户已合并更正</h1>
        <p class="public-alert" role="status">
          {{ response.public_message || '该标识已不是当前规范学者门户，请查看保留门户。' }}
        </p>
        <div>
          <h2>请前往以下规范门户</h2>
          <ul class="public-stack" style="margin-top: 0.55rem">
            <li v-for="replacement in response.replacement_ids" :key="replacement">
              <RouterLink
                :to="{ name: 'scholar-detail', params: { id: replacement }, query: { data_scope: dataScope } }"
              >
                查看规范学者门户 {{ shortUuid(replacement) }}
              </RouterLink>
              <span class="public-small">（{{ replacement }}）</span>
            </li>
          </ul>
        </div>
      </section>

      <template v-else-if="scholar">
        <div class="public-grid public-grid--wide">
          <section class="public-card public-stack">
            <div class="public-inline">
              <span
                class="public-badge"
                :class="scholar.claim_state === 'claimed' ? 'public-badge--success' : 'public-badge--muted'"
              >
                {{ scholar.claim_state === 'claimed' ? '门户已认领' : '门户待认领' }}
              </span>
              <span class="public-badge" :class="`public-badge--${dataScope}`">
                {{ dataScopeLabels[dataScope] }}
              </span>
              <span class="public-small">公开更新：{{ formatDateTime(scholar.public_updated_at) }}</span>
            </div>
            <h1>{{ scholar.name }}</h1>
            <p v-if="scholar.aliases.length" class="public-result-authors">
              别名：{{ scholar.aliases.join('、') }}
            </p>
            <div v-if="knownAffiliations.length" class="public-tags" aria-label="关联公开机构">
              <span v-for="org in knownAffiliations.slice(0, 6)" :key="org" class="public-tag public-tag--keyword">
                {{ org }}
              </span>
            </div>
            <div>
              <h2>公开简介</h2>
              <p class="public-stack" style="margin-top: 0.4rem">
                {{ scholar.biography || '该学者暂未公开简介。' }}
              </p>
            </div>
            <div>
              <h2>公开领域</h2>
              <p v-if="topicsLoading" class="public-small">正在加载领域名称…</p>
              <p v-else-if="topicsError" class="public-small">{{ topicsError }}（下方可能显示领域标识）</p>
              <div v-if="scholarTopics.length" class="public-tags" style="margin-top: 0.45rem">
                <span v-for="topic in scholarTopics" :key="topic.id" class="public-tag">
                  {{ topic.name }}
                  <span class="public-small">（{{ topic.meta }}）</span>
                </span>
              </div>
              <p v-else class="public-small">该学者暂未公开领域分类。</p>
            </div>
            <div class="public-actions">
              <RouterLink class="public-button" :to="claimLink(scholar.id)">认领此门户</RouterLink>
              <RouterLink class="public-button-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
            </div>
            <p class="public-small">
              {{ scholar.claim_state === 'claimed'
                ? '该门户已被认领；如发现归属有误，仍可从认领入口发起新的归属申请或争议。'
                : '认领入口会预填该学者标识；需先登录，再按控制渠道完成验证和审核。' }}
            </p>
          </section>

          <aside class="public-stack">
            <section class="public-card public-stack">
              <h2>门户信息</h2>
              <dl class="public-kv">
                <dt>学者标识</dt>
                <dd>
                  <span class="public-mono-chip">
                    <span :title="scholar.id">{{ shortUuid(scholar.id) }}</span>
                    <button type="button" class="public-copy-btn" @click="copyScholarId">
                      {{ copiedScholarId ? '已复制' : '复制' }}
                    </button>
                  </span>
                </dd>
                <dt>认领状态</dt>
                <dd>{{ scholar.claim_state === 'claimed' ? '已认领' : '待认领' }}</dd>
                <dt>公开查询范围</dt>
                <dd>{{ dataScopeLabels[dataScope] }}</dd>
                <dt>公开成果</dt>
                <dd>{{ formatNumber(achievementsTotal) }} 项</dd>
                <template v-if="knownAffiliations.length">
                  <dt>署名机构</dt>
                  <dd>{{ knownAffiliations.slice(0, 3).join('、') }}</dd>
                </template>
              </dl>
            </section>
            <section class="public-card public-stack">
              <h2>下一步</h2>
              <RouterLink
                class="public-button-secondary"
                :to="{ name: 'coauthor', query: { data_scope: dataScope, scholar_id: scholar.id, scholar_name: scholar.name } }"
              >
                在合作网络中查看
              </RouterLink>
              <RouterLink
                class="public-button-secondary"
                :to="{ name: 'stats', query: { data_scope: dataScope } }"
              >
                查看统计仪表盘
              </RouterLink>
            </section>
          </aside>
        </div>

        <section class="public-card public-stack">
          <div class="public-section-heading">
            <div>
              <h2>公开成果</h2>
              <p class="public-small">共 {{ formatNumber(achievementsTotal) }} 项已确认关联的公开成果</p>
            </div>
            <div class="public-segmented" role="group" aria-label="按成果类型筛选">
              <button
                v-for="choice in typeChoices"
                :key="choice.value || 'all'"
                type="button"
                :class="{ 'is-active': activeType === choice.value }"
                :aria-pressed="activeType === choice.value"
                :disabled="achievementsLoading"
                @click="changeType(choice.value)"
              >
                {{ choice.label }}
              </button>
            </div>
          </div>

          <p
            v-if="visibilityAdjusted"
            class="public-alert public-alert--warning"
            role="status"
          >
            部分已下架条目已隐藏：已加载页中累计隐藏 {{ removedInLoadedPages }} 项，总数按查询时刻计算。
          </p>

          <div v-if="achievementsLoading" class="public-loading" role="status">
            正在读取该学者的公开成果…
          </div>
          <div v-else-if="achievementsError" class="public-error" role="alert">
            <p>{{ userFacingError(achievementsError) }}</p>
            <p v-if="isCursorError(achievementsError)">重试将保留当前筛选条件，从第一页重新加载。</p>
            <div class="public-actions">
              <button class="public-button" type="button" @click="retryAchievements">重试加载</button>
            </div>
          </div>
          <template v-else>
            <div v-if="achievements.length" class="public-result-list">
              <article v-for="item in achievements" :key="item.id" class="public-result-card">
                <div class="public-result-header">
                  <h3 class="public-result-title">
                    <RouterLink
                      :to="{ name: 'work-detail', params: { id: item.id }, query: { data_scope: dataScope } }"
                    >
                      {{ item.title }}
                    </RouterLink>
                  </h3>
                  <div class="public-meta-strip">
                    <span class="public-badge">{{ typeLabel(item.type) }}</span>
                    <span class="public-badge" :class="`public-badge--${item.data_scope}`">
                      {{ scopeLabel(item.data_scope) }}
                    </span>
                    <span>{{ formatYear(item.statistical_year) }}</span>
                  </div>
                </div>
                <p class="public-result-authors">
                  {{ item.authors_display.length ? item.authors_display.join('、') : '未提供作者署名' }}
                </p>
                <p v-if="item.organization_roles.length" class="public-small">
                  {{ organizationSummary(item.organization_roles) }}
                </p>
                <div class="public-tags">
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
            <div v-else-if="!achievementsNextCursor" class="public-empty">
              <strong>暂无可展示的公开成果</strong>
              <p>该学者在当前类型与数据范围下没有已确认关联的公开成果。</p>
            </div>

            <div v-if="achievements.length || achievementsNextCursor" class="public-pager">
              <span class="public-pager-info">
                已加载 {{ achievements.length }} 项 · 共 {{ formatNumber(achievementsTotal) }} 项
              </span>
              <button
                v-if="achievementsNextCursor"
                class="public-button-secondary"
                type="button"
                :disabled="achievementsLoadingMore"
                @click="loadAchievements(false)"
              >
                {{ achievementsLoadingMore ? '正在加载…' : '加载更多' }}
              </button>
            </div>
          </template>
        </section>
      </template>

      <section v-else class="public-empty">
        <strong>门户不可用</strong>
        <p>服务端返回了空的学者门户。</p>
      </section>
    </template>
  </div>
</template>
