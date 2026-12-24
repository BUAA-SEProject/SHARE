<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  AlertTriangle,
  Ban,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  GitMerge,
  Link2,
  RefreshCw,
  Sparkles,
  Wrench,
  X,
} from '@lucide/vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import LoadingBar from '../../../shared/ui/LoadingBar.vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'
import { buildPatch, newPatch, parseJsonObject, publicEvidence } from './admin-editors'
import {
  achievementTypeLabelsShort,
  disambiguateScholarsWithAi,
  dismissAiCandidate,
  formatMatchReason,
  formatRuleScore,
  listAiScholarCandidates,
  roleCodeLabelsShort,
  type AiDisambiguateResponse,
  type AiScholarCandidate,
} from './admin-ai'
import PatchFields from './PatchFields.vue'
import ReviewMaterials from './ReviewMaterials.vue'

type HubTab = 'link' | 'merge' | 'cases'
type Review = Schemas['Resp_ReviewCase']
type ReviewSummary = NonNullable<Review['target_summary']>
type Payload = Schemas['ReviewDecisionPayload']
type Decision = Payload['decision']
type Severity = 'S1' | 'S2' | 'S3'
type Target = 'achievement' | 'scholar'
type OrgOption = { id: string; name: string }

const route = useRoute()
const router = useRouter()
const session = useConsoleSession()

function resolveInitialTab(): HubTab {
  const q = route.query.tab
  if (q === 'link' || q === 'merge' || q === 'cases') return q
  if (route.query.case_type || route.query.severity) return 'cases'
  return 'link'
}

const activeTab = ref<HubTab>(resolveInitialTab())

watch(
  () => route.query.tab,
  (next) => {
    if (next === 'link' || next === 'merge' || next === 'cases') {
      activeTab.value = next
    }
  },
)

function switchTab(tab: HubTab) {
  activeTab.value = tab
  void router.replace({ query: { ...route.query, tab } })
  if (tab === 'link' || tab === 'merge') {
    void loadAiCandidates(tab)
  } else {
    void reloadCases()
  }
}

// =====================================================================
// Shared Organizations Filter (for AI tabs)
// =====================================================================
const organizations = ref<OrgOption[]>([])
const selectedOrgId = ref('')

async function loadOrganizations() {
  try {
    const res = expectData(
      await apiClient.GET('/organizations', {
        params: { query: { page_size: 50 } },
      }),
    )
    organizations.value = res.items.map((o) => ({ id: o.id, name: o.name }))
  } catch {
    // Non-blocking optional filter
  }
}

// =====================================================================
// TAB 1 & TAB 2: AI Cross-Source Attribution & Same-Name Deduplication
// =====================================================================
const aiConfigured = ref(false)
const aiModelLabel = ref<string | null>(null)
const aiCandidates = ref<AiScholarCandidate[]>([])
const aiVerdicts = ref<Record<string, AiDisambiguateResponse>>({})
const aiSelectedContribs = ref<Record<string, string[]>>({})
const aiJudgingKey = ref('')
const aiActingKey = ref('')
const aiBatchRunning = ref(false)
const aiBatchProgress = ref('')
const aiNotice = ref('')
const aiActionError = ref('')

const { pending: loadingAi, error: aiLoadError, run: runLoadAi } = useRequest()
const { runWrite: runAiWrite } = useMutation()

function candidateKey(item: AiScholarCandidate): string {
  if (item.pair_kind === 'scholar_merge' && item.secondary_scholar) {
    return `merge:${item.primary_scholar.id}:${item.secondary_scholar.id}`
  }
  const raw = item.unlinked_contributions[0]?.raw_name ?? ''
  return `link:${item.organization_id}:${item.primary_scholar.id}:${raw}`
}

async function loadAiCandidates(tabOverride?: 'link' | 'merge') {
  const mode = tabOverride ?? (activeTab.value === 'merge' ? 'merge' : 'link')
  const pairKind = mode === 'merge' ? 'scholar_merge' : 'contribution_link'
  aiNotice.value = ''
  aiActionError.value = ''
  const res = await runLoadAi(() =>
    listAiScholarCandidates({
      organization_id: selectedOrgId.value || undefined,
      pair_kind: pairKind,
      limit: 20,
    }),
  )
  if (!res) return
  aiConfigured.value = res.ai_configured
  aiModelLabel.value = res.model ?? null
  aiCandidates.value = res.items
  const nextSel: Record<string, string[]> = { ...aiSelectedContribs.value }
  for (const item of res.items) {
    const key = candidateKey(item)
    if (!nextSel[key] && item.unlinked_contributions.length) {
      nextSel[key] = item.unlinked_contributions.map((c) => c.contribution_id)
    }
  }
  aiSelectedContribs.value = nextSel
}

function onOrgFilterChange() {
  if (activeTab.value === 'link' || activeTab.value === 'merge') {
    void loadAiCandidates(activeTab.value)
  }
}

function toggleContribSelection(key: string, contribId: string) {
  const curr = aiSelectedContribs.value[key] ?? []
  aiSelectedContribs.value = {
    ...aiSelectedContribs.value,
    [key]: curr.includes(contribId) ? curr.filter((x) => x !== contribId) : [...curr, contribId],
  }
}

async function judgeCandidate(item: AiScholarCandidate): Promise<AiDisambiguateResponse | null> {
  const key = candidateKey(item)
  aiJudgingKey.value = key
  aiActionError.value = ''
  try {
    const res = await disambiguateScholarsWithAi({
      primary_scholar_id: item.primary_scholar.id,
      secondary_scholar_id: item.secondary_scholar?.id ?? undefined,
      contribution_ids:
        item.pair_kind === 'contribution_link'
          ? item.unlinked_contributions.map((c) => c.contribution_id)
          : undefined,
      raw_name: item.unlinked_contributions[0]?.raw_name,
    })
    if (res) {
      aiVerdicts.value = { ...aiVerdicts.value, [key]: res }
      return res
    }
    return null
  } catch (err) {
    aiActionError.value = err instanceof Error ? err.message : 'AI 研判调用失败'
    return null
  } finally {
    if (aiJudgingKey.value === key) aiJudgingKey.value = ''
  }
}

async function batchJudgeVisible() {
  if (!aiCandidates.value.length || aiBatchRunning.value) return
  aiBatchRunning.value = true
  aiActionError.value = ''
  aiNotice.value = ''
  const targets = aiCandidates.value.filter((item) => !aiVerdicts.value[candidateKey(item)]).slice(0, 10)
  if (!targets.length) {
    aiNotice.value = '当前列表前 10 条均已完成 AI 研判。'
    aiBatchRunning.value = false
    return
  }
  let done = 0
  try {
    for (const item of targets) {
      aiBatchProgress.value = `正在 AI 研判第 ${done + 1} / ${targets.length} 条…`
      await judgeCandidate(item)
      done += 1
    }
    aiNotice.value = `已完成 ${done} 条候选的 AI 语义研判，可直接一键确认或排除。`
  } finally {
    aiBatchRunning.value = false
    aiBatchProgress.value = ''
  }
}

const highConfidenceCount = computed(() =>
  aiCandidates.value.filter((item) => {
    const v = aiVerdicts.value[candidateKey(item)]
    return v && ((v.verdict === 'likely_same' && v.confidence >= 90) || (v.verdict === 'different' && v.confidence >= 90))
  }).length,
)

