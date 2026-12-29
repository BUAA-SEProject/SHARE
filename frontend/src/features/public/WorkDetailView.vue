<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  ArrowLeft,
  Building2,
  Check,
  Copy,
  ExternalLink,
  FileEdit,
  GitMerge,
  Network,
  ScrollText,
  ShieldAlert,
  ShieldCheck,
  Tag,
} from '@lucide/vue'
import { toast } from 'vue-sonner'
import CopyChip from '../../shared/ui/CopyChip.vue'
import EmptyState from '../../shared/ui/EmptyState.vue'
import { useScopeStore } from '../../shared/scope'
import { useConsoleSession } from '../console/session'
import { getAchievement, PublicApiError } from './public-api'
import { isNotFoundError, userFacingError } from './public-errors'
import {
  achievementTypeLabels,
  awardReleaseStatusLabels,
  fieldLabel,
  formatAmount,
  formatDate,
  formatDateTime,
  formatSourceName,
  formatYear,
  organizationRoleLabels,
  paperKindLabels,
  patentKindLabels,
  projectStatusLabels,
  shortUuid,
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
const router = useRouter()
const scopeStore = useScopeStore()
const consoleSession = useConsoleSession()

const loading = ref(false)
const error = ref<PublicApiError | null>(null)
const result = ref<AchievementDetailResponse | null>(null)
const copiedBibtex = ref(false)
const copiedGbt = ref(false)
let requestSequence = 0
let loadAbortController: AbortController | null = null
let bibtexResetTimer: ReturnType<typeof setTimeout> | null = null
let gbtResetTimer: ReturnType<typeof setTimeout> | null = null

function clearCopyTimers() {
  if (bibtexResetTimer !== null) {
    clearTimeout(bibtexResetTimer)
    bibtexResetTimer = null
  }
  if (gbtResetTimer !== null) {
    clearTimeout(gbtResetTimer)
    gbtResetTimer = null
  }
}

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

function goBack() {
  if (window.history.length > 1) {
    router.back()
  } else {
    void router.push({ name: 'public-home' })
  }
}

const sectionTitle = computed(() => {
  const t = achievement.value?.type
  if (t === 'paper') return '发表信息'
  if (t === 'patent') return '专利信息'
  if (t === 'project') return '项目信息'
  if (t === 'award') return '获奖信息'
  return '成果信息'
})

function pushIfPresent(list: DetailRow[], label: string, raw: string | null | undefined, href?: string) {
  const val = raw?.trim()
  if (!val || val === '未提供' || val === '未知') return
  list.push(href ? { label, value: val, href } : { label, value: val })
}

function detailRows(details: AchievementDetails): DetailRow[] {
  const list: DetailRow[] = []
  switch (details.type) {
    case 'paper':
      pushIfPresent(list, '类型', paperKindLabels[details.paper_kind] ?? details.paper_kind)
      pushIfPresent(list, '发表载体', details.venue)
      if (details.published_on) pushIfPresent(list, '发表日期', formatDate(details.published_on))
      if (details.doi) {
        const cleanDoi = details.doi.trim()
        pushIfPresent(
          list,
          'DOI',
          cleanDoi,
          `https://doi.org/${encodeURIComponent(cleanDoi).replace(/%2F/gi, '/')}`,
        )
      }
      if (details.open_access_url) {
        pushIfPresent(list, '开放获取', details.open_access_url, details.open_access_url)
      }
      break
    case 'patent':
      pushIfPresent(list, '受理局', details.office)
      pushIfPresent(list, '专利类型', patentKindLabels[details.patent_kind] ?? details.patent_kind)
      pushIfPresent(list, '申请号', details.application_number)
      if (details.publication_numbers.length) {
        pushIfPresent(list, '公开号', details.publication_numbers.join('、'))
      }
      if (details.applied_on) pushIfPresent(list, '申请日期', formatDate(details.applied_on))
      if (details.granted_on) pushIfPresent(list, '授权日期', formatDate(details.granted_on))
      pushIfPresent(list, '法律状态', details.legal_status)
      if (details.grant_evidence_url) {
        pushIfPresent(list, '授权依据', details.grant_evidence_url, details.grant_evidence_url)
      }
      break
    case 'project':
      pushIfPresent(list, '资助方', details.funder)
      pushIfPresent(list, '项目类别', details.program)
      pushIfPresent(list, '立项编号', details.approval_number)
      pushIfPresent(list, '状态', projectStatusLabels[details.status] ?? details.status)
      if (details.start_on || details.end_on) {
        const range = [
          details.start_on ? formatDate(details.start_on) : '',
          details.end_on ? formatDate(details.end_on) : '',
        ]
          .filter(Boolean)
          .join(' — ')
        pushIfPresent(list, '起止时间', range)
      }
      if (details.amount !== null && details.amount !== undefined) {
        pushIfPresent(list, '资助经费', formatAmount(details.amount, details.currency))
      }
      break
    case 'award':
      pushIfPresent(list, '奖项体系', details.award_system)
      pushIfPresent(list, '获奖年份', `${details.award_year} 年`)
      pushIfPresent(list, '奖励类别', details.category)
      pushIfPresent(list, '等级', details.grade)
      pushIfPresent(list, '授奖单位', details.issuer)
      pushIfPresent(list, '官方编号', details.official_entry_id)
      if (details.announcement_date) {
        pushIfPresent(list, '公布日期', formatDate(details.announcement_date))
      }
      if (details.release_status && details.release_status !== 'unknown') {
        pushIfPresent(list, '发布状态', awardReleaseStatusLabels[details.release_status])
      }
      if (details.announcement_url) {
        pushIfPresent(list, '官方公告', details.announcement_url, details.announcement_url)
      }
      break
  }
  return list
}

const abstractText = computed(() => {
  const details = achievement.value?.type_details
  if (details?.type === 'paper' && details.abstract?.trim()) return details.abstract.trim()
  return ''
})

const primaryActionLink = computed<{ label: string; href: string } | null>(() => {
  const details = achievement.value?.type_details
  if (!details) return null
  if (details.type === 'paper') {
    if (details.open_access_url) return { label: '查看全文', href: details.open_access_url }
    if (details.doi) {
      return {
        label: '查看原文 (DOI)',
        href: `https://doi.org/${encodeURIComponent(details.doi.trim()).replace(/%2F/gi, '/')}`,
      }
    }
  }
  if (details.type === 'patent' && details.grant_evidence_url) {
    return { label: '查看专利原文', href: details.grant_evidence_url }
  }
  if (details.type === 'award' && details.announcement_url) {
    return { label: '查看官方公告', href: details.announcement_url }
  }
  const firstSrc = sourceRefs.value[0]?.public_url
  if (firstSrc) return { label: '查看原始来源', href: firstSrc }
  return null
})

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

const sourceRefs = computed(() => result.value?.achievement?.source_refs ?? [])

const contributorsLabel = computed(() => {
  const t = achievement.value?.type
  if (t === 'patent') return '发明人'
  if (t === 'project') return '项目成员'
  if (t === 'award') return '获奖人'
  return '作者'
})

function escapeBibtex(input: string): string {
  return input
    .replaceAll('\\', '\\textbackslash{}')
    .replaceAll('{', '\\{')
    .replaceAll('}', '\\}')
    .replaceAll('&', '\\&')
    .replaceAll('%', '\\%')
    .replaceAll('#', '\\#')
    .replaceAll('_', '\\_')
}

const bibtexCitation = computed(() => {
  const a = achievement.value
  if (!a) return ''
  const key = `share_${a.statistical_year ?? 'nd'}_${a.id.slice(0, 6)}`
  const authorStr = escapeBibtex(a.authors_display.join(' and ') || 'Unknown')
  const details = (a.type_details ?? {}) as Record<string, unknown>
  const paperKind = typeof details.paper_kind === 'string' ? details.paper_kind : ''
  const isConf = a.type === 'paper' && paperKind === 'conference-paper'
  const venueField = isConf ? 'booktitle' : 'journal'
  const venue =
    typeof details.venue === 'string' && details.venue
      ? `\n  ${venueField} = {${escapeBibtex(details.venue)}},`
      : ''
  const doi =
    typeof details.doi === 'string' && details.doi ? `\n  doi = {${details.doi.trim()}},` : ''
  const patentNo =
    a.type === 'patent' && typeof details.application_number === 'string' && details.application_number
      ? `\n  number = {${escapeBibtex(details.application_number)}},`
      : ''
  const entryType =
    a.type === 'paper' ? (isConf ? 'inproceedings' : 'article') : a.type === 'patent' ? 'patent' : 'misc'
  return `@${entryType}{${key},\n  title = {${escapeBibtex(a.title)}},\n  author = {${authorStr}},\n  year = {${a.statistical_year ?? ''}},${venue}${patentNo}${doi}\n}`
})

const gbtCitation = computed(() => {
  const a = achievement.value
  if (!a) return ''
  const authors =
    a.authors_display.length > 3
      ? `${a.authors_display.slice(0, 3).join(', ')}, 等`
      : a.authors_display.join(', ')
  const details = (a.type_details ?? {}) as Record<string, unknown>
  const year = a.statistical_year ?? '年份不详'
  if (a.type === 'paper') {
    const code = details.paper_kind === 'conference-paper' ? 'C' : 'J'
    const venue = typeof details.venue === 'string' && details.venue ? `. ${details.venue}` : ''
    const doi = typeof details.doi === 'string' && details.doi ? `. DOI: ${details.doi.trim()}` : ''
    return `${authors || '佚名'}. ${a.title}[${code}]${venue}, ${year}${doi}.`
  }
  if (a.type === 'patent') {
    const pubNo =
      Array.isArray(details.publication_numbers) && details.publication_numbers[0]
        ? String(details.publication_numbers[0])
        : typeof details.application_number === 'string'
          ? details.application_number
          : ''
    return `${authors || '佚名'}. ${a.title}: ${pubNo}[P]. ${year}.`
  }
  return `${authors || '佚名'}. ${a.title}[Z]. ${year}.`
})

async function copyBibtex() {
  if (!bibtexCitation.value) return
  try {
    await navigator.clipboard.writeText(bibtexCitation.value)
    copiedBibtex.value = true
    toast.success('已复制 BibTeX 引用')
    if (bibtexResetTimer !== null) clearTimeout(bibtexResetTimer)
    bibtexResetTimer = setTimeout(() => {
      bibtexResetTimer = null
      copiedBibtex.value = false
    }, 1800)
  } catch {
    toast.error('复制失败，请检查剪贴板权限')
  }
}

async function copyGbt() {
  if (!gbtCitation.value) return
  try {
    await navigator.clipboard.writeText(gbtCitation.value)
    copiedGbt.value = true
    toast.success('已复制 GB/T 7714 引用')
    if (gbtResetTimer !== null) clearTimeout(gbtResetTimer)
    gbtResetTimer = setTimeout(() => {
      gbtResetTimer = null
      copiedGbt.value = false
    }, 1800)
  } catch {
    toast.error('复制失败，请检查剪贴板权限')
  }
}

type UnifiedAuthor = {
  key: string
  name: string
  scholarId: string | null
  affiliation: string
}

const confirmedScholars = computed(() =>
  (result.value?.achievement?.confirmed_scholars ?? [])
    .map((entry) => {
      const rec = entry as Record<string, unknown>
      const id = typeof rec.id === 'string' ? rec.id : ''
      const rawName =
        typeof rec.raw_name === 'string'
          ? rec.raw_name
          : typeof rec.name === 'string'
            ? rec.name
            : ''
      const canonical = typeof rec.canonical_name === 'string' ? rec.canonical_name : rawName
      const affiliation = typeof rec.affiliation_name === 'string' ? rec.affiliation_name : ''
      return { id, name: canonical || rawName || shortUuid(id), rawName, affiliation }
    })
    .filter((entry) => entry.id),
)

// Unified single author list: merge confirmed scholar links with raw display order (no 3x repetition)
const unifiedAuthors = computed<UnifiedAuthor[]>(() => {
  const rawNames = result.value?.achievement?.authors_display ?? []
  const confirmed = confirmedScholars.value
  if (!rawNames.length) {
    return confirmed.map((s, idx) => ({
      key: `${s.id}-${idx}`,
      name: s.name,
      scholarId: s.id,
      affiliation: s.affiliation,
    }))
  }
  const byLower = new Map<string, (typeof confirmed)[number]>()
  for (const s of confirmed) {
    if (s.rawName) byLower.set(s.rawName.trim().toLowerCase(), s)
    byLower.set(s.name.trim().toLowerCase(), s)
  }
  return rawNames.map((raw, idx) => {
    const matched = byLower.get(raw.trim().toLowerCase())
    return {
      key: `${matched?.id ?? 'raw'}-${idx}`,
      name: matched?.name || raw,
      scholarId: matched?.id ?? null,
      affiliation: matched?.affiliation ?? '',
    }
  })
})

const organizationRelations = computed(() => {
  const rels = result.value?.achievement?.organization_relations ?? []
  const seen = new Set<string>()
  return rels.filter((r) => {
    const k = `${r.role}|${r.id ?? r.name.toLowerCase()}`
    if (seen.has(k)) return false
    seen.add(k)
    return true
  })
})

const distinctOrgRoles = computed(() => new Set(organizationRelations.value.map((r) => r.role)))
const classifications = computed(() => result.value?.achievement?.classifications ?? [])
const keywords = computed(() => result.value?.achievement?.keywords ?? [])

const authorsExpanded = ref(false)
const orgsExpanded = ref(false)

const visibleAuthors = computed(() =>
  authorsExpanded.value ? unifiedAuthors.value : unifiedAuthors.value.slice(0, 12),
)
const visibleOrganizations = computed(() =>
  orgsExpanded.value ? organizationRelations.value : organizationRelations.value.slice(0, 10),
)

watch(achievementId, () => {
  authorsExpanded.value = false
  orgsExpanded.value = false
  clearCopyTimers()
  copiedBibtex.value = false
  copiedGbt.value = false
})

function roleLabel(role: OrganizationRole): string {
  return organizationRoleLabels[role] ?? role
}

const firstScholarId = computed(() => confirmedScholars.value[0]?.id ?? null)
const firstScholarName = computed(() => confirmedScholars.value[0]?.name ?? '')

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

const identifierRows = computed(() => {
  const details = result.value?.achievement?.type_details
  const hasDoiInDetails = details?.type === 'paper' && Boolean(details.doi?.trim())
  return normalizeIdentifiers(result.value?.achievement?.identifiers).filter(
    (item) => !(hasDoiInDetails && item.label === 'DOI'),
  )
})

async function load() {
  if (!achievementId.value) {
    loadAbortController?.abort()
    loadAbortController = null
    result.value = null
    error.value = new PublicApiError('成果标识无效。', { code: 'INVALID_INPUT', status: 422 })
    return
  }
  loadAbortController?.abort()
  const controller = new AbortController()
  loadAbortController = controller
  const sequence = ++requestSequence
  loading.value = true
  error.value = null
  try {
    const response = await getAchievement(achievementId.value, dataScope.value, controller.signal)
    if (controller.signal.aborted || sequence !== requestSequence) return
    result.value = response
  } catch (cause) {
    if (controller.signal.aborted || sequence !== requestSequence) return
    result.value = null
    error.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
  } finally {
    if (loadAbortController === controller) loadAbortController = null
    if (sequence === requestSequence) loading.value = false
  }
}

watch([achievementId, dataScope], () => void load(), { immediate: true })

onBeforeUnmount(() => {
  loadAbortController?.abort()
  loadAbortController = null
  requestSequence += 1
  clearCopyTimers()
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
        <span>返回检索结果</span>
      </button>
      <span aria-hidden="true">/</span>
      <span class="text-ink-muted">成果详情</span>
    </nav>

    <!-- Loading -->
    <div v-if="loading" class="space-y-4 rounded-[var(--radius-md)] border border-hairline bg-surface p-6" role="status">
      <div class="h-4 w-28 animate-pulse rounded bg-subtle" />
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
        <h1 class="m-0 text-[19px] font-semibold text-ink">未找到该成果</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">该成果可能已下架或链接有误。</p>
        <div class="mt-5">
          <RouterLink class="btn-secondary" :to="{ name: 'public-home' }">返回首页</RouterLink>
        </div>
      </template>
      <template v-else>
        <h1 class="m-0 text-[18px] font-semibold text-sem-danger">成果详情加载失败</h1>
        <p class="mt-2 mb-0 text-[13.5px] text-ink-secondary">{{ userFacingError(error) }}</p>
        <div class="mt-4 flex justify-center gap-2">
          <button class="btn-primary" type="button" @click="load">重试</button>
          <RouterLink class="btn-secondary" :to="{ name: 'public-home' }">返回首页</RouterLink>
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
        </div>
        <h1 class="m-0 text-[19px] font-semibold text-ink">
          该成果已{{ kind === 'merged' ? '合并' : '拆分' }}
        </h1>
        <p class="mt-2 mb-4 text-[13.5px] text-ink-secondary" role="status">
          {{ result.public_message || '请前往更正后的成果页面查看。' }}
        </p>
        <div class="flex flex-wrap gap-2 border-t border-hairline pt-4">
          <RouterLink
            v-for="replacement in result.replacement_ids"
            :key="replacement"
            class="btn-primary btn-sm"
            :to="{ name: 'work-detail', params: { id: replacement } }"
          >
            前往规范成果
          </RouterLink>
        </div>
      </section>

      <!-- Publication Detail Layout -->
      <template v-else-if="achievement">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-[minmax(0,1fr)_300px]">
          <!-- Main Reading Canvas -->
          <article class="min-w-0 rounded-[var(--radius-md)] border border-hairline bg-surface">
            <!-- Hero Header -->
            <header class="border-b border-hairline px-6 py-5">
              <div class="mb-2 flex flex-wrap items-center gap-2">
                <span class="tag tag-brand">{{ achievementTypeLabels[achievement.type] }}</span>
                <span class="font-mono text-[12.5px] font-medium text-ink-secondary tabular-nums">
                  {{ formatYear(achievement.statistical_year) }}
                </span>
                <span
                  v-if="achievement.type_details.type === 'paper' && achievement.type_details.venue"
                  class="text-[12.5px] text-ink-muted"
                >
                  · {{ achievement.type_details.venue }}
                </span>
              </div>

              <h1 class="m-0 text-[22px] font-semibold leading-snug tracking-tight text-ink">
                {{ achievement.title }}
              </h1>

              <!-- Unified Single Clickable Author List -->
              <div
                v-if="unifiedAuthors.length"
                class="mt-3 flex flex-wrap items-center gap-x-1.5 gap-y-1.5 text-[13.5px]"
              >
                <span class="mr-0.5 text-[12px] font-medium text-ink-muted">{{ contributorsLabel }}：</span>
                <template v-for="(author, idx) in visibleAuthors" :key="author.key">
                  <RouterLink
                    v-if="author.scholarId"
                    :to="{ name: 'scholar-detail', params: { id: author.scholarId } }"
                    :title="author.affiliation || undefined"
                    class="rounded px-1 py-0.5 font-medium text-ink no-underline transition-colors hover:bg-brand-soft hover:text-brand"
                  >
                    {{ author.name }}
                  </RouterLink>
                  <RouterLink
                    v-else
                    :to="{ name: 'public-home', query: { q: author.name } }"
                    :title="`按署名“${author.name}”检索其全部成果`"
                    class="rounded px-1 py-0.5 text-ink-secondary underline decoration-dotted decoration-ink-muted/60 underline-offset-4 transition-colors hover:bg-brand-soft/60 hover:text-brand hover:decoration-brand"
                  >
                    {{ author.name }}
                  </RouterLink>
                  <span
                    v-if="idx < visibleAuthors.length - 1"
                    class="text-ink-muted/60"
                    aria-hidden="true"
                  >·</span>
                </template>
                <button
                  v-if="unifiedAuthors.length > 12"
                  type="button"
                  class="ml-1 cursor-pointer border-0 bg-transparent p-0 text-[12.5px] font-medium text-brand hover:underline"
                  @click="authorsExpanded = !authorsExpanded"
                >
                  {{ authorsExpanded ? '收起' : `展开全部 ${unifiedAuthors.length} 位` }}
                </button>
              </div>

              <!-- Primary Action Row -->
              <div class="mt-4 flex flex-wrap items-center gap-2">
                <a
                  v-if="primaryActionLink"
                  :href="primaryActionLink.href"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="btn-primary btn-sm"
                >
                  <span>{{ primaryActionLink.label }}</span>
                  <ExternalLink class="h-3.5 w-3.5" />
                </a>

                <button
                  v-if="bibtexCitation"
                  type="button"
                  class="btn-secondary btn-sm"
                  @click="copyBibtex"
                >
                  <Check v-if="copiedBibtex" class="h-3.5 w-3.5 text-sem-success" />
                  <Copy v-else class="h-3.5 w-3.5" />
                  <span>{{ copiedBibtex ? '已复制 BibTeX' : '复制 BibTeX' }}</span>
                </button>

                <button
                  v-if="gbtCitation"
                  type="button"
                  class="btn-secondary btn-sm"
                  @click="copyGbt"
                >
                  <Check v-if="copiedGbt" class="h-3.5 w-3.5 text-sem-success" />
                  <Copy v-else class="h-3.5 w-3.5" />
                  <span>{{ copiedGbt ? '已复制 GB/T 7714' : '复制 GB/T 7714' }}</span>
                </button>
              </div>
            </header>

            <!-- Abstract (only if present) -->
            <section v-if="abstractText" class="border-b border-hairline px-6 py-5">
              <h2 class="m-0 mb-2 text-[14px] font-semibold text-ink">摘要</h2>
              <p class="m-0 text-[13.5px] leading-relaxed text-ink-secondary">{{ abstractText }}</p>
            </section>

            <!-- Structured Details (non-empty fields only) -->
            <section v-if="rows.length" class="border-b border-hairline px-6 py-5">
              <h2 class="m-0 mb-2.5 text-[14px] font-semibold text-ink">{{ sectionTitle }}</h2>
              <dl class="m-0 divide-y divide-hairline/70">
                <div
                  v-for="row in rows"
                  :key="row.label"
                  class="grid grid-cols-1 gap-1 py-2 text-[13.5px] sm:grid-cols-[120px_minmax(0,1fr)]"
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
                      <span class="break-all">{{ row.value }}</span>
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
                      <th class="py-2 pr-3 font-medium">种类</th>
                      <th class="py-2 pr-3 font-medium">公开日期</th>
                      <th class="py-2 font-medium">状态</th>
                    </tr>
                  </thead>
                  <tbody class="divide-y divide-hairline/70">
                    <tr v-for="version in patentVersions" :key="version.publication_number">
                      <td class="py-2 pr-3 font-mono text-[12.5px]">{{ version.publication_number }}</td>
                      <td class="py-2 pr-3">{{ version.office }}</td>
                      <td class="py-2 pr-3">{{ version.kind_code || '—' }}</td>
                      <td class="py-2 pr-3 tabular-nums">{{ formatDate(version.published_on) }}</td>
                      <td class="py-2">{{ version.is_grant ? '已授权' : '公开' }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            <!-- Project Funding Events -->
            <section v-if="fundingEvents.length" class="border-b border-hairline px-6 py-5">
              <h2 class="m-0 mb-3 text-[14px] font-semibold text-ink">年度经费</h2>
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
                </div>
              </div>
            </section>

            <!-- Affiliations / Organizations -->
            <section v-if="organizationRelations.length" class="border-b border-hairline px-6 py-5">
              <div class="mb-2.5 flex flex-wrap items-center justify-between gap-2">
                <h2 class="m-0 flex items-center gap-1.5 text-[14px] font-semibold text-ink">
                  <Building2 class="h-4 w-4 text-ink-muted" />
                  <span>相关机构</span>
                  <span class="text-[12px] font-normal text-ink-muted tabular-nums">{{ organizationRelations.length }}</span>
                </h2>
                <button
                  v-if="organizationRelations.length > 10"
                  type="button"
                  class="btn-ghost btn-sm text-brand"
                  @click="orgsExpanded = !orgsExpanded"
                >
                  {{ orgsExpanded ? '收起' : `展开全部 ${organizationRelations.length} 家` }}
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
                            query: { organization_id: relation.id, organization_name: relation.name },
                          },
                        }
                      : {}
                  "
                  class="inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas px-2.5 py-1 text-[12.5px] text-ink no-underline transition-colors hover:border-brand/40 hover:text-brand"
                >
                  <span>{{ relation.name }}</span>
                  <span v-if="distinctOrgRoles.size > 1" class="text-[11px] text-ink-muted">
                    {{ roleLabel(relation.role) }}
                  </span>
                </component>
              </div>
            </section>

            <!-- Topics & Keywords -->
            <section
              v-if="classifications.length || keywords.length"
              class="px-6 py-5 space-y-4"
            >
              <div v-if="classifications.length">
                <h2 class="m-0 mb-2 flex items-center gap-1.5 text-[14px] font-semibold text-ink">
                  <Tag class="h-4 w-4 text-ink-muted" />
                  <span>学科领域</span>
                </h2>
                <div class="flex flex-wrap gap-1.5">
                  <span
                    v-for="classification in classifications"
                    :key="`${classification.system}-${classification.version}-${classification.code}`"
                    class="tag tag-neutral"
                  >
                    {{ classification.name }}
                  </span>
                </div>
              </div>

              <div v-if="keywords.length">
                <h2 class="m-0 mb-2 text-[14px] font-semibold text-ink">关键词</h2>
                <div class="flex flex-wrap gap-1.5">
                  <RouterLink
                    v-for="keyword in keywords"
                    :key="keyword"
                    :to="{ name: 'public-home', query: { q: keyword } }"
                    class="rounded-[var(--radius-xs)] border border-hairline bg-canvas px-2 py-0.5 text-[12px] text-ink-secondary no-underline hover:border-brand/40 hover:text-brand"
                  >
                    {{ keyword }}
                  </RouterLink>
                </div>
              </div>
            </section>
          </article>

          <!-- Sticky Right Sidebar (300px) -->
          <aside class="space-y-4 lg:sticky lg:top-[68px] lg:self-start">
            <!-- Provenance Sources -->
            <section v-if="sourceRefs.length" class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-2.5 text-[13.5px] font-semibold text-ink">数据来源</h2>
              <ol class="m-0 list-none space-y-2 p-0">
                <li
                  v-for="source in sourceRefs"
                  :key="`${source.public_url}-${source.source_name}`"
                  class="border-b border-hairline/70 pb-2 last:border-0 last:pb-0"
                >
                  <a
                    :href="source.public_url"
                    target="_blank"
                    rel="noopener noreferrer"
                    class="inline-flex items-center gap-1 text-[13px] font-medium text-brand no-underline hover:underline"
                  >
                    <span>{{ formatSourceName(source.source_name, source.public_url) }}</span>
                    <ExternalLink class="h-3 w-3 shrink-0" />
                  </a>
                  <p class="mt-0.5 mb-0 text-[11.5px] text-ink-muted tabular-nums">
                    更新于 {{ formatDateTime(source.captured_at) }}
                  </p>
                </li>
              </ol>
            </section>

            <!-- Identifiers (only if present) -->
            <section v-if="identifierRows.length" class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-2.5 text-[13.5px] font-semibold text-ink">标准标识</h2>
              <dl class="m-0 space-y-2">
                <div v-for="identifier in identifierRows" :key="identifier.key" class="space-y-0.5">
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
            </section>

            <!-- Contextual Actions -->
            <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
              <h2 class="m-0 mb-2.5 text-[13.5px] font-semibold text-ink">反馈与探索</h2>
              <div class="grid gap-1.5">
                <RouterLink
                  v-if="firstScholarId"
                  class="btn-secondary w-full justify-start"
                  :to="{ name: 'coauthor', query: { scholar_id: firstScholarId, scholar_name: firstScholarName } }"
                >
                  <Network class="h-3.5 w-3.5 text-brand" />
                  <span>查看作者合作网络</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{
                    name: 'console-submissions',
                    query: { tab: 'corrections', target_type: 'achievement', target_id: achievement.id },
                  }"
                >
                  <FileEdit class="h-3.5 w-3.5 text-ink-muted" />
                  <span>信息纠错</span>
                </RouterLink>
                <RouterLink
                  class="btn-secondary w-full justify-start"
                  :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
                >
                  <ShieldAlert class="h-3.5 w-3.5 text-ink-muted" />
                  <span>隐私申诉</span>
                </RouterLink>
              </div>
            </section>

            <!-- Admin Inline Governance Bar -->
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
                    query: { action: 'merge', target_type: 'achievement', target_id: achievement.id },
                  }"
                >
                  <GitMerge class="h-3 w-3" />
                  <span>合并重复</span>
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
                  <span>重分类</span>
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

      <EmptyState v-else title="详情暂不可用" description="请稍后重试。" />
    </template>
  </div>
</template>
