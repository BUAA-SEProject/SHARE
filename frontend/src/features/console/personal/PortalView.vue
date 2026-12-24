<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import {
  ArrowDown,
  ArrowUp,
  ExternalLink,
  Trash2,
  UserCheck,
  UserCircle2,
} from '@lucide/vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import { API_BASE_URL, apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, mockEnabled, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'

type PublicScholar = components['schemas']['PublicScholar']
type PortalDisplay = Pick<
  components['schemas']['Resp_Scholar'],
  'portal_version' | 'ordered_achievement_ids' | 'biography' | 'topic_ids'
>
type PortalSnapshot = PublicScholar & PortalDisplay
type Topic = components['schemas']['Resp_Topic']
type Achievement = components['schemas']['Resp_AchievementSummary']

const account = useConsoleSession()
const { pending: loading, error: loadError, run } = useRequest()
const { pending: findingTopics, error: topicError, run: runTopics } = useRequest()
const { pending: findingWorks, error: workError, run: runWorks } = useRequest()
const { pending, error, runWrite } = useMutation()
const releasedBindings = ref<string[]>([])
const bindings = computed(
  () => account.session?.active_bindings.filter(({ id }) => !releasedBindings.value.includes(id)) ?? [],
)
const scholarId = ref('')
const binding = computed(() => bindings.value.find(({ scholar_id }) => scholar_id === scholarId.value))
const scholar = ref<PublicScholar | null>(null)
const portalVersion = ref<number | null>(null)
const biography = ref('')
const displayTopicIds = ref<string[]>([])
const orderedIds = ref<string[]>([])
const topics = ref<Topic[]>([])
const achievements = ref<Achievement[]>([])
const workSearchQuery = ref('')
const cursor = ref<string | null>(null)
const choice = ref('')
const released = ref(false)
const releaseOpen = ref(false)
const releaseReason = ref('')
const notice = ref('')
const formError = ref('')
const redirect = ref('')

const availableWorks = computed(() => {
  const needle = workSearchQuery.value.trim().toLowerCase()
  return achievements.value.filter(
    ({ id, title }) => !orderedIds.value.includes(id) && (!needle || title.toLowerCase().includes(needle)),
  )
})
const missingTopicIds = computed(() =>
  displayTopicIds.value.filter((id) => !topics.value.some((topic) => topic.id === id)),
)

watch(
  bindings,
  (items) => {
    if (!items.some(({ scholar_id }) => scholar_id === scholarId.value)) {
      scholarId.value = items[0]?.scholar_id ?? ''
    }
  },
  { immediate: true },
)

onMounted(() => account.refreshSession())

function hasPortalSnapshot(value: PublicScholar): value is PortalSnapshot {
  const snapshot = value as Partial<PortalSnapshot>
  return (
    typeof snapshot.portal_version === 'number' &&
    Number.isInteger(snapshot.portal_version) &&
    snapshot.portal_version > 0 &&
    Array.isArray(snapshot.ordered_achievement_ids) &&
    snapshot.ordered_achievement_ids.every((id) => typeof id === 'string')
  )
}

function applySnapshot(value: PortalDisplay) {
  portalVersion.value = value.portal_version
  orderedIds.value = [...value.ordered_achievement_ids]
  displayTopicIds.value = [...value.topic_ids]
  biography.value = value.biography
}

async function getTopics() {
  const result = await runTopics(async () =>
    expectData(
      await apiClient.GET('/topics', {
        params: { query: { system: 'topic', system_version: 'topic-v1' } },
      }),
    ),
  )
  if (result) topics.value = result.items.filter(({ active }) => active)
}