async function applyHighConfidenceAll() {
  if (aiBatchRunning.value) return
  const ready = aiCandidates.value.filter((item) => {
    const v = aiVerdicts.value[candidateKey(item)]
    return v && ((v.verdict === 'likely_same' && v.confidence >= 90) || (v.verdict === 'different' && v.confidence >= 90))
  })
  if (!ready.length) return
  aiBatchRunning.value = true
  aiActionError.value = ''
  let linked = 0
  let merged = 0
  let dismissed = 0
  try {
    for (let i = 0; i < ready.length; i += 1) {
      const item = ready[i]!
      const v = aiVerdicts.value[candidateKey(item)]
      if (!v) continue
      aiBatchProgress.value = `正在执行高置信建议 ${i + 1} / ${ready.length}…`
      if (v.verdict === 'different') {
        const ok = await dismissCandidate(item, `AI 批量研判为不同人（置信度 ${v.confidence}%）`, true)
        if (ok) dismissed += 1
      } else if (item.pair_kind === 'contribution_link') {
        const ok = await confirmLinkCandidate(item, true)
        if (ok) linked += 1
      } else if (item.pair_kind === 'scholar_merge') {
        const ok = await confirmMergeCandidate(item, true)
        if (ok) merged += 1
      }
    }
    aiNotice.value = `批量执行完成：关联 ${linked} 组、合并 ${merged} 对、永久排除 ${dismissed} 对。`
  } finally {
    aiBatchRunning.value = false
    aiBatchProgress.value = ''
  }
}

async function confirmLinkCandidate(item: AiScholarCandidate, silent = false): Promise<boolean> {
  const key = candidateKey(item)
  const selected = aiSelectedContribs.value[key] ?? item.unlinked_contributions.map((c) => c.contribution_id)
  if (!selected.length) {
    aiActionError.value = '请至少勾选 1 条待归属成果。'
    return false
  }
  aiActingKey.value = key
  aiActionError.value = ''
  if (!silent) aiNotice.value = ''
  const verdict = aiVerdicts.value[key]
  const rawName = item.unlinked_contributions[0]?.raw_name ?? ''
  try {
    const res = await runAiWrite(async (idemKey) =>
      expectData(
        await apiClient.POST('/admin/contributions/batch-link', {
          params: { header: { 'Idempotency-Key': idemKey } },
          body: {
            scholar_id: item.primary_scholar.id,
            contribution_ids: selected,
            reason: verdict
              ? `AI 消歧确认归属（${verdict.verdict} ${verdict.confidence}%）：${verdict.reasons.slice(0, 2).join('；')}`.slice(
                  0,
                  500,
                )
              : `人工确认 ${item.organization_name}「${rawName}」归属 ${item.primary_scholar.name}`,
            evidence_note: `AI 消歧工作台确认：${item.organization_name} · ${rawName}`,
          },
        }),
      ),
    )
    if (res) {
      if (!silent) {
        const moreHint =
          item.unlinked_count > selected.length
            ? `（本批次已关联 ${res.succeeded_count} 条，剩余可刷新继续或通过批处理全量归属）`
            : ''
        aiNotice.value = `已将「${rawName}」的 ${res.succeeded_count} 项成果归属至 ${item.primary_scholar.name}，并自动同步中文别名。${moreHint}`
      }
      aiCandidates.value = aiCandidates.value.filter((c) => candidateKey(c) !== key)
      return true
    }
    return false
  } catch (err) {
    aiActionError.value = err instanceof Error ? err.message : '批量关联失败'
    return false
  } finally {
    if (aiActingKey.value === key) aiActingKey.value = ''
  }
}

async function confirmMergeCandidate(item: AiScholarCandidate, silent = false): Promise<boolean> {
  if (!item.secondary_scholar) return false
  const key = candidateKey(item)
  aiActingKey.value = key
  aiActionError.value = ''
  if (!silent) aiNotice.value = ''
  const verdict = aiVerdicts.value[key]
  try {
    const [primaryResp, secondaryResp] = await Promise.all([
      apiClient.GET('/admin/entities/{entity_type}/{entity_id}', {
        params: { path: { entity_type: 'scholar', entity_id: item.primary_scholar.id } },
      }),
      apiClient.GET('/admin/entities/{entity_type}/{entity_id}', {
        params: { path: { entity_type: 'scholar', entity_id: item.secondary_scholar.id } },
      }),
    ])
    const primaryCtx = primaryResp.data
    const secondaryCtx = secondaryResp.data
    if (!primaryCtx || !secondaryCtx) {
      throw new Error('未能读取两位学者的最新版本号，请刷新后重试。')
    }

    // Build explicit field_choices whenever name or biography differs (prevents 422)
    const fieldChoices: Schemas['FieldChoices'] = {}
    const pName = String(primaryCtx.title ?? '').trim()
    const sName = String(secondaryCtx.title ?? '').trim()
    if (pName !== sName) {
      fieldChoices.name = {
        kind: 'manual',
        value: verdict?.recommended_name?.trim() || pName,
        evidence: [
          {
            kind: 'public_url',
            url: `https://share.ubaa.top/scholars/${primaryCtx.id}`,
            explanation: 'AI 消歧合并时确定主学者规范姓名',
          },
        ],
      }
    }
    const pBio = String(primaryCtx.summary ?? '').trim()
    const sBio = String(secondaryCtx.summary ?? '').trim()
    if (pBio !== sBio) {
      fieldChoices.biography = {
        kind: 'manual',
        value: pBio || sBio,
        evidence: [
          {
            kind: 'public_url',
            url: `https://share.ubaa.top/scholars/${primaryCtx.id}`,
            explanation: 'AI 消歧合并时保留有效学者简介',
          },
        ],
      }
    }

    const res = await runAiWrite(async (idemKey) =>
      expectData(
        await apiClient.POST('/admin/scholars/merge', {
          params: { header: { 'Idempotency-Key': idemKey } },
          body: {
            survivor_id: primaryCtx.id,
            absorbed_ids: [secondaryCtx.id],
            expected_versions: {
              [primaryCtx.id]: primaryCtx.version,
              [secondaryCtx.id]: secondaryCtx.version,
            },
            field_choices: fieldChoices,
            reason: verdict
              ? `AI 消歧确认合并（置信度 ${verdict.confidence}%）：${verdict.reasons.slice(0, 2).join('；')}`.slice(
                  0,
                  500,
                )
              : `人工确认合并同机构同名学者：${item.primary_scholar.name}`,
          },
        }),
      ),
    )
    if (res) {
      if (!silent) {
        aiNotice.value = `已将「${item.secondary_scholar.name}」合并至「${item.primary_scholar.name}」，所有成果与别名已自动整合。`
      }
      aiCandidates.value = aiCandidates.value.filter((c) => candidateKey(c) !== key)
      return true
    }
    return false
  } catch (err) {
    aiActionError.value = err instanceof Error ? err.message : '学者合并失败（如存在认领冲突，请前往高级实体工具处理）'
    return false
  } finally {
    if (aiActingKey.value === key) aiActingKey.value = ''
  }
}

async function dismissCandidate(
  item: AiScholarCandidate,
  customReason?: string,
  silent = false,
): Promise<boolean> {
  const key = candidateKey(item)
  aiActingKey.value = key
  aiActionError.value = ''
  if (!silent) aiNotice.value = ''
  const verdict = aiVerdicts.value[key]
  const rawName = item.unlinked_contributions[0]?.raw_name
  try {
    const reasonText =
      customReason ??
      (verdict
        ? `确认不同人（AI 置信度 ${verdict.confidence}%）：${verdict.reasons[0] ?? ''}`.slice(0, 500)
        : '管理员确认为不同学者，永久排除')
    const res =
      item.pair_kind === 'scholar_merge' && item.secondary_scholar
        ? await dismissAiCandidate({
            pair_kind: 'scholar_merge',
            primary_scholar_id: item.primary_scholar.id,
            secondary_scholar_id: item.secondary_scholar.id,
            reason: reasonText,
          })
        : await dismissAiCandidate({
            pair_kind: 'contribution_link',
            primary_scholar_id: item.primary_scholar.id,
            organization_id: item.organization_id,
            raw_name: rawName ?? '',
            reason: reasonText,
          })
    if (res?.dismissed) {
      if (!silent) {
        aiNotice.value =
          item.pair_kind === 'scholar_merge'
            ? `已将「${item.primary_scholar.name}」与「${item.secondary_scholar?.name ?? ''}」标记为不同人，后续不再推荐合并。`
            : `已排除「${rawName ?? ''}」与「${item.primary_scholar.name}」的关联候选，后续不再弹出。`
      }
      aiCandidates.value = aiCandidates.value.filter((c) => candidateKey(c) !== key)
      return true
    }
    return false
  } catch (err) {
    aiActionError.value = err instanceof Error ? err.message : '排除记录写入失败'
    return false
  } finally {
    if (aiActingKey.value === key) aiActingKey.value = ''
  }
}

