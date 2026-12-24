<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import {
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Eye,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  Sparkles,
  Square,
  XCircle,
} from '@lucide/vue'
import { apiClient } from '../../../api/client'
import EntityPicker from '../../public/components/EntityPicker.vue'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'
import { expectData, useMutation } from '../console-api'
import { showDate, type Schemas } from './admin-data'
import {
  achievementTypeLabelsShort,
  disambiguateScholarsWithAi,
  dismissAiCandidate,
  formatMatchReason,
  type AiDisambiguateResponse,
} from './admin-ai'
import {
  cancelAiGovernanceRun,
  createAiGovernanceRun,
  getAiGovernanceRun,
  linkContributionsBatch,
  listAiGovernanceRunItems,
  listAiGovernanceRuns,
  listGroupedAiCandidates,
  retryAiGovernanceRun,
  type AiGovernanceRun,
  type AiGovernanceRunItem,
  type AiGroupedCandidateCard,
  type AiGroupedCandidatesPage,
  type AiGroupedScholar,
} from './admin-workspace-api'

type ReviewCase = Schemas['Resp_ReviewCase']

// ===== 1. Persistent Async AI Auto-Governance Runs =====
const runs = ref<AiGovernanceRun[]>([])
const activeRun = ref<AiGovernanceRun | null>(null)
const runsLoading = ref(false)
const runError = ref('')
const runNotice = ref('')
const startingRun = ref(false)
const controllingRun = ref(false)

const runConfig = reactive({
  mode: 'apply' as 'apply' | 'dry_run',
  orgIds: [] as string[],
  tasks: ['contribution_link', 'scholar_merge', 'review_cases'] as string[],
  maxItems: 500,
  minConfidence: 0.9,
})

// Run Items Drawer
const itemsDrawerOpen = ref(false)
const itemsDrawerRun = ref<AiGovernanceRun | null>(null)
const runItems = ref<AiGovernanceRunItem[]>([])
const runItemsTotal = ref(0)
const runItemsOffset = ref(0)
const runItemsStatus = ref('')
const runItemsLoading = ref(false)

const runStatusLabels: Record<string, string> = {
  queued: '排队中',
  running: '后台运行中',
  completed: '已完成',
  completed_with_errors: '部分失败',
  failed: '执行失败',
  cancelled: '已取消',
}

const itemStatusLabels: Record<string, string> = {
  pending: '待处理',
  processing: '处理中',
  applied: '已自动落库',
  dry_run_ready: '预演通过',
  dismissed: '已排除不同人',
  manual_review: '留待人工拍板',
  skipped: '保持未关联',
  failed: '技术失败',
  cancelled: '已取消',
}

function runStatusBadge(status: string): string {
  if (status === 'completed') return 'tag tag-success'
  if (status === 'queued' || status === 'running') return 'tag tag-brand'
  if (status === 'completed_with_errors' || status === 'cancelled') return 'tag tag-warn'
  return 'tag tag-danger'
}

const isRunActive = computed(
  () => activeRun.value?.status === 'queued' || activeRun.value?.status === 'running',
)

const runProgressPct = computed(() => {
  const r = activeRun.value
  if (!r) return 0
  if (r.status === 'completed') return 100
  if (!r.discovered_total) return r.status === 'running' ? 10 : 0
  return Math.min(99, Math.round((r.processed_total / r.discovered_total) * 100))
})

async function loadRuns() {
  runsLoading.value = true
  try {
    const res = await listAiGovernanceRuns(12, 0)
    runs.value = res.items
    const running = res.items.find((r) => r.status === 'running' || r.status === 'queued')
    activeRun.value = running ?? res.items[0] ?? null
  } catch (err) {
    runError.value = err instanceof Error ? err.message : '加载 AI 治理任务列表失败。'
  } finally {
    runsLoading.value = false
  }
}

async function pollActiveRun() {
  if (!activeRun.value || !isRunActive.value) return
  try {
    const fresh = await getAiGovernanceRun(activeRun.value.id)
    activeRun.value = fresh
    const idx = runs.value.findIndex((r) => r.id === fresh.id)
    if (idx >= 0) runs.value[idx] = fresh
    if (fresh.status !== 'running' && fresh.status !== 'queued') {
      void loadCandidates()
      void loadReviewCases()
    }
  } catch {
    // non-blocking poll
  }
}

async function startAutoGovernance() {
  if (!runConfig.tasks.length) {
    runError.value = '请至少勾选一项自动治理任务。'
    return
  }
  startingRun.value = true
  runError.value = ''
  runNotice.value = ''
  try {
    const orgId = runConfig.orgIds[0] || null
    const created = await createAiGovernanceRun({
      mode: runConfig.mode,
      scope_type: orgId ? 'organization' : 'all_active_orgs',
      organization_id: orgId,
      tasks: [...runConfig.tasks],
      min_confidence: runConfig.minConfidence,
      max_items: runConfig.maxItems,
    })
    activeRun.value = created
    runs.value = [created, ...runs.value.filter((r) => r.id !== created.id)]
    runNotice.value = '已启动后台全自动 AI 治理任务。即使关闭本页面，后台 Worker 仍会持续完成全部处理。'
  } catch (err) {
    runError.value = err instanceof Error ? err.message : '启动自动治理失败。'
  } finally {
    startingRun.value = false
  }
}

async function cancelRun(run: AiGovernanceRun) {
  controllingRun.value = true
  runError.value = ''
  try {
    const updated = await cancelAiGovernanceRun(run.id)
    activeRun.value = updated
    await loadRuns()
  } catch (err) {
    runError.value = err instanceof Error ? err.message : '取消任务失败。'
  } finally {
    controllingRun.value = false
  }
}

