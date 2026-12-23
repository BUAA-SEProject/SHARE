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
  contact_email: session.session?.account.email ?? '',
  control_channel: 'manual',
  materials: [emptyMaterial()],
  reason: '',
})
const scholarKeyword = ref('')
const selectedScholarName = ref('')
const showManualUuid = ref(false)
const scholarMatches = ref<components['schemas']['Resp_ScholarSummary'][]>([])
const { pending: searchingScholar, run: runSearchScholar } = useRequest()
const receipt = ref<PrivacyRequest>()
const requestIdInput = ref(props.requestId ?? '')
const withdrawId = ref(props.requestId ?? '')
const withdrawVersion = ref<number>(1)
const showWithdrawVersion = ref(false)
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

function selectScholar(item: components['schemas']['Resp_ScholarSummary']) {
  form.value.scholar_id = item.id
  selectedScholarName.value = item.name
  scholarMatches.value = []
  scholarKeyword.value = ''
}

function clearScholar() {
  form.value.scholar_id = ''
  selectedScholarName.value = ''
}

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

async function findScholars() {
  const q = scholarKeyword.value.trim()
  if (!q) return
  const page = await runSearchScholar(async () =>
    expectData(
      await apiClient.POST('/search/scholars', {
        body: { search_query: { mode: 'scholar', q, data_scope: 'real', page_size: 8 } },
      }),
    ),
  )
  if (page) scholarMatches.value = page.results
}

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
    if (id) form.value.scholar_id = id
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

      <!-- Integrated Scholar Selector (no clunky two-box UUID copy) -->
      <div class="space-y-2">
        <span class="block text-[12.5px] font-medium text-ink">涉及的学者门户</span>
        <div
          v-if="form.scholar_id && !showManualUuid"
          class="flex items-center justify-between gap-2 rounded-[var(--radius-sm)] border border-brand/30 bg-brand-soft/60 px-3 py-2 text-[13px]"
        >
          <span class="font-medium text-brand-ink">
            {{ selectedScholarName || `已选门户 (${form.scholar_id.slice(0, 8)}…)` }}
          </span>
          <button type="button" class="btn-ghost btn-sm" @click="clearScholar">更换</button>
        </div>

        <template v-else>
          <div class="flex gap-2">
            <input
              id="privacy-scholar-search"
              v-model="scholarKeyword"
              name="scholar_search"
              type="search"
              class="field-input flex-1"
              placeholder="输入学者姓名查找…"
              @keydown.enter.prevent="findScholars"
            />
            <button
              type="button"
              class="btn-secondary shrink-0"
              :disabled="searchingScholar || !scholarKeyword.trim()"
              @click="findScholars"
            >
              {{ searchingScholar ? '查找中…' : '查找' }}
            </button>
          </div>
          <div
            v-if="scholarMatches.length"
            class="divide-y divide-hairline rounded-[var(--radius-sm)] border border-hairline bg-canvas/50 px-3"
          >
            <div
              v-for="item in scholarMatches"
              :key="item.id"
              class="flex items-center justify-between gap-3 py-2 text-[13px]"
            >
              <span class="truncate font-medium text-ink">{{ item.name }}</span>
              <button type="button" class="btn-secondary btn-sm shrink-0" @click="selectScholar(item)">
                选择
              </button>
            </div>
          </div>
          <div>
            <button
              type="button"
              class="cursor-pointer border-0 bg-transparent p-0 text-[12px] text-ink-muted hover:text-brand"
              @click="showManualUuid = !showManualUuid"
            >
              {{ showManualUuid ? '隐藏手动输入' : '直接输入门户编号' }}
            </button>
            <input
              v-if="showManualUuid"
              id="privacy-scholar-uuid"
              v-model.trim="form.scholar_id"
              name="scholar_id"
              class="field-input mt-1.5 font-mono text-[12.5px]"
              :pattern="uuidPattern"
              placeholder="输入门户 UUID"
            />
          </div>
        </template>
      </div>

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
        <dt class="text-ink-muted">异议编号</dt><dd class="console-mono">{{ receipt.id }}</dd>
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

            <div>
              <button
                type="button"
                class="cursor-pointer border-0 bg-transparent p-0 text-[12px] text-ink-muted hover:text-brand"
                @click="showWithdrawVersion = !showWithdrawVersion"
              >
                {{ showWithdrawVersion ? '隐藏版本号' : '高级：指定记录版本' }}
              </button>
              <input
                v-if="showWithdrawVersion"
                id="privacy-withdraw-version"
                v-model.number="withdrawVersion"
                name="withdraw_version"
                class="field-input mt-1.5 w-32 tabular-nums"
                type="number"
                min="1"
                step="1"
              />
            </div>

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
