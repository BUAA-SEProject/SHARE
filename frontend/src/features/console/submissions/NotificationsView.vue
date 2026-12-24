<script setup lang="ts">
import { ref } from 'vue'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { displayTime } from './records'

type Notification = components['schemas']['Resp_Notification']
const session = useConsoleSession()
const page = ref<components['schemas']['Resp_NotificationPage']>()
const unreadCount = ref<number>()
const unreadOnly = ref(false)
const cursors = ref<(string | undefined)[]>([undefined])
const { pending, error, run } = useRequest()
const { pending: marking, error: markError, runWrite } = useMutation()

async function loadPage() {
  const response = await run(async () => {
    const listed = expectData(await apiClient.GET('/notifications', {
      params: { query: { unread_only: unreadOnly.value, cursor: cursors.value.at(-1), page_size: 20 } },
    }))
    if (unreadOnly.value && cursors.value.length === 1) {
      return { listed, unread: listed.total }
    }
    try {
      const unread = expectData(await apiClient.GET('/notifications', {
        params: { query: { unread_only: true, page_size: 1 } },
      }))
      return { listed, unread: unread.total }
    } catch {
      return { listed, unread: undefined }
    }
  })
  if (response) {
    page.value = response.listed
    unreadCount.value = response.unread
    if (response.unread !== undefined) session.unreadCount = response.unread
  }
}

function filterPage() {
  cursors.value = [undefined]
  void loadPage()
}

function nextPage() {
  const next = page.value?.next_cursor
  if (!next) return
  cursors.value.push(next)
  void loadPage()
}

function previousPage() {
  cursors.value.pop()
  void loadPage()
}

async function markRead(notification: Notification) {
  const updated = await runWrite(async (key) => expectData(await apiClient.POST('/notifications/{notification_id}/read', {
    params: { path: { notification_id: notification.id }, header: { 'Idempotency-Key': key } },
  })))
  if (!updated) return
  if (unreadCount.value !== undefined) {
    unreadCount.value = Math.max(0, unreadCount.value - 1)
    session.unreadCount = unreadCount.value
  }
  if (unreadOnly.value) {
    filterPage()
  } else if (page.value) {
    page.value.items = page.value.items.map((item) => item.id === updated.id ? updated : item)
  }
}

function detailsLink(notification: Notification) {
  switch (notification.target_type) {
    case 'claim':
    case 'claim_application':
      return `/console/claims/${encodeURIComponent(notification.target_id)}`
    case 'submission':
    case 'correction':
      return { path: '/console/submissions', query: {
        tab: notification.target_type === 'submission' ? 'submissions' : 'corrections',
        record_id: notification.target_id,
      } }
    case 'privacy_request':
      return { path: '/console/submissions', query: { tab: 'privacy', privacy_request_id: notification.target_id } }
  }
}

void loadPage()
</script>

<template>
  <article class="console-card console-stack">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-2">
        <h2 class="m-0 text-[15px] font-semibold text-ink">站内通知</h2>
        <span v-if="unreadCount !== undefined" class="console-badge" :class="unreadCount > 0 ? 'console-badge--warning' : 'console-badge--muted'">
          {{ unreadCount }} 条未读
        </span>
      </div>
      <div class="console-actions">
        <label><input v-model="unreadOnly" type="checkbox" :disabled="pending || marking" @change="filterPage" /> 仅显示未读</label>
        <button type="button" class="btn-secondary btn-sm" :disabled="pending || marking" @click="loadPage">刷新通知</button>
      </div>
    </div>
    <p v-if="error" class="console-error" role="alert">{{ error }}</p>
    <p v-if="markError" class="console-error" role="alert">{{ markError }}</p>
    <p v-if="pending" class="console-muted" role="status">正在读取通知…</p>
    <div v-else-if="page && !page.items.length" class="console-empty">
      <strong>暂无{{ unreadOnly ? '未读' : '' }}站内通知</strong>
      <p class="console-muted">门户认领、成果补录或信息更正的审核动态会实时推送至此。</p>
    </div>
    <ul v-if="page?.items.length" class="notifications">
      <li v-for="notification in page.items" :key="notification.id" class="console-stack" :class="{ 'is-unread': !notification.read_at }">
        <div class="console-section-heading">
          <strong>{{ notification.summary }}</strong>
          <span class="console-badge" :class="notification.read_at ? 'console-badge--muted' : 'console-badge--warning'">
            {{ notification.read_at ? '已读' : '未读' }}
          </span>
        </div>
        <div class="console-actions">
          <time class="console-muted" :datetime="notification.created_at">{{ displayTime(notification.created_at) }}</time>
          <RouterLink v-if="detailsLink(notification)" class="console-pill-link" :to="detailsLink(notification)!">查看相关详情</RouterLink>
          <button v-if="!notification.read_at" type="button" class="console-secondary" :disabled="pending || marking" @click="markRead(notification)">标为已读</button>
        </div>
      </li>
    </ul>
    <div v-if="cursors.length > 1 || page?.next_cursor" class="console-actions">
      <button type="button" class="console-secondary" :disabled="pending || marking || cursors.length <= 1" @click="previousPage">上一页</button>
      <button type="button" class="console-secondary" :disabled="pending || marking || !page?.next_cursor" @click="nextPage">下一页</button>
    </div>
  </article>
</template>

<style scoped>
.notifications {
  display: grid;
  gap: 0.6rem;
  list-style: none;
  margin: 0;
  padding: 0;
}

.notifications li {
  padding: 0.85rem 1rem;
  border: 1px solid #dde8e2;
  border-radius: 0.62rem;
  background: #fbfdfc;
}

.notifications li.is-unread {
  border-left: 3px solid #b37a2d;
  background: #fffdf7;
}
</style>
