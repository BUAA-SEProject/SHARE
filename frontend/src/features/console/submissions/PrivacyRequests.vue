<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { apiClient } from '../../../api/client'
import type { components, paths } from '../../../api/generated/schema'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import MaterialFields from './MaterialFields.vue'
import { changeStates, cleanMaterials, displayTime, emptyMaterial, uuidPattern } from './records'

type CreateBody = paths['/privacy-requests']['post']['requestBody']['content']['application/json']
type PrivacyRequest = components['schemas']['Resp_PrivacyRequest']

const props = defineProps<{ scholarId?: string; requestId?: string }>()
const session = useConsoleSession()
const form = ref<CreateBody>({
  scholar_id: props.scholarId ?? '',
  privacy_request_type: 'hide_portal',
  contact_email: '',
  control_channel: 'manual',
  materials: [emptyMaterial()],
  reason: '',
})
const receipt = ref<PrivacyRequest>()
const requestIdInput = ref(props.requestId ?? '')
const withdrawId = ref(props.requestId ?? '')
const withdrawVersion = ref<number | ''>('')
const withdrawToken = ref('')
const withdrawReason = ref('')
const notice = ref('')
const requestTypes: Record<string, string> = {
  hide_portal: '不愿公开门户',
  correct_profile: '更正个人信息',
  other: '其他个人信息异议',
}
const { pending: submitting, error: submitError, runWrite: createRequest } = useMutation()
const { pending: loading, error: detailError, run } = useRequest()
const { pending: withdrawing, error: withdrawError, runWrite: withdrawRequest } = useMutation()
const activeReceipt = computed(() => receipt.value?.id === withdrawId.value ? receipt.value : undefined)

function showReceipt(result: PrivacyRequest) {
  receipt.value = result
  requestIdInput.value = result.id
  withdrawId.value = result.id
  withdrawVersion.value = result.version
}

async function submit() {
  notice.value = ''
  const created = await createRequest(async (key) => {
    if (!form.value.reason.trim()) throw new Error('请填写异议理由。')
    return expectData(await apiClient.POST('/privacy-requests', {
      params: { header: { 'Idempotency-Key': key } },
      body: { ...form.value, materials: cleanMaterials(form.value.materials) },
    }))
  })
  if (created) {
    showReceipt(created)
    form.value.contact_email = ''
    form.value.materials = [emptyMaterial()]
    form.value.reason = ''
    notice.value = '异议已提交，请保留异议编号和当前版本，方便后续查询或撤回。'
  }
}

async function load() {
  const id = requestIdInput.value
  if (!new RegExp(`^${uuidPattern}$`).test(id)) return
  notice.value = ''
  const result = await run(async () => expectData(await apiClient.GET('/privacy-requests/{privacy_request_id}', {
    params: { path: { privacy_request_id: id } },
  })))
  if (result) showReceipt(result)
}

async function withdraw() {
  notice.value = ''
  const id = withdrawId.value
  const version = withdrawVersion.value
  const token = withdrawToken.value
  const reason = withdrawReason.value
  const result = await withdrawRequest(async (key) => {
    if (typeof version !== 'number' || !Number.isInteger(version) || version < 1) throw new Error('请输入有效的异议版本。')
    if (!session.session && !token) throw new Error('请输入发往已验证联系邮箱的一次性撤回令牌。')
    return expectData(await apiClient.POST('/privacy-requests/{privacy_request_id}/withdraw', {
      params: { path: { privacy_request_id: id }, header: { 'Idempotency-Key': key } },
      body: {
        expected_version: version,
        ...(token ? { withdraw_token: token } : {}),
        ...(reason ? { reason } : {}),
      },
    }))
  })
  if (result) {
    withdrawToken.value = ''
    withdrawReason.value = ''
    showReceipt(result)
    notice.value = '异议已撤回。'
  }
}

watch(() => props.requestId, (id) => {
  if (!id) return
  requestIdInput.value = id
  withdrawId.value = id
  if (session.session) void load()
}, { immediate: true })

watch(() => props.scholarId, (id) => {
  if (id) form.value.scholar_id = id
})
</script>

