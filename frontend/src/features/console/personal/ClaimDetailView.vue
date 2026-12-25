<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { Check, ExternalLink } from '@lucide/vue'
import { apiClient, startOrcidNavigation } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, mockEnabled, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import ClaimMaterials from './ClaimMaterials.vue'
import {
  availableChannels, channelLabel, claimStatusLabel, cleanedMaterials, controlStatuses,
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
const scholarName = ref('')
const channels = computed(() => availableChannels(account.capabilities))
const controlChannel = ref<Channel | ''>('')
const initialEmail = typeof route.query.email === 'string' ? route.query.email : ''
const email = ref(initialEmail || account.session?.account.email || '')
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
const timer = window.setInterval(() => {
  if (!document.hidden) now.value = Date.now()
}, 1000)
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

// 4-stage milestone progress (never shows rejected/withdrawn after approved!)
const milestoneSteps = computed(() => {
  const status = claim.value?.claim_status ?? 'submitted'
  const stageIndex =
    status === 'submitted'
      ? 0
      : status === 'verifying' || status === 'needs_supplement'
        ? 1
        : status === 'pending_review'
          ? 2
          : 3
  const terminalLabel =
    status === 'approved'
      ? '已通过'
      : status === 'rejected'
        ? '已驳回'
        : status === 'withdrawn'
          ? '已撤回'
          : '审核结果'
  return [
    { label: '已提交', done: stageIndex > 0, active: stageIndex === 0 },
    { label: status === 'needs_supplement' ? '待补充材料' : '身份验证', done: stageIndex > 1, active: stageIndex === 1 },
    { label: '人工审核', done: stageIndex > 2, active: stageIndex === 2 },
    { label: terminalLabel, done: status === 'approved', active: stageIndex === 3 },
  ]
})

function setClaim(next: Claim) {
  if (next.id !== claimId.value) return
  if (claim.value && claim.value.evidence_version !== next.evidence_version) {
    challenge.value = null
    retryAt.value = 0
    code.value = ''
  }
  claim.value = next
  void resolveScholarName(next.scholar_id)
}

async function resolveScholarName(id: string) {
  try {
    const detail = expectData(
      await apiClient.GET('/scholars/{scholar_id}', {
        params: { path: { scholar_id: id }, query: { data_scope: 'real' } },
      }),
    )
    if (detail.scholar?.name) scholarName.value = detail.scholar.name
  } catch {
    // keep fallback
  }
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
    scholarName.value = ''
    challenge.value = null
    retryAt.value = 0
    const nextEmail = typeof route.query.email === 'string' ? route.query.email : ''
    email.value = nextEmail || account.session?.account.email || ''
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
    notice.value = `验证码已发送，有效期至 ${new Date(result.expires_at).toLocaleString('zh-CN')}。`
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
    notice.value = '邮箱验证已完成。'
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
  startOrcidNavigation(current.id, current.evidence_version)
}

async function supplement(current: Claim) {
  notice.value = ''
  formError.value = ''
  const channel = controlChannel.value
  const links = cleanedMaterials(materials.value)
  if (!channel || !channels.value.some(({ value }) => value === channel) || !validMaterials(links)) {
    formError.value = '请选择有效的验证方式，并检查证明链接与说明。'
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
    notice.value = '补充材料已保存。'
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
  <section class="console-stack max-w-3xl">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">认领申请详情</h1>
      <RouterLink class="btn-secondary btn-sm" to="/console/claims">返回认领列表</RouterLink>
    </div>

    <p v-if="loading && !claim" class="console-muted" role="status">加载中…</p>
    <p v-if="loadError || error || formError" class="console-error" role="alert">{{ formError || error || loadError }}</p>
    <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>

    <template v-if="claim">
      <div class="console-card space-y-5">
        <!-- 4-Stage Milestone Stepper -->
        <ol class="m-0 grid list-none grid-cols-2 gap-2 p-0 sm:grid-cols-4" aria-label="审核进度">
          <li
            v-for="(step, idx) in milestoneSteps"
            :key="step.label"
            :class="[
              'flex items-center gap-2 rounded-[var(--radius-sm)] border px-3 py-2 text-[12.5px] font-medium',
              step.active
                ? 'border-brand bg-brand-soft text-brand-ink'
                : step.done
                  ? 'border-hairline bg-canvas text-ink'
                  : 'border-hairline/70 bg-surface text-ink-muted',
            ]"
            :aria-current="step.active ? 'step' : undefined"
          >
            <span
              :class="[
                'inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold tabular-nums',
                step.done
                  ? 'bg-brand text-white'
                  : step.active
                    ? 'border border-brand text-brand'
                    : 'bg-subtle text-ink-muted',
              ]"
            >
              <Check v-if="step.done" class="h-3 w-3" />
              <span v-else>{{ idx + 1 }}</span>
            </span>
            <span class="truncate">{{ step.label }}</span>
          </li>
        </ol>

        <dl class="claim-info border-t border-hairline pt-4 text-[13px]">
          <dt class="text-ink-muted">当前状态</dt>
          <dd class="font-medium text-ink">{{ claimStatusLabel(claim.claim_status) }}</dd>
          <dt class="text-ink-muted">认领门户</dt>
          <dd>
            <RouterLink
              :to="`/scholars/${claim.scholar_id}`"
              class="inline-flex items-center gap-1 font-medium text-brand no-underline hover:underline"
            >
              <span>{{ scholarName || `学者门户 (${claim.scholar_id.slice(0, 8)}…)` }}</span>
              <ExternalLink class="h-3 w-3" />
            </RouterLink>
          </dd>
          <dt class="text-ink-muted">验证方式</dt>
          <dd>{{ channelLabel(claim.control_channel) }} · {{ provedExpired ? '已过期' : (controlStatuses[claim.control_status] ?? claim.control_status) }}</dd>
          <dt v-if="claim.proof_expires_at" class="text-ink-muted">验证有效期</dt>
          <dd v-if="claim.proof_expires_at" class="tabular-nums">{{ new Date(claim.proof_expires_at).toLocaleString('zh-CN') }}</dd>
          <dt v-if="claim.multi_portal_reason" class="text-ink-muted">多门户说明</dt>
          <dd v-if="claim.multi_portal_reason">{{ claim.multi_portal_reason }}</dd>
          <dt v-if="claim.reason" class="text-ink-muted">处理意见</dt>
          <dd v-if="claim.reason">{{ claim.reason }}</dd>
        </dl>

        <p v-if="claim.ownership_conflict" class="console-notice m-0">该门户存在归属冲突，请留意处理意见。</p>
        <p v-if="orcidReturned" class="console-notice m-0" role="status">已从 ORCID 返回，验证状态已同步。</p>
        <p v-if="provedExpired" class="console-notice m-0">验证证明已过期，请重新验证。</p>

        <div v-if="claim.claim_status === 'approved' && owned">
          <RouterLink class="btn-primary btn-sm" to="/console/portal">前往维护门户</RouterLink>
        </div>

        <div v-if="claim.materials.length" class="border-t border-hairline pt-3">
          <h3 class="m-0 mb-2 text-[13px] font-semibold text-ink">已提交材料</h3>
          <ul class="materials-list m-0 list-none p-0 text-[13px]">
            <li v-for="(material, index) in claim.materials" :key="index" class="rounded bg-canvas px-3 py-2">
              <a v-if="typeof material.url === 'string' && /^https:\/\//i.test(material.url)" :href="material.url" target="_blank" rel="noopener noreferrer" class="text-brand hover:underline">{{ material.url }}</a>
              <span v-if="typeof material.explanation === 'string'" class="mt-0.5 text-ink-secondary">{{ material.explanation }}</span>
            </li>
          </ul>
        </div>
      </div>

      <section v-if="canVerify && activeChannel && !supplementing" class="console-card console-stack">
        <h2 class="m-0 text-[15px] font-semibold text-ink">身份验证</h2>
        <template v-if="claim.control_channel === 'email'">
          <form class="console-form" @submit.prevent="sendCode(claim)">
            <label for="claim-verify-email">机构邮箱
              <input id="claim-verify-email" v-model.trim="email" name="email" type="email" required maxlength="254" autocomplete="email" class="field-input" />
            </label>
            <div class="console-actions">
              <button type="submit" class="btn-secondary" :disabled="pending || retryIn > 0">
                {{ retryIn > 0 ? `${retryIn} 秒后可重发` : '发送验证码' }}
              </button>
            </div>
          </form>
          <form v-if="usableChallenge" class="console-form" @submit.prevent="verifyCode(claim)">
            <label for="claim-verify-code">邮箱验证码
              <input id="claim-verify-code" v-model.trim="code" name="code" required autocomplete="one-time-code" class="field-input font-mono" />
            </label>
            <div class="console-actions"><button type="submit" class="btn-primary" :disabled="pending">完成验证</button></div>
          </form>
          <p v-else-if="challenge" class="console-muted m-0">验证码已过期，请重新发送。</p>
        </template>
        <div v-else-if="claim.control_channel === 'orcid'" class="console-actions">
          <button type="button" class="btn-primary" :disabled="pending" @click="navigateOrcid(claim)">前往 ORCID 授权</button>
        </div>
        <p v-else class="console-muted m-0">已转入人工核实，请等待管理员审核。</p>
      </section>

      <form v-if="canSupplement && supplementing" class="console-card console-form" @submit.prevent="supplement(claim)">
        <h2 class="m-0 text-[15px] font-semibold text-ink">补充材料</h2>
        <label for="claim-supp-channel">身份验证方式
          <select id="claim-supp-channel" v-model="controlChannel" name="control_channel" class="field-select" required>
            <option v-for="channel in channels" :key="channel.value" :value="channel.value">{{ channel.label }}</option>
          </select>
        </label>
        <label v-if="controlChannel === 'email'" for="claim-supp-email">机构邮箱
          <input id="claim-supp-email" v-model.trim="email" name="email" type="email" required maxlength="254" autocomplete="email" class="field-input" />
        </label>
        <ClaimMaterials v-model="materials" />
        <div class="console-actions">
          <button type="submit" class="btn-primary" :disabled="pending">保存材料</button>
          <button type="button" class="btn-secondary" :disabled="pending" @click="supplementing = false">取消</button>
        </div>
      </form>

      <div v-if="canSupplement || canWithdraw" class="console-actions">
        <button v-if="canSupplement && !supplementing && channels.length" type="button" class="btn-secondary" :disabled="pending" @click="editMaterials(claim)">补充材料</button>
        <button v-if="canWithdraw && !confirmWithdrawal" type="button" class="btn-danger-outline" :disabled="pending" @click="confirmWithdrawal = true">撤回申请</button>
      </div>

      <div v-if="canWithdraw && confirmWithdrawal" class="console-card console-stack">
        <p class="m-0 text-[13.5px] text-ink">确认撤回当前认领申请？</p>
        <div class="console-actions">
          <button type="button" class="btn-danger btn-sm" :disabled="pending" @click="withdraw(claim)">确认撤回</button>
          <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="confirmWithdrawal = false">取消</button>
        </div>
      </div>
    </template>
  </section>
</template>

<style scoped>
.claim-info { display: grid; grid-template-columns: 92px minmax(0, 1fr); margin: 0; gap: 0.55rem 1rem; }
.claim-info dt { font-weight: 500; }
.claim-info dd { margin: 0; overflow-wrap: anywhere; }
.materials-list { display: grid; gap: 0.5rem; }
.materials-list li { overflow-wrap: anywhere; }
.materials-list span { display: block; }
</style>
