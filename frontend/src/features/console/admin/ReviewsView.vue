<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { AlertTriangle, ExternalLink, RefreshCw, Search, X } from '@lucide/vue'
import CopyChip from '../../../shared/ui/CopyChip.vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'
import { buildPatch, newPatch, parseJsonObject, publicEvidence } from './admin-editors'
import PatchFields from './PatchFields.vue'
import ReviewMaterials from './ReviewMaterials.vue'

type Review = Schemas['Resp_ReviewCase']
type Payload = Schemas['ReviewDecisionPayload']
type Decision = Payload['decision']
type Severity = 'S1' | 'S2' | 'S3'
type Target = 'achievement' | 'scholar'
type TargetPreview = {
  kind: 'achievement' | 'scholar'
  id: string
  title: string
  subtitle: string
  meta: string[]
  publicPath: string
}

const session = useConsoleSession()
const caseTypes = {
  field_missing: '字段缺失',
  identity_unknown: '身份不明',
  identifier_conflict: '主标识冲突',
  possible_duplicate: '疑似重复',
  classification_unmapped: '分类未映射',
  source_format_changed: '来源格式变化',
  governance: '治理异议',
}
const targetTypeLabels: Record<string, string> = {
  achievement: '成果',
  scholar: '学者',
  source_record: '来源记录',
  contribution: '作者关联',
  organization: '机构',
}
const reasonTokens: Record<string, string> = {
  missing_application_number: '缺少专利申请号',
  missing_approval_number: '缺少项目批准号',
  missing_doi: '缺少 DOI',
  missing_award_year: '缺少获奖年度',
  paper_date: '缺少论文发表日期',
  patent_date: '缺少专利日期',
  project_date: '缺少项目起止日期',
  award_date: '缺少获奖公告日期',
  identity_unknown: '人员或机构身份待核实',
  possible_duplicate: '疑似重复条目',
  classification_unmapped: '领域分类未映射',
  source_format_changed: '来源数据结构变化',
  identifier_conflict: '主标识冲突',
  field_missing: '核心字段缺失',
}
function targetTypeLabel(raw: string): string {
  return targetTypeLabels[raw] ?? raw
}
const decisions: Record<Decision, string> = {
  link: '关联已有对象',
  create: '创建新对象',
  retain_separate: '保留原状或分别保留',
  correct: '应用修正',
  quarantine: '隔离来源记录',
  out_of_scope: '标为范围外',
}
const caseType = ref<keyof typeof caseTypes | ''>('')
const severity = ref<Severity | ''>('')
const review = ref<Review | null>(null)
const targetPreview = ref<TargetPreview | null>(null)
const loadingPreview = ref(false)

function severityTagClass(level: string) {
  if (level === 'S1') return 'tag-danger'
  if (level === 'S2') return 'tag-warn'
  return 'tag-info'
}

function formatReasonText(raw: string): string {
  return raw
    .split(/[,，;\s]+/)
    .filter(Boolean)
    .map((token) => reasonTokens[token] ?? token)
    .join('、')
}

const decision = ref<Decision>('retain_separate')
const targetType = ref<Target>('achievement')
const linkTarget = ref('')
const targetId = ref('')
const targetVersion = ref<number | null>(null)
const specText = ref('')
const fields = ref([newPatch()])
const selectedSources = ref<string[]>([])
const evidenceSource = ref('')
const evidenceUrl = ref('')
const evidenceNote = ref('')
const reason = ref('')
const notice = ref('')
const self = computed(
  () => review.value?.submitted_by != null && review.value.submitted_by === session.session?.account.id,
)
const availableDecisions = computed(() =>
  review.value?.proposal
    ? (['correct', 'retain_separate'] as Decision[])
    : (Object.keys(decisions) as Decision[]),
)

const page = useAdminPage<Review, { case_type?: string; severity?: Severity }>(
  async (cursor, filters) =>
    expectData(
      await apiClient.GET('/admin/review-cases', {
        params: { query: { ...filters, cursor, page_size: 20 } },
      }),
    ),
)
const { rows, nextCursor, pending, error } = page
const { pending: opening, error: openError, run } = useRequest()
const { pending: writing, error: writeError, runWrite } = useMutation()

