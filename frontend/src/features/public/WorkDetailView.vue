<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { getAchievement, PublicApiError } from './public-api'
import { isNotFoundError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  awardIdentifierTypeLabels,
  awardReleaseStatusLabels,
  dataScopeLabels,
  datePrecisionLabels,
  fieldLabel,
  formatAmount,
  formatDate,
  formatDateTime,
  formatSourceName,
  formatValue,
  formatYear,
  organizationRoleLabels,
  paperKindLabels,
  patentKindLabels,
  projectStatusLabels,
  scholarRoleLabels,
  shortUuid,
  topicSystemLabels,
} from './public-format'
import type {
  AchievementDetailResponse,
  DataScope,
  OrganizationRole,
  PublicAchievement,
} from './public-types'

type DetailRow = { label: string; value: string; href?: string }
type AchievementDetails = PublicAchievement['type_details']

const route = useRoute()
const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const result = ref<AchievementDetailResponse | null>(null)
let requestSequence = 0

function resolveScope(value: unknown): DataScope {
  return value === 'simulated' || value === 'mixed' ? value : 'real'
}

const achievementId = computed(() => String(route.params.id ?? ''))
const dataScope = computed(() => resolveScope(route.query.data_scope))
const achievement = computed(() => result.value?.achievement ?? null)
const kind = computed(() => result.value?.kind ?? null)
const kindLabel = computed(() => {
  if (kind.value === 'merged') return '已合并'
  if (kind.value === 'split') return '已拆分'
  return ''
})

function externalLink(
  href: string | null | undefined,
  fallback = '未提供',
): Pick<DetailRow, 'value' | 'href'> {
  return href ? { value: href, href } : { value: fallback }
}

function detailRows(details: AchievementDetails): DetailRow[] {
  switch (details.type) {
    case 'paper':
      return [
        { label: fieldLabel('paper_kind'), value: paperKindLabels[details.paper_kind] ?? details.paper_kind },
        { label: fieldLabel('doi'), value: formatValue(details.doi) },
        { label: fieldLabel('venue'), value: formatValue(details.venue) },
        { label: fieldLabel('published_on'), value: formatDate(details.published_on) },
        { label: fieldLabel('abstract'), value: formatValue(details.abstract) },
        {
          label: fieldLabel('open_access_url'),
          ...externalLink(details.open_access_url),
        },
      ]
    case 'patent':
      return [
        { label: fieldLabel('office'), value: details.office },
        { label: fieldLabel('application_number'), value: details.application_number },
        { label: fieldLabel('publication_numbers'), value: details.publication_numbers.join('、') },
        { label: fieldLabel('patent_kind'), value: patentKindLabels[details.patent_kind] ?? details.patent_kind },
        { label: fieldLabel('applied_on'), value: formatDate(details.applied_on) },
        { label: fieldLabel('granted_on'), value: formatDate(details.granted_on) },
        ...(details.applied_on_precision && details.applied_on_precision !== 'unknown'
          ? [{
              label: fieldLabel('applied_on_precision'),
              value: datePrecisionLabels[details.applied_on_precision] ?? details.applied_on_precision,
            }]
          : []),
        ...(details.granted_on_precision && details.granted_on_precision !== 'unknown'
          ? [{
              label: fieldLabel('granted_on_precision'),
              value: datePrecisionLabels[details.granted_on_precision] ?? details.granted_on_precision,
            }]
          : []),
        { label: fieldLabel('legal_status'), value: formatValue(details.legal_status) },
        { label: fieldLabel('grant_evidence_url'), ...externalLink(details.grant_evidence_url) },
      ]
    case 'project':
      return [
        { label: fieldLabel('funder'), value: details.funder },
        { label: fieldLabel('approval_number'), value: details.approval_number },
        { label: fieldLabel('program'), value: formatValue(details.program) },
        { label: fieldLabel('start_on'), value: formatDate(details.start_on) },
        { label: fieldLabel('end_on'), value: formatDate(details.end_on) },
        { label: fieldLabel('status'), value: projectStatusLabels[details.status] ?? details.status },
        ...(details.start_on_precision && details.start_on_precision !== 'unknown'
          ? [{
              label: fieldLabel('start_on_precision'),
              value: datePrecisionLabels[details.start_on_precision] ?? details.start_on_precision,
            }]
          : []),
        ...(details.end_on_precision && details.end_on_precision !== 'unknown'
          ? [{
              label: fieldLabel('end_on_precision'),
              value: datePrecisionLabels[details.end_on_precision] ?? details.end_on_precision,
            }]
          : []),
        { label: fieldLabel('amount'), value: formatAmount(details.amount, details.currency) },
      ]
    case 'award':
      return [
        { label: fieldLabel('award_system'), value: details.award_system },
        { label: fieldLabel('award_year'), value: `${details.award_year} 年` },
        { label: fieldLabel('category'), value: details.category },
        { label: fieldLabel('grade'), value: formatValue(details.grade) },
        { label: fieldLabel('official_entry_id'), value: formatValue(details.official_entry_id) },
        { label: fieldLabel('issuer'), value: formatValue(details.issuer) },
        { label: fieldLabel('announcement_date'), value: formatDate(details.announcement_date) },
        {
          label: fieldLabel('announcement_date_precision'),
          value: datePrecisionLabels[details.announcement_date_precision ?? 'unknown'] ?? '日期精度未知',
        },
        {
          label: fieldLabel('release_status'),
          value: awardReleaseStatusLabels[details.release_status ?? 'unknown'] ?? '状态未知',
        },
        {
          label: fieldLabel('identifier_type'),
          value: awardIdentifierTypeLabels[details.identifier_type ?? 'unknown'] ?? '编号类型未知',
        },
        { label: fieldLabel('local_sequence'), value: formatValue(details.local_sequence) },
        { label: fieldLabel('announcement_url'), ...externalLink(details.announcement_url) },
      ]
  }
}

