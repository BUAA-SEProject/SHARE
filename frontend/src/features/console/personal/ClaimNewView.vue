<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import ClaimMaterials from './ClaimMaterials.vue'
import { availableChannels, cleanedMaterials, emptyMaterial, validMaterials, validUuid, type Channel } from './claims'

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
const conflict = ref(false)

watch(channels, (options) => {
  if (!options.some(({ value }) => value === controlChannel.value)) {
    controlChannel.value = options[0]?.value ?? ''
  }
}, { immediate: true })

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
  conflict.value = false
  const channel = controlChannel.value
  const links = cleanedMaterials(materials.value)
  const scholar = scholarId.value.trim()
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
    conflict.value = result.response.status === 409
    return expectData(result)
  })
  if (claim) await router.push(`/console/claims/${claim.id}`)
}
</script>

<template>
  <section class="console-stack">
    <div class="console-section-heading">
      <h1>发起门户认领</h1>
      <RouterLink to="/console/claims">我的认领</RouterLink>
    </div>
    <form class="console-card console-form" @submit.prevent="search">
      <label>
        按姓名查找公开学者门户
        <input v-model="name" maxlength="200" required />
      </label>
      <div class="console-actions"><button type="submit" class="console-secondary" :disabled="searching">查找门户</button></div>
      <p v-if="searchError" class="console-error" role="alert">{{ searchError }}</p>
      <p v-if="matches && !matches.length" class="console-muted">未找到匹配的门户。</p>
      <ul v-if="matches?.length" class="scholar-matches">
        <li v-for="scholar in matches" :key="scholar.id">
          <RouterLink :to="`/scholars/${scholar.id}`">{{ scholar.name }}</RouterLink>
          <span v-if="scholar.source_affiliation_and_years.length" class="console-muted">{{ scholar.source_affiliation_and_years.join('、') }}</span>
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
          <input v-model.trim="scholarId" required maxlength="36" autocomplete="off" />
        </label>
        <label>
          身份验证方式
          <select v-model="controlChannel" aria-label="身份验证方式" required>
            <option v-for="channel in channels" :key="channel.value" :value="channel.value">{{ channel.label }}</option>
          </select>
        </label>
      </div>
      <label v-if="controlChannel === 'email'">
        机构邮箱
        <input v-model.trim="email" type="email" maxlength="254" autocomplete="email" required />
      </label>
      <ClaimMaterials v-model="materials" />
      <label v-if="hasBinding">
        多门户认领原因
        <textarea v-model.trim="reason" rows="3" maxlength="1000" required placeholder="说明为什么你的公开科研记录对应不同的学者门户" />
      </label>
      <p v-if="error || formError" class="console-error" role="alert">{{ formError || error }}</p>
      <div v-if="conflict" class="console-actions">
        <RouterLink to="/console/claims">查看已有申请</RouterLink>
        <RouterLink :to="{ path: '/console/submissions', query: { tab: 'privacy', scholar_id: scholarId } }">提交个人信息异议</RouterLink>
      </div>
      <div class="console-actions"><button type="submit" :disabled="pending">{{ pending ? '正在提交…' : '提交认领申请' }}</button></div>
    </form>
  </section>
</template>

<style scoped>
.scholar-matches { display: grid; gap: 0.75rem; padding: 0; margin: 0; list-style: none; }
.scholar-matches li { display: flex; align-items: center; flex-wrap: wrap; gap: 0.65rem; }
</style>