function verdictBadgeClass(verdict: AiDisambiguateResponse['verdict']): string {
  if (verdict === 'likely_same') return 'tag-success'
  if (verdict === 'different') return 'tag-danger'
  return 'tag-warn'
}

function verdictLabel(verdict: AiDisambiguateResponse['verdict']): string {
  if (verdict === 'likely_same') return 'AI 建议：同一人'
  if (verdict === 'different') return 'AI 建议：不同人'
  return 'AI 暂不确定，请人工判断'
}

// =====================================================================
// TAB 3: Structured Exception & Governance Review Cases (Zero Raw UUIDs)
// =====================================================================
const caseTypes = {
  possible_duplicate: '疑似重复成果',
  identity_unknown: '署名归属待定',
  identifier_conflict: '主标识冲突',
  governance: '学者治理异议',
  classification_unmapped: '学科分类未映射',
  field_missing: '核心字段缺失',
  source_format_changed: '来源格式变化',
}
const reasonLabels: Record<string, string> = {
  unresolved_contributor: '署名缺少稳定唯一标识，需确认归属哪位学者',
  author_mapping_conflict: '来源作者标识与已有学者映射存在冲突',
  weak_match: '标题与作者高度相似，疑似重复成果',
  missing_project_title: '源站未公开项目标题',
  invalid_project: '项目缺少标题或立项批准号等必填字段',
  missing_application_number: '缺少专利申请号',
  missing_approval_number: '缺少项目批准号',
  missing_doi: '缺少论文 DOI',
  missing_award_year: '缺少获奖年度',
  paper_date: '缺少论文发表日期',
  patent_date: '缺少专利日期',
  project_date: '缺少项目起止日期',
  award_date: '缺少获奖公告日期',
  classification_unmapped: '领域分类暂未映射到标准学科',
  source_format_changed: '上游数据源返回结构发生变化',
  identifier_conflict: '主标识（DOI / 专利号 / 批准号）冲突',
  field_missing: '核心元数据字段缺失',
}
const fieldNameLabels: Record<string, string> = {
  normalized_name: '标准化姓名',
  affiliations: '同期所属机构',
  coauthors: '共同合作者',
  topics: '研究主题',
  title: '题名',
  year: '年份',
}
const decisions: Record<Decision, string> = {
  link: '关联至候选对象',
  retain_separate: '保持独立（不关联）',
  correct: '采纳并应用修正',
  quarantine: '隔离来源记录',
  out_of_scope: '标为收录范围外',
  create: '创建新实体',
}

const caseType = ref<keyof typeof caseTypes | ''>('')
const severity = ref<Severity | ''>('')
const caseStatus = ref<'open' | 'resolved'>('open')
const review = ref<Review | null>(null)
const showAdvancedForm = ref(false)
const caseNotice = ref('')

const decision = ref<Decision>('retain_separate')
const targetType = ref<Target>('scholar')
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

const selfSubmitted = computed(
  () => review.value?.submitted_by != null && review.value.submitted_by === session.session?.account.id,
)
const availableDecisions = computed(() =>
  review.value?.proposal
    ? (['correct', 'retain_separate'] as Decision[])
    : (Object.keys(decisions) as Decision[]),
)

const page = useAdminPage<Review, { case_type?: string; severity?: Severity; status?: 'open' | 'resolved' }>(
  async (cursor, filters) =>
    expectData(
      await apiClient.GET('/admin/review-cases', {
        params: { query: { ...filters, cursor, page_size: 20 } },
      }),
    ),
)
const { rows: caseRows, nextCursor, pending: loadingCases, error: casesError } = page
const { pending: openingCase, error: openCaseError, run: runOpenCase } = useRequest()
const { pending: writingCase, error: writeCaseError, runWrite: runCaseWrite } = useMutation()

async function reloadCases() {
  await page.reload({
    case_type: caseType.value || undefined,
    severity: severity.value || undefined,
    status: caseStatus.value,
  })
  if (caseRows.value.length && (!review.value || !caseRows.value.some((r) => r.id === review.value?.id))) {
    void openCase(caseRows.value[0]!.id)
  } else if (!caseRows.value.length) {
    review.value = null
  }
}

function severityTagClass(level: string) {
  if (level === 'S1') return 'tag-danger'
  if (level === 'S2') return 'tag-warn'
  return 'tag-info'
}

function caseLabel(item: Review) {
  return caseTypes[item.case_type as keyof typeof caseTypes] ?? item.case_type
}

function formatReasonText(raw: string | null | undefined): string {
  if (!raw) return '需管理员核查确认'
  return raw
    .split(/[,，;\s]+/)
    .filter(Boolean)
    .map((token) => reasonLabels[token] ?? token)
    .join('；')
}

function formatFieldList(list: string[] | undefined): string {
  if (!list?.length) return '无'
  return list.map((k) => fieldNameLabels[k] ?? k).join('、')
}

function summaryHeadline(item: Review): string {
  const s = item.target_summary as ReviewSummary | null | undefined
  if (!s) return `${caseLabel(item)} · #${item.id.slice(0, 8)}`
  if (s.kind === 'contribution') {
    const role = roleCodeLabelsShort[s.role_code] ?? '署名'
    return `${s.raw_name}（${role}）`
  }
  if (s.kind === 'achievement') return s.title
  if (s.kind === 'scholar') return s.name
  return `${s.source_name} · ${s.source_record_key}`
}

function summarySubline(item: Review): string {
  const s = item.target_summary as ReviewSummary | null | undefined
  if (!s) return formatReasonText(item.quarantine_reason)
  if (s.kind === 'contribution') {
    const kind = achievementTypeLabelsShort[s.achievement_type] ?? s.achievement_type
    const yr = s.statistical_year ? ` (${s.statistical_year})` : ''
    return `${kind}${yr} · ${s.achievement_title}`
  }
  if (s.kind === 'achievement') {
    const kind = achievementTypeLabelsShort[s.achievement_type] ?? s.achievement_type
    return [kind, s.statistical_year ? `${s.statistical_year} 年` : null, s.organizations[0]].filter(Boolean).join(' · ')
  }
  if (s.kind === 'scholar') {
    return `学者档案 · 已关联 ${s.work_count} 项成果`
  }
  return formatReasonText(s.quarantine_reason ?? item.quarantine_reason)
}

function resetCaseForm(item: Review) {
  showAdvancedForm.value = false
  caseNotice.value = ''
  decision.value = item.proposal ? 'correct' : item.candidates.length ? 'link' : 'retain_separate'
  targetType.value = item.target_type === 'scholar' ? 'scholar' : 'achievement'
  targetId.value = item.target_id
  targetVersion.value = item.target_version ?? null
  linkTarget.value = item.candidates[0]?.target_id ?? ''
  selectedSources.value = [...item.source_record_ids]
  evidenceSource.value = item.source_record_ids[0] ?? ''
  evidenceUrl.value = ''
  evidenceNote.value = ''
  reason.value = ''
  specText.value = ''
  fields.value = [newPatch()]
}

async function openCase(id: string) {
  const res = await runOpenCase(async () =>
    expectData(await apiClient.GET('/review-cases/{case_id}', { params: { path: { case_id: id } } })),
  )
  if (res) {
    review.value = res
    resetCaseForm(res)
  }
}

