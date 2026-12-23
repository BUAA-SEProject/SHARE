<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { API_BASE_URL, apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, mockEnabled, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'

type PublicScholar = components['schemas']['PublicScholar']
type PortalDisplay = Pick<components['schemas']['Resp_Scholar'], 'portal_version' | 'ordered_achievement_ids' | 'biography' | 'topic_ids'>
type PortalSnapshot = PublicScholar & PortalDisplay
type Topic = components['schemas']['Resp_Topic']
type Achievement = components['schemas']['Resp_AchievementSummary']

const account = useConsoleSession()
const { pending: loading, error: loadError, run } = useRequest()
const { pending: findingTopics, error: topicError, run: runTopics } = useRequest()
const { pending: findingWorks, error: workError, run: runWorks } = useRequest()
const { pending, error, runWrite } = useMutation()
const releasedBindings = ref<string[]>([])
const bindings = computed(() => account.session?.active_bindings.filter(({ id }) => !releasedBindings.value.includes(id)) ?? [])
const scholarId = ref('')
const binding = computed(() => bindings.value.find(({ scholar_id }) => scholar_id === scholarId.value))
const scholar = ref<PublicScholar | null>(null)
const portalVersion = ref<number | null>(null)
const biography = ref('')
const displayTopicIds = ref<string[]>([])
const orderedIds = ref<string[]>([])
const topics = ref<Topic[]>([])
const achievements = ref<Achievement[]>([])
const cursor = ref<string | null>(null)
const choice = ref('')
const released = ref(false)
const releaseOpen = ref(false)
const releaseReason = ref('')
const notice = ref('')
const formError = ref('')
const redirect = ref('')

const availableWorks = computed(() => achievements.value.filter(({ id }) => !orderedIds.value.includes(id)))
const missingTopicIds = computed(() => displayTopicIds.value.filter((id) => !topics.value.some((topic) => topic.id === id)))

watch(bindings, (items) => {
  if (!items.some(({ scholar_id }) => scholar_id === scholarId.value)) scholarId.value = items[0]?.scholar_id ?? ''
}, { immediate: true })

onMounted(() => account.refreshSession())

function hasPortalSnapshot(value: PublicScholar): value is PortalSnapshot {
  const snapshot = value as Partial<PortalSnapshot>
  return typeof snapshot.portal_version === 'number' && Number.isInteger(snapshot.portal_version)
    && snapshot.portal_version > 0 && Array.isArray(snapshot.ordered_achievement_ids)
    && snapshot.ordered_achievement_ids.every((id) => typeof id === 'string')
}

function applySnapshot(value: PortalDisplay) {
  portalVersion.value = value.portal_version
  orderedIds.value = [...value.ordered_achievement_ids]
  displayTopicIds.value = [...value.topic_ids]
  biography.value = value.biography
}

async function getTopics() {
  const result = await runTopics(async () => expectData(await apiClient.GET('/topics', {
    params: { query: { system: 'topic', system_version: 'topic-v1' } },
  })))
  if (result) topics.value = result.items.filter(({ active }) => active)
}

async function getAchievements(id: string, append = false) {
  const result = await runWorks(async () => expectData(await apiClient.POST('/scholars/{scholar_id}/achievements/search', {
    params: { path: { scholar_id: id } },
    body: { search_query: { mode: 'achievement', q: '', data_scope: 'mixed', page_size: 50, cursor: append ? cursor.value ?? undefined : undefined } },
  })))
  if (result && scholarId.value === id) {
    const confirmed = result.results.filter(({ confirmed_scholar_ids }) => confirmed_scholar_ids.includes(id))
    achievements.value = append ? [...achievements.value, ...confirmed] : confirmed
    cursor.value = result.next_cursor
  }
}

async function loadPortal(id: string) {
  if (!mockEnabled) {
    const ownerPortal = await run(async () => {
      const resp = await fetch(`${API_BASE_URL}/scholars/${encodeURIComponent(id)}/portal`, {
        credentials: 'include',
      })
      if (!resp.ok) {
        const err = await resp.json().catch(() => null)
        throw new Error(err?.message ?? `读取门户失败（HTTP ${resp.status}）`)
      }
      return (await resp.json()) as PortalSnapshot
    })
    if (!ownerPortal || scholarId.value !== id) return
    scholar.value = ownerPortal
    redirect.value = ''
    if (hasPortalSnapshot(ownerPortal)) {
      applySnapshot(ownerPortal)
      await Promise.all([getTopics(), getAchievements(id)])
    }
    return
  }
  const result = await run(async () => expectData(await apiClient.GET('/scholars/{scholar_id}', {
    params: { path: { scholar_id: id }, query: { data_scope: 'mixed' } },
  })))
  if (!result || scholarId.value !== id) return
  scholar.value = result.scholar
  portalVersion.value = null
  redirect.value = result.kind === 'merged' ? result.public_message ?? '此门户已合并。' : ''
  if (result.scholar && hasPortalSnapshot(result.scholar)) {
    applySnapshot(result.scholar)
    await Promise.all([getTopics(), getAchievements(id)])
  }
}

watch(scholarId, (id) => {
  scholar.value = null
  portalVersion.value = null
  achievements.value = []
  cursor.value = null
  choice.value = ''
  releaseOpen.value = false
  releaseReason.value = ''
  formError.value = ''
  redirect.value = ''
  notice.value = ''
  if (id) void loadPortal(id)
}, { immediate: true })

function nameFor(id: string): string {
  return achievements.value.find((a) => a.id === id)?.title ?? id
}

function addAchievement() {
  if (availableWorks.value.some(({ id }) => id === choice.value) && orderedIds.value.length < 200) {
    orderedIds.value.push(choice.value)
    choice.value = ''
  }
}

function move(index: number, distance: number) {
  const target = index + distance
  if (target < 0 || target >= orderedIds.value.length) return
  const [id] = orderedIds.value.splice(index, 1)
  orderedIds.value.splice(target, 0, id)
}

async function save() {
  const id = scholarId.value
  const version = portalVersion.value
  if (!binding.value || version === null) return
  notice.value = ''
  formError.value = ''
  if (biography.value.length > 2000 || displayTopicIds.value.length > 100 || orderedIds.value.length > 200) {
    formError.value = '最多填写 2000 字简介、选择 100 个主题和排序 200 项成果。'
    return
  }
  const body = {
    expected_version: version,
    biography: biography.value,
    display_topic_ids: [...displayTopicIds.value],
    ordered_achievement_ids: [...orderedIds.value],
  }
  const result = await runWrite(async (key) => expectData(await apiClient.PATCH('/scholars/{scholar_id}/portal', {
    params: { path: { scholar_id: id }, header: { 'Idempotency-Key': key } },
    body,
  })))
  if (result && scholarId.value === id) {
    applySnapshot(result)
    if (scholar.value) scholar.value = { ...scholar.value, biography: result.biography, topic_ids: result.topic_ids }
    notice.value = '门户显示内容已保存。'
  }
}

async function release() {
  const currentBinding = binding.value
  const reason = releaseReason.value.trim()
  if (!currentBinding || !reason) return
  notice.value = ''
  formError.value = ''
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/scholars/{scholar_id}/binding/release', {
    params: { path: { scholar_id: currentBinding.scholar_id }, header: { 'Idempotency-Key': key } },
    body: { expected_binding_version: currentBinding.version, reason },
  })))
  if (result) {
    releaseOpen.value = false
    releasedBindings.value.push(currentBinding.id)
    released.value = true
    await account.refreshSession()
  }
}
</script>

