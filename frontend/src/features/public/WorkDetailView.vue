<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  ArrowLeft,
  Building2,
  ExternalLink,
  FileEdit,
  GitMerge,
  Network,
  ScrollText,
  ShieldAlert,
  ShieldCheck,
  Tag,
  UserCheck,
} from '@lucide/vue'
import CopyChip from '../../shared/ui/CopyChip.vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import InfoTip from '../../shared/ui/InfoTip.vue'
import { useScopeStore } from '../../shared/scope'
import { useConsoleSession } from '../console/session'
import { getAchievement, PublicApiError } from './public-api'
import { isNotFoundError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  awardIdentifierTypeLabels,
  awardReleaseStatusLabels,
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
const scopeStore = useScopeStore()
const consoleSession = useConsoleSession()

const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const result = ref<AchievementDetailResponse | null>(null)
let requestSequence = 0

function resolveScope(value: unknown): DataScope {
  if (value === 'simulated' || value === 'mixed' || value === 'real') return value
  return scopeStore.dataScope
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
        {
          label: fieldLabel('paper_kind'),
          value: paperKindLabels[details.paper_kind] ?? details.paper_kind,
        },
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
        {
          label: fieldLabel('patent_kind'),
          value: patentKindLabels[details.patent_kind] ?? details.patent_kind,
        },
        { label: fieldLabel('applied_on'), value: formatDate(details.applied_on) },
        { label: fieldLabel('granted_on'), value: formatDate(details.granted_on) },
        ...(details.applied_on_precision && details.applied_on_precision !== 'unknown'
          ? [
              {
                label: fieldLabel('applied_on_precision'),
                value:
                  datePrecisionLabels[details.applied_on_precision] ??
                  details.applied_on_precision,
              },
            ]
          : []),
        ...(details.granted_on_precision && details.granted_on_precision !== 'unknown'
          ? [
              {
                label: fieldLabel('granted_on_precision'),
                value:
                  datePrecisionLabels[details.granted_on_precision] ??
                  details.granted_on_precision,
              },
            ]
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
        {
          label: fieldLabel('status'),
          value: projectStatusLabels[details.status] ?? details.status,
        },
        ...(details.start_on_precision && details.start_on_precision !== 'unknown'
          ? [
              {
                label: fieldLabel('start_on_precision'),
                value:
                  datePrecisionLabels[details.start_on_precision] ?? details.start_on_precision,
              },
            ]
          : []),
        ...(details.end_on_precision && details.end_on_precision !== 'unknown'
          ? [
              {
                label: fieldLabel('end_on_precision'),
                value: datePrecisionLabels[details.end_on_precision] ?? details.end_on_precision,
              },
            ]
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
          value:
            datePrecisionLabels[details.announcement_date_precision ?? 'unknown'] ??
            '日期精度未知',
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

function normalizeIdentifiers(
  raw: unknown,
): Array<{ key: string; label: string; value: string; href?: string }> {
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
const bibtexCitation = computed(() => {
  const a = achievement.value
  if (!a) return ''
  const key = `share_${a.statistical_year ?? 'nd'}_${a.id.slice(0, 6)}`
  const authorStr = a.authors_display.join(' and ') || 'Unknown'
  const details = (a.type_details ?? {}) as Record<string, unknown>
  const venue = typeof details.venue === 'string' && details.venue ? `\n  journal = {${details.venue}},` : ''
  const doi = typeof details.doi === 'string' && details.doi ? `\n  doi = {${details.doi}},` : ''
  const entryType = a.type === 'paper' ? 'article' : 'misc'
  return `@${entryType}{${key},\n  title = {${a.title}},\n  author = {${authorStr}},\n  year = {${a.statistical_year ?? ''}},${venue}${doi}\n}`
})

const confirmedScholars = computed(() =>
  (result.value?.achievement?.confirmed_scholars ?? [])
    .map((entry) => {
      const rec = entry as Record<string, unknown>
      const id = typeof rec.id === 'string' ? rec.id : ''
      const rawName = typeof rec.raw_name === 'string' ? rec.raw_name : typeof rec.name === 'string' ? rec.name : ''
      const canonical = typeof rec.canonical_name === 'string' ? rec.canonical_name : rawName
      const affiliation = typeof rec.affiliation_name === 'string' ? rec.affiliation_name : ''
      const role = typeof rec.role === 'string' ? rec.role : ''
      return { id, name: canonical || rawName || shortUuid(id), rawName, affiliation, role }
    })
    .filter((entry) => entry.id),
)
const organizationRelations = computed(() => result.value?.achievement?.organization_relations ?? [])
const classifications = computed(() => result.value?.achievement?.classifications ?? [])
const keywords = computed(() => result.value?.achievement?.keywords ?? [])
const authors = computed(() => result.value?.achievement?.authors_display ?? [])

const authorsExpanded = ref(false)
const scholarsExpanded = ref(false)
const orgsExpanded = ref(false)

const visibleAuthors = computed(() =>
  authorsExpanded.value ? authors.value : authors.value.slice(0, 12),
)
const visibleConfirmedScholars = computed(() =>
  scholarsExpanded.value ? confirmedScholars.value : confirmedScholars.value.slice(0, 12),
)
const visibleOrganizations = computed(() =>
  orgsExpanded.value ? organizationRelations.value : organizationRelations.value.slice(0, 8),
)

watch(achievementId, () => {
  authorsExpanded.value = false
  scholarsExpanded.value = false
  orgsExpanded.value = false
})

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
      <span class="text-ink-muted">成果详情</span>
    </nav>

    <!-- Loading -->
    <div v-if="loading" class="space-y-4 rounded-[var(--radius-md)] border border-hairline bg-surface p-6" role="status">
      <div class="h-4 w-32 animate-pulse rounded bg-subtle" />
      <div class="h-7 w-4/5 animate-pulse rounded bg-subtle" />
      <div class="h-4 w-2/3 animate-pulse rounded bg-subtle" />
    </div>

    <!-- Error / Not Found -->
    <section
      v-else-if="error"
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-8 text-center"
      role="alert"
    >
      <template v-if="isNotFoundError(error)">
        <h1 class="m-0 text-[20px] font-semibold text-ink">该成果已下架或不存在</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">
          公开页面不会返回已下架成果的题名、来源或治理原因。
        </p>
        <div class="mt-5">
          <RouterLink class="btn-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
        </div>
      </template>
      <template v-else>
        <h1 class="m-0 text-[18px] font-semibold text-sem-danger">成果详情暂不可用</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">{{ userFacingError(error) }}</p>
        <div class="mt-4 flex justify-center gap-2">
          <button class="btn-primary" type="button" @click="load">重试</button>
          <RouterLink class="btn-secondary" :to="{ name: 'public-home' }">返回公开检索</RouterLink>
        </div>
      </template>
    </section>

    <template v-else-if="result">
      <!-- Merged / Split Redirect Notice -->
      <section
        v-if="kind !== 'detail'"
        class="rounded-[var(--radius-md)] border border-sem-info/30 bg-surface p-6"
      >
        <div class="mb-2 flex items-center gap-2">
          <span class="tag tag-info">{{ kindLabel }}</span>
          <CopyChip :value="achievementId" :display="shortUuid(achievementId)" compact />
        </div>
        <h1 class="m-0 text-[20px] font-semibold text-ink">
          该成果已发生{{ kind === 'merged' ? '合并' : '拆分' }}更正
        </h1>
        <p class="mt-2 mb-4 text-[13.5px] text-ink-secondary" role="status">
          {{ result.public_message || '该标识已不是当前规范成果，请查看更正后的成果。' }}
        </p>
        <div class="space-y-2 border-t border-hairline pt-4">
          <h2 class="m-0 text-[13px] font-semibold text-ink-muted">请前往以下规范成果</h2>
          <ul class="m-0 list-none space-y-2 p-0">
            <li
              v-for="replacement in result.replacement_ids"
              :key="replacement"
              class="flex flex-wrap items-center gap-2"
            >
              <RouterLink
                class="btn-primary btn-sm"
                :to="{
                  name: 'work-detail',
                  params: { id: replacement },
                  query: { data_scope: dataScope },
                }"
              >
                查看规范成果 {{ shortUuid(replacement) }}
              </RouterLink>
              <CopyChip :value="replacement" compact />
            </li>
          </ul>
        </div>
      </section>

      <!-- Publication Detail 68 / 32 Layout -->
      <template v-else-if="achievement">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-[minmax(0,1fr)_320px]">
          <!-- Main Reading Canvas (68%) -->
          <article class="min-w-0 rounded-[var(--radius-md)] border border-hairline bg-surface">
            <!-- Header Block -->
            <header class="border-b border-hairline px-6 py-5">
              <div class="mb-2.5 flex flex-wrap items-center gap-1.5">
                <span class="tag tag-brand">{{ achievementTypeLabels[achievement.type] }}</span>
                <span class="tag tag-neutral tabular-nums">
                  {{ formatYear(achievement.statistical_year) }}
                </span>
                <span
                  v-if="achievement.date_precision !== 'unknown'"
                  class="tag tag-neutral"
                >
                  {{ datePrecisionLabels[achievement.date_precision] ?? achievement.date_precision }}
                </span>
              </div>

              <h1 class="m-0 text-[22px] font-semibold leading-snug tracking-tight text-ink">
                {{ achievement.title }}
              </h1>

              <div
                v-if="achievement.authors_display.length"
                class="mt-2.5 text-[14px] text-ink-secondary"
              >
                <span>{{ visibleAuthors.join('、') }}</span>
                <span v-if="!authorsExpanded && achievement.authors_display.length > 12" class="text-ink-muted">
                  等 {{ achievement.authors_display.length }} 位作者
                </span>
                <button
                  v-if="achievement.authors_display.length > 12"
                  type="button"
                  class="ml-2 text-[12.5px] font-medium text-brand hover:underline"
                  @click="authorsExpanded = !authorsExpanded"
                >
                  {{ authorsExpanded ? '收起' : `展开全部 ${achievement.authors_display.length} 位` }}
                </button>
              </div>

              <div class="mt-3 flex flex-wrap items-center gap-3 text-[12px] text-ink-muted">
                <span>
                  最近更新：
                  <time :datetime="achievement.updated_at" class="tabular-nums">
                    {{ formatDateTime(achievement.updated_at) }}
                  </time>
                </span>
                <CopyChip
                  v-if="bibtexCitation"
                  :value="bibtexCitation"
                  display="复制 BibTeX 引用"
                  label="BibTeX 引用已复制"
                  compact
                />
                <CopyChip
                  :value="achievement.id"
                  :display="`ID ${shortUuid(achievement.id)}`"
                  label="成果标识已复制"
                  compact
                />
              </div>
            </header>

            <!-- Type-Specific Details -->
            <section class="border-b border-hairline px-6 py-5">
              <h2 class="m-0 mb-3 text-[14px] font-semibold text-ink">
                {{ achievementTypeLabels[achievement.type] }}专属信息
              </h2>
              <dl class="m-0 divide-y divide-hairline/70">
                <div
                  v-for="row in rows"
                  :key="row.label"
                  class="grid grid-cols-1 gap-1 py-2 text-[13.5px] sm:grid-cols-[140px_minmax(0,1fr)]"
                >
                  <dt class="font-medium text-ink-muted">{{ row.label }}</dt>
                  <dd class="m-0 break-words text-ink">
                    <a
                      v-if="row.href"
                      :href="row.href"
                      target="_blank"
                      rel="noopener noreferrer"
                      class="inline-flex items-center gap-1 text-brand hover:underline"
                    >
                      <span class="break-all">{{ row.href }}</span>
                      <ExternalLink class="h-3.5 w-3.5 shrink-0" />
                    </a>
                    <span v-else>{{ row.value }}</span>
                  </dd>
                </div>
              </dl>
            </section>

            <!-- Patent Versions -->
            <section v-if="patentVersions.length" class="border-b border-hairline px-6 py-5">
              <h2 class="m-0 mb-3 text-[14px] font-semibold text-ink">公开版本</h2>
              <div class="overflow-x-auto">
                <table class="w-full border-collapse text-left text-[13px]">
                  <thead>
                    <tr class="border-b border-hairline text-ink-muted">
                      <th class="py-2 pr-3 font-medium">公开号</th>
                      <th class="py-2 pr-3 font-medium">专利局</th>
                      <th class="py-2 pr-3 font-medium">种类代码</th>
                      <th class="py-2 pr-3 font-medium">公开日期</th>
                      <th class="py-2 font-medium">是否授权</th>
                    </tr>
                  </thead>
                  <tbody class="divide-y divide-hairline/70">
                    <tr v-for="version in patentVersions" :key="version.publication_number">
                      <td class="py-2 pr-3 font-mono text-[12.5px]">{{ version.publication_number }}</td>
                      <td class="py-2 pr-3">{{ version.office }}</td>
                      <td class="py-2 pr-3">{{ version.kind_code || '未提供' }}</td>
                      <td class="py-2 pr-3 tabular-nums">{{ formatDate(version.published_on) }}</td>
                      <td class="py-2">{{ version.is_grant ? '是' : '否' }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            <!-- Project Funding Events -->
            <section v-if="fundingEvents.length" class="border-b border-hairline px-6 py-5">
              <h2 class="m-0 mb-3 text-[14px] font-semibold text-ink">经费事件</h2>
              <div class="divide-y divide-hairline/70">
                <div
                  v-for="event in fundingEvents"
                  :key="`${event.source_record_id}-${event.year}`"
                  class="py-2.5 first:pt-0"
                >
                  <div class="flex flex-wrap items-center gap-3 text-[13.5px]">
                    <strong class="tabular-nums">{{ event.year }} 年</strong>
                    <span class="font-medium text-brand tabular-nums">
                      {{ formatAmount(event.amount, event.currency) }}
                    </span>
                    <span class="text-ink-secondary">{{ event.funder }}</span>
                  </div>
                  <div
                    v-for="evidence in event.evidence"
                    :key="evidence.kind === 'public_url' ? evidence.url : evidence.source_record_id"
                    class="mt-1 text-[12.5px] text-ink-muted"
                  >
                    <template v-if="evidence.kind === 'public_url'">
                      <a
                        :href="evidence.url"
                        target="_blank"
                        rel="noopener noreferrer"
                        class="text-brand hover:underline"
                      >
                        公开依据
                      </a>
                      ：{{ evidence.explanation }}
                    </template>
                    <template v-else>
                      来源记录 {{ shortUuid(evidence.source_record_id) }}：{{ evidence.explanation }}
                    </template>
                  </div>
                </div>
              </div>
            </section>

            <!-- Confirmed Scholars -->
            <section v-if="confirmedScholars.length" class="border-b border-hairline px-6 py-5">
              <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
                <h2 class="m-0 flex items-center gap-1.5 text-[14px] font-semibold text-ink">
                  <UserCheck class="h-4 w-4 text-brand" />
                  <span>已确认人员</span>
                  <span class="text-[12px] font-normal text-ink-muted tabular-nums">（{{ confirmedScholars.length }} 位）</span>
                </h2>
                <button
                  v-if="confirmedScholars.length > 12"
                  type="button"
                  class="btn-ghost btn-sm text-brand"
                  @click="scholarsExpanded = !scholarsExpanded"
                >
                  {{ scholarsExpanded ? '收起列表' : `展开全部 ${confirmedScholars.length} 位` }}
                </button>
              </div>
              <div class="flex flex-wrap gap-2">
                <RouterLink
                  v-for="scholar in visibleConfirmedScholars"
                  :key="`${scholar.id}-${scholar.role}`"
                  :to="{
                    name: 'scholar-detail',
                    params: { id: scholar.id },
                    query: { data_scope: dataScope },
                  }"
                  class="inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas px-2.5 py-1 text-[13px] font-medium text-ink no-underline transition-colors hover:border-brand/40 hover:bg-brand-soft hover:text-brand-ink"
                >
                  <span>{{ scholar.name }}</span>
                  <span v-if="scholar.rawName && scholar.rawName !== scholar.name" class="text-[11.5px] text-ink-muted">
                    ({{ scholar.rawName }})
                  </span>
                  <span v-if="scholar.affiliation" class="text-[11.5px] text-ink-secondary">
                    · {{ scholar.affiliation }}
                  </span>
                  <span class="text-[11.5px] text-ink-muted">
                    {{ scholarRoleLabels[scholar.role] ?? scholar.role }}
                  </span>
                </RouterLink>
              </div>
            </section>

            <!-- Organization Relations -->
            <section v-if="organizationRelations.length" class="border-b border-hairline px-6 py-5">
              <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
                <h2 class="m-0 flex items-center gap-1.5 text-[14px] font-semibold text-ink">
                  <Building2 class="h-4 w-4 text-ink-muted" />
                  <span>机构与角色</span>
                  <span class="text-[12px] font-normal text-ink-muted tabular-nums">（{{ organizationRelations.length }} 家）</span>
                </h2>
                <button
                  v-if="organizationRelations.length > 8"
                  type="button"
                  class="btn-ghost btn-sm text-brand"
                  @click="orgsExpanded = !orgsExpanded"
                >
                  {{ orgsExpanded ? '收起列表' : `展开全部 ${organizationRelations.length} 家` }}
                </button>
              </div>
              <div class="flex flex-wrap gap-2">
                <component
                  :is="relation.id ? RouterLink : 'span'"
                  v-for="relation in visibleOrganizations"
                  :key="`${relation.role}-${relation.id ?? 'unknown'}-${relation.name}`"
                  v-bind="
                    relation.id
                      ? {
                          to: {
                            name: 'public-home',
                            query: { organization_id: relation.id, data_scope: dataScope },
                          },
                        }
                      : {}
                  "
                  class="inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] border border-hairline bg-subtle/60 px-2.5 py-1 text-[12.5px] text-ink-secondary no-underline hover:border-brand/40 hover:text-brand"
                >
                  <span class="text-ink-muted">{{ roleLabel(relation.role) }}：</span>
                  <span class="font-medium text-ink">{{ relation.name }}</span>
                </component>
              </div>
            </section>

            <!-- Classifications & Keywords -->
            <section
              v-if="classifications.length || keywords.length"
              class="border-b border-hairline px-6 py-5 space-y-4"
            >
              <div v-if="classifications.length">
                <h2 class="m-0 mb-2.5 flex items-center gap-1.5 text-[14px] font-semibold text-ink">
                  <Tag class="h-4 w-4 text-ink-muted" />
                  <span>领域分类</span>
                </h2>
                <div class="flex flex-wrap gap-1.5">
                  <span
                    v-for="classification in classifications"
                    :key="`${classification.system}-${classification.version}-${classification.code}`"
                    class="tag tag-neutral"
                    :title="`${topicSystemLabels[classification.system as keyof typeof topicSystemLabels] ?? classification.system} · ${classification.version}`"
                  >
                    {{ classification.name }} · {{ classification.code }}
                  </span>
                </div>
              </div>

              <div v-if="keywords.length">
                <h2 class="m-0 mb-2 text-[14px] font-semibold text-ink">关键词</h2>
                <div class="flex flex-wrap gap-1.5">
                  <RouterLink
                    v-for="keyword in keywords"
                    :key="keyword"
                    :to="{ name: 'public-home', query: { q: keyword, data_scope: dataScope } }"
                    class="rounded-[var(--radius-xs)] border border-hairline bg-canvas px-2 py-0.5 text-[12px] text-ink-secondary no-underline hover:border-brand/40 hover:text-brand"
                  >
                    {{ keyword }}
                  </RouterLink>
                </div>
              </div>
            </section>

            <!-- Raw Authors Provenance -->
            <section v-if="authors.length" class="px-6 py-4">
              <div class="mb-1.5 flex items-center gap-1.5">
                <h2 class="m-0 text-[13px] font-semibold text-ink-muted">原始署名</h2>
                <InfoTip text="原始署名保留来源记录原貌用于溯源；规范学者关联以上方“已确认人员”为准。" label="原始署名说明" />
              </div>
              <p class="m-0 text-[13px] text-ink-secondary">{{ authors.join('、') }}</p>
            </section>
          </article>

          <!-- Sticky Right Sidebar (320px) -->
          <aside class="space-y-4 lg:sticky lg:top-[68px] lg:self-start">
            <!-- Provenance Sources -->
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-3 text-[13.5px] font-semibold text-ink">来源溯源</h2>
              <ol v-if="sourceRefs.length" class="m-0 list-none space-y-2.5 p-0">
                <li
                  v-for="source in sourceRefs"
                  :key="`${source.public_url}-${source.source_name}`"
                  class="border-b border-hairline/70 pb-2.5 last:border-0 last:pb-0"
                >
                  <a
                    :href="source.public_url"
                    target="_blank"
                    rel="noopener noreferrer"
                    :title="source.source_name"
                    class="inline-flex items-center gap-1 text-[13px] font-medium text-brand no-underline hover:underline"
                  >
                    <span>{{ formatSourceName(source.source_name, source.public_url) }}</span>
                    <ExternalLink class="h-3 w-3 shrink-0" />
                  </a>
                  <p class="mt-0.5 mb-0 text-[11.5px] text-ink-muted tabular-nums">
                    采集时间：{{ formatDateTime(source.captured_at) }}
                  </p>
                </li>
              </ol>
              <p v-else class="m-0 text-[12.5px] text-ink-muted">未提供公开来源链接。</p>
            </section>

            <!-- Identifiers -->
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-3 text-[13.5px] font-semibold text-ink">标识符</h2>
              <dl v-if="identifierRows.length" class="m-0 space-y-2.5">
                <div v-for="identifier in identifierRows" :key="identifier.key" class="space-y-1">
                  <dt class="text-[11.5px] font-medium text-ink-muted">{{ identifier.label }}</dt>
                  <dd class="m-0 flex items-center gap-1.5">
                    <a
                      v-if="identifier.href"
                      :href="identifier.href"
                      target="_blank"
                      rel="noopener noreferrer"
                      class="truncate font-mono text-[12px] text-brand hover:underline"
                    >
                      {{ identifier.value }}
                    </a>
                    <CopyChip v-else :value="identifier.value" compact />
                  </dd>
                </div>
              </dl>
              <p v-else class="m-0 text-[12.5px] text-ink-muted">未提供额外标识符。</p>
            </section>

            <!-- Contextual Actions (Act in Context) -->
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-2.5 text-[13.5px] font-semibold text-ink">业务与探索</h2>
              <div class="grid gap-2">
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{
                    name: 'console-submissions',
                    query: { tab: 'corrections', target_type: 'achievement', target_id: achievement.id },
                  }"
                >
                  <FileEdit class="h-3.5 w-3.5 text-brand" />
                  <span>报告信息错误 / 申请更正</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
                >
                  <ShieldAlert class="h-3.5 w-3.5 text-ink-muted" />
                  <span>提交隐私异议</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{ name: 'coauthor', query: { data_scope: dataScope } }"
                >
                  <Network class="h-3.5 w-3.5 text-ink-muted" />
                  <span>探索合作网络</span>
                </RouterLink>
              </div>
            </section>

            <!-- Admin Inline Governance Bar (visible when logged in as Admin) -->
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
                    query: { action: 'merge', target_type: 'achievement', target_id: achievement.id },
                  }"
                >
                  <GitMerge class="h-3 w-3" />
                  <span>合并重复项</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary btn-sm justify-start"
                  :to="{
                    path: '/console/admin/governance',
                    query: { action: 'override', target_type: 'achievement', target_id: achievement.id },
                  }"
                >
                  <FileEdit class="h-3 w-3" />
                  <span>字段覆写</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary btn-sm justify-start"
                  :to="{
                    path: '/console/admin/governance',
                    query: { action: 'reclassify', target_type: 'achievement', target_id: achievement.id },
                  }"
                >
                  <Tag class="h-3 w-3" />
                  <span>重新分类</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary btn-sm justify-start"
                  :to="{ path: '/console/admin/audit', query: { target_id: achievement.id } }"
                >
                  <ScrollText class="h-3 w-3" />
                  <span>审计记录</span>
                </RouterLink>
              </div>
            </section>
          </aside>
        </div>
      </template>

      <EmptyState v-else title="详情不可用" description="服务端返回了空的成果详情。" />
    </template>
  </div>
</template>