async function retryRun(run: AiGovernanceRun) {
  controllingRun.value = true
  runError.value = ''
  try {
    const updated = await retryAiGovernanceRun(run.id)
    activeRun.value = updated
    runNotice.value = '已将技术失败项重新入队执行。'
    await loadRuns()
  } catch (err) {
    runError.value = err instanceof Error ? err.message : '重试失败项未能启动。'
  } finally {
    controllingRun.value = false
  }
}

async function openRunItems(run: AiGovernanceRun, status = '') {
  itemsDrawerRun.value = run
  runItemsStatus.value = status
  runItemsOffset.value = 0
  itemsDrawerOpen.value = true
  await loadRunItems()
}

async function loadRunItems() {
  if (!itemsDrawerRun.value) return
  runItemsLoading.value = true
  try {
    const res = await listAiGovernanceRunItems(itemsDrawerRun.value.id, {
      status: runItemsStatus.value || undefined,
      offset: runItemsOffset.value,
      limit: 20,
    })
    runItems.value = res.items
    runItemsTotal.value = res.total
  } finally {
    runItemsLoading.value = false
  }
}

// ===== 2. Remaining Manual Queue (Grouped 1-Card-Per-RawName + Real Pagination) =====
const activeSubTab = ref<'candidates' | 'cases'>('candidates')
const candKind = ref<'all' | 'contribution_link' | 'scholar_merge'>('all')
const candOrgIds = ref<string[]>([])
const candQuery = ref('')
const candOffset = ref(0)
const candLimit = 12
const candPage = ref<AiGroupedCandidatesPage | null>(null)
const candLoading = ref(false)
const candError = ref('')
const candActionError = ref('')
const candActionNotice = ref('')
const workingKey = ref('')
const judgments = ref<Record<string, AiDisambiguateResponse>>({})

const candTotalPages = computed(() =>
  Math.max(1, Math.ceil((candPage.value?.total ?? 0) / candLimit)),
)
const candCurrentPage = computed(() => Math.floor(candOffset.value / candLimit) + 1)

async function loadCandidates() {
  candLoading.value = true
  candError.value = ''
  try {
    candPage.value = await listGroupedAiCandidates({
      kind: candKind.value,
      organization_id: candOrgIds.value[0] || undefined,
      q: candQuery.value,
      offset: candOffset.value,
      limit: candLimit,
    })
  } catch (err) {
    candError.value = err instanceof Error ? err.message : '加载待人工拍板队列失败。'
  } finally {
    candLoading.value = false
  }
}

async function analyzeWithAi(card: AiGroupedCandidateCard, candidate?: AiGroupedScholar) {
  const key = candidate ? `${card.group_key}:${candidate.id}` : card.group_key
  workingKey.value = key
  candActionError.value = ''
  try {
    const res =
      card.kind === 'scholar_merge' && card.primary_scholar && card.secondary_scholar
        ? await disambiguateScholarsWithAi({
            primary_scholar_id: card.primary_scholar.id,
            secondary_scholar_id: card.secondary_scholar.id,
          })
        : await disambiguateScholarsWithAi({
            primary_scholar_id: candidate!.id,
            contribution_ids: card.contribution_ids ?? [],
            raw_name: card.raw_name,
          })
    judgments.value = { ...judgments.value, [key]: res }
  } catch (err) {
    candActionError.value = err instanceof Error ? err.message : 'AI 研判调用失败。'
  } finally {
    workingKey.value = ''
  }
}

async function confirmLinkCandidate(card: AiGroupedCandidateCard, candidate: AiGroupedScholar) {
  if (!card.contribution_ids?.length) return
  workingKey.value = `link:${card.group_key}:${candidate.id}`
  candActionError.value = ''
  candActionNotice.value = ''
  try {
    const res = await linkContributionsBatch({
      scholar_id: candidate.id,
      contribution_ids: card.contribution_ids,
      reason: `管理员人工确认：${card.organization_name}「${card.raw_name}」归属学者「${candidate.name}」`,
      evidence_note: `AI 自动治理工作台人工确认：${card.organization_name} · ${card.raw_name}`,
    })
    candActionNotice.value = `已成功将 ${res.succeeded_count} 条署名归属至「${candidate.name}」。`
    await loadCandidates()
  } catch (err) {
    candActionError.value = err instanceof Error ? err.message : '归属写入失败，请检查版本冲突后重试。'
  } finally {
    workingKey.value = ''
  }
}

async function confirmMergePair(card: AiGroupedCandidateCard) {
  if (!card.primary_scholar || !card.secondary_scholar) return
  workingKey.value = `merge:${card.group_key}`
  candActionError.value = ''
  candActionNotice.value = ''
  try {
    const primary = card.primary_scholar
    const secondary = card.secondary_scholar
    const origin = typeof window !== 'undefined' ? window.location.origin : 'https://share.ubaa.top'
    expectData(
      await apiClient.POST('/admin/scholars/merge', {
        params: { header: { 'Idempotency-Key': `ai-merge-${crypto.randomUUID()}` } },
        body: {
          survivor_id: primary.id,
          absorbed_ids: [secondary.id],
          expected_versions: {
            [primary.id]: primary.version,
            [secondary.id]: secondary.version,
          },
          field_choices:
            primary.name !== secondary.name
              ? {
                  name: {
                    kind: 'manual',
                    value: primary.name,
                    evidence: [
                      {
                        kind: 'public_url',
                        url: `${origin}/scholars/${primary.id}`,
                        explanation: '管理员确认同名/倒序学者合并，保留规范姓名',
                      },
                    ],
                  },
                }
              : {},
          reason: `管理员人工确认合并重复学者：${primary.name} ← ${secondary.name}`,
        },
      }),
    )
    candActionNotice.value = `已成功合并学者「${secondary.name}」→「${primary.name}」。`
    await loadCandidates()
  } catch (err) {
    candActionError.value = err instanceof Error ? err.message : '学者合并失败。'
  } finally {
    workingKey.value = ''
  }
}

