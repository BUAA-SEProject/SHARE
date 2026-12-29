<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  Activity,
  Calculator,
  ExternalLink,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Square,
  X,
} from '@lucide/vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'
import { parseJsonObject } from './admin-editors'
import {
  estimateCollectionScope,
  lookupCollectionEntities,
  type CollectionEstimateResult,
  type CollectionLookupItem,
} from './admin-ai'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'

type Task = Schemas['Resp_CollectionTask']
type Source = Schemas['Resp_DataSource']
type TaskRecords = Schemas['Resp_CollectionTaskRecords']
type TaskStatus = '待执行' | '运行中' | '重试' | '成功' | '失败' | '已停止'
type SourceAdapterKind = 'openalex_works' | 'openalex_awards' | 'lens_patents' | 'nsf' | 'generic'

interface SelectedEntity {
  short_id: string
  name: string
  country_code?: string | null
}

const states: TaskStatus[] = ['待执行', '运行中', '重试', '成功', '失败', '已停止']
const statusLabels: Record<string, TaskStatus> = {
  queued: '待执行',
  running: '运行中',
  retrying: '重试',
  succeeded: '成功',
  failed: '失败',
  stopped: '已停止',
}
function taskLabel(status: string) {
  return statusLabels[status] ?? status
}
function taskBadgeClass(status: string) {
  const label = taskLabel(status)
  if (label === '成功') return 'console-badge--success'
  if (label === '运行中' || label === '待执行' || label === '重试') return 'console-badge--info'
  if (label === '失败') return 'console-badge--danger'
  return 'console-badge--muted'
}

function detectAdapter(source: Source | undefined): SourceAdapterKind {
  if (!source) return 'generic'
  const entries = source.entrypoints ?? []
  for (const entry of entries) {
    if (entry.includes('api.openalex.org/awards')) return 'openalex_awards'
    if (entry.includes('api.openalex.org/works')) return 'openalex_works'
    if (entry.includes('api.lens.org')) return 'lens_patents'
    if (entry.includes('api.nsf.gov')) return 'nsf'
  }
  return 'generic'
}

const FAILURE_CODE_LABELS: Record<string, string> = {
  LEASE_EXPIRED: '后台进程重启导致租约中断，前序批次已保存（可一键续跑）',
  UPSTREAM_RATE_LIMIT: '上游接口触发限流，请稍后续跑',
  UPSTREAM_TIMEOUT: '上游接口响应超时，请稍后续跑',
  INVALID_SOURCE_RESPONSE: '上游返回数据结构异常',
}

const QUARANTINE_REASON_LABELS: Record<string, string> = {
  missing_project_title: '源站未公开项目标题',
  invalid_project: '缺少项目标题或必填字段',
  invalid_patent: '专利号或必填字段异常',
  invalid_paper: '论文元数据残缺',
  invalid_award: '获奖元数据残缺',
}

const TYPE_LABELS_ZH: Record<string, string> = {
  paper: '论文',
  patent: '专利',
  project: '项目',
  award: '获奖',
}

function formatFailureSummary(item: Task): string {
  const errObj = item.error as { code?: string; message?: string } | null | undefined
  const code = typeof errObj?.code === 'string' ? errObj.code : ''
  const msg = typeof errObj?.message === 'string' ? errObj.message : ''
  if (code && FAILURE_CODE_LABELS[code]) return FAILURE_CODE_LABELS[code]
  if (msg) return msg
  return code
}

function formatQuarantineTooltip(item: Task): string {
  const counts = item.quarantine_reason_counts
  if (!counts || typeof counts !== 'object') {
    return '源数据缺少标题或核心必填字段，已自动拦截不进入公开库'
  }
  const parts = Object.entries(counts as Record<string, number>)
    .filter(([, n]) => n > 0)
    .map(([k, n]) => `${QUARANTINE_REASON_LABELS[k] ?? k}：${n.toLocaleString('zh-CN')} 条`)
  return parts.length
    ? `拦截明细 — ${parts.join('；')}`
    : '源数据缺少标题或核心必填字段，已自动拦截不进入公开库'
}

const orgNameByExternalKey = ref<Record<string, string>>({})

