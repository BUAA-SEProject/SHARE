<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { apiClient, buildOrcidStartUrl } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, mockEnabled, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import ClaimMaterials from './ClaimMaterials.vue'
import {
  availableChannels, channelLabel, claimStatusLabel, claimStatuses, cleanedMaterials, controlStatuses,
  materialDraft, validMaterials, type Channel, type Claim, type Material,
} from './claims'

type Challenge = components['schemas']['Resp_ChallengeView']

const route = useRoute()
const router = useRouter()
const account = useConsoleSession()
const { pending: loading, error: loadError, run } = useRequest()
const { pending, error, runWrite } = useMutation()
const claimId = computed(() => String(route.params.claim_id ?? ''))
const claim = ref<Claim | null>(null)
const channels = computed(() => availableChannels(account.capabilities))
const controlChannel = ref<Channel | ''>('')
const email = ref('')
const code = ref('')
const materials = ref<Material[]>([])
const challenge = ref<Challenge | null>(null)
const supplementing = ref(false)
const confirmWithdrawal = ref(false)
const formError = ref('')
const notice = ref('')
const retryAt = ref(0)
const now = ref(Date.now())
let reloadPending = false
const timer = window.setInterval(() => { now.value = Date.now() }, 1000)
onUnmounted(() => window.clearInterval(timer))

const owned = computed(() => !!claim.value && claim.value.account_id === account.session?.account.id)
const canVerify = computed(() => owned.value && !!claim.value && ['submitted', 'verifying', 'needs_supplement'].includes(claim.value.claim_status))
const canWithdraw = computed(() => canVerify.value || (owned.value && claim.value?.claim_status === 'pending_review'))
const canSupplement = computed(() => owned.value && !!claim.value && ['needs_supplement', 'pending_review'].includes(claim.value.claim_status))
const activeChannel = computed(() => channels.value.some(({ value }) => value === claim.value?.control_channel))
const provedExpired = computed(() => claim.value?.claim_status === 'pending_review' && !!claim.value.proof_expires_at
  && Date.parse(claim.value.proof_expires_at) <= now.value)
const retryIn = computed(() => Math.max(0, Math.ceil((retryAt.value - now.value) / 1000)))
const usableChallenge = computed(() => challenge.value && Date.parse(challenge.value.expires_at) > now.value)
const orcidReturned = computed(() => route.query.orcid === 'completed')

function setClaim(next: Claim) {
  if (next.id !== claimId.value) return
  if (claim.value && claim.value.evidence_version !== next.evidence_version) {
    challenge.value = null
    retryAt.value = 0
    code.value = ''
  }
  claim.value = next
}

async function loadClaim() {
  if (loading.value) {
    reloadPending = true
    return
  }
  const id = claimId.value
  if (!id) return
  const next = await run(async () => expectData(await apiClient.GET('/claims/{claim_id}', {
    params: { path: { claim_id: id } },
  })))
  if (next) setClaim(next)
  if (reloadPending) {
    reloadPending = false
    await loadClaim()
  }
}

watch([claimId, orcidReturned], ([id], old) => {
  if (id !== old?.[0]) {
    claim.value = null
    challenge.value = null
    retryAt.value = 0
    email.value = ''
    code.value = ''
    notice.value = ''
    formError.value = ''
    supplementing.value = false
    confirmWithdrawal.value = false
  }
  void loadClaim()
}, { immediate: true })

watch(provedExpired, (expired) => { if (expired) void loadClaim() })

function editMaterials(current: Claim) {
  const supported = channels.value.find(({ value }) => value === current.control_channel)
  controlChannel.value = supported?.value ?? channels.value[0]?.value ?? ''
  materials.value = materialDraft(current.materials)
  formError.value = ''
  supplementing.value = true
}

async function sendCode(current: Claim) {
  notice.value = ''
  formError.value = ''
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/claims/{claim_id}/email-challenges', {
    params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
    body: { email: email.value.trim(), evidence_version: current.evidence_version },
  })))
  if (result && current.id === claimId.value) {
    challenge.value = result
    code.value = ''
    retryAt.value = Date.now() + result.retry_after_seconds * 1000
    notice.value = `验证码已发送。有效期至 ${new Date(result.expires_at).toLocaleString('zh-CN')}。`
    await loadClaim()
  }
}

async function verifyCode(current: Claim) {
  if (!challenge.value || !usableChallenge.value || !code.value.trim()) return
  const verification = { challenge_id: challenge.value.challenge_id, code: code.value.trim(), evidence_version: current.evidence_version }
  notice.value = ''
  formError.value = ''
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/claims/{claim_id}/email-verifications', {
    params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
    body: verification,
  })))
  code.value = ''
  if (result && current.id === claimId.value) {
    challenge.value = null
    setClaim(result)
    notice.value = '邮箱验证结果已更新。'
  }
}