const rows = computed<DetailRow[]>(() => {
  const details = result.value?.achievement?.type_details
  return details ? detailRows(details) : []
})

const patentVersions = computed(() => {
  const details = result.value?.achievement?.type_details
  return details?.type === 'patent' ? (details.publication_versions ?? []) : []
})

const fundingEvents = computed(() => {
  const details = result.value?.achievement?.type_details
  return details?.type === 'project' ? (details.funding_events ?? []) : []
})

const copiedId = ref(false)

async function copyAchievementId() {
  if (!achievement.value) return
  try {
    await navigator.clipboard.writeText(achievement.value.id)
    copiedId.value = true
    window.setTimeout(() => { copiedId.value = false }, 1800)
  } catch {
    // 忽略剪贴板权限拒绝
  }
}

function normalizeIdentifiers(raw: unknown): Array<{ key: string; label: string; value: string; href?: string }> {
  const entries: Array<[string, string]> = []
  const visit = (item: unknown) => {
    if (!item) return
    if (Array.isArray(item)) {
      for (const child of item) visit(child)
      return
    }
    if (typeof item === 'object') {
      const record = item as Record<string, unknown>
      if (typeof record.kind === 'string' && typeof record.value === 'string') {
        entries.push([record.kind, record.value])
        return
      }
      for (const [k, v] of Object.entries(record)) {
        if (v === null || v === undefined || v === '') continue
        if (typeof v === 'string' || typeof v === 'number') {
          entries.push([k, String(v)])
        } else if (typeof v === 'object') {
          visit(v)
        }
      }
    }
  }
  visit(raw)
  const seen = new Set<string>()
  const rowsList: Array<{ key: string; label: string; value: string; href?: string }> = []
  for (const [k, v] of entries) {
    const clean = v.trim()
    if (!clean) continue
    const dedup = `${k.toLowerCase()}|${clean}`
    if (seen.has(dedup)) continue
    seen.add(dedup)
    const lower = k.toLowerCase()
    const href =
      lower === 'doi'
        ? `https://doi.org/${encodeURIComponent(clean).replace(/%2F/gi, '/')}`
        : /^https?:\/\//i.test(clean)
          ? clean
          : undefined
    rowsList.push({
      key: dedup,
      label: fieldLabel(k),
      value: clean,
      href,
    })
  }
  return rowsList
}

