<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'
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
  field_missing: '字段缺失', identity_unknown: '身份不明', identifier_conflict: '主标识冲突', possible_duplicate: '疑似重复',
  classification_unmapped: '分类未映射', source_format_changed: '来源格式变化', governance: '治理异议',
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
  link: '关联已有对象', create: '创建新对象', retain_separate: '保留原状或分别保留',
  correct: '应用修正', quarantine: '隔离来源记录', out_of_scope: '标为范围外',
}
const caseType = ref<keyof typeof caseTypes | ''>('')
const severity = ref<Severity | ''>('')
const review = ref<Review | null>(null)
const targetPreview = ref<TargetPreview | null>(null)
const loadingPreview = ref(false)
const detailEl = ref<HTMLElement | null>(null)

function severityBadgeClass(level: string) {
  if (level === 'S1') return 'console-badge--danger'
  if (level === 'S2') return 'console-badge--warning'
  return 'console-badge--info'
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
const self = computed(() => review.value?.submitted_by != null && review.value.submitted_by === session.session?.account.id)
const availableDecisions = computed(() => review.value?.proposal
  ? (['correct', 'retain_separate'] as Decision[])
  : (Object.keys(decisions) as Decision[]))

const page = useAdminPage<Review, { case_type?: string; severity?: Severity }>(async (cursor, filters) => expectData(await apiClient.GET('/admin/review-cases', {
  params: { query: { ...filters, cursor, page_size: 20 } },
})))
const { rows, nextCursor, pending, error } = page
const { pending: opening, error: openError, run } = useRequest()
const { pending: writing, error: writeError, runWrite } = useMutation()

function reload() {
  return page.reload({ case_type: caseType.value || undefined, severity: severity.value || undefined })
}
onMounted(reload)

function caseLabel(item: Review) {
  return caseTypes[item.case_type as keyof typeof caseTypes] ?? item.case_type
}

const publicPreviewCaseTypes = new Set(['classification_unmapped', 'governance', 'possible_duplicate'])

async function loadTargetPreview(item: Review) {
  targetPreview.value = null
  // 仅对已发布公开类别（分类未映射/治理异议/疑似重复）拉取公开快照，避免对隔离来源记录发出必然 404 的请求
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
        const typeMap: Record<string, string> = { paper: '论文', patent: '专利', project: '项目', award: '获奖' }
        const orgs = a.organization_relations.map((o) => o.name).filter(Boolean).slice(0, 3)
        targetPreview.value = {
          kind: 'achievement',
          id: a.id,
          title: a.title,
          subtitle: a.authors_display.length ? `署名：${a.authors_display.slice(0, 6).join('、')}` : '未提供作者署名',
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
  const result = await run(async () => expectData(await apiClient.GET('/review-cases/{case_id}', {
    params: { path: { case_id: id } },
  })))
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
  await nextTick()
  window.requestAnimationFrame(() => {
    detailEl.value?.scrollIntoView({ behavior: 'smooth', block: 'start' })
  })
}

function makeDecision(current: Review): Payload {
  switch (decision.value) {
    case 'link': {
      const candidate = current.candidates.find((item) => item.target_id === linkTarget.value)
      if (!candidate) throw new Error('请选择本案候选对象。')
      return { decision: 'link', target_type: candidate.target_type, target_id: candidate.target_id, target_version: candidate.version }
    }
    case 'create': {
      const spec = parseJsonObject(specText.value, '对象规范')
      return targetType.value === 'scholar'
        ? { decision: 'create', target_type: 'scholar', scholar_spec: spec as Schemas['ScholarSpec'] }
        : { decision: 'create', target_type: 'achievement', achievement_spec: spec as Schemas['AchievementSpec'] }
    }
    case 'retain_separate': {
      const versions = new Map<string, number>()
      if (!current.proposal) {
        for (const candidate of current.candidates) versions.set(candidate.target_id, candidate.version)
      }
      if (current.target_version && current.target_version > 0) versions.set(current.target_id, current.target_version)
      if (!versions.size) throw new Error('当前案件没有可用的对象版本，请选择其他决定。')
      return { decision: 'retain_separate', candidate_ids: [...versions.keys()], expected_versions: Object.fromEntries(versions) }
    }
    case 'correct': {
      if (current.proposal) {
        if (!current.target_version || !['achievement', 'scholar'].includes(current.target_type)) throw new Error('案件缺少可核对的目标版本。')
        return {
          decision: 'correct', target_type: current.target_type as Target, target_id: current.target_id,
          target_version: current.target_version, governance_proposal: current.proposal,
        }
      }
      if (!targetVersion.value || targetVersion.value < 1) throw new Error('请输入当前目标版本。')
      return { decision: 'correct', target_type: targetType.value, target_id: targetId.value, target_version: targetVersion.value, patch: buildPatch(fields.value) }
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
      ? { kind: 'source_record', source_record_id: evidenceSource.value, source_version: current.source_record_version, explanation: evidenceNote.value.trim() }
      : publicEvidence(evidenceUrl.value, evidenceNote.value)
    return expectData(await apiClient.POST('/admin/review-cases/{case_id}/resolve', {
      params: { path: { case_id: current.id }, header: { 'Idempotency-Key': key } },
      body: {
        expected_version: current.version, decision: payload.decision,
        decision_payload: payload, evidence: [evidence], reason: reason.value.trim(),
      },
    }))
  })
  if (result) {
    review.value = result
    notice.value = '复核决定已保存。'
    await reload()
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <div class="console-heading-copy">
        <h1>复核队列</h1>
        <p>对照目标对象、来源证据、候选对象与冲突字段，提交带证据的复核决定。</p>
      </div>
    </header>
    <section class="console-card console-stack">
      <form class="console-filter-bar" @submit.prevent="reload">
        <label>问题类型<select v-model="caseType"><option value="">全部类型</option><option v-for="(label, key) in caseTypes" :key="key" :value="key">{{ label }}</option></select></label>
        <label>严重度<select v-model="severity"><option value="">全部严重度</option><option>S1</option><option>S2</option><option>S3</option></select></label>
        <div class="console-actions"><button :disabled="pending">查询复核队列</button></div>
      </form>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载复核队列…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>暂无符合条件的复核单</strong>
        <p class="console-muted">当数据清洗、去重消歧或字段校验发现异常时，复核单将自动进入队列。</p>
      </div>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>严重度</th><th>问题类型</th><th>对象类型</th><th>对象 ID</th><th>状态</th><th>创建时间</th><th>操作</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td><span class="console-badge" :class="severityBadgeClass(item.severity)">{{ item.severity }}</span></td>
            <td><strong>{{ caseLabel(item) }}</strong></td>
            <td>{{ targetTypeLabel(item.target_type) }}</td>
            <td class="console-mono" :title="item.target_id">{{ item.target_id.slice(0, 8) }}…</td>
            <td><span class="console-badge" :class="item.status === 'open' ? 'console-badge--warning' : 'console-badge--success'">{{ item.status === 'open' ? '待处理' : '已处理' }}</span></td>
            <td>{{ showDate(item.created_at) }}</td>
            <td><button class="console-secondary" :disabled="opening || writing" @click="openCase(item.id)">查看</button></td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
      <p v-if="openError" class="console-error" role="alert">{{ openError }}</p>
    </section>
    <section v-if="review" ref="detailEl" class="console-card console-stack">
      <div class="console-section-heading">
        <div class="console-heading-copy">
          <h2>{{ caseLabel(review) }} · 复核单</h2>
          <p class="console-mono">{{ review.id }} · 案件版本 {{ review.version }} · 来源记录版本 {{ review.source_record_version }}</p>
        </div>
        <div class="console-actions">
          <span class="console-badge" :class="severityBadgeClass(review.severity)">{{ review.severity }}</span>
          <button class="console-secondary" :disabled="opening || writing" @click="openCase(review.id)">刷新详情</button>
          <button type="button" class="console-secondary" @click="review = null">关闭</button>
        </div>
      </div>

      <div class="console-card console-card--soft console-stack" style="padding: 0.9rem 1rem">
        <div class="console-section-heading" style="align-items: center">
          <h3>目标对象上下文</h3>
          <RouterLink v-if="targetPreview" class="console-pill-link" :to="targetPreview.publicPath" target="_blank">
            在新窗口查看公开页 ↗
          </RouterLink>
        </div>
        <p v-if="loadingPreview" class="console-muted" role="status">正在读取目标对象详情…</p>
        <template v-else-if="targetPreview">
          <strong>{{ targetPreview.title }}</strong>
          <p class="console-muted">{{ targetPreview.subtitle }}</p>
          <div class="console-actions">
            <span v-for="tag in targetPreview.meta" :key="tag" class="console-badge console-badge--muted">{{ tag }}</span>
          </div>
        </template>
        <p v-else class="console-muted">
          目标对象（{{ targetTypeLabel(review.target_type) }} · <span class="console-mono">{{ review.target_id }}</span>）尚未公开或处于待发布/隔离状态，请结合下方触发原因与来源记录核查。
        </p>
      </div>

      <p v-if="review.quarantine_reason" class="console-warning">
        <strong>触发/隔离原因：</strong>{{ formatReasonText(review.quarantine_reason) }}
        <span v-if="formatReasonText(review.quarantine_reason) !== review.quarantine_reason" class="console-muted console-mono">（{{ review.quarantine_reason }}）</span>
      </p>
      <p v-if="review.source_record_ids.length" class="console-muted">
        涉及来源记录：<span class="console-mono">{{ review.source_record_ids.join('、') }}</span>
      </p>
      <p v-if="self" class="console-error" role="status">该复核单由当前账号提交，请交由另一位管理员处理。</p>
      <p v-if="review.reason" class="console-notice">
        <strong>问题/处理说明：</strong>{{ formatReasonText(review.reason) }}
      </p>
      <ReviewMaterials :materials="review.evidence" />
      <div v-if="review.candidates.length" class="console-stack">
        <h3>候选对象</h3>
        <details v-for="candidate in review.candidates" :key="candidate.target_id">
          <summary>{{ candidate.display_name }} · 版本 {{ candidate.version }}</summary>
          <p>{{ candidate.target_id }}</p>
          <p>匹配字段 · {{ candidate.matched_fields.join('、') || '—' }}</p>
          <p>冲突字段 · {{ candidate.conflicting_fields.join('、') || '—' }}</p>
          <ReviewMaterials :materials="candidate.evidence" />
        </details>
      </div>
      <details v-if="review.proposal">
        <summary>查看发起人原始结构化提案</summary>
        <pre>{{ JSON.stringify(review.proposal, null, 2) }}</pre>
      </details>
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
      <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
      <form v-if="review.status === 'open' && !self" class="console-form" @submit.prevent="resolve">
        <h3>处理复核单</h3>
        <label>决定<select v-model="decision"><option v-for="item in availableDecisions" :key="item" :value="item">{{ decisions[item] }}</option></select></label>
        <label v-if="decision === 'link'">关联候选
          <select v-model="linkTarget" required><option value="" disabled>选择候选</option><option v-for="candidate in review.candidates" :key="candidate.target_id" :value="candidate.target_id">{{ candidate.display_name }} · {{ candidate.target_id }}</option></select>
        </label>
        <label v-if="decision === 'create' || (decision === 'correct' && !review.proposal)">目标类型
          <select v-model="targetType"><option value="achievement">成果</option><option value="scholar">学者</option></select>
        </label>
        <label v-if="decision === 'create'">对象规范（{{ targetType === 'scholar' ? 'ScholarSpec' : 'AchievementSpec' }} JSON）
          <textarea v-model="specText" required rows="5" spellcheck="false"></textarea>
        </label>
        <template v-if="decision === 'correct' && !review.proposal">
          <div class="console-grid">
            <label>目标 ID<input v-model.trim="targetId" required :pattern="uuidPattern"></label>
            <label>目标版本<input v-model.number="targetVersion" type="number" min="1" required></label>
          </div>
          <PatchFields v-model="fields" :target="targetType" />
        </template>
        <p v-if="decision === 'correct' && review.proposal" class="console-muted">批准时应用上方原始提案及目标版本。需要提出其他修正时另建复核单。</p>
        <fieldset v-if="decision === 'quarantine' || decision === 'out_of_scope'">
          <legend>涉及的来源记录</legend>
          <label v-for="id in review.source_record_ids" :key="id"><input v-model="selectedSources" type="checkbox" :value="id"> {{ id }}</label>
        </fieldset>
        <div class="console-grid">
          <label v-if="review.source_record_version > 0 && review.source_record_ids.length">证据来源记录
            <select v-model="evidenceSource"><option value="">使用公开链接</option><option v-for="id in review.source_record_ids" :key="id" :value="id">{{ id }}</option></select>
          </label>
          <label v-if="!evidenceSource">公开证据 HTTPS 链接<input v-model.trim="evidenceUrl" type="url" pattern="https://.+" maxlength="2048" required></label>
          <label>证据说明<input v-model.trim="evidenceNote" maxlength="1000" required></label>
        </div>
        <label>处理理由<textarea v-model.trim="reason" maxlength="1000" required></textarea></label>
        <div class="console-actions"><button :disabled="writing || opening">保存复核决定</button></div>
      </form>
    </section>
  </section>
</template>

<style scoped>
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