function buildDefaultEvidence(item: Review, note: string): Schemas['Evidence'][] {
  if (item.source_record_ids.length) {
    return [
      {
        kind: 'source_record',
        source_record_id: item.source_record_ids[0]!,
        source_version: Math.max(1, item.source_record_version || 1),
        explanation: note,
      },
    ]
  }
  return [
    {
      kind: 'public_url',
      url: 'https://share.ubaa.top/',
      explanation: note,
    },
  ]
}

async function quickLinkCandidate(candidate: Review['candidates'][number]) {
  const item = review.value
  if (!item || item.status !== 'open') return
  caseNotice.value = ''
  const note = `管理员确认署名归属候选学者：${candidate.display_name}`
  const updated = await runCaseWrite(async (idemKey) =>
    expectData(
      await apiClient.POST('/admin/review-cases/{case_id}/resolve', {
        params: { path: { case_id: item.id }, header: { 'Idempotency-Key': idemKey } },
        body: {
          expected_version: item.version,
          decision: 'link',
          decision_payload: {
            decision: 'link',
            target_type: candidate.target_type,
            target_id: candidate.target_id,
            target_version: candidate.version,
          },
          evidence: buildDefaultEvidence(item, note),
          reason: note,
        },
      }),
    ),
  )
  if (updated) {
    caseNotice.value = `已将署名确认归属至「${candidate.display_name}」并结案。`
    await reloadCases()
  }
}

async function quickRetainSeparate() {
  const item = review.value
  if (!item || item.status !== 'open') return
  caseNotice.value = ''
  const note = '管理员核查后确认为独立个体，保持原状不关联'
  const expected_versions: Record<string, number> = {}
  for (const c of item.candidates) expected_versions[c.target_id] = c.version
  const updated = await runCaseWrite(async (idemKey) =>
    expectData(
      await apiClient.POST('/admin/review-cases/{case_id}/resolve', {
        params: { path: { case_id: item.id }, header: { 'Idempotency-Key': idemKey } },
        body: {
          expected_version: item.version,
          decision: 'retain_separate',
          decision_payload: {
            decision: 'retain_separate',
            candidate_ids: item.candidates.map((c) => c.target_id),
            expected_versions,
          },
          evidence: buildDefaultEvidence(item, note),
          reason: note,
        },
      }),
    ),
  )
  if (updated) {
    caseNotice.value = '已确认保持独立并关闭该复核单。'
    await reloadCases()
  }
}

async function quickApplyProposal() {
  const item = review.value
  if (!item || !item.proposal || item.status !== 'open' || item.target_version == null) return
  const targetVer = item.target_version
  caseNotice.value = ''
  const note = '管理员核验材料无误，采纳学者提交的治理修正方案'
  const updated = await runCaseWrite(async (idemKey) =>
    expectData(
      await apiClient.POST('/admin/review-cases/{case_id}/resolve', {
        params: { path: { case_id: item.id }, header: { 'Idempotency-Key': idemKey } },
        body: {
          expected_version: item.version,
          decision: 'correct',
          decision_payload: {
            decision: 'correct',
            target_type: item.target_type === 'scholar' ? 'scholar' : 'achievement',
            target_id: item.target_id,
            target_version: targetVer,
            governance_proposal: item.proposal!,
          },
          evidence: buildDefaultEvidence(item, note),
          reason: note,
        },
      }),
    ),
  )
  if (updated) {
    caseNotice.value = '已采纳并应用治理修正。'
    await reloadCases()
  }
}

function buildAdvancedPayload(item: Review): Payload {
  if (decision.value === 'link') {
    const picked = item.candidates.find((c) => c.target_id === linkTarget.value)
    if (!picked) throw new Error('请选择要关联的候选对象')
    return {
      decision: 'link',
      target_type: picked.target_type,
      target_id: picked.target_id,
      target_version: picked.version,
    }
  }
  if (decision.value === 'create') {
    const spec = parseJsonObject(specText.value, '新对象 JSON')
    return targetType.value === 'scholar'
      ? { decision: 'create', target_type: 'scholar', scholar_spec: spec as Schemas['ScholarSpec'] }
      : { decision: 'create', target_type: 'achievement', achievement_spec: spec as Schemas['AchievementSpec'] }
  }
  if (decision.value === 'retain_separate') {
    const versions: Record<string, number> = {}
    for (const c of item.candidates) versions[c.target_id] = c.version
    return { decision: 'retain_separate', candidate_ids: item.candidates.map((c) => c.target_id), expected_versions: versions }
  }
  if (decision.value === 'correct') {
    if (!new RegExp(`^${uuidPattern}$`).test(targetId.value.trim()) || targetVersion.value == null || targetVersion.value < 1) {
      throw new Error('请填写有效目标编号与版本')
    }
    return item.proposal
      ? {
          decision: 'correct',
          target_type: targetType.value,
          target_id: targetId.value.trim(),
          target_version: targetVersion.value,
          governance_proposal: item.proposal,
        }
      : {
          decision: 'correct',
          target_type: targetType.value,
          target_id: targetId.value.trim(),
          target_version: targetVersion.value,
          patch: buildPatch(fields.value),
        }
  }
  if (!selectedSources.value.length) throw new Error('请至少选择一条来源记录')
  return { decision: decision.value, source_record_ids: selectedSources.value }
}

async function resolveAdvanced() {
  const item = review.value
  if (!item) return
  caseNotice.value = ''
  const updated = await runCaseWrite(async (idemKey) => {
    const decision_payload = buildAdvancedPayload(item)
    const ev: Schemas['Evidence'][] = evidenceSource.value
      ? [
          {
            kind: 'source_record',
            source_record_id: evidenceSource.value,
            source_version: Math.max(1, item.source_record_version || 1),
            explanation: evidenceNote.value.trim() || reason.value.trim() || '管理员复核确认',
          },
        ]
      : evidenceUrl.value.trim()
        ? [publicEvidence(evidenceUrl.value, evidenceNote.value || reason.value || '公开参考依据')]
        : buildDefaultEvidence(item, reason.value.trim() || '管理员复核确认')
    return expectData(
      await apiClient.POST('/admin/review-cases/{case_id}/resolve', {
        params: { path: { case_id: item.id }, header: { 'Idempotency-Key': idemKey } },
        body: {
          expected_version: item.version,
          decision: decision_payload.decision,
          decision_payload,
          evidence: ev,
          reason: reason.value.trim() || '管理员复核处理完成',
        },
      }),
    )
  })
  if (updated) {
    caseNotice.value = '已保存复核决定并更新队列。'
    await reloadCases()
  }
}

onMounted(() => {
  void loadOrganizations()
  if (activeTab.value === 'cases') {
    void reloadCases()
  } else {
    void loadAiCandidates(activeTab.value)
  }
})
</script>