const identifierRows = computed(() => normalizeIdentifiers(result.value?.achievement?.identifiers))

const sourceRefs = computed(() => result.value?.achievement?.source_refs ?? [])
const confirmedScholars = computed(() => result.value?.achievement?.confirmed_scholars ?? [])
const organizationRelations = computed(() => result.value?.achievement?.organization_relations ?? [])
const classifications = computed(() => result.value?.achievement?.classifications ?? [])
const keywords = computed(() => result.value?.achievement?.keywords ?? [])
const authors = computed(() => result.value?.achievement?.authors_display ?? [])

function roleLabel(role: OrganizationRole): string {
  return organizationRoleLabels[role] ?? role
}

async function load() {
  if (!achievementId.value) {
    result.value = null
    error.value = new PublicApiError('成果标识为空。', { code: 'INVALID_INPUT', status: 422 })
    return
  }
  const sequence = ++requestSequence
  loading.value = true
  error.value = null
  try {
    const response = await getAchievement(achievementId.value, dataScope.value)
    if (sequence !== requestSequence) return
    result.value = response
  } catch (cause) {
    if (sequence !== requestSequence) return
    result.value = null
    error.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
  } finally {
    if (sequence === requestSequence) loading.value = false
  }
}

watch([achievementId, dataScope], () => void load(), { immediate: true })
</script>