function reload() {
  return page.reload({
    case_type: caseType.value || undefined,
    severity: severity.value || undefined,
  })
}
onMounted(reload)

function caseLabel(item: Review) {
  return caseTypes[item.case_type as keyof typeof caseTypes] ?? item.case_type
}

const publicPreviewCaseTypes = new Set([
  'classification_unmapped',
  'governance',
  'possible_duplicate',
])

async function loadTargetPreview(item: Review) {
  targetPreview.value = null
  if (
    !item.target_id ||
    !['achievement', 'scholar'].includes(item.target_type) ||
    !publicPreviewCaseTypes.has(item.case_type)
  ) {
    return
  }
  loadingPreview.value = true
  try {
    if (item.target_type === 'achievement') {
      const resp = await apiClient.GET('/achievements/{achievement_id}', {
        params: { path: { achievement_id: item.target_id }, query: { data_scope: 'mixed' } },
      })
      const a = resp.data?.achievement
      if (a && review.value?.id === item.id) {
        const typeMap: Record<string, string> = {
          paper: '论文',
          patent: '专利',
          project: '项目',
          award: '获奖',
        }
        const orgs = a.organization_relations.map((o) => o.name).filter(Boolean).slice(0, 3)
        targetPreview.value = {
          kind: 'achievement',
          id: a.id,
          title: a.title,
          subtitle: a.authors_display.length
            ? `署名：${a.authors_display.slice(0, 6).join('、')}`
            : '未提供作者署名',
          meta: [
            typeMap[a.type] ?? a.type,
            a.statistical_year ? `${a.statistical_year} 年` : '年份未知',
            a.data_scope === 'simulated' ? '模拟数据' : '真实数据',
            ...(orgs.length ? [`机构：${orgs.join('、')}`] : []),
          ],
          publicPath: `/works/${a.id}?data_scope=${a.data_scope}`,
        }
      }
    } else {
      const resp = await apiClient.GET('/scholars/{scholar_id}', {
        params: { path: { scholar_id: item.target_id }, query: { data_scope: 'mixed' } },
      })
      const s = resp.data?.scholar
      if (s && review.value?.id === item.id) {
        targetPreview.value = {
          kind: 'scholar',
          id: s.id,
          title: s.name,
          subtitle: s.aliases.length ? `别名：${s.aliases.join('、')}` : '无公开别名',
          meta: [
            s.claim_state === 'claimed' ? '已认领门户' : '待认领门户',
            ...(s.biography ? [s.biography.slice(0, 80)] : []),
          ],
          publicPath: `/scholars/${s.id}?data_scope=mixed`,
        }
      }
    }
  } catch {
    // 非公开或隔离记录静默回退
  } finally {
    loadingPreview.value = false
  }
}

async function openCase(id: string) {
  if (review.value?.id !== id) {
    review.value = null
    targetPreview.value = null
  }
  const result = await run(async () =>
    expectData(
      await apiClient.GET('/review-cases/{case_id}', {
        params: { path: { case_id: id } },
      }),
    ),
  )
  if (!result) return
  review.value = result
  decision.value = 'retain_separate'
  targetType.value = result.target_type === 'scholar' ? 'scholar' : 'achievement'
  targetId.value = result.target_id
  targetVersion.value = result.target_version
  linkTarget.value = ''
  selectedSources.value = [...result.source_record_ids]
  specText.value = ''
  fields.value = [newPatch()]
  evidenceSource.value = result.source_record_version > 0 ? (result.source_record_ids[0] ?? '') : ''
  evidenceUrl.value = ''
  evidenceNote.value = ''
  reason.value = ''
  notice.value = ''
  void loadTargetPreview(result)
}