async function getAchievements(id: string, append = false) {
  const result = await runWorks(async () =>
    expectData(
      await apiClient.POST('/scholars/{scholar_id}/achievements/search', {
        params: { path: { scholar_id: id } },
        body: {
          search_query: {
            mode: 'achievement',
            q: '',
            data_scope: 'real',
            page_size: 50,
            cursor: append ? (cursor.value ?? undefined) : undefined,
          },
        },
      }),
    ),
  )
  if (result && scholarId.value === id) {
    const confirmed = result.results.filter(({ confirmed_scholar_ids }) =>
      confirmed_scholar_ids.includes(id),
    )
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
  const result = await run(async () =>
    expectData(
      await apiClient.GET('/scholars/{scholar_id}', {
        params: { path: { scholar_id: id }, query: { data_scope: 'real' } },
      }),
    ),
  )
  if (!result || scholarId.value !== id) return
  scholar.value = result.scholar
  portalVersion.value = null
  redirect.value = result.kind === 'merged' ? (result.public_message ?? '此门户已合并。') : ''
  if (result.scholar && hasPortalSnapshot(result.scholar)) {
    applySnapshot(result.scholar)
    await Promise.all([getTopics(), getAchievements(id)])
  }
}

watch(
  scholarId,
  (id) => {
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
  },
  { immediate: true },
)

function nameFor(id: string): string {
  return achievements.value.find((a) => a.id === id)?.title ?? id
}

function bindingOptionLabel(item: (typeof bindings.value)[number], idx: number): string {
  const enriched = item as typeof item & { scholar_name?: string }
  return enriched.scholar_name || (scholar.value?.id === item.scholar_id ? scholar.value.name : `学者门户 #${idx + 1}`)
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
  if (
    biography.value.length > 2000 ||
    displayTopicIds.value.length > 100 ||
    orderedIds.value.length > 200
  ) {
    formError.value = '最多填写 2000 字简介、选择 100 个主题和排序 200 项成果。'
    return
  }
  const body = {
    expected_version: version,
    biography: biography.value,
    display_topic_ids: [...displayTopicIds.value],
    ordered_achievement_ids: [...orderedIds.value],
  }
  const result = await runWrite(async (key) =>
    expectData(
      await apiClient.PATCH('/scholars/{scholar_id}/portal', {
        params: { path: { scholar_id: id }, header: { 'Idempotency-Key': key } },
        body,
      }),
    ),
  )
  if (result && scholarId.value === id) {
    applySnapshot(result)
    if (scholar.value) {
      scholar.value = { ...scholar.value, biography: result.biography, topic_ids: result.topic_ids }
    }
    notice.value = '门户显示内容已保存。'
  }
}

async function release() {
  const currentBinding = binding.value
  const reason = releaseReason.value.trim()
  if (!currentBinding || !reason) return
  notice.value = ''
  formError.value = ''
  const result = await runWrite(async (key) =>
    expectData(
      await apiClient.POST('/scholars/{scholar_id}/binding/release', {
        params: { path: { scholar_id: currentBinding.scholar_id }, header: { 'Idempotency-Key': key } },
        body: { expected_binding_version: currentBinding.version, reason },
      }),
    ),
  )
  if (result) {
    releaseOpen.value = false
    releasedBindings.value.push(currentBinding.id)
    released.value = true
    await account.refreshSession()
  }
}
</script>

<template>
  <section class="space-y-5">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">我的门户</h1>
      <div class="flex flex-wrap items-center gap-2">
        <RouterLink v-if="scholarId" class="btn-secondary btn-sm" :to="`/scholars/${scholarId}`">
          <ExternalLink class="h-3.5 w-3.5" />
          <span>查看公开主页</span>
        </RouterLink>
        <RouterLink
          :class="bindings.length ? 'btn-secondary btn-sm' : 'btn-primary btn-sm'"
          to="/console/claims/new"
        >
          <UserCheck class="h-3.5 w-3.5" />
          <span>{{ bindings.length ? '认领其他门户' : '认领门户' }}</span>
        </RouterLink>
      </div>
    </div>

    <p
      v-if="released"
      class="m-0 rounded-[var(--radius-sm)] border border-sem-success/25 bg-sem-success-bg px-3.5 py-2 text-[13px] text-sem-success"
      role="status"
    >
      已解除绑定。
    </p>

    <EmptyState
      v-if="!bindings.length"
      :icon="UserCircle2"
      title="尚未绑定学者门户"
      description="认领您的公开学者门户后，可编辑个人简介、研究领域与代表成果排序。"
    >
      <template #actions>
        <RouterLink class="btn-primary btn-sm" to="/console/claims/new">发起认领</RouterLink>
        <RouterLink class="btn-secondary btn-sm" to="/console/claims">查看认领进度</RouterLink>
      </template>
    </EmptyState>

    <template v-else>
      <!-- Bound Portal Switcher (only shown when > 1 bound portal) -->
      <div
        v-if="bindings.length > 1 || redirect"
        class="flex flex-wrap items-end justify-between gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-4"
      >
        <label v-if="bindings.length > 1" for="portal-select" class="min-w-[240px] flex-1 space-y-1">
          <span class="text-[12.5px] font-medium text-ink">切换已绑定门户</span>
          <select
            id="portal-select"
            v-model="scholarId"
            name="scholar_id"
            class="field-select text-[13px]"
            :disabled="pending || loading || findingWorks || findingTopics"
          >
            <option v-for="(item, idx) in bindings" :key="item.id" :value="item.scholar_id">
              {{ bindingOptionLabel(item, idx) }}
            </option>
          </select>
        </label>
        <p v-if="redirect" class="m-0 w-full text-[12.5px] text-sem-info">{{ redirect }}</p>
      </div>

      <p
        v-if="error || loadError || formError"
        class="m-0 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3.5 py-2 text-[13px] text-sem-danger"
        role="alert"
      >
        {{ formError || error || loadError }}
      </p>
      <p
        v-if="notice"
        class="m-0 rounded-[var(--radius-sm)] border border-sem-success/25 bg-sem-success-bg px-3.5 py-2 text-[13px] text-sem-success"
        role="status"
      >
        {{ notice }}
      </p>

      <div
        v-if="scholar && portalVersion === null"
        class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-2"
      >
        <h2 class="m-0 text-[16px] font-semibold text-ink">{{ scholar.name }}</h2>
        <p v-if="scholar.biography" class="m-0 whitespace-pre-wrap text-[13.5px] text-ink-secondary">
          {{ scholar.biography }}
        </p>
        <p class="m-0 text-[12.5px] text-ink-muted">
          服务端未提供门户编辑版本和当前成果顺序。取得编辑数据后即可保存修改。
        </p>
      </div>

      <form
        v-else-if="scholar"
        class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-5"
        @submit.prevent="save"
      >
        <div class="flex items-center justify-between border-b border-hairline pb-3">
          <h2 class="m-0 text-[16px] font-semibold text-ink">{{ scholar.name }}</h2>
        </div>

        <label for="portal-bio" class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">个人简介</span>
          <textarea id="portal-bio" v-model="biography" name="biography" maxlength="2000" rows="4" class="field-textarea" placeholder="介绍研究方向、任职经历或学术头衔…" />
        </label>

        <fieldset class="m-0 border-0 border-t border-hairline p-0 pt-4 space-y-2.5">
          <legend class="text-[13.5px] font-semibold text-ink">展示主题</legend>
          <p v-if="topicError" class="m-0 text-[12.5px] text-sem-danger" role="alert">
            {{ topicError }}
          </p>
          <p v-if="findingTopics" class="m-0 text-[12.5px] text-ink-muted">正在读取主题…</p>
          <p
            v-else-if="!topics.length && !missingTopicIds.length"
            class="m-0 text-[12.5px] text-ink-muted"
          >
            当前没有可用主题。
          </p>
          <div class="flex flex-wrap gap-2">
            <label
              v-for="topic in topics"
              :key="topic.id"
              :class="[
                'inline-flex cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border px-2.5 py-1 text-[12.5px] transition-colors',
                displayTopicIds.includes(topic.id)
                  ? 'border-brand/40 bg-brand-soft text-brand-ink font-medium'
                  : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong',
              ]"
            >
              <input v-model="displayTopicIds" type="checkbox" :value="topic.id" class="accent-brand" />
              <span>{{ topic.name }}</span>
            </label>
            <label
              v-for="id in missingTopicIds"
              :key="id"
              class="inline-flex cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border border-sem-warn/30 bg-sem-warn-bg px-2.5 py-1 text-[12px] text-sem-warn"
            >
              <input v-model="displayTopicIds" type="checkbox" :value="id" class="accent-brand" />
              <span>{{ id }}（当前主题列表未返回）</span>
            </label>
          </div>
        </fieldset>

        <fieldset class="m-0 border-0 border-t border-hairline p-0 pt-4 space-y-3">
          <div>
            <legend class="text-[13.5px] font-semibold text-ink">代表成果置顶</legend>
            <p class="mt-0.5 mb-0 text-[12.5px] text-ink-muted">
              置顶成果优先展示，其余成果按年份倒序排列。
            </p>
          </div>

          <p v-if="workError" class="m-0 text-[12.5px] text-sem-danger" role="alert">
            {{ workError }}
          </p>

          <ol v-if="orderedIds.length" class="m-0 list-none divide-y divide-hairline rounded-[var(--radius-sm)] border border-hairline p-0">
            <li
              v-for="(id, index) in orderedIds"
              :key="id"
              class="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5"
            >
              <span class="min-w-0 flex-1 text-[13px] text-ink">
                <span class="mr-2 font-mono text-[12px] text-ink-muted tabular-nums">{{ index + 1 }}.</span>
                <span>{{ nameFor(id) }}</span>
              </span>
              <div class="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="!index"
                  :aria-label="`上移 ${nameFor(id)}`"
                  @click="move(index, -1)"
                >
                  <ArrowUp class="h-3 w-3" />
                  <span>上移</span>
                </button>
                <button
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="index === orderedIds.length - 1"
                  :aria-label="`下移 ${nameFor(id)}`"
                  @click="move(index, 1)"
                >
                  <ArrowDown class="h-3 w-3" />
                  <span>下移</span>
                </button>
                <button
                  type="button"
                  class="btn-danger-outline btn-sm"
                  :aria-label="`移除 ${nameFor(id)}`"
                  @click="orderedIds.splice(index, 1)"
                >
                  <Trash2 class="h-3 w-3" />
                  <span>移除</span>
                </button>
              </div>
            </li>
          </ol>

          <div v-if="achievements.length > orderedIds.length" class="space-y-2">
            <input
              v-if="achievements.length > 8"
              v-model="workSearchQuery"
              type="search"
              class="field-input"
              placeholder="按题名关键词筛选可选成果…"
              aria-label="筛选可选成果"
            />
            <div class="flex flex-wrap items-end gap-2">
              <label class="min-w-[240px] flex-1 space-y-1">
                <span class="text-[12px] font-medium text-ink-secondary">添加关联成果</span>
                <select v-model="choice" aria-label="添加关联成果" class="field-select">
                  <option value="">选择成果（共 {{ availableWorks.length }} 项可选）</option>
                  <option v-for="item in availableWorks" :key="item.id" :value="item.id">
                    {{ item.title }}
                  </option>
                </select>
              </label>
              <button
                type="button"
                class="btn-secondary"
                :disabled="!choice || orderedIds.length >= 200"
                @click="addAchievement"
              >
                添加到排序
              </button>
            </div>
          </div>

          <p v-if="findingWorks" class="m-0 text-[12.5px] text-ink-muted" role="status">
            正在读取可排序成果…
          </p>
          <div v-if="cursor">
            <button
              type="button"
              class="btn-secondary btn-sm"
              :disabled="findingWorks"
              @click="getAchievements(scholarId, true)"
            >
              加载更多成果
            </button>
          </div>
        </fieldset>

        <div class="border-t border-hairline pt-4">
          <button type="submit" class="btn-primary" :disabled="pending || loading">
            {{ pending ? '正在保存…' : '保存门户' }}
          </button>
        </div>
      </form>

      <!-- Danger Zone: Unbind -->
      <section
        v-if="binding"
        class="rounded-[var(--radius-md)] border border-sem-danger/25 bg-surface p-5 space-y-3"
      >
        <div>
          <h2 class="m-0 text-[14.5px] font-semibold text-sem-danger">解除门户绑定</h2>
          <p class="mt-0.5 mb-0 text-[12.5px] text-ink-secondary">
            解除后将失去此门户的编辑权限；重新获得权限需要再次提交认领申请。
          </p>
        </div>
        <div v-if="!releaseOpen">
          <button
            type="button"
            class="btn-danger-outline btn-sm"
            :disabled="pending"
            @click="releaseOpen = true"
          >
            解除绑定
          </button>
        </div>
        <form v-else class="space-y-3" @submit.prevent="release">
          <label class="block space-y-1">
            <span class="text-[12.5px] font-medium text-ink">解除原因</span>
            <textarea
              v-model.trim="releaseReason"
              rows="3"
              maxlength="1000"
              required
              class="field-textarea"
            />
          </label>
          <div class="flex items-center gap-2">
            <button type="submit" class="btn-danger btn-sm" :disabled="pending || !releaseReason">
              确认解除
            </button>
            <button
              type="button"
              class="btn-secondary btn-sm"
              :disabled="pending"
              @click="releaseOpen = false"
            >
              取消
            </button>
          </div>
        </form>
      </section>
    </template>
  </section>
</template>
