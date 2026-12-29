<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  AlertTriangle,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  RefreshCw,
  RotateCcw,
  Scale,
  Search,
  SlidersHorizontal,
  Sparkles,
  Undo2,
  XCircle,
} from '@lucide/vue'
import { showDate } from './admin-data'
import { achievementTypeLabelsShort } from './admin-ai'
import {
  decideAiGovernanceCase,
  getAiGovernanceOverview,
  listAiGovernanceCases,
  listAiGovernanceDecisions,
  triggerAiGovernanceSweep,
  undoAiGovernanceDecision,
  updateAiGovernancePolicy,
  type AiGovernanceCase,
  type AiGovernanceDecisionItem,
  type AiGovernanceOverview,
} from './admin-workspace-api'

type TabId = 'overview' | 'cases' | 'decisions'
const route = useRoute()
function resolveTab(raw: unknown): TabId {
  return raw === 'cases' || raw === 'decisions' || raw === 'overview' ? raw : 'overview'
}
const activeTab = ref<TabId>(resolveTab(route.query.tab))
watch(
  () => route.query.tab,
  (tab) => {
    if (tab === 'cases' || tab === 'decisions' || tab === 'overview') {
      activeTab.value = tab
    }
  },
)

// ===== Overview & Policy =====
const overview = ref<AiGovernanceOverview | null>(null)
const overviewLoading = ref(false)
const sweepRunning = ref(false)
const savingPolicy = ref(false)
const policyInitialized = ref(false)
const policyDirty = ref(false)
const bannerNotice = ref('')
const bannerError = ref('')

const policyForm = reactive({
  auto_enabled: true,
  auto_link_min_confidence: 0.82,
  auto_merge_min_confidence: 0.9,
  daily_token_limit: 5_000_000,
  daily_cost_limit_yuan: 50,
  max_concurrency: 4,
})

const coverageOrder: Array<{ key: 'paper' | 'patent' | 'project' | 'award'; label: string }> = [
  { key: 'paper', label: '论文' },
  { key: 'patent', label: '专利' },
  { key: 'project', label: '项目' },
  { key: 'award', label: '奖项' },
]

const todayTokens = computed(() => {
  const t = overview.value?.today
  return t ? Number(t.prompt_tokens || 0) + Number(t.completion_tokens || 0) : 0
})

const tokenBudgetPct = computed(() => {
  const limit = overview.value?.policy.daily_token_limit || 1
  return Math.min(100, Math.round((todayTokens.value / limit) * 100))
})

const todayCostYuan = computed(() => {
  const t = overview.value?.today as
    | (AiGovernanceOverview['today'] & { estimated_cost_yuan?: number | string })
    | undefined
  if (t?.estimated_cost_yuan !== undefined && t.estimated_cost_yuan !== null) {
    const val = Number(t.estimated_cost_yuan)
    if (Number.isFinite(val)) return val.toFixed(2)
  }
  const fen = Number(t?.estimated_cost_fen || 0)
  return (fen / 100).toFixed(2)
})

function formatNumber(n: number | undefined | null): string {
  return Number(n ?? 0).toLocaleString('zh-CN')
}

function formatPct(rate: number | undefined | null): string {
  return `${Math.round(Number(rate ?? 0) * 1000) / 10}%`
}

async function loadOverview(forceSyncPolicy = false) {
  overviewLoading.value = true
  try {
    const data = await getAiGovernanceOverview()
    overview.value = data
    if (!policyInitialized.value || forceSyncPolicy || !policyDirty.value) {
      policyForm.auto_enabled = data.policy.auto_enabled
      policyForm.auto_link_min_confidence = Number(data.policy.auto_link_min_confidence.toFixed(2))
      policyForm.auto_merge_min_confidence = Number(data.policy.auto_merge_min_confidence.toFixed(2))
      policyForm.daily_token_limit = data.policy.daily_token_limit
      policyForm.daily_cost_limit_yuan = Math.round(data.policy.daily_cost_limit_fen / 100)
      policyForm.max_concurrency = data.policy.max_concurrency
      policyInitialized.value = true
      policyDirty.value = false
    }
  } catch (err) {
    bannerError.value = err instanceof Error ? err.message : '加载 AI 治理总览失败'
  } finally {
    overviewLoading.value = false
  }
}

async function handleSavePolicy() {
  savingPolicy.value = true
  bannerError.value = ''
  bannerNotice.value = ''
  try {
    await updateAiGovernancePolicy({
      auto_enabled: policyForm.auto_enabled,
      auto_link_min_confidence: Number(policyForm.auto_link_min_confidence),
      auto_merge_min_confidence: Number(policyForm.auto_merge_min_confidence),
      daily_token_limit: Math.max(10_000, Math.round(Number(policyForm.daily_token_limit))),
      daily_cost_limit_fen: Math.max(100, Math.round(Number(policyForm.daily_cost_limit_yuan) * 100)),
      max_concurrency: Math.min(48, Math.max(1, Math.round(Number(policyForm.max_concurrency)))),
    })
    policyDirty.value = false
    bannerNotice.value = '治理策略已生效'
    await loadOverview(true)
  } catch (err) {
    bannerError.value = err instanceof Error ? err.message : '保存策略失败'
  } finally {
    savingPolicy.value = false
  }
}

async function handleSweep() {
  sweepRunning.value = true
  bannerError.value = ''
  bannerNotice.value = ''
  try {
    const res = await triggerAiGovernanceSweep()
    bannerNotice.value = res.started
      ? `后台增量巡检已启动（重置 ${res.reset} 项），进度将自动刷新`
      : `后台巡检已在运行中（重置 ${res.reset} 项）`
    await Promise.all([loadOverview(), loadCases(), loadDecisions()])
  } catch (err) {
    bannerError.value = err instanceof Error ? err.message : '触发增量巡检失败'
  } finally {
    sweepRunning.value = false
  }
}

// ===== Tab 2: Exception Cases Queue =====
const cases = ref<AiGovernanceCase[]>([])
const casesTotal = ref(0)
const casesOffset = ref(0)
const casesLimit = 10
const casesLoading = ref(false)
const casesError = ref('')
const caseState = ref<'needs_human_review' | 'awaiting_evidence' | 'unassessed' | 'resolved'>(
  'needs_human_review',
)
const caseKind = ref<'' | 'contribution_micro_cluster' | 'scholar_pair'>('')
const caseSearch = ref('')
const selectedTargets = reactive<Record<string, string>>({})
const expandedCandidates = reactive<Record<string, boolean>>({})
const actingCaseId = ref<string | null>(null)

function rankedCandidates(item: AiGovernanceCase) {
  return [...item.candidates].sort((a, b) => {
    const coDiff = (b.coauthor_overlap?.length ?? 0) - (a.coauthor_overlap?.length ?? 0)
    if (coDiff !== 0) return coDiff
    return Number(b.embedding_similarity ?? -1) - Number(a.embedding_similarity ?? -1)
  })
}

function visibleCandidates(item: AiGovernanceCase) {
  const sorted = rankedCandidates(item)
  if (expandedCandidates[item.id] || sorted.length <= 5) return sorted
  return sorted.slice(0, 5)
}

