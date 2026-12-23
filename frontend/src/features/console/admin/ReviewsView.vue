<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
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

const session = useConsoleSession()
const caseTypes = {
  field_missing: '字段缺失', identity_unknown: '身份不明', identifier_conflict: '主标识冲突', possible_duplicate: '疑似重复',
  classification_unmapped: '分类未映射', source_format_changed: '来源格式变化', governance: '治理异议',
}
const decisions: Record<Decision, string> = {
  link: '关联已有对象', create: '创建新对象', retain_separate: '保留原状或分别保留',
  correct: '应用修正', quarantine: '隔离来源记录', out_of_scope: '标为范围外',
}
const caseType = ref<keyof typeof caseTypes | ''>('')
const severity = ref<Severity | ''>('')
const review = ref<Review | null>(null)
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

async function openCase(id: string) {
  if (review.value?.id !== id) review.value = null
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
      <h1>复核队列</h1>
      <p>对照来源、候选对象与冲突字段，提交带证据的复核决定。</p>
    </header>
    <section class="console-card console-stack">
      <form class="console-form" @submit.prevent="reload">
        <div class="console-grid">
          <label>问题类型<select v-model="caseType"><option value="">全部类型</option><option v-for="(label, key) in caseTypes" :key="key" :value="key">{{ label }}</option></select></label>
          <label>严重度<select v-model="severity"><option value="">全部严重度</option><option>S1</option><option>S2</option><option>S3</option></select></label>
        </div>
        <div class="console-actions"><button :disabled="pending">查询复核队列</button></div>
      </form>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status">正在加载复核队列…</p>
      <p v-else-if="!rows.length" class="console-muted">暂无符合条件的复核单。</p>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>严重度</th><th>问题类型</th><th>对象 ID</th><th>状态</th><th>创建时间</th><th>操作</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td><span class="console-badge">{{ item.severity }}</span></td><td>{{ caseLabel(item) }}</td><td>{{ item.target_id }}</td>
            <td>{{ item.status === 'open' ? '待处理' : '已处理' }}</td><td>{{ showDate(item.created_at) }}</td>
            <td><button class="console-secondary" :disabled="opening || writing" @click="openCase(item.id)">查看</button></td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
      <p v-if="openError" class="console-error" role="alert">{{ openError }}</p>
    </section>
    <section v-if="review" class="console-card console-stack">
      <div class="console-actions">
        <h2>{{ caseLabel(review) }} · 复核单</h2>
        <button class="console-secondary" :disabled="opening || writing" @click="openCase(review.id)">刷新详情</button>
      </div>
      <p>{{ review.id }} · 案件版本 {{ review.version }} · 来源记录版本 {{ review.source_record_version }}</p>
      <p v-if="review.quarantine_reason">隔离原因 · {{ review.quarantine_reason }}</p>
      <p v-if="review.source_record_ids.length">来源记录 · {{ review.source_record_ids.join('、') }}</p>
      <p v-if="self" class="console-error" role="status">该复核单由当前账号提交，请交由另一位管理员处理。</p>
      <p v-if="review.reason">处理理由 · {{ review.reason }}</p>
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