<template>
  <section class="console-stack">
    <!-- Unified Header -->
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex flex-wrap items-center gap-2.5">
        <Sparkles class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">AI 消歧与复核</h1>
        <span class="tag" :class="aiConfigured ? 'tag-success' : 'tag-info'">
          {{ aiConfigured ? `AI 就绪：${aiModelLabel ?? 'DeepSeek'}` : '规则召回模式' }}
        </span>
      </div>
      <RouterLink
        :to="{ name: 'console-admin-governance' }"
        class="btn-secondary btn-sm no-underline"
      >
        <Wrench class="h-3.5 w-3.5" />
        <span>高级实体工具</span>
      </RouterLink>
    </header>

    <!-- 3-Tab Business Navigation -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="inline-flex flex-wrap rounded-[var(--radius-md)] border border-hairline bg-surface p-1">
        <button
          type="button"
          :class="[
            'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors',
            activeTab === 'link' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink',
          ]"
          @click="switchTab('link')"
        >
          <Link2 class="h-3.5 w-3.5" />
          <span>专利/项目/获奖归属</span>
        </button>
        <button
          type="button"
          :class="[
            'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors',
            activeTab === 'merge' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink',
          ]"
          @click="switchTab('merge')"
        >
          <GitMerge class="h-3.5 w-3.5" />
          <span>同名学者去重</span>
        </button>
        <button
          type="button"
          :class="[
            'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors',
            activeTab === 'cases' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink',
          ]"
          @click="switchTab('cases')"
        >
          <AlertTriangle class="h-3.5 w-3.5" />
          <span>数据异常与异议</span>
        </button>
      </div>
    </div>

    <!-- =================================================================
         TAB 1 & TAB 2: AI Attribution & Same-Name Scholar Deduplication
         ================================================================= -->
    <section v-if="activeTab === 'link' || activeTab === 'merge'" class="console-card console-stack relative overflow-hidden">
      <LoadingBar :active="loadingAi || aiBatchRunning" />

      <!-- Toolbar -->
      <div class="flex flex-wrap items-center justify-between gap-2.5">
        <div class="flex flex-wrap items-center gap-2">
          <select
            v-model="selectedOrgId"
            class="field-select min-w-[180px]"
            aria-label="按机构筛选候选"
            @change="onOrgFilterChange"
          >
            <option value="">全部标准机构</option>
            <option v-for="org in organizations" :key="org.id" :value="org.id">
              {{ org.name }}
            </option>
          </select>

          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="loadingAi || aiBatchRunning || !aiCandidates.length"
            @click="batchJudgeVisible"
          >
            <Sparkles class="h-3.5 w-3.5" />
            <span>{{ aiBatchRunning ? aiBatchProgress || 'AI 批量研判中…' : 'AI 批量研判前 10 条' }}</span>
          </button>

          <button
            v-if="highConfidenceCount > 0"
            type="button"
            class="btn-primary btn-sm"
            :disabled="aiBatchRunning"
            @click="applyHighConfidenceAll"
          >
            <CheckCircle2 class="h-3.5 w-3.5" />
            <span>一键执行高置信建议（{{ highConfidenceCount }}）</span>
          </button>
        </div>

        <button
          type="button"
          class="btn-secondary btn-sm"
          :disabled="loadingAi || aiBatchRunning"
          @click="loadAiCandidates(activeTab)"
        >
          <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': loadingAi }" />
          <span>{{ loadingAi ? '扫描中…' : '刷新队列' }}</span>
        </button>
      </div>

      <p v-if="aiLoadError" class="console-error m-0" role="alert">{{ aiLoadError }}</p>
      <p v-if="aiActionError" class="console-error m-0" role="alert">{{ aiActionError }}</p>
      <p v-if="aiNotice" class="console-notice m-0" role="status">{{ aiNotice }}</p>

      <div v-if="loadingAi && !aiCandidates.length" class="py-8 text-center text-[13px] text-ink-muted">
        正在按机构与拼音规则扫描候选…
      </div>

      <EmptyState
        v-else-if="!aiCandidates.length"
        :title="activeTab === 'link' ? '当前筛选下没有待归属的跨源署名候选' : '当前筛选下没有待去重的同名学者候选'"
        :description="
          activeTab === 'link'
            ? '所有命中拼音规则的专利、项目与获奖署名已处理完毕或已排除，可切换机构查看。'
            : '同机构同名学者候选已处理或已排除，可切换机构查看。'
        "
      />

      <div v-else class="space-y-3">
        <article
          v-for="item in aiCandidates"
          :key="candidateKey(item)"
          class="rounded-[var(--radius-md)] border border-hairline bg-canvas p-4 space-y-3"
        >
          <!-- Card Header -->
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2 text-[12.5px]">
              <span class="tag" :class="item.pair_kind === 'contribution_link' ? 'tag-info' : 'tag-brand'">
                {{ item.pair_kind === 'contribution_link' ? '跨源署名归属' : '同名学者合并' }}
              </span>
              <span class="font-semibold text-ink">{{ item.organization_name }}</span>
              <span class="text-ink-secondary">· {{ formatMatchReason(item.match_reason) }}</span>
              <span class="tag tag-neutral tabular-nums">规则匹配 {{ formatRuleScore(item.rule_score) }}</span>
              <span
                v-if="item.pair_kind === 'contribution_link' && item.unlinked_count > 0"
                class="tag tag-warn tabular-nums"
              >
                待归属 {{ item.unlinked_count }} 项成果
              </span>
            </div>
            <button
              type="button"
              class="btn-secondary btn-sm"
              :disabled="aiJudgingKey === candidateKey(item) || aiBatchRunning"
              @click="judgeCandidate(item)"
            >
              <Sparkles class="h-3.5 w-3.5" />
              <span>{{ aiJudgingKey === candidateKey(item) ? '研判中…' : aiVerdicts[candidateKey(item)] ? '重新 AI 研判' : 'AI 语义研判' }}</span>
            </button>
          </div>

          <!-- Side-by-Side Comparison -->
          <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
            <!-- Left: Primary Scholar -->
            <div class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3.5 space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[11.5px] font-semibold text-brand">
                  {{ item.pair_kind === 'contribution_link' ? '目标学者（已有档案）' : '保留主学者' }}
                </span>
                <RouterLink :to="`/scholars/${item.primary_scholar.id}`" target="_blank" class="inline-flex items-center gap-1 text-[11.5px]">
                  <span>查看门户</span>
                  <ExternalLink class="h-3 w-3" />
                </RouterLink>
              </div>
              <div class="flex flex-wrap items-baseline gap-2">
                <span class="text-[15px] font-semibold text-ink">{{ item.primary_scholar.name }}</span>
                <span v-if="item.primary_scholar.aliases?.length" class="text-[12px] text-ink-muted">
                  ({{ item.primary_scholar.aliases.slice(0, 3).join(' / ') }})
                </span>
              </div>
              <div class="text-[12px] text-ink-secondary tabular-nums">
                已关联 {{ item.primary_scholar.work_count }} 项成果
              </div>
              <ul v-if="item.primary_scholar.sample_titles.length" class="m-0 pl-4 text-[12px] text-ink-muted space-y-0.5">
                <li v-for="(t, i) in item.primary_scholar.sample_titles" :key="i" class="truncate" :title="t">{{ t }}</li>
              </ul>
            </div>

            <!-- Right: Secondary Scholar (merge) -->
            <div
              v-if="item.pair_kind === 'scholar_merge' && item.secondary_scholar"
              class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3.5 space-y-1.5"
            >
              <div class="flex items-center justify-between gap-2">
                <span class="text-[11.5px] font-semibold text-sem-warn">待并入学者</span>
                <RouterLink :to="`/scholars/${item.secondary_scholar.id}`" target="_blank" class="inline-flex items-center gap-1 text-[11.5px]">
                  <span>查看门户</span>
                  <ExternalLink class="h-3 w-3" />
                </RouterLink>
              </div>
              <div class="flex flex-wrap items-baseline gap-2">
                <span class="text-[15px] font-semibold text-ink">{{ item.secondary_scholar.name }}</span>
                <span v-if="item.secondary_scholar.aliases?.length" class="text-[12px] text-ink-muted">
                  ({{ item.secondary_scholar.aliases.slice(0, 3).join(' / ') }})
                </span>
              </div>
              <div class="text-[12px] text-ink-secondary tabular-nums">
                已关联 {{ item.secondary_scholar.work_count }} 项成果
              </div>
              <ul v-if="item.secondary_scholar.sample_titles.length" class="m-0 pl-4 text-[12px] text-ink-muted space-y-0.5">
                <li v-for="(t, i) in item.secondary_scholar.sample_titles" :key="i" class="truncate" :title="t">{{ t }}</li>
              </ul>
            </div>

            <!-- Right: Unlinked Patent/Project/Award Cluster -->
            <div v-else class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3.5 space-y-2">
              <div class="flex flex-wrap items-center justify-between gap-1 text-[12px]">
                <span class="font-semibold text-ink">
                  待归属署名：「{{ item.unlinked_contributions[0]?.raw_name ?? '—' }}」
                </span>
                <span class="text-[11.5px] text-ink-muted tabular-nums">
                  已选 {{ (aiSelectedContribs[candidateKey(item)] ?? []).length }} / 样本 {{ item.unlinked_contributions.length }}（总计 {{ item.unlinked_count }}）
                </span>
              </div>
              <div class="max-h-44 overflow-y-auto divide-y divide-hairline rounded border border-hairline bg-canvas/60">
                <label
                  v-for="c in item.unlinked_contributions"
                  :key="c.contribution_id"
                  class="flex cursor-pointer items-start gap-2 px-2.5 py-1.5 text-[12px]"
                >
                  <input
                    type="checkbox"
                    class="mt-0.5 accent-brand"
                    :checked="(aiSelectedContribs[candidateKey(item)] ?? []).includes(c.contribution_id)"
                    @change="toggleContribSelection(candidateKey(item), c.contribution_id)"
                  />
                  <span class="min-w-0 flex-1">
                    <RouterLink
                      :to="`/works/${c.achievement_id}`"
                      target="_blank"
                      class="block truncate font-medium text-ink no-underline hover:text-brand hover:underline"
                      :title="c.achievement_title"
                    >
                      {{ c.achievement_title }}
                    </RouterLink>
                    <span class="block text-[11px] text-ink-muted">
                      {{ achievementTypeLabelsShort[c.achievement_type] ?? c.achievement_type }} ·
                      {{ roleCodeLabelsShort[c.role_code] ?? c.role_code }} ·
                      {{ c.statistical_year ? `${c.statistical_year} 年` : '年份未知' }}
                    </span>
                  </span>
                </label>
              </div>
            </div>
          </div>

          <!-- AI Verdict Card -->
          <div
            v-if="aiVerdicts[candidateKey(item)]"
            class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3 space-y-1.5 text-[12.5px]"
          >
            <div class="flex flex-wrap items-center gap-2">
              <span class="tag" :class="verdictBadgeClass(aiVerdicts[candidateKey(item)]!.verdict)">
                {{ verdictLabel(aiVerdicts[candidateKey(item)]!.verdict) }}
              </span>
              <strong class="text-ink tabular-nums">置信度 {{ aiVerdicts[candidateKey(item)]!.confidence }}%</strong>
              <span v-if="aiVerdicts[candidateKey(item)]!.recommended_name" class="text-ink-secondary">
                建议规范名：<strong>{{ aiVerdicts[candidateKey(item)]!.recommended_name }}</strong>
              </span>
              <span
                v-if="aiVerdicts[candidateKey(item)]!.signals.shared_coauthors.length"
                class="tag tag-neutral"
              >
                共享合作者 {{ aiVerdicts[candidateKey(item)]!.signals.shared_coauthors.length }} 人
              </span>
              <span
                v-if="aiVerdicts[candidateKey(item)]!.signals.shared_topics.length"
                class="tag tag-neutral"
              >
                共享主题 {{ aiVerdicts[candidateKey(item)]!.signals.shared_topics.length }} 项
              </span>
            </div>
            <ul v-if="aiVerdicts[candidateKey(item)]!.reasons.length" class="m-0 pl-4 text-ink-secondary space-y-0.5">
              <li v-for="(r, idx) in aiVerdicts[candidateKey(item)]!.reasons" :key="idx">{{ r }}</li>
            </ul>
            <p v-if="aiVerdicts[candidateKey(item)]!.notice" class="m-0 text-[11.5px] text-ink-muted">
              {{ aiVerdicts[candidateKey(item)]!.notice }}
            </p>
          </div>

          <!-- In-place Closed-Loop Action Bar -->
          <div class="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-hairline/70">
            <div class="flex flex-wrap items-center gap-2">
              <template v-if="aiVerdicts[candidateKey(item)]?.verdict === 'different'">
                <button
                  type="button"
                  class="btn-primary btn-sm"
                  :disabled="aiActingKey === candidateKey(item) || aiBatchRunning"
                  @click="dismissCandidate(item)"
                >
                  <Ban class="h-3.5 w-3.5" />
                  <span>{{ aiActingKey === candidateKey(item) ? '处理中…' : '确认不同人（永久排除）' }}</span>
                </button>
                <button
                  v-if="item.pair_kind === 'contribution_link'"
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="aiActingKey === candidateKey(item) || aiBatchRunning"
                  @click="confirmLinkCandidate(item)"
                >
                  <Link2 class="h-3.5 w-3.5" />
                  <span>仍归属此人</span>
                </button>
                <button
                  v-else
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="aiActingKey === candidateKey(item) || aiBatchRunning"
                  @click="confirmMergeCandidate(item)"
                >
                  <GitMerge class="h-3.5 w-3.5" />
                  <span>仍执行合并</span>
                </button>
              </template>

              <template v-else>
                <button
                  v-if="item.pair_kind === 'contribution_link'"
                  type="button"
                  class="btn-primary btn-sm"
                  :disabled="aiActingKey === candidateKey(item) || aiBatchRunning"
                  @click="confirmLinkCandidate(item)"
                >
                  <Check class="h-3.5 w-3.5" />
                  <span>{{ aiActingKey === candidateKey(item) ? '归属中…' : '确认为同一人（立即归属并同步中文名）' }}</span>
                </button>
                <button
                  v-else
                  type="button"
                  class="btn-primary btn-sm"
                  :disabled="aiActingKey === candidateKey(item) || aiBatchRunning"
                  @click="confirmMergeCandidate(item)"
                >
                  <GitMerge class="h-3.5 w-3.5" />
                  <span>{{ aiActingKey === candidateKey(item) ? '合并中…' : '确认为同一人（原地立即合并）' }}</span>
                </button>

                <button
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="aiActingKey === candidateKey(item) || aiBatchRunning"
                  @click="dismissCandidate(item)"
                >
                  <Ban class="h-3.5 w-3.5" />
                  <span>确认为不同人（永久排除）</span>
                </button>
              </template>
            </div>

            <RouterLink
              v-if="item.pair_kind === 'scholar_merge'"
              :to="{
                name: 'console-admin-governance',
                query: { action: 'merge', target_type: 'scholar', target_id: item.primary_scholar.id },
              }"
              class="text-[12px] text-ink-muted no-underline hover:text-brand"
            >
              高级并排合并 →
            </RouterLink>
          </div>
        </article>
      </div>
    </section>

    <!-- =================================================================
         TAB 3: Exception & Governance Review Queue (Human-Readable Cards)
         ================================================================= -->
    <template v-else>
      <section class="console-card relative overflow-hidden">
        <LoadingBar :active="loadingCases || openingCase" />
        <form class="console-filter-bar" @submit.prevent="reloadCases">
          <label>
            问题类型
            <select v-model="caseType" class="field-select" @change="reloadCases">
              <option value="">全部类型</option>
              <option v-for="(label, key) in caseTypes" :key="key" :value="key">{{ label }}</option>
            </select>
          </label>
          <label>
            优先级
            <select v-model="severity" class="field-select" @change="reloadCases">
              <option value="">全部</option>
              <option value="S1">S1 · 高优先</option>
              <option value="S2">S2 · 中优先</option>
              <option value="S3">S3 · 低优先</option>
            </select>
          </label>
          <label>
            状态
            <select v-model="caseStatus" class="field-select" @change="reloadCases">
              <option value="open">待处理</option>
              <option value="resolved">已处理</option>
            </select>
          </label>
          <div class="console-actions">
            <button type="button" class="btn-secondary btn-sm" :disabled="loadingCases" @click="reloadCases">
              <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': loadingCases }" />
              <span>刷新</span>
            </button>
          </div>
        </form>
        <p v-if="casesError" class="console-error mt-2 mb-0" role="alert">{{ casesError }}</p>
      </section>

      <div class="grid grid-cols-1 gap-4 xl:grid-cols-[360px_minmax(0,1fr)] items-start">
        <!-- Left Master List (Zero Raw UUIDs) -->
        <aside class="console-card p-0 overflow-hidden">
          <div class="flex items-center justify-between border-b border-hairline px-3.5 py-2.5 text-[12.5px] font-medium text-ink-secondary">
            <span>{{ caseStatus === 'open' ? '待核查工单' : '已处理工单' }}（{{ caseRows.length }}）</span>
            <span v-if="loadingCases" class="text-[11.5px] text-ink-muted">加载中…</span>
          </div>

          <div v-if="!loadingCases && !caseRows.length" class="p-4">
            <EmptyState
              title="当前队列已清空"
              description="没有需要人工介入的数据异常或治理异议。"
            />
          </div>

          <ul v-else class="m-0 list-none divide-y divide-hairline p-0 max-h-[680px] overflow-y-auto">
            <li
              v-for="item in caseRows"
              :key="item.id"
              class="cursor-pointer px-3.5 py-3 transition-colors"
              :class="review?.id === item.id ? 'bg-brand-soft/45' : 'hover:bg-canvas'"
              @click="openCase(item.id)"
            >
              <div class="flex items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="tag" :class="severityTagClass(item.severity)">{{ item.severity }}</span>
                  <span class="text-[12px] font-medium text-ink-secondary">{{ caseLabel(item) }}</span>
                </div>
                <span class="text-[11px] text-ink-muted tabular-nums">{{ showDate(item.created_at) }}</span>
              </div>
              <div class="mt-1 truncate text-[13.5px] font-semibold text-ink">
                {{ summaryHeadline(item) }}
              </div>
              <div class="mt-0.5 truncate text-[12px] text-ink-muted">
                {{ summarySubline(item) }}
              </div>
              <div v-if="item.candidates.length" class="mt-1.5 text-[11.5px] text-brand font-medium">
                系统找到 {{ item.candidates.length }} 位候选对象
              </div>
            </li>
          </ul>

          <div v-if="nextCursor" class="border-t border-hairline p-2.5 text-center">
            <button type="button" class="btn-secondary btn-sm w-full" :disabled="loadingCases" @click="page.more">
              加载更多
            </button>
          </div>
        </aside>

        <!-- Right Detail Workspace -->
        <section class="console-card console-stack">
          <p v-if="openCaseError" class="console-error m-0" role="alert">{{ openCaseError }}</p>
          <p v-if="writeCaseError" class="console-error m-0" role="alert">{{ writeCaseError }}</p>
          <p v-if="caseNotice" class="console-notice m-0" role="status">{{ caseNotice }}</p>

          <EmptyState
            v-if="!review && !openingCase"
            title="选择左侧工单查看详情"
            description="选中后可直接核对所属成果、候选学者并一键处理。"
          />

          <template v-else-if="review">
            <div class="flex flex-wrap items-start justify-between gap-2 border-b border-hairline pb-3">
              <div>
                <div class="flex flex-wrap items-center gap-2">
                  <span class="tag" :class="severityTagClass(review.severity)">{{ review.severity }}</span>
                  <h2 class="m-0 text-[16px] font-semibold text-ink">{{ caseLabel(review) }}</h2>
                  <span class="tag" :class="review.status === 'open' ? 'tag-warn' : 'tag-success'">
                    {{ review.status === 'open' ? '待处理' : '已处理' }}
                  </span>
                </div>
                <p class="mt-1 mb-0 text-[12.5px] text-ink-secondary">
                  {{ formatReasonText(review.quarantine_reason) }}
                </p>
              </div>
              <button type="button" class="btn-secondary btn-sm" :disabled="openingCase" @click="openCase(review.id)">
                <RefreshCw class="h-3.5 w-3.5" />
                <span>刷新</span>
              </button>
            </div>

            <!-- Human-Readable Target Summary Card -->
            <div v-if="review.target_summary" class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 space-y-2">
              <template v-if="review.target_summary.kind === 'contribution'">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <span class="text-[11.5px] font-semibold text-brand">待确认归属的成果署名</span>
                  <RouterLink
                    :to="`/works/${review.target_summary.achievement_id}`"
                    target="_blank"
                    class="inline-flex items-center gap-1 text-[12px] text-brand no-underline hover:underline"
                  >
                    <span>查看原成果</span>
                    <ExternalLink class="h-3 w-3" />
                  </RouterLink>
                </div>
                <div class="flex flex-wrap items-baseline gap-2">
                  <span class="text-[16px] font-semibold text-ink">{{ review.target_summary.raw_name }}</span>
                  <span class="tag tag-neutral">{{ roleCodeLabelsShort[review.target_summary.role_code] ?? review.target_summary.role_code }}</span>
                  <span v-if="review.target_summary.raw_affiliation" class="text-[12.5px] text-ink-secondary">
                    署名单位：{{ review.target_summary.raw_affiliation }}
                  </span>
                </div>
                <div class="text-[13px] text-ink">
                  <span class="font-medium text-ink-secondary">所属成果：</span>
                  <RouterLink :to="`/works/${review.target_summary.achievement_id}`" target="_blank" class="text-ink hover:text-brand">
                    {{ review.target_summary.achievement_title }}
                  </RouterLink>
                </div>
                <div class="flex flex-wrap items-center gap-2 text-[12px] text-ink-muted">
                  <span>{{ achievementTypeLabelsShort[review.target_summary.achievement_type] ?? review.target_summary.achievement_type }}</span>
                  <span v-if="review.target_summary.statistical_year">· {{ review.target_summary.statistical_year }} 年</span>
                  <span v-if="review.target_summary.organizations.length">· {{ review.target_summary.organizations.slice(0, 3).join('、') }}</span>
                </div>
              </template>

              <template v-else-if="review.target_summary.kind === 'achievement'">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-[11.5px] font-semibold text-brand">关联成果</span>
                  <RouterLink :to="`/works/${review.target_id}`" target="_blank" class="inline-flex items-center gap-1 text-[12px]">
                    <span>打开详情</span>
                    <ExternalLink class="h-3 w-3" />
                  </RouterLink>
                </div>
                <div class="text-[15px] font-semibold text-ink">{{ review.target_summary.title }}</div>
                <div class="text-[12px] text-ink-secondary">
                  {{ achievementTypeLabelsShort[review.target_summary.achievement_type] ?? review.target_summary.achievement_type }}
                  <span v-if="review.target_summary.statistical_year"> · {{ review.target_summary.statistical_year }} 年</span>
                  <span v-if="review.target_summary.organizations.length"> · {{ review.target_summary.organizations.slice(0, 3).join('、') }}</span>
                </div>
              </template>

              <template v-else-if="review.target_summary.kind === 'scholar'">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-[11.5px] font-semibold text-brand">关联学者</span>
                  <RouterLink :to="`/scholars/${review.target_id}`" target="_blank" class="inline-flex items-center gap-1 text-[12px]">
                    <span>打开门户</span>
                    <ExternalLink class="h-3 w-3" />
                  </RouterLink>
                </div>
                <div class="text-[15px] font-semibold text-ink">{{ review.target_summary.name }}</div>
                <div class="text-[12px] text-ink-secondary">
                  已关联 {{ review.target_summary.work_count }} 项成果
                  <span v-if="review.target_summary.aliases.length"> · 别名：{{ review.target_summary.aliases.join(' / ') }}</span>
                </div>
              </template>

              <template v-else>
                <div class="text-[11.5px] font-semibold text-brand">来源记录</div>
                <div class="text-[14px] font-semibold text-ink">{{ review.target_summary.source_name }}</div>
                <div class="text-[12px] text-ink-secondary break-all">
                  记录标识：{{ review.target_summary.source_record_key }}
                </div>
                <a
                  v-if="review.target_summary.source_url"
                  :href="review.target_summary.source_url"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="inline-flex items-center gap-1 text-[12px]"
                >
                  <span>查看原始来源</span>
                  <ExternalLink class="h-3 w-3" />
                </a>
              </template>
            </div>

            <!-- Governance Proposal (if submitted by scholar) -->
            <div v-if="review.proposal" class="rounded-[var(--radius-sm)] border border-brand/30 bg-brand-soft/20 p-3.5 space-y-2">
              <div class="flex items-center justify-between gap-2">
                <strong class="text-[13px] text-ink">学者提交的修正建议</strong>
                <button
                  v-if="review.status === 'open' && !selfSubmitted"
                  type="button"
                  class="btn-primary btn-sm"
                  :disabled="writingCase"
                  @click="quickApplyProposal"
                >
                  <Check class="h-3.5 w-3.5" />
                  <span>一键采纳修正</span>
                </button>
              </div>
              <p v-if="review.reason" class="m-0 text-[12.5px] text-ink-secondary">申请说明：{{ review.reason }}</p>
              <ReviewMaterials :materials="review.evidence" />
            </div>

            <!-- Enriched Candidate Comparison Cards (Expanded by default!) -->
            <div v-if="review.candidates.length" class="space-y-2.5">
              <div class="flex items-center justify-between">
                <strong class="text-[13px] text-ink">系统召回的候选对象（{{ review.candidates.length }}）</strong>
              </div>
              <div class="grid grid-cols-1 gap-2.5 md:grid-cols-2">
                <div
                  v-for="(candidate, idx) in review.candidates"
                  :key="candidate.target_id"
                  class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3.5 flex flex-col justify-between gap-2.5"
                >
                  <div class="space-y-1.5">
                    <div class="flex items-center justify-between gap-2">
                      <span class="text-[11.5px] font-semibold text-brand">候选 #{{ idx + 1 }}</span>
                      <RouterLink
                        :to="candidate.target_type === 'scholar' ? `/scholars/${candidate.target_id}` : `/works/${candidate.target_id}`"
                        target="_blank"
                        class="inline-flex items-center gap-1 text-[11.5px]"
                      >
                        <span>查看门户</span>
                        <ExternalLink class="h-3 w-3" />
                      </RouterLink>
                    </div>
                    <div class="text-[14.5px] font-semibold text-ink">{{ candidate.display_name }}</div>
                    <div class="flex flex-wrap gap-x-3 gap-y-0.5 text-[12px] text-ink-secondary">
                      <span v-if="candidate.work_count != null">已关联 {{ candidate.work_count }} 项成果</span>
                      <span v-if="candidate.organizations?.length">{{ candidate.organizations.join('、') }}</span>
                    </div>
                    <ul v-if="candidate.sample_titles?.length" class="m-0 pl-4 text-[11.5px] text-ink-muted space-y-0.5">
                      <li v-for="(t, i) in candidate.sample_titles" :key="i" class="truncate" :title="t">{{ t }}</li>
                    </ul>
                    <div class="pt-1 text-[11.5px] text-ink-muted">
                      <span>命中特征：{{ formatFieldList(candidate.matched_fields) }}</span>
                      <span v-if="candidate.conflicting_fields.length" class="ml-2 text-sem-warn">
                        冲突：{{ formatFieldList(candidate.conflicting_fields) }}
                      </span>
                    </div>
                  </div>

                  <button
                    v-if="review.status === 'open' && !selfSubmitted && review.target_type === 'contribution'"
                    type="button"
                    class="btn-primary btn-sm w-full"
                    :disabled="writingCase"
                    @click="quickLinkCandidate(candidate)"
                  >
                    <Check class="h-3.5 w-3.5" />
                    <span>确认为此人（立即关联）</span>
                  </button>
                </div>
              </div>
            </div>

            <!-- Resolved Status Banner -->
            <div v-if="review.status !== 'open'" class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3 text-[12.5px] text-ink-secondary">
              <strong>处理结论：</strong>{{ review.decision ? decisions[review.decision as Decision] ?? review.decision : '已处理' }}
              <span v-if="review.reason"> · {{ review.reason }}</span>
            </div>

            <!-- Quick One-Click Bar + Collapsible Advanced Decision Form -->
            <template v-else>
              <p v-if="selfSubmitted" class="console-error m-0" role="alert">
                此工单由您本人提交或涉及您已认领的学者，按回避规则需由其他管理员复核。
              </p>
              <div v-else class="space-y-3 border-t border-hairline pt-3">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      class="btn-secondary btn-sm"
                      :disabled="writingCase"
                      @click="quickRetainSeparate"
                    >
                      <X class="h-3.5 w-3.5" />
                      <span>都不是 / 保持独立并结案</span>
                    </button>
                  </div>
                  <button
                    type="button"
                    class="inline-flex items-center gap-1 border-0 bg-transparent p-0 text-[12px] text-ink-muted hover:text-brand cursor-pointer"
                    @click="showAdvancedForm = !showAdvancedForm"
                  >
                    <span>{{ showAdvancedForm ? '收起高级决策表单' : '展开高级决策表单（隔离/覆写/新建）' }}</span>
                    <ChevronUp v-if="showAdvancedForm" class="h-3.5 w-3.5" />
                    <ChevronDown v-else class="h-3.5 w-3.5" />
                  </button>
                </div>

                <form
                  v-if="showAdvancedForm"
                  class="console-form rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5"
                  @submit.prevent="resolveAdvanced"
                >
                  <div class="console-grid">
                    <label>
                      决定
                      <select v-model="decision" class="field-select">
                        <option v-for="option in availableDecisions" :key="option" :value="option">
                          {{ decisions[option] }}
                        </option>
                      </select>
                    </label>
                    <label v-if="decision === 'link'">
                      候选对象
                      <select v-model="linkTarget" class="field-select" required>
                        <option value="" disabled>选择候选</option>
                        <option v-for="c in review.candidates" :key="c.target_id" :value="c.target_id">
                          {{ c.display_name }}（v{{ c.version }}）
                        </option>
                      </select>
                    </label>
                    <label v-if="decision === 'create' || decision === 'correct'">
                      目标类型
                      <select v-model="targetType" class="field-select">
                        <option value="achievement">成果</option>
                        <option value="scholar">学者</option>
                      </select>
                    </label>
                  </div>

                  <div v-if="decision === 'correct'" class="console-grid">
                    <label>
                      目标编号
                      <input v-model="targetId" class="field-input" required :pattern="uuidPattern" />
                    </label>
                    <label>
                      目标版本
                      <input v-model.number="targetVersion" class="field-input" type="number" min="1" required />
                    </label>
                  </div>
                  <PatchFields v-if="decision === 'correct' && !review.proposal" v-model="fields" :target="targetType" />
                  <label v-if="decision === 'create'">
                    新对象规格（JSON）
                    <textarea v-model="specText" class="field-textarea" rows="4" required />
                  </label>
                  <div v-if="decision === 'quarantine' || decision === 'out_of_scope'" class="console-grid">
                    <label v-for="src in review.source_record_ids" :key="src" class="flex items-center gap-2">
                      <input v-model="selectedSources" type="checkbox" :value="src" />
                      <span class="font-mono text-[12px]">{{ src }}</span>
                    </label>
                  </div>

                  <label>
                    处理理由
                    <textarea v-model="reason" class="field-textarea" rows="2" placeholder="选填，简述核查依据" />
                  </label>

                  <div class="console-actions">
                    <button class="btn-primary btn-sm" :disabled="writingCase">
                      {{ writingCase ? '提交中…' : '提交高级决定' }}
                    </button>
                  </div>
                </form>
              </div>
            </template>
          </template>
        </section>
      </div>
    </template>
  </section>
</template>
