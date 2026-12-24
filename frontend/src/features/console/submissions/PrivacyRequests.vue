<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { apiClient } from '../../../api/client'
import type { components, paths } from '../../../api/generated/schema'
import CopyChip from '../../../shared/ui/CopyChip.vue'
import ScholarPicker from '../../public/components/ScholarPicker.vue'
import { formatBilingualScholarName } from '../../public/public-format'
import type { ScholarSelection } from '../../public/public-types'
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
  contact_email: session.session?.account.email ?? '',
  control_channel: 'manual',
  materials: [emptyMaterial()],
  reason: '',
})
const selectedScholar = ref<ScholarSelection | null>(
  props.scholarId ? { id: props.scholarId, name: '加载中学者…' } : null,
)
const receipt = ref<PrivacyRequest>()
const requestIdInput = ref(props.requestId ?? '')
const withdrawId = ref(props.requestId ?? '')
const withdrawVersion = ref<number>(1)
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
const activeReceipt = computed(() => (receipt.value?.id === withdrawId.value ? receipt.value : undefined))

function showReceipt(result: PrivacyRequest) {
  receipt.value = result
  requestIdInput.value = result.id
  withdrawId.value = result.id
  withdrawVersion.value = result.version
}

async function hydrateScholar(id: string) {
  if (!id || !new RegExp(`^${uuidPattern}$`).test(id)) return
  try {
    const detail = expectData(
      await apiClient.GET('/scholars/{scholar_id}', {
        params: { path: { scholar_id: id }, query: { data_scope: 'real' } },
      }),
    )
    if (detail.scholar) {
      const bi = formatBilingualScholarName(detail.scholar.name, detail.scholar.aliases)
      selectedScholar.value = { id, name: bi.secondary ? `${bi.primary} (${bi.secondary})` : bi.primary }
    }
  } catch {
    // non-blocking
  }
}

watch(selectedScholar, (val) => {
  form.value.scholar_id = val?.id ?? ''
})

onMounted(() => {
  if (props.scholarId) void hydrateScholar(props.scholarId)
})

async function submit() {
  notice.value = ''
  const created = await createRequest(async (key) => {
    if (!form.value.scholar_id) throw new Error('请先选择需要申诉的学者门户。')
    if (!form.value.reason.trim()) throw new Error('请填写异议理由。')
    return expectData(
      await apiClient.POST('/privacy-requests', {
        params: { header: { 'Idempotency-Key': key } },
        body: { ...form.value, materials: cleanMaterials(form.value.materials) },
      }),
    )
  })
  if (created) {
    showReceipt(created)
    form.value.contact_email = session.session?.account.email ?? ''
    form.value.materials = [emptyMaterial()]
    form.value.reason = ''
    notice.value = '异议已提交，请妥善保存下方异议编号。'
  }
}

async function load() {
  const id = requestIdInput.value
  if (!new RegExp(`^${uuidPattern}$`).test(id)) return
  notice.value = ''
  const result = await run(async () =>
    expectData(
      await apiClient.GET('/privacy-requests/{privacy_request_id}', {
        params: { path: { privacy_request_id: id } },
      }),
    ),
  )
  if (result) showReceipt(result)
}

async function withdraw() {
  notice.value = ''
  const id = withdrawId.value
  const version = Number(withdrawVersion.value) || 1
  const token = withdrawToken.value.trim()
  const reason = withdrawReason.value.trim()
  const result = await withdrawRequest(async (key) => {
    if (!session.session && !token) throw new Error('请输入发送至联系邮箱的一次性撤回令牌。')
    return expectData(
      await apiClient.POST('/privacy-requests/{privacy_request_id}/withdraw', {
        params: { path: { privacy_request_id: id }, header: { 'Idempotency-Key': key } },
        body: {
          expected_version: version,
          ...(token ? { withdraw_token: token } : {}),
          ...(reason ? { reason } : {}),
        },
      }),
    )
  })
  if (result) {
    withdrawToken.value = ''
    withdrawReason.value = ''
    showReceipt(result)
    notice.value = '异议已撤回。'
  }
}

watch(
  () => props.requestId,
  (id) => {
    if (!id) return
    requestIdInput.value = id
    withdrawId.value = id
    if (session.session) void load()
  },
  { immediate: true },
)

watch(
  () => session.session?.account.email,
  (email) => {
    if (email && !form.value.contact_email) form.value.contact_email = email
  },
  { immediate: true },
)

watch(
  () => props.scholarId,
  (id) => {
    if (id) {
      form.value.scholar_id = id
      selectedScholar.value = { id, name: '加载中学者…' }
      void hydrateScholar(id)
    }
  },
)
</script>

