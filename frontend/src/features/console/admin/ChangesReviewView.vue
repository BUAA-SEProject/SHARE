<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from 'vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'
import { buildPatch, newPatch } from './admin-editors'
import PatchFields from './PatchFields.vue'
import ReviewMaterials from './ReviewMaterials.vue'

type RecordType = 'submission' | 'correction'
type ChangeItem = Schemas['Resp_Submission'] | Schemas['Resp_Correction']
type Privacy = Schemas['Resp_PrivacyRequest']
const states: Record<string, string> = {
  draft: '草稿', submitted: '待审核', needs_changes: '待修改', approved: '已通过', rejected: '已驳回', withdrawn: '已撤回',
}
const privacyTypes: Record<string, string> = { hide_portal: '隐藏门户', correct_profile: '更正公开资料', other: '其他异议' }
const session = useConsoleSession()
const recordType = ref<RecordType>('submission')
const status = ref('submitted')
const activeRecordType = ref<RecordType>('submission')
const record = ref<ChangeItem | null>(null)
const decision = ref<'approve' | 'reject' | 'request_changes'>('request_changes')
const reason = ref('')
const notice = ref('')
const self = computed(() => record.value?.submitter_id === session.session?.account.id)
const privacyId = ref('')
const privacy = ref<Privacy | null>(null)
const privacyDecision = ref<'approve' | 'reject'>('reject')
const privacyReason = ref('')
const privacyNotice = ref('')
const patchFields = ref([newPatch()])
const detailEl = ref<HTMLElement | null>(null)
const needsPatch = computed(() => privacy.value?.type === 'correct_profile' && privacyDecision.value === 'approve')
const ownPortal = computed(() => session.session?.active_bindings.some((binding) => binding.scholar_id === privacy.value?.scholar_id))

const page = useAdminPage<ChangeItem, { record_type: RecordType; status?: string }>(async (cursor, filters) => {
  const result = expectData(await apiClient.GET('/change-requests', {
    params: { query: { ...filters, cursor, page_size: 20 } },
  }))
  activeRecordType.value = filters.record_type
  return result
})
const { rows, nextCursor, pending, error } = page
const { pending: opening, error: openError, run } = useRequest()
const { pending: writing, error: writeError, runWrite } = useMutation()
const { pending: openingPrivacy, error: privacyError, run: runPrivacy } = useRequest()
const { pending: writingPrivacy, error: privacyWriteError, runWrite: runPrivacyWrite } = useMutation()

function reload() {
  return page.reload({ record_type: recordType.value, status: status.value || undefined })
}
onMounted(reload)

function recordTitle(item: ChangeItem) {
  if ('achievement_spec' in item) return typeof item.achievement_spec.title === 'string' ? item.achievement_spec.title : item.id
  return item.target_id
}

async function openRecord(id: string, type: RecordType) {
  if (record.value?.id !== id) record.value = null
  const result = await run(async () => expectData(await apiClient.GET('/change-requests/{record_type}/{record_id}', {
    params: { path: { record_type: type, record_id: id } },
  })))
  if (result) {
    record.value = result.record
    reason.value = ''
    notice.value = ''
    decision.value = 'request_changes'
    void nextTick(() => detailEl.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }))
  }
}

async function decide() {
  const current = record.value
  if (!current || self.value || current.status !== 'submitted') return
  const body = { expected_version: current.version, decision: decision.value, reason: reason.value.trim() }
  const result = await runWrite<ChangeItem>(async (key) => {
    const header = { 'Idempotency-Key': key }
    if ('target_version' in current) {
      return expectData(await apiClient.POST('/admin/corrections/{correction_id}/decision', {
        params: { path: { correction_id: current.id }, header },
        body: { ...body, target_version: current.target_version },
      }))
    }
    return expectData(await apiClient.POST('/admin/submissions/{submission_id}/decision', {
      params: { path: { submission_id: current.id }, header }, body,
    }))
  })
  if (result) {
    record.value = result
    notice.value = '审核决定已保存。'
    await reload()
  }
}

async function openPrivacy() {
  privacyNotice.value = ''
  if (privacy.value?.id !== privacyId.value) privacy.value = null
  const result = await runPrivacy(async () => expectData(await apiClient.GET('/privacy-requests/{privacy_request_id}', {
    params: { path: { privacy_request_id: privacyId.value } },
  })))
  if (result) {
    privacy.value = result
    privacyDecision.value = 'reject'
    privacyReason.value = ''
    patchFields.value = [newPatch()]
  }
}

