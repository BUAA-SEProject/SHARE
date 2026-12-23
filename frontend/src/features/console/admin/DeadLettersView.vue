<script setup lang="ts">
import { nextTick, onMounted, ref } from 'vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation } from '../console-api'
import { showDate, useAdminPage, type Schemas } from './admin-data'
import PipelineStepper from './PipelineStepper.vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'

type Attempt = Schemas['Resp_DeliveryAttempt']
const page = useAdminPage<Attempt>(async (cursor) => expectData(await apiClient.GET('/admin/delivery-dead-letters', {
  params: { query: { cursor, page_size: 20 } },
})))
const { rows, nextCursor, pending, error } = page
const { pending: writing, error: writeError, runWrite } = useMutation()
const selected = ref<Attempt | null>(null)
const retryFormEl = ref<HTMLElement | null>(null)
const reason = ref('')
const notice = ref('')
onMounted(() => page.reload(undefined))

function select(attempt: Attempt) {
  selected.value = attempt
  notice.value = ''
  reason.value = ''
  void nextTick(() => retryFormEl.value?.scrollIntoView({ behavior: 'smooth', block: 'center' }))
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
    <PipelineStepper active="dead-letters" />
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-1.5">
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">投递死信</h1>
        <InfoTip text="查看异步邮件投递失败原因，并在邮件服务恢复后为同一事件与收件人重新排队。" />
      </div>
      <div class="console-actions">
        <button class="btn-secondary" :disabled="pending || writing" @click="page.reload(undefined)">刷新</button>
      </div>
    </header>
    <section class="console-card console-stack">
      <div class="console-section-heading">
        <h2>失败记录</h2>
        <span class="console-badge" :class="rows.length ? 'console-badge--danger' : 'console-badge--success'">
          {{ rows.length ? `${rows.length} 条待处理` : '投递健康' }}
        </span>
      </div>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载死信…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>暂无待重发死信</strong>
        <p class="console-muted">当前所有站外邮件通知均正常投递或尚未触发死信。</p>
      </div>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>事件 ID</th><th>收件人 ID</th><th>失败信息</th><th>尝试次数</th><th>创建时间</th><th>操作</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td class="console-mono">{{ item.event_id }}</td>
            <td class="console-mono">{{ item.recipient_id }}</td>
            <td><span class="console-badge console-badge--danger">{{ item.last_error_code ?? '—' }}</span></td>
            <td>{{ item.attempt_count }}</td>
            <td>{{ showDate(item.created_at) }}</td>
            <td><button v-if="item.status === 'dead'" class="console-secondary" :disabled="writing" @click="select(item)">准备重发</button><span v-else class="console-badge console-badge--muted">{{ item.status }}</span></td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
    </section>
    <form v-if="selected" ref="retryFormEl" class="console-card console-form" @submit.prevent="retry">
      <div class="console-section-heading">
        <h2>重发邮件</h2>
        <button type="button" class="console-secondary" :disabled="writing" @click="selected = null">关闭</button>
      </div>
      <p class="console-muted">投递记录 <span class="console-mono">{{ selected.id }}</span> · 收件人 <span class="console-mono">{{ selected.recipient_id }}</span></p>
      <label>重发理由<textarea v-model.trim="reason" required maxlength="1000" rows="2"></textarea></label>
      <div class="console-actions">
        <button :disabled="writing">确认重发</button>
        <button type="button" class="console-secondary" :disabled="writing" @click="selected = null">取消</button>
      </div>
      <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
    </form>
  </section>
</template>