<template>
  <div :class="['max-w-3xl space-y-5', !session.session ? 'mx-auto' : '']">
    <article class="console-card console-stack">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="m-0 text-[15px] font-semibold text-ink">提交个人信息异议</h2>
        <span class="text-[12px] text-ink-muted">请勿上传身份证件、人脸照片等敏感私密材料</span>
      </div>

      <!-- Unified Scholar Picker -->
      <ScholarPicker
        v-model="selectedScholar"
        scope="real"
        label="涉及的学者门户"
        placeholder="输入中文或英文姓名搜索学者…"
      />

      <form class="console-form console-stack" @submit.prevent="submit">
        <fieldset :disabled="submitting" class="min-w-0 border-t border-hairline pt-4">
          <div class="console-stack">
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <label for="privacy-type">
                异议类型
                <select id="privacy-type" v-model="form.privacy_request_type" name="privacy_request_type" class="field-select">
                  <option value="hide_portal">不愿公开门户</option>
                  <option value="correct_profile">更正个人信息</option>
                  <option value="other">其他异议</option>
                </select>
              </label>
              <label for="privacy-email">
                联系邮箱
                <input
                  id="privacy-email"
                  v-model.trim="form.contact_email"
                  name="contact_email"
                  class="field-input"
                  type="email"
                  required
                  maxlength="254"
                  autocomplete="email"
                />
              </label>
              <label for="privacy-channel">
                核实渠道
                <select id="privacy-channel" v-model="form.control_channel" name="control_channel" class="field-select">
                  <option value="email">机构邮箱</option>
                  <option value="orcid">ORCID</option>
                  <option value="manual">人工核实</option>
                </select>
              </label>
            </div>

            <label for="privacy-reason">
              异议理由
              <textarea
                id="privacy-reason"
                v-model.trim="form.reason"
                name="reason"
                class="field-textarea"
                required
                rows="3"
                maxlength="1000"
                placeholder="简要说明原因；若为代理人请注明授权关系"
              />
            </label>

            <MaterialFields v-model="form.materials" />
            <p v-if="submitError" class="console-error" role="alert">{{ submitError }}</p>
            <div class="border-t border-hairline pt-3">
              <button type="submit" class="btn-primary">
                {{ submitting ? '提交中…' : '提交异议' }}
              </button>
            </div>
          </div>
        </fieldset>
      </form>
    </article>

    <article class="console-card console-stack">
      <h2 class="m-0 text-[15px] font-semibold text-ink">查询与撤回</h2>
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>

      <form v-if="session.session" class="flex flex-wrap items-end gap-2" @submit.prevent="load">
        <label for="privacy-query-id" class="min-w-[240px] flex-1">
          异议编号
          <input
            id="privacy-query-id"
            v-model.trim="requestIdInput"
            name="query_request_id"
            class="field-input font-mono text-[12.5px]"
            required
            :pattern="uuidPattern"
            placeholder="输入已提交的异议单号"
          />
        </label>
        <button type="submit" class="btn-secondary" :disabled="loading || withdrawing">
          {{ loading ? '查询中…' : '查询' }}
        </button>
      </form>

      <p v-if="detailError" class="console-error" role="alert">{{ detailError }}</p>

      <dl v-if="receipt" class="privacy-receipt rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 text-[13px]">
        <dt class="text-ink-muted">异议回执</dt><dd><CopyChip :value="receipt.id" compact /></dd>
        <dt class="text-ink-muted">类型</dt><dd>{{ requestTypes[receipt.type] ?? receipt.type }}</dd>
        <dt class="text-ink-muted">状态</dt><dd><span class="console-badge">{{ changeStates[receipt.status] ?? receipt.status }}</span></dd>
        <dt class="text-ink-muted">提交时间</dt><dd>{{ displayTime(receipt.created_at) }}</dd>
        <dt v-if="receipt.reason" class="text-ink-muted">理由</dt><dd v-if="receipt.reason">{{ receipt.reason }}</dd>
      </dl>

      <form class="console-form console-stack" autocomplete="off" @submit.prevent="withdraw">
        <fieldset :disabled="withdrawing || loading" class="min-w-0 border-t border-hairline pt-4">
          <legend>撤回待审核异议</legend>
          <div class="console-stack pt-1">
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label for="privacy-withdraw-id">
                异议编号
                <input
                  id="privacy-withdraw-id"
                  v-model.trim="withdrawId"
                  name="withdraw_request_id"
                  class="field-input font-mono text-[12.5px]"
                  required
                  :pattern="uuidPattern"
                  autocomplete="off"
                />
              </label>
              <label for="privacy-withdraw-token">
                撤回令牌{{ session.session ? '（选填）' : '' }}
                <input
                  id="privacy-withdraw-token"
                  v-model.trim="withdrawToken"
                  name="withdraw_one_time_token"
                  type="text"
                  class="field-input font-mono text-[12.5px]"
                  minlength="16"
                  maxlength="128"
                  :required="!session.session"
                  autocomplete="off"
                  spellcheck="false"
                  data-1p-ignore
                  data-lpignore="true"
                  :placeholder="session.session ? '已登录本人提交可留空' : '输入邮箱收到的一次性撤回令牌'"
                />
              </label>
            </div>

            <label for="privacy-withdraw-reason">
              撤回理由（选填）
              <textarea
                id="privacy-withdraw-reason"
                v-model.trim="withdrawReason"
                name="withdraw_reason"
                class="field-textarea"
                rows="2"
                maxlength="1000"
              />
            </label>

            <p v-if="withdrawError" class="console-error" role="alert">{{ withdrawError }}</p>
            <div class="border-t border-hairline pt-3">
              <button
                type="submit"
                class="btn-danger-outline"
                :disabled="Boolean(activeReceipt && activeReceipt.status !== 'submitted')"
              >
                {{ withdrawing ? '撤回中…' : '撤回异议' }}
              </button>
            </div>
          </div>
        </fieldset>
      </form>
    </article>
  </div>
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