async function decidePrivacy() {
  const current = privacy.value
  if (!current || ownPortal.value || current.status !== 'submitted') return
  const result = await runPrivacyWrite(async (key) => expectData(await apiClient.POST('/admin/privacy-requests/{privacy_request_id}/decision', {
    params: { path: { privacy_request_id: current.id }, header: { 'Idempotency-Key': key } },
    body: {
      expected_version: current.version, decision: privacyDecision.value, reason: privacyReason.value.trim(),
      ...(needsPatch.value ? { patch: buildPatch(patchFields.value) } : {}),
    },
  })))
  if (result) {
    privacy.value = result
    privacyNotice.value = '异议处理决定已保存。'
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <div class="console-heading-copy">
        <h1>补录、更正与隐私</h1>
        <p>审核科研人员提交的成果补录与信息更正申请，并按单号处理涉及学者门户的隐私异议。</p>
      </div>
    </header>
    <section class="console-card console-stack">
      <h2>补录与更正队列</h2>
      <form class="console-filter-bar" @submit.prevent="reload">
        <label>申请类型<select v-model="recordType"><option value="submission">成果补录</option><option value="correction">信息更正</option></select></label>
        <label>状态<select v-model="status"><option value="">全部状态</option><option v-for="(label, value) in states" :key="value" :value="value">{{ label }}</option></select></label>
        <div class="console-actions"><button :disabled="pending">查询申请</button></div>
      </form>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载申请…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>暂无符合条件的申请</strong>
        <p class="console-muted">当前状态筛选下没有待处理的{{ recordType === 'submission' ? '成果补录' : '信息更正' }}单据。</p>
      </div>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>目标</th><th>申请人</th><th>状态</th><th>时间</th><th>操作</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td><strong>{{ recordTitle(item) }}</strong></td>
            <td class="console-mono">{{ item.submitter_id }}</td>
            <td><span class="console-badge" :class="item.status === 'submitted' ? 'console-badge--warning' : item.status === 'approved' ? 'console-badge--success' : 'console-badge--muted'">{{ states[item.status] ?? item.status }}</span></td>
            <td>{{ showDate(item.updated_at) }}</td>
            <td><button class="console-secondary" :disabled="opening || writing" @click="openRecord(item.id, activeRecordType)">查看</button></td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
      <p v-if="openError" class="console-error" role="alert">{{ openError }}</p>
    </section>
    <section v-if="record" ref="detailEl" class="console-card console-stack">
      <div class="console-section-heading">
        <h2>{{ 'target_version' in record ? '更正详情' : '补录详情' }}</h2>
        <div class="console-actions">
          <button class="console-secondary" :disabled="opening || writing" @click="openRecord(record.id, 'target_version' in record ? 'correction' : 'submission')">刷新详情</button>
          <button type="button" class="console-secondary" @click="record = null">关闭</button>
        </div>
      </div>
      <p class="console-mono">{{ record.id }} · 当前版本 {{ record.version }} · {{ states[record.status] ?? record.status }}</p>
      <p v-if="'target_version' in record">目标 {{ record.target_id }} · 版本 {{ record.target_version }}</p>
      <p v-if="record.reason">处理理由 · {{ record.reason }}</p>
      <p v-if="self" class="console-error" role="status">该申请由当前账号提交，请交由另一位管理员审核。</p>
      <details>
        <summary>查看申请的结构化内容</summary>
        <pre>{{ JSON.stringify('target_version' in record ? record.patch : record.achievement_spec, null, 2) }}</pre>
      </details>
      <ReviewMaterials :materials="record.materials" />
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
      <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
      <form v-if="!self && record.status === 'submitted'" class="console-form" @submit.prevent="decide">
        <label>审核决定<select v-model="decision"><option value="request_changes">要求修改</option><option value="approve">通过</option><option value="reject">驳回</option></select></label>
        <label>理由<textarea v-model.trim="reason" required maxlength="1000"></textarea></label>
        <div class="console-actions"><button :disabled="writing || opening">保存审核决定</button></div>
      </form>
    </section>
    <section class="console-card console-stack">
      <div class="console-heading-copy">
        <h2>隐私异议</h2>
        <p class="console-muted">出于隐私最小化原则，异议单不批量暴露个人信息；请输入站内通知或邮件中的异议单号 UUID 调阅审核。</p>
      </div>
      <form class="console-filter-bar" @submit.prevent="openPrivacy">
        <label class="console-filter-grow">异议单号<input v-model.trim="privacyId" :pattern="uuidPattern" required placeholder="输入隐私异议单号 UUID"></label>
        <div class="console-actions"><button :disabled="openingPrivacy || writingPrivacy">查看异议</button></div>
      </form>
      <p v-if="privacyError" class="console-error" role="alert">{{ privacyError }}</p>
      <template v-if="privacy">
        <p>{{ privacyTypes[privacy.type] ?? privacy.type }} · {{ states[privacy.status] ?? privacy.status }} · 版本 {{ privacy.version }}</p>
        <p>门户 {{ privacy.scholar_id }} · {{ showDate(privacy.created_at) }}</p>
        <p v-if="privacy.reason">理由 · {{ privacy.reason }}</p>
        <ReviewMaterials :materials="privacy.materials" />
        <p v-if="ownPortal" class="console-error" role="status">当前账号绑定了该门户，请交由另一位管理员处理。</p>
        <p v-if="privacyNotice" class="console-notice" role="status">{{ privacyNotice }}</p>
        <p v-if="privacyWriteError" class="console-error" role="alert">{{ privacyWriteError }}</p>
        <form v-if="privacy.status === 'submitted' && !ownPortal" class="console-form" @submit.prevent="decidePrivacy">
          <label>审核决定<select v-model="privacyDecision"><option value="reject">驳回</option><option value="approve">批准</option></select></label>
          <PatchFields v-if="needsPatch" v-model="patchFields" target="scholar" />
          <label>审核理由<textarea v-model.trim="privacyReason" required maxlength="1000"></textarea></label>
          <div class="console-actions"><button :disabled="writingPrivacy || openingPrivacy">保存隐私异议决定</button></div>
        </form>
      </template>
    </section>
  </section>
</template>

<style scoped>
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
