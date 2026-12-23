<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { localDateInput, showDate, useAdminPage, type Schemas } from './admin-data'
import ReviewMaterials from './ReviewMaterials.vue'

type Claim = Schemas['Resp_ClaimApplication']
type Decision = 'approve' | 'reject' | 'request_supplement'
const states: Record<string, string> = {
  submitted: '已提交', verifying: '验证中', needs_supplement: '待补充', pending_review: '待审核',
  approved: '已通过', rejected: '已驳回', withdrawn: '已撤回',
}
const proofLabels: Record<string, string> = {
  unverified: '未验证', verified: '已验证', expired: '已过期', failed: '验证失败', manual_verified: '人工验证通过',
}
const channels: Record<string, string> = { email: '机构邮箱', orcid: 'ORCID', manual: '人工核验' }
const contactMethods = {
  institution_public_email: '机构公开邮箱', institution_public_phone: '机构公开电话', public_institution_confirmation: '机构公开确认',
}
const session = useConsoleSession()
const claimStatus = ref('')
const claim = ref<Claim | null>(null)
const decision = ref<Decision>('request_supplement')
const decisionReason = ref('')
const contactMethod = ref<keyof typeof contactMethods>('institution_public_email')
const sourceUrl = ref('')
const checkedAt = ref(localDateInput(Date.now()))
const proofNote = ref('')
const notice = ref('')
const detailEl = ref<HTMLElement | null>(null)

function claimBadgeClass(status: string) {
  if (status === 'approved' || status === '已通过') return 'console-badge--success'
  if (status === 'rejected' || status === '已驳回') return 'console-badge--danger'
  if (status === 'pending_review' || status === 'needs_supplement' || status === '待审核' || status === '待补充') {
    return 'console-badge--warning'
  }
  return 'console-badge--muted'
}

const self = computed(() => claim.value?.account_id === session.session?.account.id)
const canReview = computed(() => claim.value && !self.value && ['pending_review', '待审核'].includes(claim.value.claim_status))
const proofExpired = ref(false)
const proofDeadline = computed(() => {
  const current = claim.value
  if (!canReview.value || !current?.proof_expires_at || !['verified', 'manual_verified'].includes(current.control_status)) {
    return NaN
  }
  return Date.parse(current.proof_expires_at)
})
const canApprove = computed(() => Number.isFinite(proofDeadline.value) && !proofExpired.value && !claim.value?.ownership_conflict)
const canRecordManual = computed(() => {
  const current = claim.value
  return current && session.isAdmin && !self.value && current.control_channel === 'manual'
    && current.materials.length > 0 && current.materials.length <= 5
    && ['submitted', 'verifying', 'needs_supplement', '已提交', '验证中', '待补充'].includes(current.claim_status)
})
const page = useAdminPage<Claim, string>(async (cursor, status) => expectData(await apiClient.GET('/claims', {
  params: { query: { cursor, page_size: 20, claim_status: status || undefined } },
})))
const { rows, nextCursor, pending, error } = page
const { pending: opening, error: openError, run } = useRequest()
const { pending: writing, error: writeError, runWrite } = useMutation()
const { pending: verifying, error: verifyError, runWrite: runManual } = useMutation()
onMounted(() => page.reload(claimStatus.value))

function expireProof() {
  if (!claim.value || proofExpired.value) return
  proofExpired.value = true
  if (!opening.value && !writing.value) void openClaim(claim.value.id, true)
}

// A repeated response with the same expired proof must not trigger a refresh loop.
watch([() => claim.value?.id, proofDeadline], ([id, deadline], _, onCleanup) => {
  proofExpired.value = false
  if (!id || !Number.isFinite(deadline)) return
  let timer: number
  function checkDeadline() {
    window.clearTimeout(timer)
    const remaining = deadline - Date.now()
    if (remaining <= 0) expireProof()
    else timer = window.setTimeout(checkDeadline, Math.min(remaining, 2_147_483_647))
  }
  checkDeadline()
  document.addEventListener('visibilitychange', checkDeadline)
  onCleanup(() => {
    window.clearTimeout(timer)
    document.removeEventListener('visibilitychange', checkDeadline)
  })
})

async function openClaim(id: string, afterExpiry = false) {
  if (claim.value?.id !== id) claim.value = null
  notice.value = ''
  const result = await run(async () => expectData(await apiClient.GET('/claims/{claim_id}', {
    params: { path: { claim_id: id } },
  })))
  if (result?.id === id) {
    claim.value = result
    if (afterExpiry) {
      // Keep the reviewer’s draft. An expired approval must never turn into another decision.
      notice.value = '原控制证明已过期，请核对最新申请状态。'
      await page.reload(claimStatus.value)
      return
    }
    decision.value = 'request_supplement'
    decisionReason.value = ''
    sourceUrl.value = ''
    checkedAt.value = localDateInput(Date.now())
    proofNote.value = ''
    void nextTick(() => detailEl.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }))
  }
}

async function decide() {
  const current = claim.value
  if (!current || !canReview.value || opening.value || writing.value) return
  if (decision.value === 'approve') {
    if (proofDeadline.value <= Date.now()) expireProof()
    if (!canApprove.value) return
  }
  notice.value = ''
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/claims/{claim_id}/decision', {
    params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
    body: { expected_version: current.version, decision: decision.value, reason: decisionReason.value.trim() },
  })))
  if (result) {
    claim.value = result
    decisionReason.value = ''
    notice.value = '审核决定已保存。'
    await page.reload(claimStatus.value)
  }
}