<template>
  <div class="public-stack">
    <nav class="public-meta-strip" aria-label="面包屑">
      <RouterLink :to="{ name: 'public-home' }">公开检索</RouterLink>
      <span aria-hidden="true">/</span>
      <span>成果详情</span>
    </nav>

    <section v-if="loading" class="public-loading" role="status">正在读取公开成果详情…</section>

    <section v-else-if="error" class="public-card public-stack" role="alert">
      <div v-if="isNotFoundError(error)" class="public-empty">
        <h1>该成果已下架或不存在</h1>
        <p>公开页面不会返回已下架成果的题名、来源或治理原因。</p>
        <RouterLink class="public-button-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
      </div>
      <template v-else>
        <h1>成果详情暂不可用</h1>
        <p class="public-error">{{ userFacingError(error) }}</p>
        <div class="public-actions">
          <button class="public-button" type="button" @click="load">重试</button>
          <RouterLink class="public-button-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
        </div>
      </template>
    </section>

    <template v-else-if="result">
      <section v-if="kind !== 'detail'" class="public-card public-stack">
        <div class="public-inline">
          <span class="public-badge public-badge--mixed">{{ kindLabel }}</span>
          <span class="public-badge">成果 {{ shortUuid(achievementId) }}</span>
        </div>
        <h1>该成果已发生{{ kind === 'merged' ? '合并' : '拆分' }}更正</h1>
        <p class="public-alert" role="status">
          {{ result.public_message || '该标识已不是当前规范成果，请查看更正后的成果。' }}
        </p>
        <div>
          <h2>请前往以下规范成果</h2>
          <ul class="public-stack" style="margin-top: 0.55rem">
            <li v-for="replacement in result.replacement_ids" :key="replacement">
              <RouterLink
                :to="{ name: 'work-detail', params: { id: replacement }, query: { data_scope: dataScope } }"
              >
                查看规范成果 {{ shortUuid(replacement) }}
              </RouterLink>
              <span class="public-small">（{{ replacement }}）</span>
            </li>
          </ul>
        </div>
      </section>

      <template v-else-if="achievement">
        <section class="public-card public-stack">
          <div class="public-inline">
            <span class="public-badge">{{ achievementTypeLabels[achievement.type] }}</span>
            <span class="public-badge" :class="`public-badge--${achievement.data_scope}`">
              {{ dataScopeLabels[achievement.data_scope] }}
            </span>
            <span class="public-badge public-badge--muted">{{ formatYear(achievement.statistical_year) }}</span>
            <span v-if="achievement.date_precision !== 'unknown'" class="public-badge public-badge--muted">
              {{ datePrecisionLabels[achievement.date_precision] ?? achievement.date_precision }}
            </span>
            <span v-if="dataScope !== achievement.data_scope" class="public-small">
              查询范围：{{ dataScopeLabels[dataScope] }}
            </span>
          </div>
          <h1>{{ achievement.title }}</h1>
          <p v-if="achievement.authors_display.length" class="public-result-authors">
            原始署名：{{ achievement.authors_display.join('、') }}
          </p>
          <div class="public-meta-strip">
            <span>最近更新：<time :datetime="achievement.updated_at">{{ formatDateTime(achievement.updated_at) }}</time></span>
            <span class="public-mono-chip">
              <span>{{ shortUuid(achievement.id) }}</span>
              <button type="button" class="public-copy-btn" :title="achievement.id" @click="copyAchievementId">
                {{ copiedId ? '已复制' : '复制 ID' }}
              </button>
            </span>
          </div>
        </section>

        <div class="public-grid public-grid--wide">
          <div class="public-stack">
            <section class="public-card public-stack">
              <h2>{{ achievementTypeLabels[achievement.type] }}专属信息</h2>
              <dl class="public-kv">
                <template v-for="row in rows" :key="row.label">
                  <dt>{{ row.label }}</dt>
                  <dd>
                    <a v-if="row.href" :href="row.href" target="_blank" rel="noopener noreferrer">
                      {{ row.href }}
                    </a>
                    <span v-else>{{ row.value }}</span>
                  </dd>
                </template>
              </dl>
            </section>

            <section v-if="patentVersions.length" class="public-card public-stack">
              <h2>公开版本</h2>
              <div class="public-table-wrap">
                <table class="public-table">
                  <thead>
                    <tr>
                      <th>公开号</th>
                      <th>专利局</th>
                      <th>种类代码</th>
                      <th>公开日期</th>
                      <th>是否授权</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="version in patentVersions" :key="version.publication_number">
                      <td>{{ version.publication_number }}</td>
                      <td>{{ version.office }}</td>
                      <td>{{ version.kind_code || '未提供' }}</td>
                      <td>{{ formatDate(version.published_on) }}</td>
                      <td>{{ version.is_grant ? '是' : '否' }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            <section v-if="fundingEvents.length" class="public-card public-stack">
              <h2>经费事件</h2>
              <div class="public-stack">
                <article
                  v-for="event in fundingEvents"
                  :key="`${event.source_record_id}-${event.year}`"
                  class="public-card public-card--soft public-stack"
                >
                  <div class="public-meta-strip">
                    <strong>{{ event.year }} 年</strong>
                    <span>{{ formatAmount(event.amount, event.currency) }}</span>
                    <span>{{ event.funder }}</span>
                  </div>
                  <div v-for="evidence in event.evidence" :key="evidence.kind === 'public_url' ? evidence.url : evidence.source_record_id" class="public-small">
                    <template v-if="evidence.kind === 'public_url'">
                      <a :href="evidence.url" target="_blank" rel="noopener noreferrer">公开依据</a>：{{ evidence.explanation }}
                    </template>
                    <template v-else>
                      来源记录 {{ shortUuid(evidence.source_record_id) }}：{{ evidence.explanation }}
                    </template>
                  </div>
                </article>
              </div>
            </section>

            <section v-if="confirmedScholars.length" class="public-card public-stack">
              <h2>已确认人员</h2>
              <div class="public-tags">
                <RouterLink
                  v-for="scholar in confirmedScholars"
                  :key="`${scholar.id}-${scholar.role}`"
                  class="public-tag public-tag--keyword"
                  :to="{ name: 'scholar-detail', params: { id: scholar.id }, query: { data_scope: dataScope } }"
                >
                  {{ scholar.name }} · {{ scholarRoleLabels[scholar.role] ?? scholar.role }}
                </RouterLink>
              </div>
            </section>

            <section v-if="organizationRelations.length" class="public-card public-stack">
              <h2>机构与角色</h2>
              <div class="public-tags">
                <span
                  v-for="relation in organizationRelations"
                  :key="`${relation.role}-${relation.id ?? 'unknown'}-${relation.name}`"
                  class="public-tag"
                >
                  {{ roleLabel(relation.role) }}：{{ relation.name }}
                </span>
              </div>
            </section>

            <section v-if="classifications.length" class="public-card public-stack">
              <h2>领域分类</h2>
              <div class="public-tags">
                <span
                  v-for="classification in classifications"
                  :key="`${classification.system}-${classification.version}-${classification.code}`"
                  class="public-tag"
                  :title="`${topicSystemLabels[classification.system as keyof typeof topicSystemLabels] ?? classification.system} · ${classification.version}`"
                >
                  {{ classification.name }} · {{ classification.code }}
                </span>
              </div>
            </section>

            <section v-if="keywords.length" class="public-card public-stack">
              <h2>关键词</h2>
              <div class="public-tags">
                <span v-for="keyword in keywords" :key="keyword" class="public-tag public-tag--keyword">
                  {{ keyword }}
                </span>
              </div>
            </section>

            <section v-if="authors.length" class="public-card public-stack">
              <h2>原始署名</h2>
              <p>{{ authors.join('、') }}</p>
              <p class="public-small">原始署名用于来源溯源；已确认人员以上方“已确认人员”为准。</p>
            </section>
          </div>

          <aside class="public-stack">
            <section class="public-card public-stack">
              <h2>来源溯源</h2>
              <ol v-if="sourceRefs.length" class="public-stack" style="padding-left: 1.15rem; margin: 0">
                <li v-for="source in sourceRefs" :key="`${source.public_url}-${source.source_name}`">
                  <a
                    :href="source.public_url"
                    target="_blank"
                    rel="noopener noreferrer"
                    :title="source.source_name"
                  >
                    {{ formatSourceName(source.source_name, source.public_url) }}
                  </a>
                  <p class="public-small">采集时间：{{ formatDateTime(source.captured_at) }}</p>
                </li>
              </ol>
              <p v-else class="public-small">未提供公开来源链接。</p>
            </section>

            <section class="public-card public-stack">
              <h2>标识符</h2>
              <dl v-if="identifierRows.length" class="public-kv">
                <template v-for="identifier in identifierRows" :key="identifier.key">
                  <dt>{{ identifier.label }}</dt>
                  <dd>
                    <a v-if="identifier.href" :href="identifier.href" target="_blank" rel="noopener noreferrer">
                      {{ identifier.value }}
                    </a>
                    <span v-else>{{ identifier.value }}</span>
                  </dd>
                </template>
              </dl>
              <p v-else class="public-small">未提供额外标识符。</p>
            </section>

            <section class="public-card public-stack">
              <h2>快捷入口</h2>
              <RouterLink class="public-button-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
              <RouterLink class="public-button-secondary" :to="{ name: 'coauthor', query: { data_scope: dataScope } }">查看合作网络</RouterLink>
            </section>
          </aside>
        </div>
      </template>

      <section v-else class="public-empty">
        <strong>详情不可用</strong>
        <p>服务端返回了空的成果详情。</p>
      </section>
    </template>
  </div>
</template>