function makeDecision(current: Review): Payload {
  switch (decision.value) {
    case 'link': {
      const candidate = current.candidates.find((item) => item.target_id === linkTarget.value)
      if (!candidate) throw new Error('请选择本案候选对象。')
      return {
        decision: 'link',
        target_type: candidate.target_type,
        target_id: candidate.target_id,
        target_version: candidate.version,
      }
    }
    case 'create': {
      const spec = parseJsonObject(specText.value, '对象规范')
      return targetType.value === 'scholar'
        ? { decision: 'create', target_type: 'scholar', scholar_spec: spec as Schemas['ScholarSpec'] }
        : {
            decision: 'create',
            target_type: 'achievement',
            achievement_spec: spec as Schemas['AchievementSpec'],
          }
    }
    case 'retain_separate': {
      const versions = new Map<string, number>()
      if (!current.proposal) {
        for (const candidate of current.candidates) versions.set(candidate.target_id, candidate.version)
      }
      if (current.target_version && current.target_version > 0) {
        versions.set(current.target_id, current.target_version)
      }
      if (!versions.size) throw new Error('当前案件没有可用的对象版本，请选择其他决定。')
      return {
        decision: 'retain_separate',
        candidate_ids: [...versions.keys()],
        expected_versions: Object.fromEntries(versions),
      }
    }
    case 'correct': {
      if (current.proposal) {
        if (!current.target_version || !['achievement', 'scholar'].includes(current.target_type)) {
          throw new Error('案件缺少可核对的目标版本。')
        }
        return {
          decision: 'correct',
          target_type: current.target_type as Target,
          target_id: current.target_id,
          target_version: current.target_version,
          governance_proposal: current.proposal,
        }
      }
      if (!targetVersion.value || targetVersion.value < 1) throw new Error('请输入当前目标版本。')
      return {
        decision: 'correct',
        target_type: targetType.value,
        target_id: targetId.value,
        target_version: targetVersion.value,
        patch: buildPatch(fields.value),
      }
    }
    case 'quarantine':
    case 'out_of_scope':
      if (!selectedSources.value.length) throw new Error('请至少选择一条本案来源记录。')
      return { decision: decision.value, source_record_ids: selectedSources.value }
  }
}

async function resolve() {
  const current = review.value
  if (!current || self.value || current.status !== 'open') return
  const result = await runWrite(async (key) => {
    const payload = makeDecision(current)
    if (!evidenceNote.value.trim()) throw new Error('请填写审核证据说明。')
    const evidence: Schemas['Evidence'] = evidenceSource.value
      ? {
          kind: 'source_record',
          source_record_id: evidenceSource.value,
          source_version: current.source_record_version,
          explanation: evidenceNote.value.trim(),
        }
      : publicEvidence(evidenceUrl.value, evidenceNote.value)
    return expectData(
      await apiClient.POST('/admin/review-cases/{case_id}/resolve', {
        params: { path: { case_id: current.id }, header: { 'Idempotency-Key': key } },
        body: {
          expected_version: current.version,
          decision: payload.decision,
          decision_payload: payload,
          evidence: [evidence],
          reason: reason.value.trim(),
        },
      }),
    )
  })
  if (result) {
    review.value = result
    notice.value = '复核决定已保存。'
    await reload()
  }
}
</script>

