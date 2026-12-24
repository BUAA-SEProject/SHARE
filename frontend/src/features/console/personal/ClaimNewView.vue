<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { BadgeCheck, ExternalLink } from '@lucide/vue'
import { apiClient } from '../../../api/client'
import ScholarPicker from '../../public/components/ScholarPicker.vue'
import { formatBilingualScholarName } from '../../public/public-format'
import type { ScholarSelection } from '../../public/public-types'
import { expectData, useMutation } from '../console-api'
import { useConsoleSession } from '../session'
import ClaimMaterials from './ClaimMaterials.vue'
import OwnershipDisputeForm from './OwnershipDisputeForm.vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import {
  availableChannels,
  cleanedMaterials,
  emptyMaterial,
  validMaterials,
  validUuid,
  type Channel,
  type Material,
} from './claims'

const route = useRoute()
const router = useRouter()
const account = useConsoleSession()
const { pending, error, runWrite } = useMutation()
const channels = computed(() => availableChannels(account.capabilities))
const hasBinding = computed(() => !!account.session?.active_bindings.length)

const initialScholarId = typeof route.query.scholar_id === 'string' ? route.query.scholar_id : ''
const initialScholarName = typeof route.query.scholar_name === 'string' ? route.query.scholar_name : ''
const initialMode = route.query.mode === 'dispute' ? 'dispute' : 'claim'

const selectedScholar = ref<ScholarSelection | null>(
  initialScholarId ? { id: initialScholarId, name: initialScholarName || '加载中学者…' } : null,
)
const selectedScholarDetail = ref('')
const selectedClaimState = ref<'claimed' | 'unclaimed' | ''>('')
const controlChannel = ref<Channel | ''>('')
const email = ref(account.session?.account.email ?? '')
const reason = ref('')
const materials = ref([emptyMaterial()])
const formError = ref('')
type ClaimConflict =
  | { kind: 'bound'; scholarId: string; scholarName: string; materials: Material[] }
  | { kind: 'pending'; claimId?: string }
const conflict = ref<ClaimConflict | null>(null)
const disputeOpen = ref(initialMode === 'dispute' && Boolean(initialScholarId))

const scholarId = computed(() => selectedScholar.value?.id ?? '')

watch(
  channels,
  (options) => {
    if (!options.some(({ value }) => value === controlChannel.value)) {
      controlChannel.value = options[0]?.value ?? ''
    }
  },
  { immediate: true },
)

async function hydrateScholarMeta(id: string) {
  if (!validUuid(id)) return
  try {
    const detail = expectData(
      await apiClient.GET('/scholars/{scholar_id}', {
        params: { path: { scholar_id: id }, query: { data_scope: 'real' } },
      }),
    )
    if (detail.scholar && selectedScholar.value?.id === id) {
      const bi = formatBilingualScholarName(detail.scholar.name, detail.scholar.aliases)
      selectedScholar.value = {
        id,
        name: bi.secondary ? `${bi.primary} (${bi.secondary})` : bi.primary,
      }
      selectedScholarDetail.value = detail.scholar.affiliations?.map((a) => a.name).slice(0, 2).join(' · ') ?? ''
      selectedClaimState.value = detail.scholar.claim_state === 'claimed' ? 'claimed' : 'unclaimed'
      if (selectedClaimState.value === 'claimed' && initialMode === 'dispute') {
        disputeOpen.value = true
      }
    }
  } catch {
    // non-blocking
  }
}

watch(
  () => selectedScholar.value?.id,
  (id) => {
    conflict.value = null
    error.value = ''
    formError.value = ''
    if (!id) {
      selectedScholarDetail.value = ''
      selectedClaimState.value = ''
      disputeOpen.value = false
      return
    }
    if (id !== initialScholarId || initialMode !== 'dispute') {
      disputeOpen.value = false
    }
    void hydrateScholarMeta(id)
  },
)

onMounted(() => {
  if (initialScholarId) {
    void hydrateScholarMeta(initialScholarId)
  }
})

function onScholarPicked(opt: { id: string; name: string; secondaryName: string | null; detail: string; claimState: string }) {
  selectedScholarDetail.value = opt.detail
  selectedClaimState.value = opt.claimState === 'claimed' ? 'claimed' : 'unclaimed'
}

async function submit() {
  formError.value = ''
  conflict.value = null
  const channel = controlChannel.value
  const links = cleanedMaterials(materials.value)
  const scholar = scholarId.value.trim().toLowerCase()
  if (!validUuid(scholar) || !channel || !channels.value.some(({ value }) => value === channel)) {
    formError.value = '请先搜索并选择目标学者门户，以及可用的验证方式。'
    return
  }
  if (!validMaterials(links)) {
    formError.value = '请检查每条材料的 HTTPS 链接和关系说明。'
    return
  }
  if (channel === 'email' && !email.value.trim()) {
    formError.value = '请填写机构邮箱。'
    return
  }
  if (hasBinding.value && !reason.value.trim()) {
    formError.value = '你已有绑定门户，请说明本次申请与已有门户的关系。'
    return
  }
  const claim = await runWrite(async (key) => {
    const result = await apiClient.POST('/claims', {
      params: { header: { 'Idempotency-Key': key } },
      body: {
        scholar_id: scholar,
        control_channel: channel,
        materials: links,
        ...(channel === 'email' ? { email: email.value.trim() } : {}),
        ...(reason.value.trim() ? { multi_portal_reason: reason.value.trim() } : {}),
      },
    })
    if (result.response.status === 409 && scholarId.value.trim().toLowerCase() === scholar) {
      if (result.error?.code === 'PORTAL_ALREADY_CLAIMED') {
        conflict.value = {
          kind: 'bound',
          scholarId: scholar,
          scholarName: selectedScholar.value?.name ?? '该学者门户',
          materials: links,
        }
      } else if (result.error?.code === 'EXISTING_PENDING_CLAIM') {
        const id: unknown = result.error.details?.claim_id
        conflict.value = {
          kind: 'pending',
          claimId: typeof id === 'string' && validUuid(id) ? id.toLowerCase() : undefined,
        }
      }
    }
    return expectData(result)
  })
  if (claim) {
    await router.push({
      path: `/console/claims/${claim.id}`,
      query: channel === 'email' && email.value.trim() ? { email: email.value.trim() } : undefined,
    })
  }
}
</script>