<template>
  <article class="console-card console-stack">
    <h2>提交个人信息异议</h2>
    <p class="console-muted">本人或代理人可提交异议。代理人请在理由中说明授权情况。身份依据限公开材料，请勿提交身份证件、人脸照片或私人通信。</p>
    <form class="console-form console-stack" @submit.prevent="submit">
      <fieldset :disabled="submitting" class="console-stack">
        <legend>异议信息</legend>
        <div class="console-grid">
          <label>学者 ID <input v-model.trim="form.scholar_id" required :pattern="uuidPattern" /></label>
          <label>
            异议类型
            <select v-model="form.privacy_request_type">
              <option value="hide_portal">不愿公开门户</option>
              <option value="correct_profile">更正个人信息</option>
              <option value="other">其他个人信息异议</option>
            </select>
          </label>
          <label>联系邮箱 <input v-model.trim="form.contact_email" type="email" required maxlength="254" autocomplete="email" /></label>
          <label>
            身份核实渠道
            <select v-model="form.control_channel">
              <option value="email">机构邮箱</option>
              <option value="orcid">ORCID</option>
              <option value="manual">人工核实</option>
            </select>
          </label>
        </div>
        <label>异议理由 <textarea v-model.trim="form.reason" required rows="3" maxlength="1000" /></label>
        <MaterialFields v-model="form.materials" />
        <p v-if="submitError" class="console-error" role="alert">{{ submitError }}</p>
        <div><button type="submit">{{ submitting ? '正在提交…' : '提交异议' }}</button></div>
      </fieldset>
    </form>
  </article>

  <article class="console-card console-stack">
    <h2>异议处理与撤回</h2>
    <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
    <form v-if="session.session" class="console-form console-actions" @submit.prevent="load">
      <label>查询异议编号 <input v-model.trim="requestIdInput" required :pattern="uuidPattern" /></label>
      <button type="submit" class="console-secondary" :disabled="loading || withdrawing">{{ loading ? '正在查询…' : '查询本人异议' }}</button>
    </form>
    <p v-if="detailError" class="console-error" role="alert">{{ detailError }}</p>
    <dl v-if="receipt" class="privacy-receipt">
      <dt>异议编号</dt><dd>{{ receipt.id }}</dd>
      <dt>当前版本</dt><dd>{{ receipt.version }}</dd>
      <dt>类型</dt><dd>{{ requestTypes[receipt.type] ?? receipt.type }}</dd>
      <dt>状态</dt><dd>{{ changeStates[receipt.status] ?? receipt.status }}</dd>
      <dt>提交时间</dt><dd>{{ displayTime(receipt.created_at) }}</dd>
      <dt v-if="receipt.reason">理由</dt><dd v-if="receipt.reason">{{ receipt.reason }}</dd>
    </dl>
    <form class="console-form console-stack" @submit.prevent="withdraw">
      <fieldset :disabled="withdrawing || loading" class="console-stack">
        <legend>撤回待审核异议</legend>
        <div class="console-grid">
          <label>需要撤回的异议编号 <input v-model.trim="withdrawId" required :pattern="uuidPattern" /></label>
          <label>异议当前版本 <input v-model.number="withdrawVersion" type="number" min="1" step="1" required /></label>
        </div>
        <label>
          匿名提交时的一次性撤回令牌
          <input v-model.trim="withdrawToken" type="password" minlength="16" maxlength="128" :required="!session.session" autocomplete="off" />
        </label>
        <p class="console-muted">匿名提交者用发往已验证联系邮箱的令牌撤回，本人登录提交的异议可直接撤回。</p>
        <label>撤回理由（选填） <textarea v-model.trim="withdrawReason" rows="2" maxlength="1000" /></label>
        <p v-if="withdrawError" class="console-error" role="alert">{{ withdrawError }}</p>
        <div>
          <button type="submit" :disabled="Boolean(activeReceipt && activeReceipt.status !== 'submitted')">
            {{ withdrawing ? '正在撤回…' : '撤回异议' }}
          </button>
        </div>
      </fieldset>
    </form>
  </article>
</template>

<style scoped>
.privacy-receipt {
  display: grid;
  grid-template-columns: max-content 1fr;
  gap: 0.375rem 1rem;
}

.privacy-receipt dd {
  margin: 0;
  overflow-wrap: anywhere;
}
</style>