async function dismissCard(card: AiGroupedCandidateCard, specificCandidate?: AiGroupedScholar) {
  workingKey.value = `dismiss:${card.group_key}`
  candActionError.value = ''
  candActionNotice.value = ''
  try {
    if (card.kind === 'scholar_merge' && card.primary_scholar && card.secondary_scholar) {
      await dismissAiCandidate({
        pair_kind: 'scholar_merge',
        primary_scholar_id: card.primary_scholar.id,
        secondary_scholar_id: card.secondary_scholar.id,
        reason: '管理员确认为不同学者',
      })
    } else {
      const targets = specificCandidate ? [specificCandidate] : (card.candidates ?? [])
      for (const s of targets) {
        await dismissAiCandidate({
          pair_kind: 'contribution_link',
          primary_scholar_id: s.id,
          organization_id: card.organization_id,
          raw_name: card.raw_name ?? '',
          reason: '管理员排除归属候选',
        })
      }
    }
    candActionNotice.value = '已记录人工排除，后续自动治理将尊重此决定。'
    await loadCandidates()
  } catch (err) {
    candActionError.value = err instanceof Error ? err.message : '排除操作失败。'
  } finally {
    workingKey.value = ''
  }
}

// ===== 3. Remaining Open Review Cases (Zero nested scrollbar, fixed 0/1-candidate retain_separate) =====
const cases = ref<ReviewCase[]>([])
const casesTotal = ref(0)
const casesNextCursor = ref<string | null>(null)
const casesLoading = ref(false)
const casesError = ref('')
const selectedCase = ref<ReviewCase | null>(null)
const caseReason = ref('核查确认保持独立/未关联状态')
const { pending: resolvingCase, error: resolveCaseError, runWrite: runResolveCase } = useMutation()

const caseTypeLabels: Record<string, string> = {
  identity_unknown: '作者身份待确认',
  possible_duplicate: '疑似重复记录',
  identifier_conflict: '标识冲突',
  field_missing: '字段缺失',
  classification_unmapped: '学科未映射',
  governance: '治理申请',
}

function caseSummaryText(c: ReviewCase): string {
  const enriched = c as ReviewCase & { target_summary?: { title?: string; raw_name?: string } }
  return enriched.target_summary?.title || enriched.target_summary?.raw_name || c.quarantine_reason || '待核查记录'
}

async function loadReviewCases(append = false) {
  casesLoading.value = true
  casesError.value = ''
  try {
    const res = expectData(
      await apiClient.GET('/admin/review-cases', {
        params: {
          query: {
            page_size: 20,
            cursor: append ? (casesNextCursor.value ?? undefined) : undefined,
          },
        },
      }),
    )
    cases.value = append ? [...cases.value, ...res.items] : res.items
    casesTotal.value = res.total
    casesNextCursor.value = res.next_cursor ?? null
  } catch (err) {
    casesError.value = err instanceof Error ? err.message : '加载质量复核单失败。'
  } finally {
    casesLoading.value = false
  }
}

async function resolveSelectedCase(decision: 'retain_separate' | 'quarantine') {
  const c = selectedCase.value
  if (!c) return
  const ok = await runResolveCase(async (key) => {
    const candidateEntries = Array.isArray(c.candidates) ? c.candidates : []
    const candidateIds = candidateEntries.map((x) => x.target_id)
    const expectedVersions = Object.fromEntries(
      candidateEntries.map((x) => [x.target_id, x.version]),
    )
    const decisionPayload =
      decision === 'retain_separate'
        ? { decision: 'retain_separate' as const, candidate_ids: candidateIds, expected_versions: expectedVersions }
        : {
            decision: 'quarantine' as const,
            source_record_ids: c.source_record_ids ?? [],
          }
    return expectData(
      await apiClient.POST('/admin/review-cases/{case_id}/resolve', {
        params: { path: { case_id: c.id }, header: { 'Idempotency-Key': key } },
        body: {
          decision,
          decision_payload: decisionPayload,
          expected_version: c.version,
          reason: caseReason.value.trim() || '管理员核查结案',
          evidence: [],
        },
      }),
    )
  })
  if (ok) {
    selectedCase.value = null
    await loadReviewCases(false)
  }
}

watch(candOrgIds, () => {
  candOffset.value = 0
  void loadCandidates()
})