const casesPage = computed(() => Math.floor(casesOffset.value / casesLimit) + 1)
const casesPageCount = computed(() => Math.max(1, Math.ceil(casesTotal.value / casesLimit)))
const casesJumpPage = ref('')
const casesSectionRef = ref<HTMLElement | null>(null)

function buildPageItems(current: number, total: number): Array<number | 'ellipsis'> {
  if (total <= 7) {
    return Array.from({ length: total }, (_, idx) => idx + 1)
  }
  const pages = new Set<number>([1, total, current])
  if (current <= 4) {
    for (let p = 2; p <= 5; p += 1) pages.add(p)
  } else if (current >= total - 3) {
    for (let p = total - 4; p <= total - 1; p += 1) pages.add(p)
  } else {
    pages.add(current - 1)
    pages.add(current + 1)
  }
  const sorted = [...pages].filter((p) => p >= 1 && p <= total).sort((a, b) => a - b)
  const out: Array<number | 'ellipsis'> = []
  for (let i = 0; i < sorted.length; i += 1) {
    const p = sorted[i]!
    const prev = sorted[i - 1]
    if (prev !== undefined && p - prev > 1) out.push('ellipsis')
    out.push(p)
  }
  return out
}

const casesPageItems = computed(() => buildPageItems(casesPage.value, casesPageCount.value))