<template>
  <section class="space-y-4">
    <header class="flex items-center gap-2 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">复核队列</h1>
      <InfoTip text="左队列右裁决分屏：对照目标对象上下文、来源证据与候选冲突，连续完成裁决。" label="复核队列说明" />
    </header>

    <!-- Compact Filter Bar -->
    <form
      class="flex flex-wrap items-end gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-3"
      @submit.prevent="reload"
    >
      <label class="min-w-[160px] space-y-1">
        <span class="text-[12px] font-medium text-ink-secondary">问题类型</span>
        <select v-model="caseType" class="field-select">
          <option value="">全部类型</option>
          <option v-for="(label, key) in caseTypes" :key="key" :value="key">{{ label }}</option>
        </select>
      </label>
      <label class="min-w-[130px] space-y-1">
        <span class="text-[12px] font-medium text-ink-secondary">严重度</span>
        <select v-model="severity" class="field-select">
          <option value="">全部严重度</option>
          <option>S1</option>
          <option>S2</option>
          <option>S3</option>
        </select>
      </label>
      <button class="btn-primary" :disabled="pending">
        <Search class="h-3.5 w-3.5" />
        <span>查询复核队列</span>
      </button>
    </form>

    <p v-if="error" class="console-error m-0" role="alert">{{ error }}</p>
    <p v-if="openError" class="console-error m-0" role="alert">{{ openError }}</p>

    <!-- Master-Detail Split Triage Workspace -->
    <div class="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(280px,0.88fr)_minmax(0,1.4fr)]">
      <!-- Left Master Queue -->
      <section class="overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface">
        <div class="flex items-center justify-between border-b border-hairline bg-subtle/60 px-3.5 py-2.5 text-[12px] text-ink-muted">
          <span>待复核工单（{{ rows.length }}）</span>
          <span v-if="pending" role="status">加载中…</span>
        </div>

        <div v-if="pending && !rows.length" class="space-y-2 p-4" role="status">
          <div v-for="n in 5" :key="n" class="h-14 animate-pulse rounded bg-subtle" />
        </div>

        <div v-else-if="!rows.length" class="p-4">
          <EmptyState
            :icon="AlertTriangle"
            title="暂无符合条件的复核单"
            description="当数据清洗、去重消歧或字段校验发现异常时，复核单将自动进入队列。"
          />
        </div>

        <div v-else class="max-h-[calc(100dvh-260px)] divide-y divide-hairline overflow-y-auto">
          <div
            v-for="item in rows"
            :key="item.id"
            :class="[
              'flex items-center justify-between gap-3 px-3.5 py-3 transition-colors',
              review?.id === item.id ? 'bg-brand-soft/65' : 'hover:bg-subtle/60',
            ]"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <span :class="['tag', severityTagClass(item.severity)]">{{ item.severity }}</span>
                <strong class="text-[13px] font-semibold text-ink">{{ caseLabel(item) }}</strong>
                <span :class="['tag', item.status === 'open' ? 'tag-warn' : 'tag-success']">
                  {{ item.status === 'open' ? '待处理' : '已处理' }}
                </span>
              </div>
              <div class="flex flex-wrap items-center gap-2 text-[12px] text-ink-muted">
                <span>{{ targetTypeLabel(item.target_type) }}</span>
                <span class="font-mono text-[11.5px]" :title="item.target_id">
                  {{ item.target_id.slice(0, 8) }}…
                </span>
                <span class="tabular-nums">{{ showDate(item.created_at) }}</span>
              </div>
            </div>
            <button
              type="button"
              :class="review?.id === item.id ? 'btn-primary btn-sm' : 'btn-secondary btn-sm'"
              :disabled="opening || writing"
              @click="openCase(item.id)"
            >
              查看
            </button>
          </div>
        </div>

        <div v-if="nextCursor" class="border-t border-hairline p-3 text-center">
          <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="page.more">
            加载更多
          </button>
        </div>
      </section>

      <!-- Right Sticky Inspector & Decision Pane -->
      <section class="min-w-0 lg:sticky lg:top-[68px] lg:self-start">
        <div
          v-if="!review"
          class="rounded-[var(--radius-md)] border border-dashed border-border-strong bg-surface/70 px-6 py-16 text-center"
        >
          <p class="m-0 text-[14px] font-semibold text-ink">选择左侧复核单开始裁决</p>
          <p class="mt-1 mb-0 text-[12.5px] text-ink-muted">
            右侧将完整呈现目标对象上下文、触发原因、来源证据与裁决表单。
          </p>
        </div>

        <div
          v-else
          class="space-y-4 rounded-[var(--radius-md)] border border-hairline bg-surface p-5"
        >
          <div class="flex flex-wrap items-start justify-between gap-2 border-b border-hairline pb-3">
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span :class="['tag', severityTagClass(review.severity)]">{{ review.severity }}</span>
                <h2 class="m-0 text-[16px] font-semibold text-ink">{{ caseLabel(review) }} · 复核单</h2>
              </div>
              <div class="flex flex-wrap items-center gap-2 text-[12px] text-ink-muted">
                <CopyChip :value="review.id" :display="review.id.slice(0, 12) + '…'" compact />
                <span class="tabular-nums">版本 v{{ review.version }}</span>
                <span class="tabular-nums">来源记录 v{{ review.source_record_version }}</span>
              </div>
            </div>
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                class="btn-secondary btn-sm"
                :disabled="opening || writing"
                @click="openCase(review.id)"
              >
                <RefreshCw class="h-3 w-3" />
                <span>刷新详情</span>
              </button>
              <button
                type="button"
                class="btn-ghost btn-sm h-7 w-7 p-0"
                aria-label="关闭"
                @click="review = null"
              >
                <X class="h-4 w-4" />
              </button>
            </div>
          </div>

          <!-- Target Object Context Card -->
          <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <span class="text-[12px] font-semibold text-ink-muted">目标对象上下文</span>
              <RouterLink
                v-if="targetPreview"
                :to="targetPreview.publicPath"
                target="_blank"
                class="inline-flex items-center gap-1 text-[12px] font-medium text-brand no-underline hover:underline"
              >
                <span>在新窗口查看公开页</span>
                <ExternalLink class="h-3 w-3" />
              </RouterLink>
            </div>
            <p v-if="loadingPreview" class="m-0 text-[12.5px] text-ink-muted" role="status">
              正在读取目标对象详情…
            </p>
            <template v-else-if="targetPreview">
              <div class="text-[14px] font-semibold text-ink">{{ targetPreview.title }}</div>
              <p class="m-0 text-[12.5px] text-ink-secondary">{{ targetPreview.subtitle }}</p>
              <div class="flex flex-wrap gap-1.5 pt-1">
                <span v-for="tag in targetPreview.meta" :key="tag" class="tag tag-neutral">{{ tag }}</span>
              </div>
            </template>
            <p v-else class="m-0 text-[12.5px] text-ink-secondary">
              目标对象（{{ targetTypeLabel(review.target_type) }} ·
              <span class="font-mono text-[12px]">{{ review.target_id }}</span>）尚未公开或处于隔离状态，请结合触发原因与来源记录核查。
            </p>
          </div>

          <p
            v-if="review.quarantine_reason"
            class="m-0 rounded-[var(--radius-sm)] border border-sem-warn/25 bg-sem-warn-bg px-3 py-2 text-[12.5px] text-sem-warn"
          >
            <strong>触发/隔离原因：</strong>{{ formatReasonText(review.quarantine_reason) }}
          </p>

          <p v-if="review.source_record_ids.length" class="m-0 text-[12px] text-ink-muted">
            涉及来源记录：<span class="font-mono">{{ review.source_record_ids.join('、') }}</span>
          </p>

          <p v-if="self" class="console-error m-0" role="status">
            该复核单由当前账号提交，请交由另一位管理员处理。
          </p>

          <p v-if="review.reason" class="console-notice m-0">
            <strong>问题/处理说明：</strong>{{ formatReasonText(review.reason) }}
          </p>

          <ReviewMaterials :materials="review.evidence" />

          <div v-if="review.candidates.length" class="space-y-2">
            <h3 class="m-0 text-[13px] font-semibold text-ink">候选对象（{{ review.candidates.length }}）</h3>
            <details
              v-for="candidate in review.candidates"
              :key="candidate.target_id"
              class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3 text-[12.5px]"
            >
              <summary class="cursor-pointer font-medium text-ink">
                {{ candidate.display_name }} · 版本 v{{ candidate.version }}
              </summary>
              <div class="mt-2 space-y-1 text-ink-secondary">
                <p class="m-0 font-mono text-[11.5px]">{{ candidate.target_id }}</p>
                <p class="m-0">匹配字段：{{ candidate.matched_fields.join('、') || '—' }}</p>
                <p class="m-0">冲突字段：{{ candidate.conflicting_fields.join('、') || '—' }}</p>
                <ReviewMaterials :materials="candidate.evidence" />
              </div>
            </details>
          </div>

          <details
            v-if="review.proposal"
            class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3 text-[12px]"
          >
            <summary class="cursor-pointer font-medium text-ink-secondary">
              查看发起人原始结构化提案
            </summary>
            <pre class="mt-2 mb-0 overflow-x-auto font-mono text-[11.5px]">{{ JSON.stringify(review.proposal, null, 2) }}</pre>
          </details>

          <p v-if="notice" class="console-notice m-0" role="status">{{ notice }}</p>
          <p v-if="writeError" class="console-error m-0" role="alert">{{ writeError }}</p>

          <!-- Decision Form -->
          <form
            v-if="review.status === 'open' && !self"
            class="space-y-3 border-t border-hairline pt-4"
            @submit.prevent="resolve"
          >
            <h3 class="m-0 text-[14px] font-semibold text-ink">处理复核单</h3>
            <label class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">决定</span>
              <select v-model="decision" class="field-select">
                <option v-for="item in availableDecisions" :key="item" :value="item">
                  {{ decisions[item] }}
                </option>
              </select>
            </label>

            <label v-if="decision === 'link'" class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">关联候选</span>
              <select v-model="linkTarget" required class="field-select">
                <option value="" disabled>选择候选</option>
                <option
                  v-for="candidate in review.candidates"
                  :key="candidate.target_id"
                  :value="candidate.target_id"
                >
                  {{ candidate.display_name }} · {{ candidate.target_id }}
                </option>
              </select>
            </label>

            <label
              v-if="decision === 'create' || (decision === 'correct' && !review.proposal)"
              class="block space-y-1"
            >
              <span class="text-[12.5px] font-medium text-ink">目标类型</span>
              <select v-model="targetType" class="field-select">
                <option value="achievement">成果</option>
                <option value="scholar">学者</option>
              </select>
            </label>

            <label v-if="decision === 'create'" class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">
                对象规范（{{ targetType === 'scholar' ? 'ScholarSpec' : 'AchievementSpec' }} JSON）
              </span>
              <textarea v-model="specText" required rows="5" spellcheck="false" class="field-textarea font-mono text-[12px]" />
            </label>

            <template v-if="decision === 'correct' && !review.proposal">
              <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <label class="block space-y-1">
                  <span class="text-[12.5px] font-medium text-ink">目标 ID</span>
                  <input v-model.trim="targetId" required :pattern="uuidPattern" class="field-input font-mono text-[12px]" />
                </label>
                <label class="block space-y-1">
                  <span class="text-[12.5px] font-medium text-ink">目标版本</span>
                  <input v-model.number="targetVersion" type="number" min="1" required class="field-input tabular-nums" />
                </label>
              </div>
              <PatchFields v-model="fields" :target="targetType" />
            </template>

            <p v-if="decision === 'correct' && review.proposal" class="m-0 text-[12px] text-ink-muted">
              批准时应用上方原始提案及目标版本。
            </p>

            <fieldset
              v-if="decision === 'quarantine' || decision === 'out_of_scope'"
              class="rounded-[var(--radius-sm)] border border-hairline p-3 space-y-1.5"
            >
              <legend class="px-1 text-[12px] font-semibold text-ink">涉及的来源记录</legend>
              <label
                v-for="id in review.source_record_ids"
                :key="id"
                class="flex items-center gap-2 font-mono text-[12px]"
              >
                <input v-model="selectedSources" type="checkbox" :value="id" class="accent-brand" />
                <span>{{ id }}</span>
              </label>
            </fieldset>

            <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <label
                v-if="review.source_record_version > 0 && review.source_record_ids.length"
                class="block min-w-0 space-y-1"
              >
                <span class="text-[12.5px] font-medium text-ink">证据来源记录</span>
                <select v-model="evidenceSource" class="field-select min-w-0 truncate font-mono text-[12px]">
                  <option value="">使用公开链接</option>
                  <option v-for="id in review.source_record_ids" :key="id" :value="id" :title="id">
                    {{ id.length > 18 ? `${id.slice(0, 14)}…${id.slice(-4)}` : id }}
                  </option>
                </select>
              </label>
              <label v-if="!evidenceSource" class="block space-y-1">
                <span class="text-[12.5px] font-medium text-ink">公开证据 HTTPS 链接</span>
                <input
                  v-model.trim="evidenceUrl"
                  type="url"
                  pattern="https://.+"
                  maxlength="2048"
                  required
                  class="field-input"
                />
              </label>
              <label class="block space-y-1">
                <span class="text-[12.5px] font-medium text-ink">证据说明</span>
                <input v-model.trim="evidenceNote" maxlength="1000" required class="field-input" />
              </label>
            </div>

            <label class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">处理理由</span>
              <textarea v-model.trim="reason" maxlength="1000" required rows="2" class="field-textarea" />
            </label>

            <div class="flex items-center gap-2">
              <button class="btn-primary" :disabled="writing || opening">保存复核决定</button>
            </div>
          </form>
        </div>
      </section>
    </div>
  </section>
</template>