<template>
  <section class="console-stack">
    <div class="console-section-heading">
      <div class="console-heading-copy">
        <h1>我的学者门户</h1>
        <p>编辑已绑定门户的公开简介、研究主题与代表成果展示顺序。</p>
      </div>
      <RouterLink :class="bindings.length ? 'console-secondary' : 'console-primary'" to="/console/claims/new">
        {{ bindings.length ? '认领其他门户' : '发起门户认领' }}
      </RouterLink>
    </div>
    <p v-if="released" class="console-notice" role="status">已解除绑定。公开门户仍可访问。</p>
    <div v-if="!bindings.length" class="console-empty">
      <strong>当前尚未绑定学者门户</strong>
      <p class="console-muted">完成门户认领并通过审核后，即可在此维护个人公开资料与成果展示顺序。</p>
      <RouterLink class="console-primary" to="/console/claims/new">立即发起门户认领</RouterLink>
    </div>
    <template v-else>
      <div class="console-card console-filter-bar">
        <label class="console-filter-grow">选择已绑定门户
          <select v-model="scholarId" :disabled="pending || loading || findingWorks || findingTopics">
            <option v-for="item in bindings" :key="item.id" :value="item.scholar_id">{{ item.scholar_id }}</option>
          </select>
        </label>
        <div class="console-actions">
          <RouterLink v-if="scholarId" class="console-secondary" :to="`/scholars/${scholarId}`">查看公开门户</RouterLink>
          <button type="button" class="console-secondary" :disabled="!scholarId || pending || loading || findingWorks || findingTopics" @click="loadPortal(scholarId)">
            重新读取门户
          </button>
        </div>
        <p v-if="loading" class="console-muted" role="status">正在读取门户…</p>
        <p v-if="redirect" class="console-notice">{{ redirect }}</p>
      </div>
      <p v-if="error || loadError || formError" class="console-error" role="alert">{{ formError || error || loadError }}</p>
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
      <div v-if="scholar && portalVersion === null" class="console-card console-stack">
        <h2>{{ scholar.name }}</h2>
        <p v-if="scholar.biography" class="biography-preview">{{ scholar.biography }}</p>
        <p class="console-notice">服务端未提供门户编辑版本和当前成果顺序。取得编辑数据后即可保存修改。</p>
      </div>
      <form v-else-if="scholar" class="console-card console-form" @submit.prevent="save">
        <h2>编辑 {{ scholar.name }} 的门户</h2>
        <label>公开简介<textarea v-model="biography" maxlength="2000" rows="6" /></label>
        <fieldset>
          <legend>展示主题</legend>
          <p v-if="topicError" class="console-error" role="alert">{{ topicError }}</p>
          <p v-if="findingTopics" class="console-muted">正在读取主题…</p>
          <p v-else-if="!topics.length && !missingTopicIds.length" class="console-muted">当前没有可用主题。</p>
          <div class="topic-options">
            <label v-for="topic in topics" :key="topic.id">
              <input v-model="displayTopicIds" type="checkbox" :value="topic.id" /> {{ topic.name }}
            </label>
            <label v-for="id in missingTopicIds" :key="id">
              <input v-model="displayTopicIds" type="checkbox" :value="id" /> {{ id }}（当前主题列表未返回）
            </label>
          </div>
        </fieldset>
        <fieldset>
          <legend>展示顺序</legend>
          <p class="console-muted">优先展示以下成果。其余成果按统计年份降序、ID 升序展示。</p>
          <p v-if="workError" class="console-error" role="alert">{{ workError }}</p>
          <ol v-if="orderedIds.length" class="ordered-works">
            <li v-for="(id, index) in orderedIds" :key="id">
              <span>{{ nameFor(id) }}</span>
              <div class="console-actions">
                <button type="button" class="console-secondary" :disabled="!index" :aria-label="`上移 ${nameFor(id)}`" @click="move(index, -1)">上移</button>
                <button type="button" class="console-secondary" :disabled="index === orderedIds.length - 1" :aria-label="`下移 ${nameFor(id)}`" @click="move(index, 1)">下移</button>
                <button type="button" class="console-danger-outline" :aria-label="`移除 ${nameFor(id)}`" @click="orderedIds.splice(index, 1)">移除</button>
              </div>
            </li>
          </ol>
          <div v-if="availableWorks.length" class="console-filter-bar">
            <label class="console-filter-grow">添加关联成果
              <select v-model="choice" aria-label="添加关联成果">
                <option value="">选择成果</option>
                <option v-for="item in availableWorks" :key="item.id" :value="item.id">
                  {{ item.title }}{{ item.data_scope === 'simulated' ? '（模拟数据）' : '' }}
                </option>
              </select>
            </label>
            <div class="console-actions">
              <button type="button" class="console-secondary" :disabled="!choice || orderedIds.length >= 200" @click="addAchievement">添加到排序</button>
            </div>
          </div>
          <p v-if="findingWorks" class="console-muted" role="status">正在读取可排序成果…</p>
          <div v-if="cursor" class="console-actions">
            <button type="button" class="console-secondary" :disabled="findingWorks" @click="getAchievements(scholarId, true)">加载更多成果</button>
          </div>
        </fieldset>
        <div class="console-actions"><button type="submit" :disabled="pending || loading">{{ pending ? '正在保存…' : '保存门户' }}</button></div>
      </form>
      <section v-if="binding" class="console-card console-stack">
        <h2>解除门户绑定</h2>
        <p class="console-muted">解除后你将失去此门户的编辑权限。重新获得权限需要再次提交认领申请。</p>
        <div v-if="!releaseOpen" class="console-actions">
          <button type="button" class="console-danger-outline" :disabled="pending" @click="releaseOpen = true">解除绑定</button>
        </div>
        <form v-else class="console-form" @submit.prevent="release">
          <label>解除原因<textarea v-model.trim="releaseReason" rows="3" maxlength="1000" required /></label>
          <div class="console-actions">
            <button type="submit" class="console-danger" :disabled="pending || !releaseReason">确认解除</button>
            <button type="button" class="console-secondary" :disabled="pending" @click="releaseOpen = false">取消</button>
          </div>
        </form>
      </section>
    </template>
  </section>
</template>

<style scoped>
fieldset { display: grid; gap: 0.65rem; border: 0; padding: 0; margin: 0; min-inline-size: 0; }
legend { padding: 0; font-weight: 650; }
.topic-options { display: flex; gap: 0.6rem 1.25rem; flex-wrap: wrap; }
.topic-options label { display: inline-flex; align-items: center; gap: 0.3rem; }
.topic-options input { width: auto; }
.ordered-works { display: grid; gap: 0.65rem; margin: 0; }
.ordered-works li { overflow-wrap: anywhere; }
.ordered-works li .console-actions { margin-top: 0.35rem; }
.biography-preview { white-space: pre-wrap; }
</style>