async function verifyManually() {
  const current = claim.value
  if (!current || !canRecordManual.value) return
  notice.value = ''
  const result = await runManual(async (key) => expectData(await apiClient.POST('/claims/{claim_id}/manual-control-evidence', {
    params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
    body: {
      expected_version: current.version, evidence_version: current.evidence_version,
      contact_method: contactMethod.value, public_source_url: sourceUrl.value.trim(),
      checked_at: new Date(checkedAt.value).toISOString(), note: proofNote.value.trim(),
    },
  })))
  if (result) {
    claim.value = result
    notice.value = '核验记录已保存，申请仍须独立审核。'
    await page.reload(claimStatus.value)
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <div class="console-heading-copy">
        <h1>门户认领审核</h1>
        <p>检查公开材料、核验结果和门户归属后作出审核决定。</p>
      </div>
    </header>
    <section class="console-card console-stack">
      <form class="console-filter-bar" @submit.prevent="page.reload(claimStatus)">
        <label>申请状态
          <select v-model="claimStatus"><option value="">全部状态</option><option v-for="(label, state) in states" :key="state" :value="state">{{ label }}</option></select>
        </label>
        <div class="console-actions"><button :disabled="pending">查询申请</button></div>
      </form>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载申请…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>暂无符合条件的认领申请</strong>
        <p class="console-muted">当科研人员提交门户认领申请后，将自动出现在此处供独立审核。</p>
      </div>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>申请 ID</th><th>门户 ID</th><th>状态</th><th>提交时间</th><th>操作</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td class="console-mono">{{ item.id }}</td><td class="console-mono">{{ item.scholar_id }}</td>
            <td>
              <span class="console-badge" :class="claimBadgeClass(item.claim_status)">{{ states[item.claim_status] ?? item.claim_status }}</span>
              <span v-if="item.ownership_conflict" class="console-badge console-badge--danger" style="margin-left: 0.35rem">归属冲突</span>
            </td>
            <td>{{ showDate(item.created_at) }}</td>
            <td><button class="console-secondary" :disabled="opening || writing || verifying" @click="openClaim(item.id)">查看</button></td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
      <p v-if="openError" class="console-error" role="alert">{{ openError }}</p>
    </section>

    <section v-if="claim" ref="detailEl" class="console-card console-stack">
      <div class="console-section-heading">
        <h2>申请详情</h2>
        <div class="console-actions">
          <button class="console-secondary" :disabled="opening || writing || verifying" @click="openClaim(claim.id)">刷新详情</button>
          <button type="button" class="console-secondary" @click="claim = null">关闭</button>
        </div>
      </div>
      <p>{{ claim.id }} · 申请版本 {{ claim.version }} · 材料版本 {{ claim.evidence_version }}</p>
      <p>申请人 {{ claim.account_id }} · 门户 <RouterLink :to="'/scholars/' + claim.scholar_id">{{ claim.scholar_id }}</RouterLink></p>
      <p>{{ states[claim.claim_status] ?? claim.claim_status }} · {{ channels[claim.control_channel] ?? claim.control_channel }} · {{ proofLabels[claim.control_status] ?? claim.control_status }}</p>
      <p v-if="claim.proof_expires_at">证明到期 {{ showDate(claim.proof_expires_at) }}</p>
      <p v-if="proofExpired && !notice" class="console-notice" role="status">控制证明已过期，无法通过审核。</p>
      <p v-if="claim.reason">已有审核理由 · {{ claim.reason }}</p>
      <p v-if="claim.multi_portal_reason" class="console-notice">多门户说明 · {{ claim.multi_portal_reason }}。如确认是同一公开身份的重复实体，应要求补充材料并走学者合并流程。</p>
      <p v-if="claim.ownership_conflict" class="console-error" role="status">存在门户归属冲突，请先核对相关归属再处理批准。</p>
      <p v-if="self" class="console-error" role="status">该申请由当前账号提交，须由另一位符合资格的管理员处理。</p>
      <ReviewMaterials :materials="claim.materials" />
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
      <p v-if="verifyError || writeError" class="console-error" role="alert">{{ verifyError || writeError }}</p>
      <form v-if="canRecordManual" class="console-form" @submit.prevent="verifyManually">
        <h3>登记人工核验</h3>
        <div class="console-grid">
          <label>联系渠道<select v-model="contactMethod"><option v-for="(label, value) in contactMethods" :key="value" :value="value">{{ label }}</option></select></label>
          <label>核验时间<input v-model="checkedAt" type="datetime-local" :max="localDateInput(Date.now())" required></label>
          <label>公开来源 HTTPS 链接<input v-model.trim="sourceUrl" type="url" pattern="https://.+" maxlength="2048" required></label>
          <label>核验说明<textarea v-model.trim="proofNote" required maxlength="1000"></textarea></label>
        </div>
        <div class="console-actions"><button :disabled="verifying || opening">保存核验记录</button></div>
      </form>
      <form v-if="canReview" class="console-form" @submit.prevent="decide">
        <h3>审核决定</h3>
        <label>决定
          <select v-model="decision">
            <option value="request_supplement">要求补充材料</option>
            <option value="approve" :disabled="!canApprove">通过</option>
            <option value="reject">驳回</option>
          </select>
        </label>
        <label>理由<textarea v-model.trim="decisionReason" required maxlength="1000"></textarea></label>
        <div class="console-actions"><button :disabled="writing || opening || (decision === 'approve' && !canApprove)">提交审核决定</button></div>
      </form>
    </section>
  </section>
</template>