async function navigateOrcid(current: Claim) {
  if (mockEnabled) {
    const started = await runWrite(async () => {
      const result = await apiClient.GET('/claims/{claim_id}/orcid/start', {
        params: { path: { claim_id: current.id }, query: { evidence_version: current.evidence_version } },
      })
      if (!result.response.ok) expectData(result)
      return true
    })
    if (started && current.id === claimId.value) {
      await router.replace({ path: `/console/claims/${current.id}`, query: { orcid: 'completed' } })
    }
    return
  }
  // The frozen URL builder omits the version required by OpenAPI; preserve top-level navigation.
  const query = new URLSearchParams({ evidence_version: String(current.evidence_version) })
  window.location.assign(`${buildOrcidStartUrl(current.id)}?${query}`)
}

async function supplement(current: Claim) {
  notice.value = ''
  formError.value = ''
  const channel = controlChannel.value
  const links = cleanedMaterials(materials.value)
  if (!channel || !channels.value.some(({ value }) => value === channel) || !validMaterials(links)) {
    formError.value = '请选择可用的验证方式，并检查材料的 HTTPS 链接和关系说明。'
    return
  }
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/claims/{claim_id}/evidence', {
    params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
    body: {
      expected_version: current.version,
      control_channel: channel,
      materials: links,
      ...(channel === 'email' ? { email: email.value.trim() } : {}),
    },
  })))
  if (result && current.id === claimId.value) {
    setClaim(result)
    supplementing.value = false
    notice.value = '材料已保存，请查看当前验证状态。'
  }
}

async function withdraw(current: Claim) {
  notice.value = ''
  formError.value = ''
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/claims/{claim_id}/withdraw', {
    params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
    body: { expected_version: current.version },
  })))
  if (result && current.id === claimId.value) {
    setClaim(result)
    confirmWithdrawal.value = false
    supplementing.value = false
  }
}
</script>