<template>
  <section class="console-stack max-w-3xl">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-1.5">
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">发起门户认领</h1>
        <InfoTip text="搜索并选中您的公开学者门户，完成身份验证后即可维护个人学术主页。" />
      </div>
      <RouterLink class="btn-secondary btn-sm" to="/console/claims">我的认领</RouterLink>
    </div>

    <!-- Step 1: Clean Scholar Picker (Zero raw UUID input!) -->
    <div class="console-card space-y-3">
      <ScholarPicker
        v-model="selectedScholar"
        scope="real"
        label="第一步：选择要认领的学者门户"
        placeholder="输入中文或英文姓名搜索公开学者…"
        show-claim-status
        @select="onScholarPicked"
      />

      <div
        v-if="selectedScholar"
        class="flex flex-wrap items-center justify-between gap-3 rounded-[var(--radius-sm)] border border-hairline bg-canvas px-3.5 py-2.5 text-[13px]"
      >
        <div class="min-w-0 space-y-0.5">
          <div class="flex flex-wrap items-center gap-2">
            <strong class="text-ink">{{ selectedScholar.name }}</strong>
            <span
              v-if="selectedClaimState === 'claimed'"
              class="tag tag-warn"
            >
              <BadgeCheck class="h-3 w-3" />
              <span>已被认证</span>
            </span>
            <span
              v-else-if="selectedClaimState === 'unclaimed'"
              class="tag tag-success"
            >
              可认领
            </span>
          </div>
          <div v-if="selectedScholarDetail" class="truncate text-[12px] text-ink-muted">
            {{ selectedScholarDetail }}
          </div>
        </div>
        <RouterLink
          :to="`/scholars/${selectedScholar.id}`"
          target="_blank"
          class="btn-ghost btn-sm shrink-0 no-underline"
        >
          <span>查看公开主页</span>
          <ExternalLink class="h-3 w-3" />
        </RouterLink>
      </div>

      <div
        v-if="selectedScholar && selectedClaimState === 'claimed' && !disputeOpen"
        class="flex flex-wrap items-center justify-between gap-3 rounded-[var(--radius-sm)] border border-sem-warn/30 bg-sem-warn-bg px-3.5 py-2.5 text-[13px]"
      >
        <span class="text-ink">该学者门户当前已被其他账号认领。如该主页实际属于您本人，请直接发起归属争议。</span>
        <button type="button" class="btn-danger-outline btn-sm shrink-0" @click="disputeOpen = true">
          发起归属争议
        </button>
      </div>
    </div>

    <OwnershipDisputeForm
      v-if="selectedScholar && (disputeOpen || conflict?.kind === 'bound')"
      :scholar-id="conflict?.kind === 'bound' ? conflict.scholarId : selectedScholar.id"
      :scholar-name="conflict?.kind === 'bound' ? conflict.scholarName : selectedScholar.name"
      :initial-materials="conflict?.kind === 'bound' ? conflict.materials : materials"
      @close="disputeOpen = false; conflict = null"
    />

    <p v-else-if="!channels.length" class="console-notice">当前没有可用的认领验证方式，请稍后重试。</p>

    <form
      v-else-if="selectedScholar && selectedClaimState !== 'claimed'"
      class="console-card console-form"
      @submit.prevent="submit"
    >
      <div class="console-grid">
        <label>
          身份验证方式
          <select v-model="controlChannel" class="field-select" aria-label="身份验证方式" required>
            <option v-for="channel in channels" :key="channel.value" :value="channel.value">
              {{ channel.label }}
            </option>
          </select>
        </label>
        <label v-if="controlChannel === 'email'">
          机构邮箱
          <input
            v-model.trim="email"
            type="email"
            class="field-input"
            maxlength="254"
            autocomplete="email"
            required
            placeholder="例如：name@institution.edu.cn"
          />
        </label>
      </div>

      <ClaimMaterials v-model="materials" />

      <label v-if="hasBinding">
        多门户认领原因
        <textarea
          v-model.trim="reason"
          class="field-textarea"
          rows="3"
          maxlength="1000"
          required
          placeholder="说明为什么您的公开科研记录对应不同的学者门户"
        />
      </label>

      <p v-if="error || formError" class="console-error" role="alert">{{ formError || error }}</p>

      <div v-if="conflict?.kind === 'pending'" class="console-actions">
        <RouterLink
          class="btn-secondary btn-sm"
          :to="conflict.claimId ? { name: 'console-claim', params: { claim_id: conflict.claimId } } : { name: 'console-claims' }"
        >
          查看已有认领申请
        </RouterLink>
      </div>

      <div class="console-actions border-t border-hairline pt-3">
        <button type="submit" class="btn-primary" :disabled="pending">
          {{ pending ? '正在提交…' : '提交认领申请' }}
        </button>
      </div>
    </form>
  </section>
</template>
