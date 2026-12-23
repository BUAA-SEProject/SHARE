<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterLink, RouterView, useRoute, useRouter } from 'vue-router'
import { apiClient } from '../../api/client'
import { expectData, mockEnabled, useRequest } from './console-api'
import { useConsoleSession } from './session'
import './console.css'

const state = useConsoleSession()
const route = useRoute()
const router = useRouter()
const { pending, error, run } = useRequest()
const unreadCount = ref(0)
const inAdmin = computed(() => route.meta.consoleAccess === 'admin')
const isLoginPage = computed(() => route.name === 'console-login')
const adminLinks = [
  ['sources', '来源管理'], ['import', '文件导入'], ['tasks', '采集任务'],
  ['claims', '认领审核'], ['reviews', '复核队列'], ['changes', '补录、更正与隐私'],
  ['governance', '数据治理'], ['audit', '审计日志'], ['dead-letters', '投递死信'],
] as const

async function loadUnreadCount() {
  if (!state.session) {
    unreadCount.value = 0
    return
  }
  try {
    const page = expectData(await apiClient.GET('/notifications', {
      params: { query: { unread_only: true, page_size: 1 } },
    }))
    unreadCount.value = page.total ?? 0
  } catch {
    // 忽略侧栏未读角标的瞬时失败
  }
}

async function signOut() {
  await run(async () => {
    await state.signOut()
    unreadCount.value = 0
    await router.replace({ name: 'console-login' })
  })
}

function refreshOnFocus() {
  if (state.session) {
    void state.refreshSession()
    void loadUnreadCount()
  }
}

watch(() => state.session?.account.id, () => {
  void loadUnreadCount()
}, { immediate: true })

onMounted(() => window.addEventListener('focus', refreshOnFocus))
onUnmounted(() => window.removeEventListener('focus', refreshOnFocus))
</script>

<template>
  <div class="console-shell">
    <div class="console-topbar">
      <div class="console-topbar-left">
        <RouterLink class="console-title" :to="{ name: 'console-home' }">工作台</RouterLink>
        <span v-if="mockEnabled" class="console-badge console-badge--warning">本地 Mock</span>
        <nav class="console-nav" aria-label="工作台">
          <RouterLink :to="{ name: 'console-home' }">概览</RouterLink>
          <template v-if="state.session">
            <RouterLink :class="{ 'console-current': route.path.startsWith('/console/claims') }" :to="{ name: 'console-claims' }">
              门户认领
            </RouterLink>
            <RouterLink :to="{ name: 'console-portal' }">我的门户</RouterLink>
            <RouterLink :to="{ name: 'console-submissions' }">
              业务办理
              <span v-if="unreadCount > 0" class="console-unread-dot" aria-hidden="true">{{ unreadCount > 99 ? '99+' : unreadCount }}</span>
            </RouterLink>
            <RouterLink v-if="state.isAdmin" to="/console/admin" :class="{ 'console-current': inAdmin }">管理后台</RouterLink>
          </template>
          <RouterLink v-else :to="{ name: 'console-submissions', query: { tab: 'privacy' } }">隐私异议</RouterLink>
        </nav>
      </div>
      <div v-if="state.session" class="console-account">
        <span class="console-account-name">{{ state.session.account.display_name }}</span>
        <span class="console-badge console-badge--muted">{{ state.isAdmin ? '管理员' : '科研人员' }}</span>
        <RouterLink class="console-pill-link" :to="{ name: 'console-change-password' }">修改密码</RouterLink>
        <button class="console-secondary" type="button" :disabled="pending" @click="signOut">退出</button>
      </div>
      <RouterLink v-else-if="!isLoginPage" class="console-primary" :to="{ name: 'console-login' }">登录</RouterLink>
    </div>
    <nav v-if="inAdmin && state.isAdmin" class="console-admin-nav" aria-label="管理后台">
      <RouterLink v-for="[path, label] in adminLinks" :key="path" :to="`/console/admin/${path}`">{{ label }}</RouterLink>
    </nav>
    <p v-if="state.capabilities?.maintenance" class="console-warning" role="status">平台正在维护，部分服务可能暂时不可用。</p>
    <p v-if="state.capabilitiesError" class="console-warning" role="status">
      {{ state.capabilitiesError }} <button type="button" class="console-secondary" @click="state.refreshCapabilities">重试</button>
    </p>
    <p v-if="state.sessionError || error" class="console-error" role="alert">{{ error || state.sessionError }}</p>
    <div v-if="route.meta.consoleAccess && (!state.session || (inAdmin && !state.isAdmin))" class="console-card console-stack">
      <p>会话已失效或权限不可用。</p>
      <div class="console-actions">
        <RouterLink class="console-primary" :to="{ name: 'console-login', query: { next: route.fullPath } }">重新登录</RouterLink>
      </div>
    </div>
    <RouterView v-else v-slot="{ Component, route: page }">
      <component :is="Component" :key="String(page.name) + ':' + (state.session?.account.id ?? '')" />
    </RouterView>
  </div>
</template>