<template>
  <section class="console-stack">
    <div class="console-section-heading">
      <h1>门户认领详情</h1>
      <RouterLink to="/console/claims">我的认领</RouterLink>
    </div>
    <p v-if="loading && !claim" class="console-muted" role="status">正在读取申请…</p>
    <p v-if="loadError || error || formError" class="console-error" role="alert">{{ formError || error || loadError }}</p>
    <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
    <div class="console-actions"><button type="button" class="console-secondary" :disabled="loading || pending" @click="loadClaim">刷新状态</button></div>
    <template v-if="claim">
      <div class="console-card console-stack">
        <h2>申请进度</h2>
        <ul class="claim-states" aria-label="申请状态">
          <li v-for="(label, state) in claimStatuses" :key="state" class="console-badge" :class="{ current: claim.claim_status === state }"
            :aria-current="claim.claim_status === state ? 'step' : undefined">{{ label }}</li>
        </ul>
        <dl class="claim-info">
          <dt>当前申请状态</dt><dd>{{ claimStatusLabel(claim.claim_status) }}</dd>
          <dt>学者门户</dt><dd><RouterLink :to="`/scholars/${claim.scholar_id}`">{{ claim.scholar_id }}</RouterLink></dd>
          <dt>身份验证</dt><dd>{{ channelLabel(claim.control_channel) }} · {{ provedExpired ? '已过期' : (controlStatuses[claim.control_status] ?? claim.control_status) }}</dd>
          <dt v-if="claim.proof_expires_at">证明有效期</dt><dd v-if="claim.proof_expires_at">{{ new Date(claim.proof_expires_at).toLocaleString('zh-CN') }}</dd>
          <dt>版本</dt><dd>申请 {{ claim.version }} · 材料 {{ claim.evidence_version }}</dd>
          <dt v-if="claim.multi_portal_reason">多门户认领原因</dt><dd v-if="claim.multi_portal_reason">{{ claim.multi_portal_reason }}</dd>
          <dt v-if="claim.reason">处理意见</dt><dd v-if="claim.reason">{{ claim.reason }}</dd>
        </dl>
        <p v-if="claim.ownership_conflict" class="console-notice">该门户存在认领冲突。请核对处理意见。</p>
        <p v-if="orcidReturned" class="console-notice" role="status">已返回 ORCID 授权页。验证结果以此处的身份验证状态为准。</p>
        <p v-if="provedExpired" class="console-notice">身份验证证明已过期。请刷新状态并按当前提示重新验证。</p>
        <p v-else-if="claim.claim_status === 'pending_review'" class="console-muted">材料已送审。请等待管理员决定。</p>
        <RouterLink v-if="claim.claim_status === 'approved' && owned" to="/console/portal">维护已绑定门户</RouterLink>
        <div v-if="claim.materials.length">
          <h3>已提交的材料</h3>
          <ul class="materials-list">
            <li v-for="(material, index) in claim.materials" :key="index">
              <a v-if="typeof material.url === 'string' && /^https:\/\//i.test(material.url)" :href="material.url" target="_blank" rel="noopener noreferrer">{{ material.url }}</a>
              <span v-if="typeof material.explanation === 'string'">{{ material.explanation }}</span>
            </li>
          </ul>
        </div>
      </div>

      <section v-if="canVerify && activeChannel && !supplementing" class="console-card console-stack">
        <h2>身份验证</h2>
        <template v-if="claim.control_channel === 'email'">
          <form class="console-form" @submit.prevent="sendCode(claim)">
            <label>机构邮箱<input v-model.trim="email" type="email" required maxlength="254" autocomplete="email" /></label>
            <div class="console-actions"><button type="submit" class="console-secondary" :disabled="pending || retryIn > 0">
              {{ retryIn > 0 ? `${retryIn} 秒后可重发` : '发送验证码' }}
            </button></div>
          </form>
          <form v-if="usableChallenge" class="console-form" @submit.prevent="verifyCode(claim)">
            <label>邮箱验证码<input v-model.trim="code" required autocomplete="one-time-code" /></label>
            <div class="console-actions"><button type="submit" :disabled="pending">验证邮箱</button></div>
          </form>
          <p v-else-if="challenge" class="console-muted">验证码已过期。请重新发送。</p>
        </template>
        <div v-else-if="claim.control_channel === 'orcid'" class="console-actions">
          <button type="button" :disabled="pending" @click="navigateOrcid(claim)">前往 ORCID 授权</button>
        </div>
        <p v-else class="console-muted">管理员将按公开材料进行人工核实，你可以在本页查看结果。</p>
      </section>
      <p v-if="canVerify && !activeChannel" class="console-notice">当前验证方式不可用。{{ canSupplement && channels.length ? '可通过补充材料切换验证方式。' : '请稍后重试。' }}</p>

      <form v-if="canSupplement && supplementing" class="console-card console-form" @submit.prevent="supplement(claim)">
        <h2>补充认领材料</h2>
        <p class="console-muted">更改验证方式或关联材料后，需要重新进行身份验证。</p>
        <label>身份验证方式
          <select v-model="controlChannel" aria-label="身份验证方式" required>
            <option v-for="channel in channels" :key="channel.value" :value="channel.value">{{ channel.label }}</option>
          </select>
        </label>
        <label v-if="controlChannel === 'email'">机构邮箱<input v-model.trim="email" type="email" required maxlength="254" autocomplete="email" /></label>
        <ClaimMaterials v-model="materials" />
        <div class="console-actions">
          <button type="submit" :disabled="pending">保存材料</button>
          <button type="button" class="console-secondary" :disabled="pending" @click="supplementing = false">取消</button>
        </div>
      </form>

      <div v-if="canSupplement || canWithdraw" class="console-actions">
        <button v-if="canSupplement && !supplementing && channels.length" type="button" class="console-secondary" :disabled="pending" @click="editMaterials(claim)">补充材料</button>
        <button v-if="canWithdraw && !confirmWithdrawal" type="button" class="console-secondary" :disabled="pending" @click="confirmWithdrawal = true">撤回申请</button>
      </div>
      <div v-if="canWithdraw && confirmWithdrawal" class="console-card console-stack">
        <p>确认撤回当前申请？再次认领需要提交新的申请。</p>
        <div class="console-actions">
          <button type="button" :disabled="pending" @click="withdraw(claim)">确认撤回</button>
          <button type="button" class="console-secondary" :disabled="pending" @click="confirmWithdrawal = false">取消</button>
        </div>
      </div>
    </template>
  </section>
</template>

<style scoped>
.claim-states { display: flex; gap: 0.4rem; flex-wrap: wrap; list-style: none; padding: 0; margin: 0; }
.claim-states .current { background: #1d4ed8; color: white; }
.claim-info { display: grid; grid-template-columns: max-content minmax(0, 1fr); margin: 0; gap: 0.65rem 1rem; }
.claim-info dt { font-weight: 650; }
.claim-info dd { margin: 0; overflow-wrap: anywhere; }
.materials-list { display: grid; gap: 0.5rem; }
.materials-list li { overflow-wrap: anywhere; }
.materials-list span { display: block; }
</style>
