<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { API_BASE_URL, apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import CopyChip from '../../../shared/ui/CopyChip.vue'
import { expectData, mockEnabled, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import ClaimMaterials from './ClaimMaterials.vue'
import { cleanedMaterials, validMaterials, type Material } from './claims'

const props = defineProps<{ scholarId: string; scholarName?: string; initialMaterials: Material[] }>()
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
    const data = (await resp.json()) as {
      has_active_binding?: boolean
      binding_version?: number | null
      is_current_account_owner?: boolean
    }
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

  const result = await runWrite(async (key) =>
    expectData(
      await apiClient.POST('/ownership-disputes', {
        params: { header: { 'Idempotency-Key': key } },
        body: {
          scholar_id: props.scholarId,
          expected_binding_version: version,
          materials: links,
          reason: explanation,
        },
      }),
    ),
  )
  if (result) receipt.value = result
}
</script>

<template>
  <section class="console-card console-stack">
    <div class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-2.5">
      <div>
        <h2 class="m-0 text-[15px] font-semibold text-ink">发起门户归属争议</h2>
        <p class="mt-0.5 mb-0 text-[12.5px] text-ink-muted">
          目标学者门户：<strong class="text-ink">{{ scholarName || '所选学者门户' }}</strong>
        </p>
      </div>
      <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="emit('close')">
        收起
      </button>
    </div>

    <div v-if="receipt" class="space-y-2 rounded-[var(--radius-sm)] border border-sem-success/25 bg-sem-success-bg p-3.5 text-[13px]">
      <div class="font-medium text-sem-success">归属争议已提交，等待管理员核查处理</div>
      <div class="flex flex-wrap items-center gap-2 text-ink-secondary">
        <span>回执编号：</span>
        <CopyChip :value="receipt.id" compact />
      </div>
    </div>

    <form v-else class="console-form" aria-label="发起门户归属争议" @submit.prevent="submit">
      <p v-if="loadingBinding" class="console-muted m-0" role="status">正在核验该门户当前认证状态…</p>
      <p v-else-if="bindingError" class="console-error m-0" role="alert">{{ bindingError }}</p>
      <p v-else-if="!canSubmit" class="console-notice m-0">该门户暂不可发起归属争议（可能尚未被他人绑定或已由您本人维护）。</p>

      <ClaimMaterials v-model="materials" />

      <label>
        争议理由
        <textarea
          v-model.trim="reason"
          class="field-textarea"
          rows="3"
          maxlength="1000"
          required
          placeholder="说明您与该学者主页的身份关系及现有绑定异常的原因"
        />
      </label>

      <p v-if="formError || error" class="console-error m-0" role="alert">{{ formError || error }}</p>

      <div class="console-actions border-t border-hairline pt-3">
        <button type="submit" class="btn-primary" :disabled="pending || !canSubmit">
          {{ pending ? '正在提交…' : '提交归属争议' }}
        </button>
      </div>
    </form>
  </section>
</template>