let pollTimer: number | undefined
onMounted(() => {
  void loadRuns()
  void loadCandidates()
  void loadReviewCases(false)
  pollTimer = window.setInterval(() => {
    if (!document.hidden && isRunActive.value) {
      void pollActiveRun()
    }
  }, 2500)
})
onUnmounted(() => window.clearInterval(pollTimer))
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <Sparkles class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">AI 自动治理</h1>
        <span
          v-if="candPage"
          :class="candPage.ai_configured ? 'tag tag-success' : 'tag tag-warn'"
        >
          {{ candPage.ai_configured ? `AI 模型就绪 · ${candPage.model}` : '未配置 AI 模型' }}
        </span>
      </div>
      <button
        type="button"
        class="btn-secondary btn-sm"
        :disabled="runsLoading || candLoading"
        @click="loadRuns(); loadCandidates(); loadReviewCases(false)"
      >
        <RefreshCw class="h-3.5 w-3.5" />
        <span>刷新状态</span>
      </button>
    </header>

    <!-- Hero Control Tower: Launch Background Full-Auto AI Governance -->
    <section class="console-card space-y-4">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 class="m-0 text-[15.5px] font-semibold text-ink">后台全自动治理引擎</h2>
          <p class="mt-0.5 mb-0 text-[12.5px] text-ink-secondary">
            由后台 Worker 独立异步运行（关闭网页不中断），仅对大模型高置信度研判结果执行归属与合并，绝不盲建重名学者。
          </p>
        </div>
        <button
          type="button"
          class="btn-primary"
          :disabled="startingRun || isRunActive || !candPage?.ai_configured"
          @click="startAutoGovernance"
        >
          <Play class="h-4 w-4" />
          <span>{{ startingRun ? '正在启动…' : isRunActive ? '后台运行中…' : '一键启动后台自动治理' }}</span>
        </button>
      </div>

      <!-- Run Parameters (100% Institution-Agnostic) -->
      <div class="grid grid-cols-1 gap-3 md:grid-cols-4">
        <div class="md:col-span-2">
          <EntityPicker
            v-model="runConfig.orgIds"
            kind="organizations"
            :max="1"
            label="治理机构范围（留空 = 全库所有活跃机构）"
            placeholder="留空处理全库，或搜索限定单所高校…"
          />
        </div>
        <label class="space-y-1">
          <span class="block text-[12.5px] font-medium text-ink">执行模式</span>
          <select v-model="runConfig.mode" class="field-select">
            <option value="apply">正式执行（自动落库）</option>
            <option value="dry_run">仅预演（不修改数据）</option>
          </select>
        </label>
        <label class="space-y-1">
          <span class="block text-[12.5px] font-medium text-ink">单轮处理上限</span>
          <select v-model.number="runConfig.maxItems" class="field-select tabular-nums">
            <option :value="200">200 组</option>
            <option :value="500">500 组（推荐）</option>
            <option :value="2000">2,000 组</option>
            <option :value="5000">5,000 组</option>
          </select>
        </label>
      </div>

      <div class="flex flex-wrap items-center gap-4 text-[12.5px] text-ink-secondary">
        <span class="font-medium text-ink">包含任务：</span>
        <label class="inline-flex cursor-pointer items-center gap-1.5">
          <input v-model="runConfig.tasks" type="checkbox" value="contribution_link" class="accent-brand" />
          <span>非论文署名归属（专利/项目/获奖）</span>
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1.5">
          <input v-model="runConfig.tasks" type="checkbox" value="scholar_merge" class="accent-brand" />
          <span>同名与姓名倒序学者去重</span>
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1.5">
          <input v-model="runConfig.tasks" type="checkbox" value="review_cases" class="accent-brand" />
          <span>清理遗留 S1/S2 复核单</span>
        </label>
      </div>

      <p v-if="runNotice" class="console-notice m-0" role="status">{{ runNotice }}</p>
      <p v-if="runError" class="console-error m-0" role="alert">{{ runError }}</p>

      <!-- Live / Latest Run Status Board -->
      <div
        v-if="activeRun"
        class="space-y-3 rounded-[var(--radius-md)] border border-hairline bg-canvas p-4"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <span :class="runStatusBadge(activeRun.status)">
              {{ runStatusLabels[activeRun.status] ?? activeRun.status }}
            </span>
            <strong class="text-[13.5px] text-ink">
              {{ activeRun.organization_name || '全库活跃机构' }} ·
              {{ activeRun.mode === 'apply' ? '正式执行' : '预演模式' }}
            </strong>
            <span class="text-[12px] text-ink-muted tabular-nums">{{ showDate(activeRun.created_at) }}</span>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              class="btn-secondary btn-sm"
              @click="openRunItems(activeRun)"
            >
              <Eye class="h-3.5 w-3.5" />
              <span>查看明细</span>
            </button>
            <button
              v-if="isRunActive"
              type="button"
              class="btn-danger-outline btn-sm"
              :disabled="controllingRun"
              @click="cancelRun(activeRun)"
            >
              <Square class="h-3.5 w-3.5" />
              <span>取消</span>
            </button>
            <button
              v-if="!isRunActive && activeRun.failed_total > 0"
              type="button"
              class="btn-secondary btn-sm"
              :disabled="controllingRun"
              @click="retryRun(activeRun)"
            >
              <RotateCcw class="h-3.5 w-3.5" />
              <span>仅重试失败项 ({{ activeRun.failed_total }})</span>
            </button>
          </div>
        </div>

        <div class="space-y-1">
          <div class="flex items-center justify-between text-[12px] text-ink-secondary tabular-nums">
            <span>已处理 {{ activeRun.processed_total }} / 发现 {{ activeRun.discovered_total }} 项</span>
            <span class="font-semibold text-brand">{{ runProgressPct }}%</span>
          </div>
          <div class="h-2 w-full overflow-hidden rounded-full bg-subtle">
            <div
              class="h-full rounded-full bg-brand transition-all duration-300"
              :style="{ width: `${runProgressPct}%` }"
            />
          </div>
        </div>

        <div class="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-6 text-[12px] tabular-nums">
          <div class="rounded border border-hairline bg-surface px-2.5 py-2">
            <div class="text-ink-muted">关联署名</div>
            <strong class="text-[16px] text-brand">{{ activeRun.linked_contributions }}</strong>
          </div>
          <div class="rounded border border-hairline bg-surface px-2.5 py-2">
            <div class="text-ink-muted">合并学者</div>
            <strong class="text-[16px] text-brand">{{ activeRun.merged_scholars }}</strong>
          </div>
          <div class="rounded border border-hairline bg-surface px-2.5 py-2">
            <div class="text-ink-muted">结案复核</div>
            <strong class="text-[16px] text-brand">{{ activeRun.resolved_review_cases }}</strong>
          </div>
          <div class="rounded border border-hairline bg-surface px-2.5 py-2">
            <div class="text-ink-muted">排除不同人</div>
            <strong class="text-[16px] text-ink">{{ activeRun.dismissed_total }}</strong>
          </div>
          <div class="rounded border border-hairline bg-surface px-2.5 py-2">
            <div class="text-ink-muted">留待人工</div>
            <strong class="text-[16px] text-sem-warn">{{ activeRun.manual_remaining }}</strong>
          </div>
          <div class="rounded border border-hairline bg-surface px-2.5 py-2">
            <div class="text-ink-muted">技术失败</div>
            <strong class="text-[16px]" :class="activeRun.failed_total > 0 ? 'text-sem-danger' : 'text-ink'">
              {{ activeRun.failed_total }}
            </strong>
          </div>
        </div>

        <p v-if="activeRun.error_message" class="console-error m-0">{{ activeRun.error_message }}</p>
      </div>

      <details v-if="runs.length > 1" class="text-[12.5px]">
        <summary class="cursor-pointer font-medium text-ink-secondary hover:text-ink">
          查看最近 {{ runs.length }} 次治理运行记录
        </summary>
        <div class="console-table-wrap mt-2">
          <table class="console-table">
            <thead>
              <tr>
                <th>范围 / 模式</th>
                <th>状态</th>
                <th>进度</th>
                <th>关联 / 合并 / 复核</th>
                <th>时间</th>
                <th>明细</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="r in runs" :key="r.id">
                <td>{{ r.organization_name || '全库活跃机构' }} · {{ r.mode === 'apply' ? '正式' : '预演' }}</td>
                <td><span :class="runStatusBadge(r.status)">{{ runStatusLabels[r.status] ?? r.status }}</span></td>
                <td class="tabular-nums">{{ r.processed_total }} / {{ r.discovered_total }}</td>
                <td class="tabular-nums">{{ r.linked_contributions }} / {{ r.merged_scholars }} / {{ r.resolved_review_cases }}</td>
                <td class="tabular-nums text-ink-muted">{{ showDate(r.created_at) }}</td>
                <td>
                  <button type="button" class="btn-secondary btn-sm" @click="openRunItems(r)">明细</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </details>
    </section>

    <!-- Sub-Tabs: Remaining Manual Decision Queue vs Open Review Cases -->
    <div class="inline-flex flex-wrap rounded-[var(--radius-md)] border border-hairline bg-surface p-1">
      <button
        type="button"
        :class="[
          'inline-flex cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border-0 px-3.5 py-1.5 text-[13px] font-medium transition-colors',
          activeSubTab === 'candidates' ? 'bg-brand text-white' : 'bg-transparent text-ink-secondary hover:text-ink',
        ]"
        @click="activeSubTab = 'candidates'"
      >
        <span>待人工拍板队列</span>
        <span v-if="candPage" class="rounded-full bg-black/10 px-1.5 font-mono text-[11px] tabular-nums">
          {{ candPage.total.toLocaleString('zh-CN') }}
        </span>
      </button>
      <button
        type="button"
        :class="[
          'inline-flex cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border-0 px-3.5 py-1.5 text-[13px] font-medium transition-colors',
          activeSubTab === 'cases' ? 'bg-brand text-white' : 'bg-transparent text-ink-secondary hover:text-ink',
        ]"
        @click="activeSubTab = 'cases'"
      >
        <span>遗留质量复核单</span>
        <span class="rounded-full bg-black/10 px-1.5 font-mono text-[11px] tabular-nums">
          {{ casesTotal.toLocaleString('zh-CN') }}
        </span>
      </button>
    </div>

    <!-- SUB-TAB 1: Grouped Multi-Candidate Queue -->
    <section v-if="activeSubTab === 'candidates'" class="space-y-3">
      <div class="console-card grid grid-cols-1 gap-3 md:grid-cols-12 items-end">
        <label class="md:col-span-3 space-y-1">
          <span class="block text-[12px] font-medium text-ink-secondary">队列类型</span>
          <select v-model="candKind" class="field-select" @change="candOffset = 0; loadCandidates()">
            <option value="all">全部候选</option>
            <option value="contribution_link">非论文署名归属</option>
            <option value="scholar_merge">重复/倒序学者合并</option>
          </select>
        </label>
        <div class="md:col-span-4">
          <EntityPicker
            v-model="candOrgIds"
            kind="organizations"
            :max="1"
            label="按机构筛选"
            placeholder="全部机构…"
          />
        </div>
        <form class="flex items-end gap-2 md:col-span-5" @submit.prevent="candOffset = 0; loadCandidates()">
          <label class="flex-1 space-y-1">
            <span class="block text-[12px] font-medium text-ink-secondary">关键词检索</span>
            <input
              v-model.trim="candQuery"
              type="search"
              class="field-input"
              placeholder="搜索姓名、机构或成果题名…"
            />
          </label>
          <button type="submit" class="btn-primary btn-sm h-[34px]" :disabled="candLoading">
            <Search class="h-3.5 w-3.5" />
            <span>搜索</span>
          </button>
        </form>
      </div>

      <p v-if="candActionNotice" class="console-notice m-0" role="status">{{ candActionNotice }}</p>
      <p v-if="candActionError || candError" class="console-error m-0" role="alert">{{ candActionError || candError }}</p>
      <p v-else-if="candLoading && !candPage" class="console-muted m-0" role="status">正在加载待拍板候选…</p>

      <div v-else-if="candPage && !candPage.items.length" class="console-card console-empty">
        <strong>暂无待人工拍板的候选项</strong>
        <p class="console-muted">所有高置信候选均已处理，或可尝试放宽筛选条件。</p>
      </div>

      <template v-else-if="candPage">
        <div class="space-y-3">
          <article
            v-for="card in candPage.items"
            :key="card.group_key"
            class="console-card space-y-3"
          >
            <!-- Grouped Contribution Link Card (1 card per raw_name, ALL N candidates inside!) -->
            <template v-if="card.kind === 'contribution_link'">
              <div class="flex flex-wrap items-start justify-between gap-3">
                <div class="space-y-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="tag tag-brand">非论文署名归属</span>
                    <span class="tag tag-neutral">{{ card.organization_name }}</span>
                    <span class="text-[12px] text-ink-muted tabular-nums">
                      共 {{ card.contribution_count }} 条署名
                      <template v-if="card.work_type_counts">
                        （{{
                          Object.entries(card.work_type_counts)
                            .map(([k, v]) => `${achievementTypeLabelsShort[k] ?? k} ${v}`)
                            .join(' · ')
                        }}）
                      </template>
                    </span>
                  </div>
                  <h3 class="m-0 text-[16px] font-semibold text-ink">{{ card.raw_name }}</h3>
                </div>
                <button
                  type="button"
                  class="btn-danger-outline btn-sm"
                  :disabled="Boolean(workingKey)"
                  @click="dismissCard(card)"
                >
                  <XCircle class="h-3.5 w-3.5" />
                  <span>全部排除</span>
                </button>
              </div>

              <!-- Sample Works -->
              <div v-if="card.sample_works?.length" class="rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 px-3 py-2 text-[12.5px]">
                <div class="mb-1 text-[11.5px] font-medium text-ink-muted">代表待归属成果：</div>
                <div class="space-y-1">
                  <div v-for="w in card.sample_works.slice(0, 3)" :key="w.contribution_id" class="flex items-center gap-2">
                    <span class="tag tag-neutral px-1.5 py-0 text-[10.5px]">{{ achievementTypeLabelsShort[w.achievement_type] ?? w.achievement_type }}</span>
                    <RouterLink :to="`/works/${w.achievement_id}`" target="_blank" class="truncate text-ink hover:text-brand hover:underline">
                      {{ w.achievement_title }}
                    </RouterLink>
                    <span v-if="w.statistical_year" class="shrink-0 font-mono text-[11px] text-ink-muted">{{ w.statistical_year }}</span>
                  </div>
                </div>
              </div>

              <!-- All N Candidate Scholars in One Card -->
              <div class="space-y-2">
                <div class="text-[12px] font-medium text-ink-secondary">
                  匹配候选学者（{{ card.candidates?.length ?? 0 }} 位）：
                </div>
                <div class="grid grid-cols-1 gap-2.5 md:grid-cols-2">
                  <div
                    v-for="cand in card.candidates ?? []"
                    :key="cand.id"
                    class="flex flex-col justify-between gap-2.5 rounded-[var(--radius-sm)] border border-hairline bg-surface p-3"
                  >
                    <div class="space-y-1">
                      <div class="flex items-center justify-between gap-2">
                        <RouterLink
                          :to="`/scholars/${cand.id}`"
                          target="_blank"
                          class="inline-flex items-center gap-1 font-semibold text-ink no-underline hover:text-brand"
                        >
                          <span>{{ cand.name }}</span>
                          <ExternalLink class="h-3 w-3" />
                        </RouterLink>
                        <span class="tag tag-neutral text-[11px]">{{ formatMatchReason(cand.match_reason) }}</span>
                      </div>
                      <div class="text-[12px] text-ink-muted tabular-nums">已关联 {{ cand.work_count }} 项成果</div>
                      <ul v-if="cand.sample_titles?.length" class="m-0 list-disc space-y-0.5 pl-4 text-[11.5px] text-ink-secondary">
                        <li v-for="(t, i) in cand.sample_titles.slice(0, 2)" :key="i" class="truncate">{{ t }}</li>
                      </ul>

                      <div
                        v-if="judgments[`${card.group_key}:${cand.id}`]"
                        class="mt-1.5 rounded bg-brand-soft/50 p-2 text-[12px]"
                      >
                        <strong class="text-brand-ink">
                          AI 建议：{{
                            judgments[`${card.group_key}:${cand.id}`].verdict === 'likely_same'
                              ? '同一人'
                              : judgments[`${card.group_key}:${cand.id}`].verdict === 'different'
                                ? '不同人'
                                : '不确定'
                          }}
                          （{{ Math.round(judgments[`${card.group_key}:${cand.id}`].confidence) }}%）
                        </strong>
                        <p class="mt-0.5 mb-0 text-ink-secondary">
                          {{ judgments[`${card.group_key}:${cand.id}`].reasons.join('；') }}
                        </p>
                      </div>
                    </div>

                    <div class="flex flex-wrap items-center gap-1.5 border-t border-hairline pt-2">
                      <button
                        type="button"
                        class="btn-primary btn-sm"
                        :disabled="Boolean(workingKey)"
                        @click="confirmLinkCandidate(card, cand)"
                      >
                        <CheckCircle2 class="h-3.5 w-3.5" />
                        <span>确认归属此人</span>
                      </button>
                      <button
                        type="button"
                        class="btn-secondary btn-sm"
                        :disabled="Boolean(workingKey)"
                        @click="analyzeWithAi(card, cand)"
                      >
                        <Sparkles class="h-3.5 w-3.5" />
                        <span>{{ workingKey === `${card.group_key}:${cand.id}` ? '研判中…' : 'AI 研判' }}</span>
                      </button>
                      <button
                        type="button"
                        class="btn-ghost btn-sm text-ink-muted hover:text-sem-danger"
                        :disabled="Boolean(workingKey)"
                        @click="dismissCard(card, cand)"
                      >
                        排除
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            </template>

            <!-- Scholar Merge Pair Card -->
            <template v-else-if="card.primary_scholar && card.secondary_scholar">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="tag tag-warn">重复/倒序学者合并</span>
                  <span class="tag tag-neutral">{{ card.organization_name }}</span>
                  <span class="tag tag-neutral">{{ formatMatchReason(card.match_reason) }}</span>
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    class="btn-secondary btn-sm"
                    :disabled="Boolean(workingKey)"
                    @click="analyzeWithAi(card)"
                  >
                    <Sparkles class="h-3.5 w-3.5" />
                    <span>{{ workingKey === card.group_key ? '研判中…' : 'AI 语义研判' }}</span>
                  </button>
                  <button
                    type="button"
                    class="btn-primary btn-sm"
                    :disabled="Boolean(workingKey)"
                    @click="confirmMergePair(card)"
                  >
                    <CheckCircle2 class="h-3.5 w-3.5" />
                    <span>确认合并</span>
                  </button>
                  <button
                    type="button"
                    class="btn-danger-outline btn-sm"
                    :disabled="Boolean(workingKey)"
                    @click="dismissCard(card)"
                  >
                    <span>不同人（排除）</span>
                  </button>
                </div>
              </div>

              <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
                <div
                  v-for="(sch, idx) in [card.primary_scholar, card.secondary_scholar]"
                  :key="sch.id"
                  class="rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 p-3 space-y-1"
                >
                  <div class="flex items-center justify-between gap-2">
                    <span class="text-[11px] font-medium text-ink-muted">{{ idx === 0 ? '主保留学者' : '待并入学者' }}</span>
                    <RouterLink :to="`/scholars/${sch.id}`" target="_blank" class="text-[12px] text-brand hover:underline">
                      主页 ↗
                    </RouterLink>
                  </div>
                  <div class="text-[15px] font-semibold text-ink">{{ sch.name }}</div>
                  <div class="text-[12px] text-ink-muted tabular-nums">已关联 {{ sch.work_count }} 项成果</div>
                  <ul v-if="sch.sample_titles?.length" class="m-0 list-disc space-y-0.5 pl-4 text-[11.5px] text-ink-secondary">
                    <li v-for="(t, i) in sch.sample_titles.slice(0, 3)" :key="i" class="truncate">{{ t }}</li>
                  </ul>
                </div>
              </div>

              <div v-if="judgments[card.group_key]" class="rounded bg-brand-soft/50 p-2.5 text-[12.5px]">
                <strong class="text-brand-ink">
                  AI 建议：{{
                    judgments[card.group_key].verdict === 'likely_same'
                      ? '同一人'
                      : judgments[card.group_key].verdict === 'different'
                        ? '不同人'
                        : '不确定'
                  }}
                  （{{ Math.round(judgments[card.group_key].confidence) }}%）
                </strong>
                <p class="mt-0.5 mb-0 text-ink-secondary">{{ judgments[card.group_key].reasons.join('；') }}</p>
              </div>
            </template>
          </article>
        </div>

        <!-- Real Offset/Total Pagination Bar -->
        <div
          v-if="candPage.total > candLimit"
          class="flex flex-wrap items-center justify-between gap-2 pt-2 text-[12.5px] text-ink-muted"
        >
          <span class="tabular-nums">
            第 {{ candCurrentPage }} / {{ candTotalPages }} 页 · 共 {{ candPage.total.toLocaleString('zh-CN') }} 组候选
          </span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              class="btn-secondary btn-sm"
              :disabled="candLoading || candOffset === 0"
              @click="candOffset = Math.max(0, candOffset - candLimit); loadCandidates()"
            >
              <ChevronLeft class="h-3.5 w-3.5" />
              <span>上一页</span>
            </button>
            <button
              type="button"
              class="btn-secondary btn-sm"
              :disabled="candLoading || candOffset + candLimit >= candPage.total"
              @click="candOffset += candLimit; loadCandidates()"
            >
              <span>下一页</span>
              <ChevronRight class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </template>
    </section>

    <!-- SUB-TAB 2: Remaining Open Review Cases (Single Global Scrollbar!) -->
    <section v-else class="console-card console-stack">
      <p v-if="casesError" class="console-error m-0" role="alert">{{ casesError }}</p>
      <p v-else-if="casesLoading && !cases.length" class="console-muted m-0">正在加载遗留质量复核单…</p>
      <div v-else-if="!cases.length" class="console-empty">
        <strong>质量复核队列已清空</strong>
        <p class="console-muted">当前无待处理的遗留复核单。</p>
      </div>
      <div v-else class="console-table-wrap">
        <table class="console-table">
          <thead>
            <tr>
              <th>级别 / 类型</th>
              <th>摘要</th>
              <th>候选数</th>
              <th>创建时间</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="c in cases" :key="c.id">
              <td>
                <span class="tag tag-warn mr-1">{{ c.severity }}</span>
                <span class="font-medium text-ink">{{ caseTypeLabels[c.case_type] ?? c.case_type }}</span>
              </td>
              <td class="text-[12.5px] text-ink-secondary">
                {{ caseSummaryText(c) }}
              </td>
              <td class="tabular-nums">{{ Array.isArray(c.candidates) ? c.candidates.length : 0 }}</td>
              <td class="tabular-nums text-ink-muted">{{ showDate(c.created_at) }}</td>
              <td>
                <button
                  type="button"
                  class="btn-secondary btn-sm"
                  @click="selectedCase = c; resolveCaseError = ''"
                >
                  处理
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-if="casesNextCursor" class="pt-1">
        <button type="button" class="btn-secondary btn-sm" :disabled="casesLoading" @click="loadReviewCases(true)">
          加载更多复核单
        </button>
      </div>
    </section>

    <!-- Run Items Detail Drawer -->
    <SlideDrawer
      :open="itemsDrawerOpen"
      :title="itemsDrawerRun ? `AI 治理运行明细 · ${itemsDrawerRun.organization_name || '全库活跃机构'}` : '运行明细'"
      width="xl"
      @close="itemsDrawerOpen = false"
    >
      <div class="space-y-3">
        <div class="flex flex-wrap items-center gap-2">
          <select v-model="runItemsStatus" class="field-select w-auto" @change="runItemsOffset = 0; loadRunItems()">
            <option value="">全部处理结果</option>
            <option value="applied">已自动落库</option>
            <option value="dismissed">已排除不同人</option>
            <option value="manual_review">留待人工拍板</option>
            <option value="failed">技术失败</option>
            <option value="skipped">保持未关联</option>
          </select>
          <span class="text-[12px] text-ink-muted tabular-nums">共 {{ runItemsTotal }} 项</span>
        </div>

        <p v-if="runItemsLoading" class="console-muted m-0">加载明细中…</p>
        <div v-else-if="!runItems.length" class="console-empty">暂无符合条件的运行明细。</div>
        <div v-else class="divide-y divide-hairline rounded border border-hairline">
          <div v-for="it in runItems" :key="it.id" class="space-y-1 p-3 text-[12.5px]">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <strong class="text-ink">{{ it.display_label || it.item_key }}</strong>
              <span class="tag tag-neutral">{{ itemStatusLabels[it.status] ?? it.status }}</span>
            </div>
            <div class="text-[11.5px] text-ink-muted">
              {{ it.organization_name || '全库' }}
              <template v-if="it.confidence !== null"> · 置信度 {{ Math.round(it.confidence * 100) }}%</template>
              <template v-if="it.used_llm"> · 大模型研判</template>
              <template v-else-if="it.model_name === 'deterministic_rule'"> · 规则直通（0 Token）</template>
            </div>
            <p v-if="it.rationale" class="m-0 text-ink-secondary">{{ it.rationale }}</p>
            <p v-if="it.error_message" class="m-0 text-sem-danger">{{ it.error_message }}</p>
          </div>
        </div>
        <div v-if="runItemsTotal > 20" class="flex justify-between pt-2">
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="runItemsOffset === 0"
            @click="runItemsOffset = Math.max(0, runItemsOffset - 20); loadRunItems()"
          >
            上一页
          </button>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="runItemsOffset + 20 >= runItemsTotal"
            @click="runItemsOffset += 20; loadRunItems()"
          >
            下一页
          </button>
        </div>
      </div>
    </SlideDrawer>

    <!-- Single Review Case Resolution Drawer -->
    <SlideDrawer
      :open="Boolean(selectedCase)"
      :title="selectedCase ? `${caseTypeLabels[selectedCase.case_type] ?? selectedCase.case_type} · 结案处理` : '处理复核单'"
      width="md"
      @close="selectedCase = null"
    >
      <div v-if="selectedCase" class="space-y-3 text-[13px]">
        <div class="rounded border border-hairline bg-canvas p-3 space-y-1">
          <div>严重度：<strong>{{ selectedCase.severity }}</strong></div>
          <div v-if="selectedCase.quarantine_reason">原因：{{ selectedCase.quarantine_reason }}</div>
        </div>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">处理说明</span>
          <textarea v-model.trim="caseReason" class="field-textarea" rows="3" maxlength="1000" required />
        </label>
        <p v-if="resolveCaseError" class="console-error m-0" role="alert">{{ resolveCaseError }}</p>
      </div>
      <template #footer>
        <button type="button" class="btn-secondary" :disabled="resolvingCase" @click="selectedCase = null">取消</button>
        <button
          type="button"
          class="btn-secondary"
          :disabled="resolvingCase"
          @click="resolveSelectedCase('quarantine')"
        >
          维持隔离
        </button>
        <button
          type="button"
          class="btn-primary"
          :disabled="resolvingCase"
          @click="resolveSelectedCase('retain_separate')"
        >
          保持独立并结案
        </button>
      </template>
    </SlideDrawer>
  </section>
</template>
