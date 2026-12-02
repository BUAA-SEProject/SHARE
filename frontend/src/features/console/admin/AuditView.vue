<script setup lang="ts">
import { onMounted, reactive } from 'vue'
import { apiClient } from '../../../api/client'
import { expectData } from '../console-api'
import { localDateInput, showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'

type Interval = { start: string; end: string; actor: string; target: string; action: string }
const form = reactive<Interval>({
  start: localDateInput(Date.now() - 7 * 86_400_000), end: localDateInput(Date.now() + 60_000),
  actor: '', target: '', action: '',
})
const page = useAdminPage<Schemas['Resp_AuditEntry'], Interval>(async (cursor, filters) => {
  const start = new Date(filters.start)
  const end = new Date(filters.end)
  const duration = end.getTime() - start.getTime()
  if (!Number.isFinite(duration) || duration < 0 || duration > 366 * 86_400_000) {
    throw new Error('结束时间须晚于或等于开始时间，查询范围最多 366 天。')
  }
  return expectData(await apiClient.GET('/admin/audit-logs', {
    params: {
      query: {
        time_from: start.toISOString(), time_to: end.toISOString(), cursor, page_size: 20,
        actor_id: filters.actor || undefined, target_id: filters.target || undefined, action: filters.action || undefined,
      },
    },
  }))
})
const { rows, total, nextCursor, pending, error } = page

function reload() {
  return page.reload({ ...form })
}

onMounted(reload)
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <h1>审计日志</h1>
      <p>按时间、操作人和目标查找变更记录。单次查询最多连续 366 天。</p>
    </header>
    <section class="console-card console-stack">
      <form class="console-form" @submit.prevent="reload">
        <div class="console-grid">
          <label>开始时间<input v-model="form.start" type="datetime-local" :max="form.end" required></label>
          <label>结束时间<input v-model="form.end" type="datetime-local" :min="form.start" required></label>
          <label>操作人 ID（选填）<input v-model.trim="form.actor" :pattern="uuidPattern"></label>
          <label>目标 ID（选填）<input v-model.trim="form.target" :pattern="uuidPattern"></label>
          <label>操作类型（选填）<input v-model.trim="form.action"></label>
        </div>
        <div class="console-actions"><button :disabled="pending">查询审计</button></div>
      </form>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status">正在加载审计记录…</p>
      <p v-else-if="!rows.length" class="console-muted">暂无符合条件的审计记录。</p>
      <p v-else class="console-muted">已加载 {{ rows.length }} 条，共 {{ total }} 条。</p>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>时间</th><th>操作人</th><th>目标</th><th>操作</th><th>变更详情</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td>{{ showDate(item.occurred_at) }}</td><td>{{ item.actor_id }} · {{ item.role }}</td>
            <td>{{ item.target_type }} · {{ item.target_id }}</td><td>{{ item.action }}</td>
            <td><details>
              <summary>查看详情</summary>
              <p>理由 · {{ item.reason }}</p>
              <p>版本 {{ item.before_version ?? '—' }} → {{ item.after_version ?? '—' }}</p>
              <p>请求编号 {{ item.request_id }}</p>
              <pre v-if="Object.keys(item.field_diff).length">{{ JSON.stringify(item.field_diff, null, 2) }}</pre>
            </details></td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
    </section>
  </section>
</template>

<style scoped>
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