function goToCasesPage(page: number) {
  const target = Math.min(casesPageCount.value, Math.max(1, Math.floor(page)))
  casesOffset.value = (target - 1) * casesLimit
  void loadCases()
  casesSectionRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

function submitCasesJump() {
  const parsed = Number.parseInt(casesJumpPage.value, 10)
  if (!Number.isFinite(parsed)) return
  casesJumpPage.value = ''
  goToCasesPage(parsed)
}

async function loadCases() {
  casesLoading.value = true
  casesError.value = ''
  try {
    const res = await listAiGovernanceCases({
      state: caseState.value,
      case_kind: caseKind.value || undefined,
      q: caseSearch.value.trim() || undefined,
      limit: casesLimit,
      offset: casesOffset.value,
    })
    cases.value = res.items
    casesTotal.value = res.total
    for (const item of res.items) {
      const top = rankedCandidates(item)[0]
      if (!selectedTargets[item.id] && top) {
        selectedTargets[item.id] = top.id
      }
    }
  } catch (err) {
    casesError.value = err instanceof Error ? err.message : '加载例外裁决队列失败'
  } finally {
    casesLoading.value = false
  }
}

async function handleDecide(
  item: AiGovernanceCase,
  action: 'link' | 'merge' | 'keep_separate' | 'defer',
) {
  actingCaseId.value = item.id
  casesError.value = ''
  bannerNotice.value = ''
  try {
    const target =
      action === 'link' || action === 'merge'
        ? selectedTargets[item.id] || item.candidates[0]?.id
        : undefined
    await decideAiGovernanceCase(item.id, {
      action,
      ...(target ? { target_scholar_id: target } : {}),
    })
    bannerNotice.value =
      action === 'link'
        ? `已将「${item.display_label}」归属至所选学者`
        : action === 'merge'
          ? `已完成「${item.display_label}」学者合并`
          : action === 'keep_separate'
            ? `已标记「${item.display_label}」保持独立`
            : `已暂搁置「${item.display_label}」`
    await Promise.all([loadCases(), loadOverview(), loadDecisions()])
  } catch (err) {
    casesError.value = err instanceof Error ? err.message : '提交裁决失败'
  } finally {
    actingCaseId.value = null
  }
}

watch([caseState, caseKind], () => {
  casesOffset.value = 0
  void loadCases()
})

// ===== Tab 3: Decisions Spot-Check & 1-Click Undo =====
const decisions = ref<AiGovernanceDecisionItem[]>([])
const decisionsTotal = ref(0)
const decisionsOffset = ref(0)
const decisionsLimit = ref(20)
const decisionsLoading = ref(false)
const decisionsError = ref('')
const decisionSort = ref<'confidence_asc' | 'newest'>('confidence_asc')
const decisionSource = ref<'' | 'ai' | 'rule' | 'human' | 'scholar_self'>('')
const decisionKind = ref<'' | 'link_contributions' | 'merge_scholar' | 'keep_separate' | 'enrich_name' | 'undo'>('')
const hideUndone = ref(true)
const decisionSearch = ref('')
const appliedDecisionSearch = ref('')
const decisionsJumpPage = ref('')
const decisionsSectionRef = ref<HTMLElement | null>(null)

const undoConfirmId = ref<string | null>(null)
const undoAddExclusion = ref(true)
const undoingId = ref<string | null>(null)
const undoConflictById = reactive<Record<string, string>>({})

const decisionsPage = computed(() => Math.floor(decisionsOffset.value / decisionsLimit.value) + 1)
const decisionsPageCount = computed(() =>
  Math.max(1, Math.ceil(decisionsTotal.value / decisionsLimit.value)),
)
const decisionsPageItems = computed(() =>
  buildPageItems(decisionsPage.value, decisionsPageCount.value),
)
const decisionsRangeStart = computed(() =>
  decisionsTotal.value === 0 ? 0 : decisionsOffset.value + 1,
)
const decisionsRangeEnd = computed(() =>
  Math.min(decisionsTotal.value, decisionsOffset.value + decisions.value.length),
)

const waitingReasonLabels: Record<string, string> = {
  identity_guardrail: '身份护栏拦截',
  ownership_block: '认领或争议保护',
  strong_coauthor_competition: '多位候选共享强合作者',
  mapping_or_occupation: '同论文占位或映射冲突',
  same_paper_conflict: '同论文多作者占位冲突',
  source_conflict: '来源映射冲突',
  alias_limit: '别名数量超限',
  high_output_without_overlap: '高产学者无合作重叠',
  low_semantic_similarity: '语义不相关',
  below_threshold: '置信度低于自动阈值',
  close_candidates: '候选题材接近',
  no_candidates: '暂无同机构候选',
  insufficient_evidence: '证据不足待补充',
  none: '判定非同一学者',
  truncated: '超大重名桶待补充证据',
  uncertain: '证据不足',
  superseded: '已随关联合并更新',
  undo: '撤销后待复核',
}

function formatReasonLabel(reason: string | null | undefined): string {
  if (!reason) return ''
  return waitingReasonLabels[reason] ?? reason
}

const decisionKindLabels: Record<string, string> = {
  link_contributions: '成果归属',
  merge_scholar: '学者合并',
  keep_separate: '保持独立',
  enrich_name: '中文名规范化',
  exclude: '写入排除',
  undo: '撤销操作',
}

const sourceKindLabels: Record<string, string> = {
  ai: 'AI 裁决',
  rule: '确定性规则',
  human: '管理员',
  scholar_self: '学者自认领',
}

async function loadDecisions() {
  decisionsLoading.value = true
  decisionsError.value = ''
  try {
    const res = await listAiGovernanceDecisions({
      sort: decisionSort.value,
      decided_by_kind: decisionSource.value || undefined,
      decision_kind: decisionKind.value || undefined,
      undone: hideUndone.value ? false : undefined,
      q: appliedDecisionSearch.value || undefined,
      limit: decisionsLimit.value,
      offset: decisionsOffset.value,
    })
    if (res.total > 0 && decisionsOffset.value >= res.total) {
      const lastPage = Math.max(1, Math.ceil(res.total / decisionsLimit.value))
      decisionsOffset.value = (lastPage - 1) * decisionsLimit.value
      const clamped = await listAiGovernanceDecisions({
        sort: decisionSort.value,
        decided_by_kind: decisionSource.value || undefined,
        decision_kind: decisionKind.value || undefined,
        undone: hideUndone.value ? false : undefined,
        q: appliedDecisionSearch.value || undefined,
        limit: decisionsLimit.value,
        offset: decisionsOffset.value,
      })
      decisions.value = clamped.items
      decisionsTotal.value = clamped.total
      return
    }
    decisions.value = res.items
    decisionsTotal.value = res.total
  } catch (err) {
    decisionsError.value = err instanceof Error ? err.message : '加载自动治理记录失败'
  } finally {
    decisionsLoading.value = false
  }
}

function submitDecisionSearch() {
  appliedDecisionSearch.value = decisionSearch.value.trim()
  decisionsOffset.value = 0
  void loadDecisions()
}

function clearDecisionSearch() {
  decisionSearch.value = ''
  appliedDecisionSearch.value = ''
  decisionsOffset.value = 0
  void loadDecisions()
}

function goToDecisionsPage(page: number, scroll = true) {
  const target = Math.min(decisionsPageCount.value, Math.max(1, Math.floor(page)))
  decisionsOffset.value = (target - 1) * decisionsLimit.value
  void loadDecisions()
  if (scroll) {
    decisionsSectionRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' })
  }
}

function submitDecisionsJump() {
  const parsed = Number.parseInt(decisionsJumpPage.value, 10)
  if (!Number.isFinite(parsed)) return
  decisionsJumpPage.value = ''
  goToDecisionsPage(parsed)
}

function openUndoConfirm(item: AiGovernanceDecisionItem) {
  delete undoConflictById[item.id]
  undoConfirmId.value = item.id
  const noExcl = item.decision_kind === 'keep_separate' || item.decision_kind === 'enrich_name'
  undoAddExclusion.value = !noExcl
}

async function executeUndo(item: AiGovernanceDecisionItem) {
  undoingId.value = item.id
  delete undoConflictById[item.id]
  bannerNotice.value = ''
  try {
    const noExcl = item.decision_kind === 'keep_separate' || item.decision_kind === 'enrich_name'
  const addExcl = noExcl ? false : undoAddExclusion.value
    const res = await undoAiGovernanceDecision(item.id, {
      add_exclusion: addExcl,
      reason:
        item.decision_kind === 'keep_separate'
          ? '管理员撤销独立判定并重新评估'
          : addExcl
            ? '管理员抽检撤销并排除'
            : '管理员抽检撤销退回',
    })
    undoConfirmId.value = null
    bannerNotice.value =
      item.decision_kind === 'keep_separate'
        ? '已撤销保持独立判定，案例已恢复待评估'
        : `已撤销并恢复 ${res.restored_contributions} 条署名关系，检索与统计正在同步`
    await Promise.all([loadDecisions(), loadOverview(), loadCases()])
  } catch (err) {
    undoConflictById[item.id] = err instanceof Error ? err.message : '撤销失败'
  } finally {
    undoingId.value = null
  }
}

watch([decisionSort, decisionSource, decisionKind, hideUndone, decisionsLimit], () => {
  decisionsOffset.value = 0
  void loadDecisions()
})

// Gentle auto-refresh when dirty buckets or unassessed cases are actively processing
let pollTimer: number | null = null
onMounted(() => {
  void Promise.all([loadOverview(), loadCases(), loadDecisions()])
  pollTimer = window.setInterval(() => {
    if (document.hidden) return
    const c = overview.value?.cases
    if (c && (c.unassessed > 0 || (c.dirty_buckets ?? 0) > 0)) {
      void loadOverview()
      if (activeTab.value === 'cases' && !casesLoading.value) void loadCases()
      if (activeTab.value === 'decisions' && !decisionsLoading.value && !undoConfirmId.value) {
        void loadDecisions()
      }
    }
  }, 10_000)
})

onUnmounted(() => {
  if (pollTimer !== null) window.clearInterval(pollTimer)
})
</script>

<template>
  <div class="space-y-5">
    <!-- Clean Header -->
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3.5">
      <div class="flex flex-wrap items-center gap-2.5">
        <h1 class="m-0 text-[20px] font-semibold tracking-tight text-ink">AI 治理</h1>
        <span
          v-if="overview"
          :class="[
            'inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[12px] font-medium',
            overview.policy.auto_enabled
              ? 'bg-sem-success-bg text-sem-success'
              : 'bg-surface-2 text-ink-muted',
          ]"
        >
          <span
            :class="[
              'h-1.5 w-1.5 rounded-full',
              overview.policy.auto_enabled ? 'bg-sem-success' : 'bg-ink-muted',
            ]"
          />
          {{ overview.policy.auto_enabled ? '自动治理已开启' : '自动治理已暂停' }}
        </span>
        <span
          v-if="overview?.llm.configured"
          class="rounded-full border border-hairline bg-surface-2 px-2.5 py-0.5 font-mono text-[11.5px] text-ink-secondary"
        >
          LLM · {{ overview.llm.model }}
        </span>
        <span
          v-if="overview?.embedding.configured"
          class="rounded-full border border-hairline bg-surface-2 px-2.5 py-0.5 font-mono text-[11.5px] text-ink-secondary"
        >
          向量 · {{ overview.embedding.model }} ({{ overview.embedding.dimensions }}d)
        </span>
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          class="btn-primary btn-sm"
          :disabled="sweepRunning"
          @click="handleSweep"
        >
          <Sparkles class="h-3.5 w-3.5" />
          <span>{{ sweepRunning ? '巡检入队中…' : '立即增量巡检' }}</span>
        </button>
        <button
          type="button"
          class="btn-secondary btn-sm"
          :disabled="overviewLoading"
          @click="
            () => {
              void loadOverview()
              void loadCases()
              void loadDecisions()
            }
          "
        >
          <RefreshCw :class="['h-3.5 w-3.5', overviewLoading && 'animate-spin']" />
          <span>刷新</span>
        </button>
      </div>
    </div>

    <!-- Global feedback -->
    <div
      v-if="bannerNotice"
      class="flex items-center justify-between gap-3 rounded-[var(--radius-sm)] border border-sem-success/25 bg-sem-success-bg px-3.5 py-2.5 text-[13px] text-sem-success"
    >
      <span class="flex items-center gap-1.5">
        <CheckCircle2 class="h-4 w-4 shrink-0" />
        {{ bannerNotice }}
      </span>
      <button type="button" class="text-[12px] opacity-75 hover:opacity-100" @click="bannerNotice = ''">
        关闭
      </button>
    </div>
    <div
      v-if="bannerError"
      class="flex items-center justify-between gap-3 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3.5 py-2.5 text-[13px] text-sem-danger"
      role="alert"
    >
      <span>{{ bannerError }}</span>
      <button type="button" class="text-[12px] opacity-75 hover:opacity-100" @click="bannerError = ''">
        关闭
      </button>
    </div>

    <!-- 3-Tab Navigation -->
    <div class="flex flex-wrap items-center gap-1 border-b border-hairline">
      <button
        type="button"
        :class="[
          'relative inline-flex items-center gap-2 border-b-2 px-4 py-2.5 text-[13.5px] font-medium transition-colors',
          activeTab === 'overview'
            ? 'border-brand text-brand'
            : 'border-transparent text-ink-secondary hover:text-ink',
        ]"
        @click="activeTab = 'overview'"
      >
        <SlidersHorizontal class="h-3.5 w-3.5" />
        <span>总控与策略</span>
      </button>

      <button
        type="button"
        :class="[
          'relative inline-flex items-center gap-2 border-b-2 px-4 py-2.5 text-[13.5px] font-medium transition-colors',
          activeTab === 'cases'
            ? 'border-brand text-brand'
            : 'border-transparent text-ink-secondary hover:text-ink',
        ]"
        @click="activeTab = 'cases'"
      >
        <Scale class="h-3.5 w-3.5" />
        <span>例外裁决</span>
        <span
          v-if="(overview?.cases.needs_human_review ?? 0) > 0"
          class="rounded-full bg-sem-warn-bg px-2 py-0.5 font-mono text-[11px] font-semibold text-sem-warn tabular-nums"
        >
          {{ formatNumber(overview?.cases.needs_human_review) }}
        </span>
      </button>

      <button
        type="button"
        :class="[
          'relative inline-flex items-center gap-2 border-b-2 px-4 py-2.5 text-[13.5px] font-medium transition-colors',
          activeTab === 'decisions'
            ? 'border-brand text-brand'
            : 'border-transparent text-ink-secondary hover:text-ink',
        ]"
        @click="activeTab = 'decisions'"
      >
        <Undo2 class="h-3.5 w-3.5" />
        <span>抽检与撤销</span>
        <span
          v-if="decisionsTotal > 0"
          class="rounded-full bg-surface-2 px-2 py-0.5 font-mono text-[11px] text-ink-muted tabular-nums"
        >
          {{ formatNumber(decisionsTotal) }}
        </span>
      </button>
    </div>

    <!-- ===== TAB 1: OVERVIEW & POLICY ===== -->
    <section v-if="activeTab === 'overview'" class="space-y-5">
      <!-- 4 Core KPIs -->
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <button
          type="button"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 text-left transition-colors hover:border-brand/40"
          @click="
            () => {
              caseState = 'needs_human_review'
              activeTab = 'cases'
            }
          "
        >
          <div class="text-[12px] text-ink-muted">待人工例外</div>
          <div class="mt-1.5 text-[24px] font-semibold text-sem-warn tabular-nums">
            {{ formatNumber(overview?.cases.needs_human_review) }}
          </div>
          <div class="mt-1 text-[11.5px] text-ink-muted">点击进入例外裁决</div>
        </button>

        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
          <div class="flex items-center justify-between text-[12px] text-ink-muted">
            <span>静默待证据</span>
            <span
              v-if="(overview?.cases.dirty_buckets ?? 0) + (overview?.cases.unassessed ?? 0) > 0"
              class="rounded bg-brand/10 px-1.5 py-0.5 font-mono text-[11px] text-brand tabular-nums"
            >
              待处理桶 {{ formatNumber((overview?.cases.dirty_buckets ?? 0) + (overview?.cases.unassessed ?? 0)) }}
            </span>
          </div>
          <div class="mt-1.5 text-[24px] font-semibold text-ink tabular-nums">
            {{ formatNumber(overview?.cases.awaiting_evidence) }}
          </div>
          <div class="mt-1 flex items-center justify-between text-[11.5px] text-ink-muted">
            <span>新论文入库自动唤醒</span>
            <span v-if="(overview?.cases.failed_buckets ?? 0) > 0" class="font-mono text-sem-danger tabular-nums">
              异常桶 {{ formatNumber(overview?.cases.failed_buckets) }}
            </span>
          </div>
        </div>

        <button
          type="button"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 text-left transition-colors hover:border-brand/40"
          @click="activeTab = 'decisions'"
        >
          <div class="text-[12px] text-ink-muted">今日自动治理</div>
          <div class="mt-1.5 text-[24px] font-semibold text-brand tabular-nums">
            {{ formatNumber(overview?.today.auto_decisions) }}
          </div>
          <div class="mt-1 text-[11.5px] text-ink-muted">
            已解决案件 {{ formatNumber(overview?.cases.resolved) }}
          </div>
        </button>

        <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4">
          <div class="flex items-center justify-between text-[12px] text-ink-muted">
            <span>今日预算用量</span>
            <span class="font-mono text-[12px] font-medium text-ink tabular-nums">
              ¥{{ todayCostYuan }}
            </span>
          </div>
          <div class="mt-1.5 flex items-baseline gap-1.5">
            <span class="text-[20px] font-semibold text-ink tabular-nums">
              {{ formatNumber(todayTokens) }}
            </span>
            <span class="text-[11.5px] text-ink-muted">
              / {{ formatNumber(overview?.policy.daily_token_limit) }}
            </span>
          </div>
          <div class="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-surface-2">
            <div
              class="h-full rounded-full bg-brand transition-all"
              :style="{ width: `${tokenBudgetPct}%` }"
            />
          </div>
        </div>
      </div>

      <!-- 4-Type Attribution Coverage -->
      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
        <h2 class="m-0 mb-3.5 text-[14.5px] font-semibold text-ink">成果署名归属覆盖率</h2>
        <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
          <div
            v-for="item in coverageOrder"
            :key="item.key"
            class="rounded-[var(--radius-sm)] border border-hairline/70 bg-surface-2/40 p-3.5"
          >
            <div class="flex items-center justify-between">
              <span class="text-[13px] font-medium text-ink">{{ item.label }}</span>
              <span class="font-mono text-[14px] font-semibold text-brand tabular-nums">
                {{ formatPct(overview?.coverage[item.key]?.coverage_rate) }}
              </span>
            </div>
            <div class="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-hairline/60">
              <div
                class="h-full rounded-full bg-brand transition-all"
                :style="{
                  width: `${Math.min(100, Math.round((overview?.coverage[item.key]?.coverage_rate ?? 0) * 100))}%`,
                }"
              />
            </div>
            <div class="mt-2 flex items-center justify-between text-[11.5px] text-ink-muted tabular-nums">
              <span>已归属 {{ formatNumber(overview?.coverage[item.key]?.confirmed) }}</span>
              <span>未归属 {{ formatNumber(overview?.coverage[item.key]?.unresolved) }}</span>
            </div>
          </div>
        </div>
      </div>

      <!-- Compact Policy & Budget Control -->
      <form
        class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5"
        @input="policyDirty = true"
        @change="policyDirty = true"
        @submit.prevent="handleSavePolicy"
      >
        <div class="mb-4 flex flex-wrap items-center justify-between gap-3">
          <h2 class="m-0 text-[14.5px] font-semibold text-ink">自动治理策略与预算</h2>
          <label class="inline-flex cursor-pointer items-center gap-2 text-[13px] font-medium text-ink">
            <input v-model="policyForm.auto_enabled" type="checkbox" class="h-4 w-4 accent-brand" />
            <span>开启入库后自动增量治理</span>
          </label>
        </div>

        <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-5">
          <label class="block">
            <span class="block text-[12px] text-ink-muted">成果归属阈值</span>
            <input
              v-model.number="policyForm.auto_link_min_confidence"
              type="number"
              step="0.01"
              min="0.5"
              max="1"
              class="input mt-1 w-full tabular-nums"
            />
          </label>

          <label class="block">
            <span class="block text-[12px] text-ink-muted">分身合并阈值</span>
            <input
              v-model.number="policyForm.auto_merge_min_confidence"
              type="number"
              step="0.01"
              min="0.5"
              max="1"
              class="input mt-1 w-full tabular-nums"
            />
          </label>

          <label class="block">
            <span class="block text-[12px] text-ink-muted">每日 Token 上限</span>
            <input
              v-model.number="policyForm.daily_token_limit"
              type="number"
              step="1"
              min="10000"
              class="input mt-1 w-full tabular-nums"
            />
          </label>

          <label class="block">
            <span class="block text-[12px] text-ink-muted">每日费用上限（元）</span>
            <input
              v-model.number="policyForm.daily_cost_limit_yuan"
              type="number"
              step="1"
              min="1"
              class="input mt-1 w-full tabular-nums"
            />
          </label>

          <label class="block">
            <span class="block text-[12px] text-ink-muted">最大并发数</span>
            <input
              v-model.number="policyForm.max_concurrency"
              type="number"
              min="1"
              max="48"
              class="input mt-1 w-full tabular-nums"
            />
          </label>
        </div>

        <div class="mt-4 flex justify-end">
          <button type="submit" class="btn-primary btn-sm" :disabled="savingPolicy">
            {{ savingPolicy ? '保存中…' : '保存策略' }}
          </button>
        </div>
      </form>
    </section>

    <!-- ===== TAB 2: EXCEPTION CASES QUEUE ===== -->
    <section v-else-if="activeTab === 'cases'" ref="casesSectionRef" class="space-y-4">
      <div class="flex flex-wrap items-center gap-2.5">
        <select v-model="caseState" class="input !w-auto min-w-[140px] h-9 text-[13px]">
          <option value="needs_human_review">待人工例外</option>
          <option value="awaiting_evidence">静默待证据</option>
          <option value="unassessed">待自动评估</option>
          <option value="resolved">已解决</option>
        </select>

        <select v-model="caseKind" class="input !w-auto min-w-[120px] h-9 text-[13px]">
          <option value="">全部类型</option>
          <option value="contribution_micro_cluster">成果归属</option>
          <option value="scholar_pair">学者分身</option>
        </select>

        <form
          class="flex flex-1 items-center gap-2 sm:max-w-xs"
          @submit.prevent="
            () => {
              casesOffset = 0
              void loadCases()
            }
          "
        >
          <div class="relative flex-1">
            <Search
              class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-ink-muted"
            />
            <input
              v-model="caseSearch"
              type="search"
              placeholder="按姓名筛选…"
              class="input h-9 w-full pl-8 text-[13px]"
            />
          </div>
          <button type="submit" class="btn-secondary btn-sm h-9">筛选</button>
        </form>

        <span class="ml-auto text-[12.5px] text-ink-muted tabular-nums">
          共 {{ formatNumber(casesTotal) }} 条
        </span>
      </div>

      <p
        v-if="casesError"
        class="m-0 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3.5 py-2.5 text-[13px] text-sem-danger"
      >
        {{ casesError }}
      </p>

      <div v-if="casesLoading && !cases.length" class="py-12 text-center text-[13px] text-ink-muted">
        加载中…
      </div>

      <div
        v-else-if="!cases.length"
        class="rounded-[var(--radius-md)] border border-hairline bg-surface py-12 text-center text-[13px] text-ink-muted"
      >
        当前筛选下暂无案件
      </div>

      <div v-else class="space-y-3.5">
        <article
          v-for="item in cases"
          :key="item.id"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4"
        >
          <!-- Card Header -->
          <div class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/70 pb-2.5">
            <div class="flex flex-wrap items-center gap-2">
              <span
                :class="[
                  'rounded px-2 py-0.5 text-[11.5px] font-medium',
                  item.case_kind === 'scholar_pair'
                    ? 'bg-brand/10 text-brand'
                    : 'bg-surface-2 text-ink-secondary',
                ]"
              >
                {{ item.case_kind === 'scholar_pair' ? '学者分身' : '成果微簇' }}
              </span>
              <span class="text-[15px] font-semibold text-ink">{{ item.display_label }}</span>
              <span v-if="item.organization_name" class="text-[12.5px] text-ink-muted">
                {{ item.organization_name }}
              </span>
            </div>
            <div class="flex items-center gap-2 text-[12px] text-ink-muted">
              <span
                v-if="item.defer_reason || item.waiting_reason"
                class="rounded bg-sem-warn-bg px-2 py-0.5 text-[11.5px] text-sem-warn"
              >
                {{ formatReasonLabel(item.defer_reason || item.waiting_reason) }}
              </span>
              <span>{{ showDate(item.updated_at) }}</span>
            </div>
          </div>

          <!-- Two-column comparison: Side-by-side scholars for scholar_pair, Works vs Candidates for contribution_micro_cluster -->
          <div
            v-if="item.case_kind === 'scholar_pair' && item.candidates.length >= 2"
            class="mt-3.5 grid grid-cols-1 gap-4 lg:grid-cols-2"
          >
            <label
              v-for="(cand, idx) in item.candidates.slice(0, 2)"
              :key="cand.id"
              :class="[
                'block cursor-pointer rounded-[var(--radius-sm)] border px-3.5 py-3 transition-colors',
                selectedTargets[item.id] === cand.id
                  ? 'border-brand bg-brand/5'
                  : 'border-hairline/70 bg-surface hover:border-brand/40',
              ]"
            >
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <input
                    v-model="selectedTargets[item.id]"
                    type="radio"
                    :name="`case-${item.id}`"
                    :value="cand.id"
                    class="accent-brand"
                  />
                  <span class="rounded bg-surface-2 px-1.5 py-0.5 text-[11px] text-ink-muted">
                    {{ idx === 0 ? '保留候选 A' : '保留候选 B' }}
                  </span>
                  <span class="text-[14px] font-semibold text-ink">{{ cand.name }}</span>
                </div>
                <div class="flex items-center gap-1.5">
                  <span
                    v-if="cand.embedding_similarity !== null && cand.embedding_similarity !== undefined"
                    class="rounded bg-brand/10 px-1.5 py-0.5 font-mono text-[11px] font-medium text-brand tabular-nums"
                  >
                    语义 {{ Number(cand.embedding_similarity).toFixed(2) }}
                  </span>
                  <RouterLink
                    :to="`/scholars/${cand.id}`"
                    target="_blank"
                    class="inline-flex items-center gap-0.5 text-[11.5px] text-brand no-underline hover:underline"
                    @click.stop
                  >
                    <span>主页</span>
                    <ExternalLink class="h-3 w-3" />
                  </RouterLink>
                </div>
              </div>
              <div v-if="cand.organization_name" class="mt-1 text-[12px] text-ink-muted">
                {{ cand.organization_name }}
                <template v-if="cand.orcid"> · ORCID {{ cand.orcid }}</template>
              </div>
              <div v-if="cand.coauthor_overlap.length" class="mt-2 flex flex-wrap gap-1">
                <span class="text-[11px] text-sem-success">共同合作者：</span>
                <span
                  v-for="co in cand.coauthor_overlap.slice(0, 6)"
                  :key="co"
                  class="rounded bg-sem-success-bg px-1.5 py-0.5 text-[11px] text-sem-success"
                >
                  {{ co }}
                </span>
              </div>
              <ul
                v-if="cand.sample_titles.length"
                class="mt-2 mb-0 list-disc space-y-0.5 pl-4 text-[12px] text-ink-secondary"
              >
                <li v-for="(t, i) in cand.sample_titles.slice(0, 4)" :key="i" class="truncate">
                  {{ t }}
                </li>
              </ul>
            </label>
          </div>

          <div v-else class="mt-3.5 grid grid-cols-1 gap-4 lg:grid-cols-2">
            <!-- Left: Works / Micro-cluster -->
            <div class="space-y-2">
              <div class="text-[12px] font-medium text-ink-muted">
                待归属成果（{{ item.works.length }}）
              </div>
              <div v-if="item.works.length" class="space-y-2">
                <div
                  v-for="w in item.works.slice(0, 5)"
                  :key="w.contribution_id"
                  class="rounded-[var(--radius-sm)] border border-hairline/70 bg-surface-2/40 px-3 py-2"
                >
                  <div class="flex items-start justify-between gap-2">
                    <span class="text-[13px] font-medium text-ink">{{ w.title }}</span>
                    <span class="shrink-0 font-mono text-[11px] text-ink-muted tabular-nums">
                      {{ achievementTypeLabelsShort[w.type] ?? w.type }}
                      <template v-if="w.year"> · {{ w.year }}</template>
                    </span>
                  </div>
                  <div v-if="w.coauthors.length" class="mt-1 text-[11.5px] text-ink-muted">
                    合作者：{{ w.coauthors.slice(0, 6).join('、')
                    }}<template v-if="w.coauthors.length > 6"> 等 {{ w.coauthors.length }} 人</template>
                  </div>
                </div>
                <div v-if="item.works.length > 5" class="text-[11.5px] text-ink-muted">
                  另有 {{ item.works.length - 5 }} 条同微簇成果
                </div>
              </div>
              <div v-else class="text-[12.5px] text-ink-muted">同机构学者候选对比</div>
            </div>

            <!-- Right: Candidate Scholars -->
            <div class="space-y-2">
              <div class="flex items-center justify-between text-[12px] font-medium text-ink-muted">
                <span>候选学者（{{ item.candidates.length }}）</span>
                <span v-if="item.candidates.length > 5 && !expandedCandidates[item.id]" class="text-[11px]">
                  已按证据分优先展示前 5 位
                </span>
              </div>
              <div v-if="item.candidates.length" class="space-y-2">
                <label
                  v-for="cand in visibleCandidates(item)"
                  :key="cand.id"
                  :class="[
                    'block cursor-pointer rounded-[var(--radius-sm)] border px-3 py-2.5 transition-colors',
                    selectedTargets[item.id] === cand.id
                      ? 'border-brand bg-brand/5'
                      : 'border-hairline/70 bg-surface hover:border-brand/40',
                  ]"
                >
                  <div class="flex items-center justify-between gap-2">
                    <div class="flex items-center gap-2">
                      <input
                        v-model="selectedTargets[item.id]"
                        type="radio"
                        :name="`case-${item.id}`"
                        :value="cand.id"
                        class="accent-brand"
                      />
                      <span class="text-[13.5px] font-semibold text-ink">{{ cand.name }}</span>
                      <span v-if="cand.organization_name" class="text-[12px] text-ink-muted">
                        {{ cand.organization_name }}
                      </span>
                      <span v-if="cand.orcid" class="font-mono text-[11px] text-ink-muted">
                        ORCID {{ cand.orcid }}
                      </span>
                    </div>
                    <div class="flex items-center gap-1.5">
                      <span
                        v-if="cand.embedding_similarity !== null && cand.embedding_similarity !== undefined"
                        class="rounded bg-brand/10 px-1.5 py-0.5 font-mono text-[11px] font-medium text-brand tabular-nums"
                      >
                        语义 {{ Number(cand.embedding_similarity).toFixed(2) }}
                      </span>
                      <RouterLink
                        :to="`/scholars/${cand.id}`"
                        target="_blank"
                        class="inline-flex items-center gap-0.5 text-[11.5px] text-brand no-underline hover:underline"
                        @click.stop
                      >
                        <span>主页</span>
                        <ExternalLink class="h-3 w-3" />
                      </RouterLink>
                    </div>
                  </div>

                  <div v-if="cand.coauthor_overlap.length" class="mt-1.5 flex flex-wrap gap-1">
                    <span class="text-[11px] text-sem-success">共同合作者：</span>
                    <span
                      v-for="co in cand.coauthor_overlap.slice(0, 6)"
                      :key="co"
                      class="rounded bg-sem-success-bg px-1.5 py-0.5 text-[11px] text-sem-success"
                    >
                      {{ co }}
                    </span>
                  </div>

                  <ul
                    v-if="cand.sample_titles.length"
                    class="mt-1.5 mb-0 list-disc space-y-0.5 pl-4 text-[12px] text-ink-secondary"
                  >
                    <li v-for="(t, i) in cand.sample_titles.slice(0, 3)" :key="i" class="truncate">
                      {{ t }}
                    </li>
                  </ul>
                </label>
                <button
                  v-if="item.candidates.length > 5"
                  type="button"
                  class="btn-ghost btn-sm w-full justify-center border border-dashed border-hairline text-[12px] text-ink-secondary"
                  @click="expandedCandidates[item.id] = !expandedCandidates[item.id]"
                >
                  {{
                    expandedCandidates[item.id]
                      ? '收起至前 5 位候选'
                      : `展开其余 ${item.candidates.length - 5} 位候选`
                  }}
                </button>
              </div>
              <div v-else class="text-[12.5px] text-ink-muted">暂无候选学者</div>
            </div>
          </div>

          <!-- Action Bar -->
          <div
            v-if="item.state !== 'resolved'"
            class="mt-3.5 flex flex-wrap items-center justify-end gap-2 border-t border-hairline/70 pt-3"
          >
            <button
              type="button"
              class="btn-ghost btn-sm"
              :disabled="actingCaseId === item.id"
              @click="handleDecide(item, 'defer')"
            >
              暂搁置
            </button>
            <button
              type="button"
              class="btn-secondary btn-sm"
              :disabled="actingCaseId === item.id"
              @click="handleDecide(item, 'keep_separate')"
            >
              <XCircle class="h-3.5 w-3.5" />
              <span>保持独立</span>
            </button>
            <button
              v-if="item.candidates.length"
              type="button"
              class="btn-primary btn-sm"
              :disabled="actingCaseId === item.id"
              @click="handleDecide(item, item.case_kind === 'scholar_pair' ? 'merge' : 'link')"
            >
              <CheckCircle2 class="h-3.5 w-3.5" />
              <span>{{ item.case_kind === 'scholar_pair' ? '确认合并' : '确认归属' }}</span>
            </button>
          </div>
        </article>
      </div>

      <!-- Pagination -->
      <div
        v-if="casesTotal > casesLimit"
        class="flex flex-wrap items-center justify-between gap-3 pt-2 text-[12.5px] text-ink-muted"
      >
        <span class="tabular-nums">
          第 {{ casesPage }} / {{ casesPageCount }} 页 · 共 {{ formatNumber(casesTotal) }} 条
        </span>
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="casesLoading || casesPage <= 1"
            @click="goToCasesPage(1)"
          >
            首页
          </button>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="casesLoading || casesPage <= 1"
            @click="goToCasesPage(casesPage - 1)"
          >
            <ChevronLeft class="h-3.5 w-3.5" />
            <span>上一页</span>
          </button>
          <template v-for="(entry, idx) in casesPageItems" :key="`case-pg-${idx}-${entry}`">
            <span v-if="entry === 'ellipsis'" class="px-1 text-ink-muted">…</span>
            <button
              v-else
              type="button"
              :class="[
                'btn-sm min-w-[32px] justify-center tabular-nums',
                entry === casesPage ? 'btn-primary' : 'btn-secondary',
              ]"
              :disabled="casesLoading"
              @click="goToCasesPage(entry)"
            >
              {{ entry }}
            </button>
          </template>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="casesLoading || casesPage >= casesPageCount"
            @click="goToCasesPage(casesPage + 1)"
          >
            <span>下一页</span>
            <ChevronRight class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="casesLoading || casesPage >= casesPageCount"
            @click="goToCasesPage(casesPageCount)"
          >
            末页
          </button>
          <form class="ml-1 inline-flex items-center gap-1.5" @submit.prevent="submitCasesJump">
            <span>跳至</span>
            <input
              v-model="casesJumpPage"
              type="number"
              min="1"
              :max="casesPageCount"
              placeholder="页码"
              class="input h-8 w-16 px-2 text-center text-[12px] tabular-nums"
            />
            <button type="submit" class="btn-secondary btn-sm" :disabled="casesLoading">跳转</button>
          </form>
        </div>
      </div>
    </section>

    <!-- ===== TAB 3: DECISIONS SPOT-CHECK & UNDO ===== -->
    <section v-else ref="decisionsSectionRef" class="space-y-4">
      <div class="flex flex-wrap items-center gap-2.5">
        <form
          class="flex min-w-[220px] flex-1 items-center gap-2 sm:max-w-sm"
          @submit.prevent="submitDecisionSearch"
        >
          <div class="relative flex-1">
            <Search
              class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-ink-muted"
            />
            <input
              v-model="decisionSearch"
              type="search"
              placeholder="搜索学者姓名、判定理由或模型…"
              class="input h-9 w-full pl-8 text-[13px]"
              @search="
                () => {
                  if (!decisionSearch.trim() && appliedDecisionSearch) clearDecisionSearch()
                }
              "
            />
          </div>
          <button type="submit" class="btn-secondary btn-sm h-9" :disabled="decisionsLoading">
            搜索
          </button>
          <button
            v-if="decisionSearch || appliedDecisionSearch"
            type="button"
            class="btn-ghost btn-sm h-9"
            :disabled="decisionsLoading"
            @click="clearDecisionSearch"
          >
            清空
          </button>
        </form>

        <select v-model="decisionSort" class="input !w-auto min-w-[190px] h-9 text-[13px]">
          <option value="confidence_asc">置信度从低到高（优先抽检）</option>
          <option value="newest">最新优先</option>
        </select>

        <select v-model="decisionSource" class="input !w-auto min-w-[115px] h-9 text-[13px]">
          <option value="">全部来源</option>
          <option value="ai">AI 裁决</option>
          <option value="rule">确定性规则</option>
          <option value="human">管理员</option>
          <option value="scholar_self">学者自认领</option>
        </select>

        <select v-model="decisionKind" class="input !w-auto min-w-[115px] h-9 text-[13px]">
          <option value="">全部动作</option>
          <option value="link_contributions">成果归属</option>
          <option value="merge_scholar">学者合并</option>
          <option value="keep_separate">保持独立</option>
          <option value="enrich_name">中文名规范化</option>
          <option value="undo">撤销记录</option>
        </select>

        <select
          v-model.number="decisionsLimit"
          aria-label="每页显示条数"
          class="input !w-auto min-w-[96px] h-9 text-[13px]"
        >
          <option :value="15">15 条/页</option>
          <option :value="20">20 条/页</option>
          <option :value="50">50 条/页</option>
          <option :value="100">100 条/页</option>
        </select>

        <label class="inline-flex cursor-pointer items-center gap-1.5 text-[12.5px] text-ink-secondary">
          <input v-model="hideUndone" type="checkbox" class="h-3.5 w-3.5 accent-brand" />
          <span>隐藏已撤销</span>
        </label>
      </div>

      <!-- Compact Top Status & Quick Pager -->
      <div class="flex flex-wrap items-center justify-between gap-2 text-[12.5px] text-ink-muted">
        <div class="flex flex-wrap items-center gap-2 tabular-nums">
          <span>共 {{ formatNumber(decisionsTotal) }} 条</span>
          <span v-if="decisionsTotal > 0">
            · 当前显示第 {{ formatNumber(decisionsRangeStart) }}–{{ formatNumber(decisionsRangeEnd) }} 条
          </span>
          <span
            v-if="appliedDecisionSearch"
            class="rounded bg-brand/10 px-2 py-0.5 text-[11.5px] text-brand"
          >
            关键词：{{ appliedDecisionSearch }}
          </span>
          <span v-if="decisionsLoading" class="text-[11.5px] text-brand">加载中…</span>
        </div>

        <div v-if="decisionsPageCount > 1" class="flex items-center gap-1.5">
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="decisionsLoading || decisionsPage <= 1"
            @click="goToDecisionsPage(decisionsPage - 1, false)"
          >
            <ChevronLeft class="h-3.5 w-3.5" />
            <span>上一页</span>
          </button>
          <span class="px-1.5 tabular-nums">
            {{ decisionsPage }} / {{ decisionsPageCount }}
          </span>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="decisionsLoading || decisionsPage >= decisionsPageCount"
            @click="goToDecisionsPage(decisionsPage + 1, false)"
          >
            <span>下一页</span>
            <ChevronRight class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <p
        v-if="decisionsError"
        class="m-0 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3.5 py-2.5 text-[13px] text-sem-danger"
      >
        {{ decisionsError }}
      </p>

      <div
        v-if="decisionsLoading && !decisions.length"
        class="py-12 text-center text-[13px] text-ink-muted"
      >
        加载中…
      </div>

      <div
        v-else-if="!decisions.length"
        class="rounded-[var(--radius-md)] border border-hairline bg-surface py-12 text-center text-[13px] text-ink-muted"
      >
        暂无治理决策记录
      </div>

      <div v-else class="space-y-2.5">
        <article
          v-for="d in decisions"
          :key="d.id"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4"
        >
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="min-w-0 flex-1 space-y-1.5">
              <div class="flex flex-wrap items-center gap-2">
                <span
                  v-if="d.display_label"
                  class="text-[14px] font-semibold text-ink"
                >
                  {{ d.display_label }}
                </span>
                <RouterLink
                  v-if="d.target_scholar_id && d.target_scholar_name"
                  :to="`/scholars/${d.target_scholar_id}`"
                  target="_blank"
                  class="inline-flex items-center gap-0.5 text-[12.5px] font-medium text-brand no-underline hover:underline"
                >
                  <span>→ {{ d.target_scholar_name }}</span>
                  <ExternalLink class="h-3 w-3" />
                </RouterLink>
                <span class="rounded bg-surface-2 px-2 py-0.5 text-[11.5px] font-medium text-ink">
                  {{ decisionKindLabels[d.decision_kind] ?? d.decision_kind }}
                </span>
                <span class="rounded bg-brand/10 px-2 py-0.5 text-[11.5px] font-medium text-brand">
                  {{ sourceKindLabels[d.decided_by_kind] ?? d.decided_by_kind }}
                </span>
                <span
                  v-if="d.confidence !== null"
                  class="font-mono text-[12px] font-semibold text-ink tabular-nums"
                >
                  {{ Math.round(d.confidence * 100) }}%
                </span>
                <span
                  :class="[
                    'rounded px-1.5 py-0.5 text-[11px]',
                    d.projection_status === 'synced'
                      ? 'bg-sem-success-bg text-sem-success'
                      : 'bg-sem-warn-bg text-sem-warn',
                  ]"
                >
                  {{ d.projection_status === 'synced' ? '已同步' : '同步中' }}
                </span>
                <span
                  v-if="d.undone"
                  class="rounded bg-surface-2 px-1.5 py-0.5 text-[11px] text-ink-muted"
                >
                  已撤销
                </span>
                <span
                  v-if="d.model"
                  class="font-mono text-[11px] text-ink-muted"
                >
                  {{ d.model }}
                  <template v-if="d.prompt_tokens + d.completion_tokens > 0">
                    · {{ formatNumber(d.prompt_tokens + d.completion_tokens) }} tok
                  </template>
                </span>
              </div>

              <p class="m-0 text-[13px] text-ink-secondary">
                {{ d.rationale || '—' }}
              </p>

              <div class="text-[11.5px] text-ink-muted">
                <span>{{ showDate(d.created_at) }}</span>
                <template v-if="d.actor"> · 操作人：{{ d.actor }}</template>
              </div>
            </div>

            <div class="shrink-0">
              <button
                v-if="
                  !d.undone &&
                  (d.decision_kind === 'link_contributions' ||
                    d.decision_kind === 'merge_scholar' ||
                    d.decision_kind === 'keep_separate' ||
                    d.decision_kind === 'enrich_name')
                "
                type="button"
                class="btn-secondary btn-sm"
                :disabled="undoingId === d.id"
                @click="openUndoConfirm(d)"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                <span>撤销</span>
              </button>
            </div>
          </div>

          <!-- Inline Undo Confirmation -->
          <div
            v-if="undoConfirmId === d.id"
            class="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-[var(--radius-sm)] border border-sem-warn/30 bg-sem-warn-bg/50 px-3.5 py-2.5"
          >
            <label
              v-if="d.decision_kind !== 'keep_separate' && d.decision_kind !== 'enrich_name'"
              class="inline-flex cursor-pointer items-center gap-2 text-[12.5px] text-ink"
            >
              <input v-model="undoAddExclusion" type="checkbox" class="h-3.5 w-3.5 accent-brand" />
              <span>同时标记为不是同一人（写入排除记忆）</span>
            </label>
            <span v-else-if="d.decision_kind === 'enrich_name'" class="text-[12.5px] text-ink">
              确认撤销此条中文名规范化并还原学者原姓名与别名？
            </span>
            <span v-else class="text-[12.5px] text-ink">
              确认撤销此条保持独立判定并移除排除记录？
            </span>
            <div class="flex items-center gap-2">
              <button
                type="button"
                class="btn-ghost btn-sm"
                :disabled="undoingId === d.id"
                @click="undoConfirmId = null"
              >
                取消
              </button>
              <button
                type="button"
                class="btn-primary btn-sm"
                :disabled="undoingId === d.id"
                @click="executeUndo(d)"
              >
                {{ undoingId === d.id ? '撤销中…' : '确认撤销' }}
              </button>
            </div>
          </div>

          <!-- Dependency Conflict Warning -->
          <div
            v-if="undoConflictById[d.id]"
            class="mt-2.5 flex items-center gap-2 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3 py-2 text-[12.5px] text-sem-danger"
          >
            <AlertTriangle class="h-4 w-4 shrink-0" />
            <span>{{ undoConflictById[d.id] }}</span>
          </div>
        </article>
      </div>

      <!-- Pagination -->
      <div
        v-if="decisionsTotal > decisionsLimit"
        class="flex flex-wrap items-center justify-between gap-3 pt-2 text-[12.5px] text-ink-muted"
      >
        <span class="tabular-nums">
          第 {{ decisionsPage }} / {{ decisionsPageCount }} 页 · 共 {{ formatNumber(decisionsTotal) }} 条
        </span>
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="decisionsLoading || decisionsPage <= 1"
            @click="goToDecisionsPage(1)"
          >
            首页
          </button>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="decisionsLoading || decisionsPage <= 1"
            @click="goToDecisionsPage(decisionsPage - 1)"
          >
            <ChevronLeft class="h-3.5 w-3.5" />
            <span>上一页</span>
          </button>
          <template v-for="(entry, idx) in decisionsPageItems" :key="`dec-pg-${idx}-${entry}`">
            <span v-if="entry === 'ellipsis'" class="px-1 text-ink-muted">…</span>
            <button
              v-else
              type="button"
              :class="[
                'btn-sm min-w-[32px] justify-center tabular-nums',
                entry === decisionsPage ? 'btn-primary' : 'btn-secondary',
              ]"
              :disabled="decisionsLoading"
              @click="goToDecisionsPage(entry)"
            >
              {{ entry }}
            </button>
          </template>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="decisionsLoading || decisionsPage >= decisionsPageCount"
            @click="goToDecisionsPage(decisionsPage + 1)"
          >
            <span>下一页</span>
            <ChevronRight class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="decisionsLoading || decisionsPage >= decisionsPageCount"
            @click="goToDecisionsPage(decisionsPageCount)"
          >
            末页
          </button>
          <form class="ml-1 inline-flex items-center gap-1.5" @submit.prevent="submitDecisionsJump">
            <span>跳至</span>
            <input
              v-model="decisionsJumpPage"
              type="number"
              min="1"
              :max="decisionsPageCount"
              placeholder="页码"
              class="input h-8 w-16 px-2 text-center text-[12px] tabular-nums"
            />
            <button type="submit" class="btn-secondary btn-sm" :disabled="decisionsLoading">
              跳转
            </button>
          </form>
        </div>
      </div>
    </section>
  </div>
</template>
