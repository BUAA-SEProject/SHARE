<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { MailWarning, RefreshCw, Send } from '@lucide/vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation } from '../console-api'
import { showDate, useAdminPage, type Schemas } from './admin-data'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'

type Attempt = Schemas['Resp_DeliveryAttempt']
const page = useAdminPage<Attempt>(async (cursor) =>
  expectData(
    await apiClient.GET('/admin/delivery-dead-letters', {
      params: { query: { cursor, page_size: 20 } },
    }),
  ),
)
const { rows, nextCursor, pending, error } = page
const { pending: writing, error: writeError, runWrite } = useMutation()
const selected = ref<Attempt | null>(null)
const reason = ref('')
const notice = ref('')
onMounted(() => page.reload(undefined))

function select(attempt: Attempt) {
  selected.value = attempt
  notice.value = ''
  writeError.value = ''
  reason.value = ''
}

async function retry() {
  const attempt = selected.value
  if (!attempt || attempt.status !== 'dead') return
  const result = await runWrite(async (key) =>
    expectData(
      await apiClient.POST('/admin/delivery-dead-letters/{delivery_attempt_id}/retry', {
        params: { path: { delivery_attempt_id: attempt.id }, header: { 'Idempotency-Key': key } },
        body: { reason: reason.value.trim() },
      }),
    ),
  )
  if (result) {
    notice.value = `已重新排队投递（尝试记录 ${result.id.slice(0, 8)}…）。`
    selected.value = null
    await page.reload(undefined)
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <MailWarning class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">邮件投递死信</h1>
        <InfoTip text="查看异步邮件投递失败原因，并在邮件服务恢复后为同一事件与收件人重新排队。" />
      </div>
      <div class="console-actions">
        <button class="btn-secondary" :disabled="pending || writing" @click="page.reload(undefined)">
          <RefreshCw class="h-3.5 w-3.5" />
          <span>刷新</span>
        </button>
      </div>
    </header>

    <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>

    <section class="console-card console-stack">
      <div class="console-section-heading">
        <h2>失败投递记录</h2>
        <span
          v-if="!pending && !error"
          class="console-badge"
          :class="rows.length ? 'console-badge--danger' : 'console-badge--success'"
        >
          {{ rows.length ? `当前 ${rows.length} 条待处理` : '投递健康' }}
        </span>
      </div>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载死信记录…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>暂无待重发死信</strong>
        <p class="console-muted">当前所有站外邮件通知均正常投递或尚未触发死信。</p>
      </div>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead>
            <tr>
              <th>事件标识</th>
              <th>收件人标识</th>
              <th>失败代码</th>
              <th>已重试</th>
              <th>创建时间</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in rows" :key="item.id">
              <td class="console-mono" :title="item.event_id">{{ item.event_id.slice(0, 8) }}…</td>
              <td class="console-mono" :title="item.recipient_id">{{ item.recipient_id.slice(0, 8) }}…</td>
              <td><span class="console-badge console-badge--danger">{{ item.last_error_code ?? '—' }}</span></td>
              <td class="tabular-nums">{{ item.attempt_count }} 次</td>
              <td>{{ showDate(item.created_at) }}</td>
              <td>
                <button
                  v-if="item.status === 'dead'"
                  class="btn-secondary btn-sm"
                  :disabled="writing"
                  @click="select(item)"
                >
                  <Send class="h-3 w-3" />
                  <span>重新投递</span>
                </button>
                <span v-else class="console-badge console-badge--muted">{{ item.status }}</span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-if="nextCursor">
        <button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button>
      </div>
    </section>

    <SlideDrawer
      :open="Boolean(selected)"
      title="重新投递失败邮件"
      :subtitle="selected ? `投递记录 ${selected.id.slice(0, 8)}… · 错误 ${selected.last_error_code ?? '未知'}` : ''"
      width="md"
      @close="selected = null"
    >
      <form v-if="selected" id="retry-dead-letter-form" class="console-form" @submit.prevent="retry">
        <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3 text-[12.5px] text-ink-secondary space-y-1">
          <div>事件 ID：<span class="console-mono text-ink">{{ selected.event_id }}</span></div>
          <div>收件人 ID：<span class="console-mono text-ink">{{ selected.recipient_id }}</span></div>
          <div>已尝试次数：<strong class="text-ink">{{ selected.attempt_count }} 次</strong></div>
        </div>
        <label>
          重发理由
          <textarea
            v-model.trim="reason"
            class="field-textarea"
            required
            maxlength="1000"
            rows="3"
            placeholder="例如：SMTP 通道已恢复，重新入队投递"
          />
        </label>
        <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
      </form>
      <template #footer>
        <button type="button" class="btn-secondary" :disabled="writing" @click="selected = null">取消</button>
        <button
          type="submit"
          form="retry-dead-letter-form"
          class="btn-primary"
          :disabled="writing || !reason.trim()"
        >
          <Send class="h-3.5 w-3.5" />
          <span>{{ writing ? '提交中…' : '确认重新投递' }}</span>
        </button>
      </template>
    </SlideDrawer>
  </section>
</template>
