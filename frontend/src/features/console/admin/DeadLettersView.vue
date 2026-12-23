<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation } from '../console-api'
import { showDate, useAdminPage, type Schemas } from './admin-data'

type Attempt = Schemas['Resp_DeliveryAttempt']
const page = useAdminPage<Attempt>(async (cursor) => expectData(await apiClient.GET('/admin/delivery-dead-letters', {
  params: { query: { cursor, page_size: 20 } },
})))
const { rows, nextCursor, pending, error } = page
const { pending: writing, error: writeError, runWrite } = useMutation()
const selected = ref<Attempt | null>(null)
const reason = ref('')
const notice = ref('')
onMounted(() => page.reload(undefined))

function select(attempt: Attempt) {
  selected.value = attempt
  notice.value = ''
  reason.value = ''
}

async function retry() {
  const attempt = selected.value
  if (!attempt || attempt.status !== 'dead') return
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/admin/delivery-dead-letters/{delivery_attempt_id}/retry', {
    params: { path: { delivery_attempt_id: attempt.id }, header: { 'Idempotency-Key': key } },
    body: { reason: reason.value.trim() },
  })))
  if (result) {
    notice.value = '已创建新投递尝试 ' + result.id + '。'
    selected.value = null
    await page.reload(undefined)
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <h1>邮件死信</h1>
      <p>查看投递失败原因，为同一事件和收件人重新排队。</p>
    </header>
    <section class="console-card console-stack">
      <div class="console-actions">
        <h2>失败记录</h2>
        <button class="console-secondary" :disabled="pending || writing" @click="page.reload(undefined)">刷新</button>
      </div>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status">正在加载死信…</p>
      <p v-else-if="!rows.length" class="console-muted">暂无待重发死信。</p>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>事件 ID</th><th>收件人 ID</th><th>失败信息</th><th>尝试次数</th><th>创建时间</th><th>操作</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td>{{ item.event_id }}</td><td>{{ item.recipient_id }}</td><td>{{ item.last_error_code ?? '—' }}</td>
            <td>{{ item.attempt_count }}</td><td>{{ showDate(item.created_at) }}</td>
            <td><button v-if="item.status === 'dead'" class="console-secondary" :disabled="writing" @click="select(item)">准备重发</button><span v-else>{{ item.status }}</span></td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
    </section>
    <form v-if="selected" class="console-card console-form" @submit.prevent="retry">
      <h2>重发邮件</h2>
      <p>投递记录 {{ selected.id }} · 收件人 {{ selected.recipient_id }}</p>
      <label>重发理由<textarea v-model.trim="reason" required maxlength="1000"></textarea></label>
      <div class="console-actions">
        <button :disabled="writing">确认重发</button>
        <button type="button" class="console-secondary" :disabled="writing" @click="selected = null">取消</button>
      </div>
      <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
    </form>
  </section>
</template>