async function loadKnownOrgNames() {
  try {
    const res = await apiClient.GET('/organizations', { params: { query: { page_size: 100 } } })
    const map: Record<string, string> = {}
    for (const org of res.data?.items ?? []) {
      for (const mapping of org.source_mappings ?? []) {
        const rawKey = typeof mapping.source_organization_key === 'string' ? mapping.source_organization_key.trim() : ''
        if (!rawKey) continue
        map[rawKey] = org.name
        const shortId = rawKey.replace(/^https?:\/\/openalex\.org\//i, '')
        if (shortId) map[shortId] = org.name
      }
    }
    orgNameByExternalKey.value = map
  } catch {
    // non-fatal display helper
  }
}

function resolveInstitutionLabel(rawId: string): string {
  const cleaned = rawId.trim().replace(/^https?:\/\/openalex\.org\//i, '')
  return orgNameByExternalKey.value[cleaned] ?? orgNameByExternalKey.value[rawId.trim()] ?? `机构 ${cleaned}`
}

function summarizeScope(scope: Record<string, unknown> | undefined): string {
  if (!scope || typeof scope !== 'object') return '默认范围'
  const parts: string[] = []
  if (typeof scope.dataset_name === 'string' && scope.dataset_name.trim()) {
    return `离线数据集：${scope.dataset_name.trim()}`
  }
  if (typeof scope.file_ref === 'string') return '离线文件导入批次'
  if (Array.isArray(scope.institution_ids) && scope.institution_ids.length) {
    const first = resolveInstitutionLabel(String(scope.institution_ids[0]))
    parts.push(scope.institution_ids.length > 1 ? `${first} 等 ${scope.institution_ids.length} 所` : first)
  }
  if (Array.isArray(scope.applicants) && scope.applicants.length) {
    const first = String(scope.applicants[0])
    parts.push(scope.applicants.length > 1 ? `${first} 等 ${scope.applicants.length} 个申请人` : first)
  }
  if (typeof scope.keyword === 'string' && scope.keyword.trim()) {
    parts.push(`关键词“${scope.keyword.trim()}”`)
  }
  if (typeof scope.year_from === 'number' || typeof scope.year_to === 'number') {
    parts.push(`${scope.year_from ?? '…'}–${scope.year_to ?? '…'}`)
  } else if (typeof scope.publication_year === 'number') {
    parts.push(`${scope.publication_year} 年`)
  }
  if (scope.impact_tier === 'top_10_percent') parts.push('Top 10%')
  else if (scope.impact_tier === 'top_1_percent') parts.push('Top 1%')
  if (typeof scope.max_records === 'number') parts.push(`上限 ${scope.max_records.toLocaleString('zh-CN')}`)
  return parts.join(' · ') || '默认采集窗口'
}

const route = useRoute()
const createDrawerOpen = ref(false)
const monitorDrawerOpen = ref(false)
const filterStatus = ref<TaskStatus | ''>('')
const filterSource = ref('')
const taskId = ref('')
const task = ref<Task | null>(null)
const taskRecords = ref<TaskRecords | null>(null)
const canStop = computed(() => task.value && ['待执行', '运行中', '重试'].includes(taskLabel(task.value.status)))
const canResume = computed(() => task.value && ['失败', '已停止'].includes(taskLabel(task.value.status)))
const stopReason = ref('')
const notice = ref('')
const customJsonMode = ref(false)

// Global OpenAlex lookup state
const instQuery = ref('')
const instResults = ref<CollectionLookupItem[]>([])
const { pending: lookingInst, error: lookupInstError, run: runInstLookup } = useRequest()
const selectedInstitutions = ref<SelectedEntity[]>([])

const funderQuery = ref('')
const funderResults = ref<CollectionLookupItem[]>([])
const { pending: lookingFunder, run: runFunderLookup } = useRequest()
const selectedFunder = ref<SelectedEntity | null>(null)

const fieldQuery = ref('')
const fieldResults = ref<CollectionLookupItem[]>([])
const { pending: lookingField, run: runFieldLookup } = useRequest()
const selectedField = ref<SelectedEntity | null>(null)

// Estimate state
const estimateResult = ref<CollectionEstimateResult | null>(null)
const { pending: estimating, error: estimateError, run: runEstimateReq } = useRequest()

const form = reactive({
  sourceId: '',
  batchSize: 200,
  scope: '{}',
  keyword: '',
  yearFrom: 2022 as number | null,
  yearTo: 2026 as number | null,
  impactTier: 'top_10_percent' as 'top_10_percent' | 'top_1_percent' | 'all',
  workTypes: ['article', 'conference-paper', 'preprint', 'review'] as string[],
  lensApplicantsText: '',
  lensGrantedOnly: true,
  lensJurisdictionsText: 'CN, US',
  nsfKeyword: '',
  maxRecords: '' as string | number,
})

const page = useAdminPage<Task, { task_status?: TaskStatus; source_id?: string }>(async (cursor, filters) =>
  expectData(
    await apiClient.GET('/admin/collection-tasks', {
      params: { query: { ...filters, page_size: 20, cursor } },
    }),
  ),
)
const sources = useAdminPage<Source>(async (cursor) =>
  expectData(
    await apiClient.GET('/admin/sources', {
      params: { query: { cursor, page_size: 50 } },
    }),
  ),
)
const { rows, nextCursor, pending, error } = page
const { rows: sourceRows, pending: loadingSources, error: sourceError } = sources
const extraLoadedSource = ref<Source | null>(null)

const networkSources = computed(() => {
  const list = sourceRows.value.filter(
    (source) => source.status === 'enabled' && source.kind === 'api',
  )
  if (
    extraLoadedSource.value &&
    extraLoadedSource.value.status === 'enabled' &&
    extraLoadedSource.value.kind === 'api' &&
    !list.some((s) => s.id === extraLoadedSource.value?.id)
  ) {
    return [extraLoadedSource.value, ...list]
  }
  return list
})
const selectedSource = computed(() => networkSources.value.find((s) => s.id === form.sourceId))
const activeAdapter = computed<SourceAdapterKind>(() => detectAdapter(selectedSource.value))
const sourceNameMap = computed(() => new Map(sourceRows.value.map((s) => [s.id, s.name])))
function sourceDisplayName(id: string) {
  return sourceNameMap.value.get(id) ?? `${id.slice(0, 8)}…`
}

function buildStructuredScope(): Record<string, unknown> {
  const maxNum = Number(form.maxRecords)
  const maxRecords = Number.isInteger(maxNum) && maxNum > 0 ? maxNum : undefined
  const keyword = form.keyword.trim() || undefined
  const adapter = activeAdapter.value

  if (adapter === 'openalex_works') {
    const out: Record<string, unknown> = {
      impact_tier: form.impactTier,
      work_types: [...form.workTypes],
    }
    if (selectedInstitutions.value.length) {
      out.institution_ids = selectedInstitutions.value.map((i) => i.short_id)
    }
    if (keyword) out.keyword = keyword
    if (selectedField.value) out.field_id = selectedField.value.short_id
    if (form.yearFrom) out.year_from = form.yearFrom
    if (form.yearTo) out.year_to = form.yearTo
    if (maxRecords) out.max_records = maxRecords
    return out
  }

  if (adapter === 'openalex_awards') {
    const out: Record<string, unknown> = {}
    if (selectedInstitutions.value.length) {
      out.institution_ids = selectedInstitutions.value.map((i) => i.short_id)
    }
    if (selectedFunder.value) out.funder_id = selectedFunder.value.short_id
    if (keyword) out.keyword = keyword
    if (form.yearFrom) out.year_from = form.yearFrom
    if (form.yearTo) out.year_to = form.yearTo
    if (maxRecords) out.max_records = maxRecords
    return out
  }

  if (adapter === 'lens_patents') {
    const applicants = form.lensApplicantsText
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean)
    const jurisdictions = form.lensJurisdictionsText
      .split(/[,，\s]+/)
      .map((s) => s.trim().toUpperCase())
      .filter((s) => /^[A-Z]{2}$/.test(s))
    const out: Record<string, unknown> = {
      granted_only: form.lensGrantedOnly,
    }
    if (applicants.length) out.applicants = applicants
    if (keyword) out.keyword = keyword
    if (jurisdictions.length) out.jurisdictions = jurisdictions
    if (form.yearFrom) out.year_from = form.yearFrom
    if (form.yearTo) out.year_to = form.yearTo
    if (maxRecords) out.max_records = maxRecords
    return out
  }

  if (adapter === 'nsf') {
    return { keyword: form.nsfKeyword.trim() || keyword || 'artificial intelligence' }
  }
  return {}
}

watch(
  () => [
    form.sourceId,
    form.keyword,
    form.yearFrom,
    form.yearTo,
    form.impactTier,
    form.workTypes.join(','),
    form.lensApplicantsText,
    form.lensGrantedOnly,
    form.lensJurisdictionsText,
    form.nsfKeyword,
    form.maxRecords,
    selectedInstitutions.value.map((i) => i.short_id).join(','),
    selectedFunder.value?.short_id ?? '',
    selectedField.value?.short_id ?? '',
  ],
  () => {
    estimateResult.value = null
    if (!customJsonMode.value && selectedSource.value) {
      form.scope = JSON.stringify(buildStructuredScope(), null, 2)
    }
  },
)

watch(selectedSource, (src) => {
  if (!src) return
  customJsonMode.value = false
  estimateResult.value = null
  const adapter = detectAdapter(src)
  form.batchSize = adapter === 'lens_patents' ? 100 : adapter === 'openalex_works' || adapter === 'openalex_awards' ? 200 : 100
  form.scope = JSON.stringify(buildStructuredScope(), null, 2)
})

async function searchInstitutions() {
  const q = instQuery.value.trim()
  if (!q) return
  const res = await runInstLookup(() => lookupCollectionEntities({ kind: 'institution', q, limit: 8 }))
  if (res) instResults.value = res
}

function addInstitution(item: CollectionLookupItem) {
  if (!selectedInstitutions.value.some((x) => x.short_id === item.short_id)) {
    selectedInstitutions.value = [
      ...selectedInstitutions.value,
      { short_id: item.short_id, name: item.name, country_code: item.country_code },
    ]
  }
  instResults.value = []
  instQuery.value = ''
}

function removeInstitution(shortId: string) {
  selectedInstitutions.value = selectedInstitutions.value.filter((x) => x.short_id !== shortId)
}

async function searchFunders() {
  const q = funderQuery.value.trim()
  if (!q) return
  const res = await runFunderLookup(() => lookupCollectionEntities({ kind: 'funder', q, limit: 6 }))
  if (res) funderResults.value = res
}

async function searchFields() {
  const q = fieldQuery.value.trim()
  if (!q) return
  const res = await runFieldLookup(() => lookupCollectionEntities({ kind: 'field', q, limit: 6 }))
  if (res) fieldResults.value = res
}

async function runEstimate() {
  if (!form.sourceId) return
  const scope = customJsonMode.value ? parseJsonObject(form.scope, '采集范围') : buildStructuredScope()
  const res = await runEstimateReq(() =>
    estimateCollectionScope({ source_id: form.sourceId, scope }),
  )
  if (res) estimateResult.value = res
}

const detail = ref(useRequest())
const recordsReq = useRequest()
const { pending: writing, error: writeError, runWrite } = useMutation()
const { pending: creating, error: createError, runWrite: runCreate } = useMutation()
const changingTask = computed(() => writing.value || creating.value)
let pendingCreation: { body: string; key: string; expiresAt: number } | undefined

function taskEstimatedTotal(item: Task | null | undefined): number | null {
  if (!item) return null
  if (typeof item.estimated_total === 'number' && item.estimated_total > 0) {
    return item.estimated_total
  }
  const scope = item.scope as Record<string, unknown> | undefined
  const val = scope && typeof scope.max_records === 'number' ? scope.max_records : null
  return val && val > 0 ? val : null
}

function taskProgressPercent(item: Task | null | undefined): number | null {
  if (!item) return null
  const label = taskLabel(item.status)
  if (label === '成功') return 100
  const total = taskEstimatedTotal(item)
  if (!total) return null
  return Math.min(99, Math.round((item.processed_count / total) * 100))
}

function taskEtaText(item: Task | null | undefined): string | null {
  if (!item || !['待执行', '运行中', '重试'].includes(taskLabel(item.status))) return null
  const total = taskEstimatedTotal(item)
  if (!total || item.processed_count <= 0 || item.processed_count >= total) return null
  const startMs = Date.parse(item.created_at)
  const nowMs = Date.now()
  if (!Number.isFinite(startMs) || nowMs <= startMs) return null
  const rate = item.processed_count / Math.max(1, (nowMs - startMs) / 1000)
  if (!Number.isFinite(rate) || rate <= 0) return null
  const remSec = (total - item.processed_count) / rate
  if (remSec < 60) return `约 ${Math.max(1, Math.ceil(remSec))} 秒`
  if (remSec < 3600) return `约 ${Math.ceil(remSec / 60)} 分钟`
  return `约 ${(remSec / 3600).toFixed(1)} 小时`
}

const taskTargetTotal = computed(() => taskEstimatedTotal(task.value))

const progressPercent = computed(() => taskProgressPercent(task.value) ?? 0)

const etaText = computed(() => taskEtaText(task.value))

const throughputText = computed(() => {
  if (!task.value || !task.value.processed_count) return '—'
  const startMs = Date.parse(task.value.created_at)
  const endMs = task.value.ended_at ? Date.parse(task.value.ended_at) : Date.now()
  if (!Number.isFinite(startMs) || endMs <= startMs) return '—'
  const secs = Math.max(1, (endMs - startMs) / 1000)
  const rate = task.value.processed_count / secs
  return `${rate >= 10 ? rate.toFixed(1) : rate.toFixed(2)} 条/秒`
})

const publicationSummary = computed(() => {
  const prog = task.value?.publication_progress as Record<string, unknown> | undefined
  const linked = Number(prog?.linked ?? 0)
  const published = Number(prog?.published ?? 0)
  const pendingReview = Number(prog?.pending_review ?? 0)
  const pct = linked > 0 ? Math.min(100, Math.round((published / linked) * 100)) : 0
  return { linked, published, pendingReview, pct }
})

function reload() {
  return page.reload({ task_status: filterStatus.value || undefined, source_id: filterSource.value || undefined })
}

async function loadTaskRecords(id: string) {
  const res = await recordsReq.run(async () =>
    expectData(
      await apiClient.GET('/admin/collection-tasks/{task_id}/records', {
        params: { path: { task_id: id } },
      }),
    ),
  )
  if (res && taskId.value === id) {
    taskRecords.value = res
  }
}

async function openTask(id: string, openDrawer = true, silent = false) {
  if (changingTask.value || (!silent && detail.value.pending)) return
  if (task.value?.id !== id) {
    task.value = null
    taskRecords.value = null
    stopReason.value = ''
    notice.value = ''
    writeError.value = ''
  }
  taskId.value = id
  if (openDrawer) monitorDrawerOpen.value = true
  const read = detail.value
  const result = await read.run(async () =>
    expectData(
      await apiClient.GET('/admin/collection-tasks/{task_id}', {
        params: { path: { task_id: id } },
      }),
    ),
  )
  if (read === detail.value && result?.id === id && taskId.value === id) {
    task.value = result
    const idx = rows.value.findIndex((r) => r.id === result.id)
    if (idx >= 0) rows.value[idx] = result
    if (!silent || result.processed_count > 0) {
      void loadTaskRecords(id)
    }
  }
}

function openCreateDrawer(sourceId?: string) {
  createError.value = ''
  estimateResult.value = null
  if (sourceId && networkSources.value.some((s) => s.id === sourceId)) {
    form.sourceId = sourceId
  } else if (!form.sourceId && networkSources.value.length) {
    form.sourceId = networkSources.value[0].id
  }
  createDrawerOpen.value = true
}

async function createTask() {
  const source = selectedSource.value
  if (!source || changingTask.value) return
  const result = await runCreate(async (key) => {
    const scope = customJsonMode.value ? parseJsonObject(form.scope, '采集范围') : buildStructuredScope()
    const body = {
      source_id: source.id,
      scope,
      batch_size: form.batchSize,
      data_scope: 'real' as const,
      mapping_version: source.mapping_version,
      ...(estimateResult.value ? { estimated_total: estimateResult.value.effective_limit } : {}),
    }
    const signature = JSON.stringify(body)
    if (pendingCreation?.body !== signature || pendingCreation.expiresAt <= Date.now()) {
      pendingCreation = { body: signature, key, expiresAt: Date.now() + 24 * 60 * 60 * 1000 }
    }
    const response = await apiClient.POST('/admin/collection-tasks', {
      params: { header: { 'Idempotency-Key': pendingCreation.key } },
      body,
    })
    if (!response.error?.retryable) pendingCreation = undefined
    return expectData(response)
  })
  if (result) {
    createDrawerOpen.value = false
    taskId.value = result.id
    task.value = result
    taskRecords.value = null
    notice.value = `任务已创建（当前状态：${taskLabel(result.status)}）。`
    monitorDrawerOpen.value = true
    await reload()
    void loadTaskRecords(result.id)
  }
}

async function control(action: 'stop' | 'resume') {
  const current = task.value
  if (!current || current.id !== taskId.value || changingTask.value || detail.value.pending) return
  if (action === 'stop' ? !canStop.value : !canResume.value) return
  notice.value = ''
  const result = await runWrite(async (key) => {
    const params = { path: { task_id: current.id }, header: { 'Idempotency-Key': key } }
    if (action === 'stop') {
      return expectData(
        await apiClient.POST('/admin/collection-tasks/{task_id}/stop', {
          params,
          body: { expected_version: current.version, reason: stopReason.value.trim() || '管理员手动停止' },
        }),
      )
    }
    return expectData(
      await apiClient.POST('/admin/collection-tasks/{task_id}/resume', {
        params,
        body: { expected_version: current.version },
      }),
    )
  })
  if (result) {
    task.value = result
    taskId.value = result.id
    notice.value = action === 'stop' ? '已请求停止任务，游标检查点已保留。' : '已基于上次游标检查点创建续跑任务。'
    await reload()
  }
}

let timer: number | undefined
onMounted(async () => {
  await Promise.all([reload(), sources.reload(undefined)])
  const initialSource = typeof route.query.source_id === 'string' ? route.query.source_id : ''
  if (initialSource && new RegExp(`^${uuidPattern}$`).test(initialSource)) {
    if (!networkSources.value.some((s) => s.id === initialSource)) {
      const exact = await apiClient.GET('/admin/sources/{source_id}', {
        params: { path: { source_id: initialSource } },
      })
      if (exact.data) extraLoadedSource.value = exact.data
    }
    form.sourceId = initialSource
  } else if (!form.sourceId && networkSources.value.length) {
    form.sourceId = networkSources.value[0].id
  }

  if (route.query.create === '1' || initialSource) {
    createDrawerOpen.value = true
  }

  const initialTask = route.query.task_id
  if (typeof initialTask === 'string' && new RegExp(`^${uuidPattern}$`).test(initialTask)) {
    void openTask(initialTask, true)
  }

  void loadKnownOrgNames()

  timer = window.setInterval(() => {
    if (document.hidden) return
    if (monitorDrawerOpen.value && task.value && canStop.value) {
      void openTask(task.value.id, false, true)
    }
  }, 3000)
})
onUnmounted(() => window.clearInterval(timer))
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <Activity class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">采集任务</h1>
      </div>
      <div class="console-actions">
        <button type="button" class="btn-secondary" :disabled="pending" @click="reload">
          <RefreshCw class="h-3.5 w-3.5" />
          <span>刷新</span>
        </button>
        <button type="button" class="btn-primary" @click="openCreateDrawer()">
          <Plus class="h-3.5 w-3.5" />
          <span>新建采集任务</span>
        </button>
      </div>
    </header>

    <!-- Primary Task List -->
    <section class="console-card console-stack">
      <form class="console-filter-bar" @submit.prevent="reload">
        <label>
          数据来源
          <select v-model="filterSource" class="field-select">
            <option value="">全部来源</option>
            <option v-for="source in sourceRows" :key="source.id" :value="source.id">{{ source.name }}</option>
          </select>
        </label>
        <label>
          任务状态
          <select v-model="filterStatus" class="field-select">
            <option value="">全部状态</option>
            <option v-for="state in states" :key="state">{{ state }}</option>
          </select>
        </label>
        <div class="console-actions">
          <button class="btn-secondary" :disabled="pending">筛选</button>
        </div>
      </form>

      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载采集任务…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>暂无采集任务</strong>
        <p class="console-muted">点击右上角“新建采集任务”可检索全球高校或主题关键词并实时拉取真实成果。</p>
      </div>

      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead>
            <tr>
              <th>数据来源与采集范围</th>
              <th>状态</th>
              <th title="已处理 / 预计规模，以及新增、去重、质量拦截明细">
                采集进度与明细
              </th>
              <th>创建时间</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="item in rows"
              :key="item.id"
              :class="{ 'bg-brand-soft/25': task?.id === item.id && monitorDrawerOpen }"
            >
              <td>
                <div class="font-semibold text-ink">{{ sourceDisplayName(item.source_id) }}</div>
                <div class="text-[12px] text-ink-secondary">
                  {{ summarizeScope(item.scope as Record<string, unknown> | undefined) }}
                </div>
              </td>
              <td>
                <span class="console-badge" :class="taskBadgeClass(item.status)">
                  {{ taskLabel(item.status) }}
                </span>
                <div
                  v-if="taskLabel(item.status) === '失败' && formatFailureSummary(item)"
                  class="mt-1 text-[11.5px] text-ink-muted"
                >
                  {{ formatFailureSummary(item) }}
                </div>
              </td>
              <td class="tabular-nums text-[12.5px]">
                <div class="flex items-baseline justify-between gap-2">
                  <div>
                    <strong class="text-ink">{{ item.processed_count.toLocaleString('zh-CN') }}</strong>
                    <span v-if="taskEstimatedTotal(item)" class="text-ink-muted">
                      / {{ taskEstimatedTotal(item)!.toLocaleString('zh-CN') }}
                    </span>
                  </div>
                  <span
                    v-if="taskProgressPercent(item) !== null"
                    class="text-[11.5px] font-semibold"
                    :class="taskLabel(item.status) === '成功' ? 'text-sem-ok' : 'text-brand'"
                  >
                    {{ taskProgressPercent(item) }}%
                  </span>
                </div>
                <div
                  v-if="taskEstimatedTotal(item)"
                  class="mt-1 h-1.5 w-40 max-w-full overflow-hidden rounded-full bg-subtle"
                >
                  <div
                    class="h-full rounded-full transition-all duration-300"
                    :class="
                      taskLabel(item.status) === '成功'
                        ? 'bg-sem-ok'
                        : ['待执行', '运行中', '重试'].includes(taskLabel(item.status))
                          ? 'bg-brand'
                          : 'bg-ink-muted/45'
                    "
                    :style="{ width: `${taskProgressPercent(item) ?? 0}%` }"
                  />
                </div>
                <div class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11.5px] text-ink-muted">
                  <span>新增 <strong class="font-medium text-brand">{{ item.new_count.toLocaleString('zh-CN') }}</strong></span>
                  <span>去重 {{ item.duplicate_count.toLocaleString('zh-CN') }}</span>
                  <span
                    :class="item.quarantined_count > 0 ? 'text-sem-warn font-medium underline decoration-dotted cursor-help' : ''"
                    :title="item.quarantined_count > 0 ? formatQuarantineTooltip(item) : undefined"
                  >
                    拦截 {{ item.quarantined_count.toLocaleString('zh-CN') }}
                  </span>
                </div>
                <div
                  v-if="item.quarantined_count > 0"
                  class="mt-0.5 text-[11px] text-ink-muted"
                >
                  {{ formatQuarantineTooltip(item).replace(/^拦截明细 — /, '') }}
                </div>
              </td>
              <td>{{ showDate(item.created_at) }}</td>
              <td>
                <button
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="changingTask"
                  @click="openTask(item.id, true)"
                >
                  监控与明细
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-if="nextCursor">
        <button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button>
      </div>
    </section>

    <!-- Create Collection Task Drawer -->
    <SlideDrawer
      :open="createDrawerOpen"
      title="新建在线采集任务"
      subtitle="按机构、学科、基金或关键词配置在线采集任务"
      width="xl"
      @close="createDrawerOpen = false"
    >
      <form id="create-collection-task-form" class="console-form" @submit.prevent="createTask">
        <p v-if="sourceError" class="console-error" role="alert">{{ sourceError }}</p>
        <div class="console-grid">
          <label>
            目标数据源
            <select v-model="form.sourceId" class="field-select" required :disabled="loadingSources || creating">
              <option value="" disabled>选择已启用的 API 数据源</option>
              <option v-for="source in networkSources" :key="source.id" :value="source.id">
                {{ source.name }}
              </option>
            </select>
          </label>
          <label v-if="activeAdapter !== 'nsf' && activeAdapter !== 'generic'">
            采集条数上限（留空 = 全量）
            <input
              v-model="form.maxRecords"
              class="field-input tabular-nums"
              type="number"
              min="1"
              :max="activeAdapter === 'openalex_awards' ? 50000 : activeAdapter === 'lens_patents' ? 100000 : 200000"
              placeholder="例如：1000（留空采集全部）"
            />
          </label>
        </div>

        <!-- OpenAlex Works / Awards Universal Builder -->
        <template v-if="activeAdapter === 'openalex_works' || activeAdapter === 'openalex_awards'">
          <!-- Global Institution Search Combobox -->
          <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 space-y-2.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-[12.5px] font-semibold text-ink">目标机构（全球高校与科研院所，可留空按关键词/学科采集）</span>
              <div class="flex flex-wrap items-center gap-1.5">
                <button
                  v-if="selectedInstitutions.length"
                  type="button"
                  class="btn-ghost btn-sm text-ink-muted"
                  @click="selectedInstitutions = []"
                >
                  清空已选
                </button>
              </div>
            </div>

            <div class="flex gap-2">
              <input
                v-model.trim="instQuery"
                class="field-input flex-1"
                placeholder="搜索全球任意高校/机构（如：浙江大学 / MIT / Stanford / Beihang）"
                @keydown.enter.prevent="searchInstitutions"
              />
              <button
                type="button"
                class="btn-secondary shrink-0"
                :disabled="lookingInst || !instQuery.trim()"
                @click="searchInstitutions"
              >
                <Search class="h-3.5 w-3.5" />
                <span>{{ lookingInst ? '检索中…' : '查找机构' }}</span>
              </button>
            </div>
            <p v-if="lookupInstError" class="console-error m-0">{{ lookupInstError }}</p>

            <div v-if="instResults.length" class="max-h-44 overflow-y-auto rounded border border-hairline bg-surface divide-y divide-hairline">
              <button
                v-for="item in instResults"
                :key="item.short_id"
                type="button"
                class="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-[12.5px] hover:bg-brand-soft/30"
                @click="addInstitution(item)"
              >
                <span class="min-w-0 truncate">
                  <strong class="text-ink">{{ item.name }}</strong>
                  <span v-if="item.country_code" class="ml-1.5 text-[11px] text-ink-muted">{{ item.country_code }}</span>
                </span>
                <span class="shrink-0 font-mono text-[11px] text-ink-muted">
                  {{ item.short_id }}<template v-if="item.works_count"> · {{ item.works_count.toLocaleString('zh-CN') }} 篇</template>
                </span>
              </button>
            </div>

            <div v-if="selectedInstitutions.length" class="flex flex-wrap gap-1.5 pt-1">
              <span
                v-for="inst in selectedInstitutions"
                :key="inst.short_id"
                class="inline-flex items-center gap-1 rounded-full bg-brand-soft px-2.5 py-1 text-[12px] font-medium text-brand-ink"
              >
                <span>{{ inst.name }}</span>
                <span class="font-mono text-[10.5px] opacity-70">{{ inst.short_id }}</span>
                <button type="button" class="ml-0.5 hover:text-sem-danger" @click="removeInstitution(inst.short_id)">
                  <X class="h-3 w-3" />
                </button>
              </span>
            </div>
            <p v-else class="m-0 text-[12px] text-ink-muted">未限定机构：可结合下方主题关键词、学科或年份全网采集。</p>
          </div>

          <div class="console-grid console-grid--3">
            <label>
              主题关键词（选填）
              <input v-model.trim="form.keyword" class="field-input" placeholder="如：large language model / 具身智能" />
            </label>
            <label>
              起始年份
              <input v-model.number="form.yearFrom" class="field-input tabular-nums" type="number" min="1950" max="2030" />
            </label>
            <label>
              结束年份
              <input v-model.number="form.yearTo" class="field-input tabular-nums" type="number" min="1950" max="2030" />
            </label>
          </div>

          <template v-if="activeAdapter === 'openalex_works'">
            <div class="console-grid">
              <label>
                影响力筛选口径
                <select v-model="form.impactTier" class="field-select">
                  <option value="top_10_percent">全球同年同子学科 Top 10%（推荐）</option>
                  <option value="top_1_percent">全球同年同子学科 Top 1%</option>
                  <option value="all">全部论文（不限引用分位）</option>
                </select>
              </label>
              <div>
                <span class="block text-[12.5px] font-medium text-ink-secondary mb-1">学科领域限定（选填）</span>
                <div v-if="selectedField" class="flex items-center justify-between rounded-[var(--radius-sm)] border border-brand/30 bg-brand-soft/30 px-3 py-1.5 text-[12.5px]">
                  <span>{{ selectedField.name }} <span class="font-mono text-[11px] text-ink-muted">({{ selectedField.short_id }})</span></span>
                  <button type="button" class="btn-ghost btn-sm p-0.5" @click="selectedField = null"><X class="h-3.5 w-3.5" /></button>
                </div>
                <div v-else class="flex gap-1.5">
                  <input
                    v-model.trim="fieldQuery"
                    class="field-input flex-1"
                    placeholder="搜索学科，如 Computer Science"
                    @keydown.enter.prevent="searchFields"
                  />
                  <button type="button" class="btn-secondary btn-sm shrink-0" :disabled="lookingField || !fieldQuery.trim()" @click="searchFields">
                    查学科
                  </button>
                </div>
                <div v-if="fieldResults.length" class="mt-1 max-h-32 overflow-y-auto rounded border border-hairline bg-surface divide-y divide-hairline">
                  <button
                    v-for="f in fieldResults"
                    :key="f.short_id"
                    type="button"
                    class="flex w-full justify-between px-2.5 py-1.5 text-left text-[12px] hover:bg-brand-soft/30"
                    @click="selectedField = { short_id: f.short_id, name: f.name }; fieldResults = []; fieldQuery = ''"
                  >
                    <span>{{ f.name }}</span>
                    <span class="font-mono text-ink-muted">{{ f.short_id }}</span>
                  </button>
                </div>
              </div>
            </div>

            <div class="flex flex-wrap items-center gap-3 text-[12.5px]">
              <span class="font-medium text-ink-secondary">文献类型：</span>
              <label class="inline-flex cursor-pointer items-center gap-1.5">
                <input v-model="form.workTypes" type="checkbox" value="article" class="accent-brand" />
                <span>期刊论文</span>
              </label>
              <label class="inline-flex cursor-pointer items-center gap-1.5">
                <input v-model="form.workTypes" type="checkbox" value="conference-paper" class="accent-brand" />
                <span>会议论文</span>
              </label>
              <label class="inline-flex cursor-pointer items-center gap-1.5">
                <input v-model="form.workTypes" type="checkbox" value="preprint" class="accent-brand" />
                <span>预印本</span>
              </label>
              <label class="inline-flex cursor-pointer items-center gap-1.5">
                <input v-model="form.workTypes" type="checkbox" value="review" class="accent-brand" />
                <span>综述论文</span>
              </label>
            </div>
          </template>

          <template v-else-if="activeAdapter === 'openalex_awards'">
            <div>
              <span class="block text-[12.5px] font-medium text-ink-secondary mb-1">资助基金限定（选填，支持搜 NSFC / NSF / ERC 等全球基金）</span>
              <div v-if="selectedFunder" class="flex items-center justify-between rounded-[var(--radius-sm)] border border-brand/30 bg-brand-soft/30 px-3 py-1.5 text-[12.5px]">
                <span>{{ selectedFunder.name }} <span class="font-mono text-[11px] text-ink-muted">({{ selectedFunder.short_id }})</span></span>
                <button type="button" class="btn-ghost btn-sm p-0.5" @click="selectedFunder = null"><X class="h-3.5 w-3.5" /></button>
              </div>
              <div v-else class="flex gap-1.5">
                <input
                  v-model.trim="funderQuery"
                  class="field-input flex-1"
                  placeholder="搜索基金名称（如 National Natural Science Foundation of China / NSF）"
                  @keydown.enter.prevent="searchFunders"
                />
                <button type="button" class="btn-secondary btn-sm shrink-0" :disabled="lookingFunder || !funderQuery.trim()" @click="searchFunders">
                  查基金
                </button>
              </div>
              <div v-if="funderResults.length" class="mt-1 max-h-32 overflow-y-auto rounded border border-hairline bg-surface divide-y divide-hairline">
                <button
                  v-for="f in funderResults"
                  :key="f.short_id"
                  type="button"
                  class="flex w-full justify-between px-2.5 py-1.5 text-left text-[12px] hover:bg-brand-soft/30"
                  @click="selectedFunder = { short_id: f.short_id, name: f.name }; funderResults = []; funderQuery = ''"
                >
                  <span>{{ f.name }}</span>
                  <span class="font-mono text-ink-muted">{{ f.short_id }}</span>
                </button>
              </div>
            </div>
          </template>
        </template>

        <!-- The Lens Patent Universal Builder -->
        <template v-else-if="activeAdapter === 'lens_patents'">
          <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-[12.5px] font-semibold text-ink">申请人名称（支持任意机构中英文，可留空按技术关键词采集）</span>
              <div class="flex flex-wrap items-center gap-1.5">
                <button
                  v-if="form.lensApplicantsText.trim()"
                  type="button"
                  class="btn-ghost btn-sm text-ink-muted"
                  @click="form.lensApplicantsText = ''"
                >
                  清空
                </button>
              </div>
            </div>
            <label>
              申请人名称列表（每行一个精确匹配短语，选填）
              <textarea
                v-model="form.lensApplicantsText"
                class="field-textarea font-mono text-[12px]"
                rows="3"
                placeholder="浙江大学&#10;Zhejiang University&#10;Massachusetts Institute of Technology"
              />
            </label>
            <label>
              专利主题关键词（选填，与申请人二选一或组合）
              <input v-model.trim="form.keyword" class="field-input" placeholder="如：solid-state battery / neural network" />
            </label>
            <div class="console-grid console-grid--3">
              <label>授权起始年份<input v-model.number="form.yearFrom" class="field-input tabular-nums" type="number" min="1950" max="2030" /></label>
              <label>授权结束年份<input v-model.number="form.yearTo" class="field-input tabular-nums" type="number" min="1950" max="2030" /></label>
              <label>专利局代码（逗号分隔，如 CN, US, EP, WO）
                <input v-model.trim="form.lensJurisdictionsText" class="field-input uppercase font-mono text-[12px]" placeholder="CN, US" />
              </label>
            </div>
            <label class="inline-flex cursor-pointer items-center gap-1.5 text-[13px]">
              <input v-model="form.lensGrantedOnly" type="checkbox" class="accent-brand" />
              <span>仅采集正式授权专利（推荐）</span>
            </label>
          </div>
        </template>

        <!-- NSF -->
        <template v-else-if="activeAdapter === 'nsf'">
          <label>
            资助项目关键词
            <input v-model.trim="form.nsfKeyword" class="field-input" required placeholder="例如：artificial intelligence" />
          </label>
        </template>

        <p v-else class="console-warning m-0">
          该数据源暂未匹配内置结构化适配器，请在下方高级设置中填写自定义 JSON 参数，或检查数据源入口地址。
        </p>

        <!-- Pre-flight Scale Estimation Bar -->
        <div
          v-if="activeAdapter === 'openalex_works' || activeAdapter === 'openalex_awards' || activeAdapter === 'lens_patents'"
          class="rounded-[var(--radius-sm)] border border-brand/25 bg-brand-soft/20 p-3 space-y-2"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-[12.5px] font-semibold text-ink">规模预估</span>
            <button type="button" class="btn-secondary btn-sm" :disabled="estimating || !form.sourceId" @click="runEstimate">
              <Calculator class="h-3.5 w-3.5" />
              <span>{{ estimating ? '测算中…' : '测算命中规模' }}</span>
            </button>
          </div>
          <p v-if="estimateError" class="console-error m-0">{{ estimateError }}</p>
          <div v-else-if="estimateResult" class="grid grid-cols-2 gap-2 sm:grid-cols-4 text-[12px] tabular-nums">
            <div class="rounded bg-surface px-2.5 py-1.5 border border-hairline">
              <div class="text-ink-muted">预计命中总量</div>
              <strong class="text-[14px] text-ink">{{ estimateResult.estimated_total.toLocaleString('zh-CN') }}</strong>
            </div>
            <div class="rounded bg-surface px-2.5 py-1.5 border border-hairline">
              <div class="text-ink-muted">本次计划拉取</div>
              <strong class="text-[14px] text-brand">{{ estimateResult.effective_limit.toLocaleString('zh-CN') }}</strong>
            </div>
            <div class="rounded bg-surface px-2.5 py-1.5 border border-hairline">
              <div class="text-ink-muted">预计请求次数</div>
              <strong class="text-[14px] text-ink">{{ estimateResult.estimated_requests.toLocaleString('zh-CN') }} 次</strong>
            </div>
            <div class="rounded bg-surface px-2.5 py-1.5 border border-hairline">
              <div class="text-ink-muted">预计耗时</div>
              <strong class="text-[14px] text-ink">
                {{ estimateResult.estimated_seconds >= 60 ? `${(estimateResult.estimated_seconds / 60).toFixed(1)} 分钟` : `${estimateResult.estimated_seconds} 秒` }}
              </strong>
            </div>
          </div>
          <p v-if="estimateResult?.note" class="m-0 text-[11.5px] text-ink-muted">{{ estimateResult.note }}</p>
        </div>

        <!-- Collapsible Technical Options -->
        <details class="rounded-[var(--radius-sm)] border border-hairline px-3 py-2">
          <summary class="cursor-pointer text-[12px] font-medium text-ink-secondary">
            高级参数（每批处理条数与原始采集范围 JSON）
          </summary>
          <div class="mt-2.5 space-y-2.5">
            <label>
              每批入库条数（默认按适配器最优值设置）
              <input v-model.number="form.batchSize" class="field-input tabular-nums" type="number" min="1" max="1000" required />
            </label>
            <label class="inline-flex cursor-pointer items-center gap-1.5 text-[12px] text-ink-secondary">
              <input v-model="customJsonMode" type="checkbox" class="accent-brand" />
              <span>使用下方自定义 JSON 覆盖可视化参数</span>
            </label>
            <textarea
              v-model="form.scope"
              class="field-textarea font-mono text-[12px]"
              :readonly="!customJsonMode"
              rows="4"
              spellcheck="false"
            />
          </div>
        </details>

        <p v-if="createError" class="console-error" role="alert">{{ createError }}</p>
      </form>

      <template #footer>
        <button type="button" class="btn-secondary" :disabled="creating" @click="createDrawerOpen = false">取消</button>
        <button
          type="submit"
          form="create-collection-task-form"
          class="btn-primary"
          :disabled="changingTask || !form.sourceId"
        >
          <Play class="h-3.5 w-3.5" />
          <span>{{ creating ? '创建中…' : '立即启动采集任务' }}</span>
        </button>
      </template>
    </SlideDrawer>

    <!-- Live Task Monitor & Sample Records Drawer -->
    <SlideDrawer
      :open="monitorDrawerOpen"
      :title="task ? `任务监控 · ${sourceDisplayName(task.source_id)}` : '任务实时监控'"
      :subtitle="task ? summarizeScope(task.scope as Record<string, unknown> | undefined) : ''"
      width="xl"
      @close="monitorDrawerOpen = false"
    >
      <div class="space-y-4">
        <p v-if="detail.error" class="console-error" role="alert">{{ detail.error }}</p>
        <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
        <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>

        <template v-if="task">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <span class="console-badge" :class="taskBadgeClass(task.status)">{{ taskLabel(task.status) }}</span>
              <span v-if="canStop" class="inline-flex items-center gap-1 text-[12px] text-brand">
                <RefreshCw class="h-3 w-3 animate-spin" />
                <span>1.5s 自动刷新</span>
              </span>
            </div>
            <div class="flex items-center gap-2">
              <button type="button" class="btn-secondary btn-sm" :disabled="detail.pending" @click="openTask(task.id, false)">
                刷新
              </button>
              <RouterLink class="btn-primary btn-sm" :to="{ name: 'public-home' }">
                <ExternalLink class="h-3.5 w-3.5" />
                <span>公开站验收</span>
              </RouterLink>
            </div>
          </div>

          <div class="flex flex-wrap justify-between gap-2 text-[12px] text-ink-secondary tabular-nums">
            <span>吞吐速率：<strong class="text-ink">{{ throughputText }}</strong></span>
            <span v-if="etaText">预计剩余：<strong class="text-brand">{{ etaText }}</strong></span>
            <span>游标检查点：<strong class="text-ink">{{ task.cursor ? '已持久化' : '初始/已完成' }}</strong></span>
            <span>创建时间：<strong class="text-ink">{{ showDate(task.created_at) }}</strong></span>
          </div>

          <!-- Progress Bar -->
          <div v-if="taskTargetTotal || taskLabel(task.status) === '成功' || canStop" class="space-y-1.5">
            <div class="flex items-center justify-between text-[12px] text-ink-secondary tabular-nums">
              <span>
                已处理 <strong class="text-ink">{{ task.processed_count.toLocaleString('zh-CN') }}</strong>
                <template v-if="taskTargetTotal"> / 预计 {{ taskTargetTotal.toLocaleString('zh-CN') }} 条</template>
                <template v-else> 条</template>
              </span>
              <span v-if="taskTargetTotal || taskLabel(task.status) === '成功'" class="font-semibold text-brand">
                {{ progressPercent }}%
              </span>
              <span v-else class="text-brand">获取首批规模中…</span>
            </div>
            <div class="h-2 w-full overflow-hidden rounded-full bg-subtle">
              <div
                class="h-full rounded-full bg-brand transition-all duration-300"
                :class="{ 'animate-pulse': canStop && !taskTargetTotal }"
                :style="{ width: taskTargetTotal || taskLabel(task.status) === '成功' ? `${progressPercent}%` : '18%' }"
              />
            </div>
          </div>

          <!-- 5-Card ETL Funnel -->
          <div class="console-kpi-strip">
            <div class="console-kpi"><span>已处理</span><strong>{{ task.processed_count.toLocaleString('zh-CN') }}</strong></div>
            <div class="console-kpi"><span>新增入库</span><strong class="text-brand">{{ task.new_count.toLocaleString('zh-CN') }}</strong></div>
            <div class="console-kpi"><span>更新合并</span><strong>{{ task.updated_count.toLocaleString('zh-CN') }}</strong></div>
            <div class="console-kpi"><span>去重跳过</span><strong>{{ task.duplicate_count.toLocaleString('zh-CN') }}</strong></div>
            <div class="console-kpi"><span>质量隔离</span><strong>{{ task.quarantined_count.toLocaleString('zh-CN') }}</strong></div>
          </div>

          <!-- Publication Sync -->
          <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas px-3.5 py-2.5">
            <div class="flex items-center justify-between text-[12px] tabular-nums">
              <span class="font-medium text-ink">
                公开站发布同步：<strong class="text-brand">{{ publicationSummary.published.toLocaleString('zh-CN') }}</strong>
                / {{ publicationSummary.linked.toLocaleString('zh-CN') }}
                <span v-if="publicationSummary.pendingReview > 0" class="ml-2 text-sem-warn">
                  · 待复核 {{ publicationSummary.pendingReview.toLocaleString('zh-CN') }}
                </span>
              </span>
              <span class="text-ink-muted">{{ publicationSummary.pct }}%</span>
            </div>
            <div class="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-subtle">
              <div class="h-full rounded-full bg-sem-ok transition-all duration-300" :style="{ width: `${publicationSummary.pct}%` }" />
            </div>
          </div>

          <p v-if="task.error" class="console-error" role="alert">
            {{ formatFailureSummary(task) || '任务失败，请查看审计日志。' }}
          </p>

          <!-- Stop / Resume controls -->
          <form v-if="canStop" class="flex flex-wrap items-end gap-2 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3" @submit.prevent="control('stop')">
            <label class="flex-1 min-w-[200px]">
              停止理由（保留游标，随时可断点续跑）
              <input v-model.trim="stopReason" class="field-input" maxlength="1000" placeholder="例如：暂停以调整采集窗口" />
            </label>
            <button class="btn-danger-outline shrink-0" :disabled="changingTask || detail.pending">
              <Square class="h-3.5 w-3.5" />
              <span>停止任务</span>
            </button>
          </form>
          <div v-else-if="canResume" class="flex items-center gap-2">
            <button class="btn-primary" :disabled="changingTask || detail.pending" @click="control('resume')">
              <RotateCcw class="h-3.5 w-3.5" />
              <span>从游标断点续跑</span>
            </button>
          </div>

          <!-- Sample Ingested & Quarantined Records -->
          <div v-if="taskRecords" class="space-y-3 border-t border-hairline pt-3">
            <div v-if="Object.keys(taskRecords.quarantine_reason_counts).length" class="space-y-1.5">
              <h3 class="m-0 text-[13px] font-semibold text-ink">质量隔离原因分布</h3>
              <div class="flex flex-wrap gap-1.5">
                <span
                  v-for="(cnt, code) in taskRecords.quarantine_reason_counts"
                  :key="code"
                  class="tag tag-warn tabular-nums"
                >
                  {{ QUARANTINE_REASON_LABELS[String(code)] ?? code }}：{{ cnt }}
                </span>
              </div>
            </div>

            <div class="space-y-1.5">
              <h3 class="m-0 text-[13px] font-semibold text-ink">
                最新入库成果样本（{{ taskRecords.achievements.length }} 条）
              </h3>
              <div v-if="taskRecords.achievements.length" class="divide-y divide-hairline rounded-[var(--radius-sm)] border border-hairline bg-surface">
                <RouterLink
                  v-for="rec in taskRecords.achievements"
                  :key="rec.id"
                  :to="`/works/${rec.id}`"
                  class="flex items-center justify-between gap-2 px-3 py-2 text-[12.5px] no-underline hover:bg-canvas"
                >
                  <span class="truncate font-medium text-ink">{{ rec.title }}</span>
                  <span class="shrink-0 text-[11.5px] text-ink-muted tabular-nums">
                    {{ TYPE_LABELS_ZH[rec.type] ?? rec.type }} · {{ rec.statistical_year ?? '—' }}
                  </span>
                </RouterLink>
              </div>
              <p v-else class="m-0 text-[12px] text-ink-muted">暂无新增成果样本。</p>
            </div>

            <div v-if="taskRecords.quarantined.length" class="space-y-1.5">
              <h3 class="m-0 text-[13px] font-semibold text-ink">
                最新质量隔离样本（{{ taskRecords.quarantined.length }} 条）
              </h3>
              <div class="divide-y divide-hairline rounded-[var(--radius-sm)] border border-hairline bg-surface">
                <div
                  v-for="q in taskRecords.quarantined"
                  :key="q.source_record_key"
                  class="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-[12px]"
                >
                  <span class="truncate text-ink">{{ q.title || q.source_record_key }}</span>
                  <span class="tag tag-warn shrink-0">{{ QUARANTINE_REASON_LABELS[q.quarantine_reason] ?? q.quarantine_reason }}</span>
                </div>
              </div>
            </div>
          </div>
        </template>
      </div>
    </SlideDrawer>
  </section>
</template>
