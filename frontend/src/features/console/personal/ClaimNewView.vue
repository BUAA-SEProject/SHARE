<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import ClaimMaterials from './ClaimMaterials.vue'
import OwnershipDisputeForm from './OwnershipDisputeForm.vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import { availableChannels, cleanedMaterials, emptyMaterial, validMaterials, validUuid, type Channel, type Material } from './claims'

const route = useRoute()
const router = useRouter()
const account = useConsoleSession()
const { pending, error, runWrite } = useMutation()
const { pending: searching, error: searchError, run: runSearch } = useRequest()
const channels = computed(() => availableChannels(account.capabilities))
const hasBinding = computed(() => !!account.session?.active_bindings.length)
const initialScholar = typeof route.query.scholar_id === 'string' ? route.query.scholar_id : ''
const scholarId = ref(initialScholar)
const name = ref('')
const matches = ref<components['schemas']['Resp_ScholarSummary'][] | null>(null)
const controlChannel = ref<Channel | ''>('')
const email = ref('')
const reason = ref('')
const materials = ref([emptyMaterial()])
const formError = ref('')
type ClaimConflict =
  | { kind: 'bound'; scholarId: string; materials: Material[] }
  | { kind: 'pending'; claimId?: string }
const conflict = ref<ClaimConflict | null>(null)
const disputeOpen = ref(false)

watch(channels, (options) => {
  if (!options.some(({ value }) => value === controlChannel.value)) {
    controlChannel.value = options[0]?.value ?? ''
  }
}, { immediate: true })

watch(scholarId, () => {
  conflict.value = null
  disputeOpen.value = false
  error.value = ''
})

async function search() {
  const query = name.value.trim()
  if (!query) return
  matches.value = null
  const page = await runSearch(async () => expectData(await apiClient.POST('/search/scholars', {
    body: { search_query: { mode: 'scholar', q: query, data_scope: 'real', page_size: 20 } },
  })))
  if (page) matches.value = page.results
}

async function submit() {
  formError.value = ''
  conflict.value = null
  disputeOpen.value = false
  const channel = controlChannel.value
  const links = cleanedMaterials(materials.value)
  const scholar = scholarId.value.trim().toLowerCase()
  if (!validUuid(scholar) || !channel || !channels.value.some(({ value }) => value === channel)) {
    formError.value = '请选择公开学者门户和可用的验证方式。'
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
        conflict.value = { kind: 'bound', scholarId: scholar, materials: links }
      } else if (result.error?.code === 'EXISTING_PENDING_CLAIM') {
        const id: unknown = result.error.details?.claim_id
        conflict.value = { kind: 'pending', claimId: typeof id === 'string' && validUuid(id) ? id.toLowerCase() : undefined }
      }
    }
    return expectData(result)
  })
  if (claim) await router.push(`/console/claims/${claim.id}`)
}
</script>

<template>
  <section class="console-stack max-w-4xl">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-1.5">
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">发起门户认领</h1>
        <InfoTip text="先按姓名查找目标公开学者门户，再选择身份验证方式并补充公开佐证材料。" />
      </div>
      <RouterLink class="btn-secondary" to="/console/claims">我的认领</RouterLink>
    </div>
    <form class="console-card console-stack" @submit.prevent="search">
      <div class="console-filter-bar">
        <label class="console-filter-grow">
          按姓名查找公开学者门户
          <input v-model="name" class="field-input" maxlength="200" required placeholder="输入学者姓名、英文名或别名（例如：Robillard）" />
        </label>
        <div class="console-actions">
          <button type="submit" class="btn-secondary" :disabled="searching">{{ searching ? '查找中…' : '查找门户' }}</button>
        </div>
      </div>
      <p v-if="searchError" class="console-error" role="alert">{{ searchError }}</p>
      <p v-if="matches && !matches.length" class="console-muted">未找到匹配的真实公开学者门户，可尝试英文姓名或部分关键词。</p>
      <ul v-if="matches?.length" class="scholar-matches">
        <li v-for="scholar in matches" :key="scholar.id">
          <div class="scholar-match-info">
            <RouterLink :to="`/scholars/${scholar.id}`" target="_blank">{{ scholar.name }}</RouterLink>
            <span v-if="scholar.source_affiliation_and_years.length" class="console-muted">
              {{ [...new Set(scholar.source_affiliation_and_years)].slice(0, 3).join('、') }}
            </span>
          </div>
          <button type="button" class="console-secondary" :disabled="scholarId === scholar.id" @click="scholarId = scholar.id">
            {{ scholarId === scholar.id ? '已选择' : '选择此门户' }}
          </button>
        </li>
      </ul>
    </form>
    <p v-if="!channels.length" class="console-notice">当前没有可用的认领验证方式。请稍后重试。</p>
    <form v-else class="console-card console-form" @submit.prevent="submit">
      <div class="console-grid">
        <label>
          学者门户 ID
          <input v-model.trim="scholarId" class="field-input font-mono text-[12.5px]" required maxlength="36" autocomplete="off" placeholder="可从上方搜索选择或粘贴 UUID" />
        </label>
        <label>
          身份验证方式
          <select v-model="controlChannel" class="field-select" aria-label="身份验证方式" required>
            <option v-for="channel in channels" :key="channel.value" :value="channel.value">{{ channel.label }}</option>
          </select>
        </label>
      </div>
      <label v-if="controlChannel === 'email'">
        机构邮箱
        <input v-model.trim="email" type="email" maxlength="254" autocomplete="email" required placeholder="用于接收一次性控制验证码" />
      </label>
      <ClaimMaterials v-model="materials" />
      <label v-if="hasBinding">
        多门户认领原因
        <textarea v-model.trim="reason" rows="3" maxlength="1000" required placeholder="说明为什么你的公开科研记录对应不同的学者门户" />
      </label>
      <p v-if="error || formError" class="console-error" role="alert">{{ formError || error }}</p>
      <div v-if="conflict" class="console-actions">
        <button
          v-if="conflict.kind === 'bound'"
          type="button"
          class="console-danger-outline"
          :disabled="disputeOpen"
          @click="disputeOpen = true"
        >发起绑定争议</button>
        <RouterLink v-else class="console-secondary" :to="conflict.claimId ? { name: 'console-claim', params: { claim_id: conflict.claimId } } : { name: 'console-claims' }">
          查看已有申请
        </RouterLink>
      </div>
      <div class="console-actions"><button type="submit" :disabled="pending">{{ pending ? '正在提交…' : '提交认领申请' }}</button></div>
    </form>
    <OwnershipDisputeForm
      v-if="conflict?.kind === 'bound' && disputeOpen"
      :scholar-id="conflict.scholarId"
      :initial-materials="conflict.materials"
      @close="disputeOpen = false"
    />
  </section>
</template>

<style scoped>
.scholar-matches { display: grid; gap: 0.55rem; padding: 0; margin: 0; list-style: none; }
.scholar-matches li {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.65rem;
  padding: 0.65rem 0.85rem;
  border: 1px solid #dbe7e1;
  border-radius: 0.55rem;
  background: #f9fcfb;
}
.scholar-match-info { display: grid; gap: 0.15rem; }
</style>
