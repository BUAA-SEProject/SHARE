<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { apiClient } from '../../../api/client'
import { expectData, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { claimStatusLabel, claimStatuses, channelLabel, type Claim } from './claims'
import InfoTip from '../../../shared/ui/InfoTip.vue'

const account = useConsoleSession()
const { pending, error, run } = useRequest()
const entries = ref<Claim[]>([])
const scholarNames = ref<Record<string, string>>({})
const status = ref('')
const appliedStatus = ref('')
const cursor = ref<string | null>(null)

async function resolveScholarNames(ids: string[]) {
  const missing = [...new Set(ids)].filter((id) => id && !scholarNames.value[id])
  if (!missing.length) return
  await Promise.all(
    missing.map(async (id) => {
      try {
        const res = await apiClient.GET('/scholars/{scholar_id}', {
          params: { path: { scholar_id: id }, query: { data_scope: 'real' } },
        })
        if (res.data?.scholar?.name) {
          scholarNames.value = { ...scholarNames.value, [id]: res.data.scholar.name }
        }
      } catch {
        // fallback to short UUID
      }
    }),
  )
}

async function loadMore(append = false) {
  const requestedStatus = append ? appliedStatus.value : status.value
  const page = await run(async () => expectData(await apiClient.GET('/claims', {
    params: { query: { scope: 'mine', claim_status: requestedStatus || undefined, page_size: 20, cursor: append ? cursor.value ?? undefined : undefined } },
  })))
  if (!page) return
  const mine = page.items.filter((item) => item.account_id === account.session?.account.id)
  entries.value = append ? [...entries.value, ...mine] : mine
  appliedStatus.value = requestedStatus
  cursor.value = page.next_cursor
  void resolveScholarNames(mine.map((item) => item.scholar_id))
}

function claimBadgeClass(statusValue: string): string {
  if (statusValue === 'approved') return 'tag tag-success'
  if (statusValue === 'rejected') return 'tag tag-danger'
  if (statusValue === 'needs_supplement') return 'tag tag-warn'
  if (statusValue === 'pending_review') return 'tag tag-brand'
  return 'tag tag-neutral'
}

function displayScholarName(entry: Claim): string {
  const enriched = (entry as Claim & { scholar_name?: string }).scholar_name
  if (enriched) return enriched
  return scholarNames.value[entry.scholar_id] || '学者门户'
}

onMounted(() => loadMore())
</script>

<template>
  <section class="console-stack">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-1.5">
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">我的门户认领</h1>
        <InfoTip text="查看已发起的学者门户认领申请、核验状态与审核进度。" />
      </div>
      <RouterLink class="btn-primary" to="/console/claims/new">发起新认领</RouterLink>
    </div>
    <form class="console-card console-filter-bar" @submit.prevent="loadMore()">
      <label>申请状态
        <select v-model="status" class="field-select">
          <option value="">全部状态</option>
          <option v-for="(label, value) in claimStatuses" :key="value" :value="value">{{ label }}</option>
        </select>
      </label>
      <div class="console-actions"><button type="submit" class="btn-secondary" :disabled="pending">查询</button></div>
    </form>
    <p v-if="error" role="alert" class="console-error">{{ error }}</p>
    <p v-else-if="pending && !entries.length" role="status" class="console-muted">正在读取申请…</p>
    <div v-else-if="!entries.length" class="console-empty">
      <strong>当前没有可显示的认领申请</strong>
      <p class="console-muted">认领本人公开学者门户后，可维护公开简介、展示主题和成果排序。</p>
      <RouterLink class="console-primary" to="/console/claims/new">立即发起认领</RouterLink>
    </div>
    <div v-if="entries.length" class="console-card console-table-wrap">
      <table class="console-table">
        <thead><tr><th scope="col">学者门户</th><th scope="col">状态</th><th scope="col">验证方式</th><th scope="col">提交时间</th><th scope="col">操作</th></tr></thead>
        <tbody>
          <tr v-for="entry in entries" :key="entry.id">
            <td>
              <RouterLink class="font-medium text-brand hover:underline" :to="`/scholars/${entry.scholar_id}`">
                {{ displayScholarName(entry) }}
              </RouterLink>
            </td>
            <td><span :class="claimBadgeClass(entry.claim_status)">{{ claimStatusLabel(entry.claim_status) }}</span></td>
            <td>{{ channelLabel(entry.control_channel) }}</td>
            <td>{{ new Date(entry.created_at).toLocaleString('zh-CN') }}</td>
            <td><RouterLink class="console-pill-link" :to="`/console/claims/${entry.id}`">查看详情</RouterLink></td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="cursor" class="console-actions"><button type="button" class="console-secondary" :disabled="pending" @click="loadMore(true)">加载下一页</button></div>
  </section>
</template>
