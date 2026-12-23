<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { API_BASE_URL, apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, mockEnabled, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import ClaimMaterials from './ClaimMaterials.vue'
import { cleanedMaterials, validMaterials, type Material } from './claims'

const props = defineProps<{ scholarId: string; initialMaterials: Material[] }>()
const emit = defineEmits<{ close: [] }>()
const account = useConsoleSession()
const { pending, error, runWrite } = useMutation()
const { pending: loadingBinding, error: bindingError, run: readBinding } = useRequest()

const materials = ref(cleanedMaterials(props.initialMaterials))
const reason = ref('')
const bindingVersion = ref<number | null>(null)
const formError = ref('')
const receipt = ref<components['schemas']['Resp_OwnershipDispute'] | null>(null)
const canSubmit = computed(() => account.session !== null && bindingVersion.value !== null)

onMounted(async () => {
  if (import.meta.env.DEV && mockEnabled) {
    const version = await readBinding(async () => {
      const { mockDisputeBindingVersion } = await import('../mock/claims')
      return mockDisputeBindingVersion(props.scholarId)
    })
    if (version !== undefined && Number.isSafeInteger(version) && version > 0) bindingVersion.value = version
    return
  }
  const version = await readBinding(async () => {
    const resp = await fetch(`${API_BASE_URL}/scholars/${encodeURIComponent(props.scholarId)}/binding-status`, {
      credentials: 'include',
    })
    if (!resp.ok) return null
    const data = await resp.json() as { has_active_binding?: boolean; binding_version?: number | null; is_current_account_owner?: boolean }
    if (!data.has_active_binding || data.is_current_account_owner) return null
    return typeof data.binding_version === 'number' ? data.binding_version : null
  })
  if (typeof version === 'number' && Number.isSafeInteger(version) && version > 0) {
    bindingVersion.value = version
  }
})

async function submit() {
  const version = bindingVersion.value
  if (!canSubmit.value || version === null || receipt.value) return
  formError.value = ''
  const links = cleanedMaterials(materials.value)
  const explanation = reason.value.trim()
  if (!validMaterials(links)) {
    formError.value = '请检查每条材料的 HTTPS 链接和关系说明。'
    return
  }
  if (!explanation || explanation.length > 1000) {
    formError.value = '请填写 1 至 1000 字的争议理由。'
    return
  }

  const result = await runWrite(async (key) => expectData(await apiClient.POST('/ownership-disputes', {
    params: { header: { 'Idempotency-Key': key } },
    body: {
      scholar_id: props.scholarId,
      expected_binding_version: version,
      materials: links,
      reason: explanation,
    },
  })))
  if (result) receipt.value = result
}
</script>

<template>
  <section class="console-card console-stack">
    <div class="console-section-heading">
      <h2>发起门户绑定争议</h2>
      <button type="button" class="console-secondary" :disabled="pending" @click="emit('close')">收起绑定争议</button>
    </div>
    <p>学者门户 <code>{{ scholarId }}</code></p>
    <div v-if="receipt" class="console-stack">
      <p class="console-notice" role="status">绑定争议已提交</p>
      <p>争议编号 <code>{{ receipt.id }}</code></p>
      <p>处理状态 <strong>{{ receipt.status === 'open' ? '待处理' : receipt.status }}</strong></p>
    </div>
    <form v-else class="console-form" aria-label="发起门户绑定争议" @submit.prevent="submit">
      <p v-if="loadingBinding" class="console-muted" role="status">正在读取绑定版本…</p>
      <p v-else-if="bindingError" class="console-error" role="alert">{{ bindingError }}</p>
      <p v-else-if="!canSubmit" class="console-notice">取得当前绑定版本后可提交争议。</p>
      <ClaimMaterials v-model="materials" />
      <label>
        争议理由
        <textarea v-model.trim="reason" rows="3" maxlength="1000" required />
      </label>
      <p v-if="formError || error" class="console-error" role="alert">{{ formError || error }}</p>
      <div class="console-actions">
        <button type="submit" :disabled="pending || !canSubmit">{{ pending ? '正在提交…' : '提交绑定争议' }}</button>
      </div>
    </form>
  </section>
</template>
