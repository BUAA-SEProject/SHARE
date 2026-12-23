<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterLink, RouterView, useRoute, useRouter } from 'vue-router'
import {
  Activity,
  AlertTriangle,
  Bell,
  Building2,
  Database,
  FileCheck2,
  FileUp,
  Gauge,
  GitMerge,
  Inbox,
  KeyRound,
  LayoutDashboard,
  LogOut,
  MailWarning,
  ScrollText,
  UserCheck,
  UserCircle2,
} from '@lucide/vue'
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
const isPublicAuthRoute = computed(() =>
  ['console-login', 'console-register', 'console-activate', 'console-reset-password'].includes(
    String(route.name ?? ''),
  ),
)
const isNotificationsTab = computed(
  () => route.name === 'console-submissions' && route.query.tab === 'notifications',
)

const adminGroups = [
  {
    title: '治理后台',
    items: [
      { path: 'overview', label: '运行总览', icon: Gauge },
      { path: 'sources', label: '数据源', icon: Database },
      { path: 'tasks', label: '采集任务', icon: Activity },
      { path: 'import', label: '离线导入', icon: FileUp },
    ],
  },
  {
    title: '审核与治理',
    items: [
      { path: 'claims', label: '认领审核', icon: UserCheck },
      { path: 'changes', label: '变更与隐私', icon: FileCheck2 },
      { path: 'reviews', label: '质量复核', icon: AlertTriangle },
      { path: 'governance', label: '实体治理', icon: GitMerge },
      { path: 'organizations', label: '机构字典', icon: Building2 },
    ],
  },
  {
    title: '系统运维',
    items: [
      { path: 'audit', label: '审计日志', icon: ScrollText },
      { path: 'dead-letters', label: '邮件死信', icon: MailWarning },
    ],
  },
] as const

async function loadUnreadCount() {
  if (!state.session) {
    unreadCount.value = 0
    return
  }
  try {
    const page = expectData(
      await apiClient.GET('/notifications', {
        params: { query: { unread_only: true, page_size: 1 } },
      }),
    )
    unreadCount.value = page.total ?? 0
  } catch {
    // Non-blocking badge refresh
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

watch(
  () => state.session?.account.id,
  () => {
    void loadUnreadCount()
  },
  { immediate: true },
)

onMounted(() => window.addEventListener('focus', refreshOnFocus))
onUnmounted(() => window.removeEventListener('focus', refreshOnFocus))
</script>

<template>
  <div class="console-shell min-h-[calc(100dvh-52px)] bg-canvas">
    <!-- System Notices -->
    <div
      v-if="state.capabilities?.maintenance || state.capabilitiesError || state.sessionError || error"
      class="mx-auto max-w-[1440px] space-y-2 px-4 pt-4 lg:px-6"
    >
      <p v-if="state.capabilities?.maintenance" class="console-warning m-0" role="status">
        平台正在维护，部分服务暂不可用。
      </p>
      <p v-if="state.capabilitiesError" class="console-warning m-0" role="status">
        {{ state.capabilitiesError }}
        <button type="button" class="btn-secondary btn-sm ml-2" @click="state.refreshCapabilities">
          重试
        </button>
      </p>
      <p v-if="state.sessionError || error" class="console-error m-0" role="alert">
        {{ error || state.sessionError }}
      </p>
    </div>

    <!-- Main Container -->
    <div class="mx-auto max-w-[1440px] px-4 py-5 lg:px-6">
      <div
        v-if="route.meta.consoleAccess && (!state.session || (inAdmin && !state.isAdmin))"
        class="mx-auto max-w-md rounded-[var(--radius-md)] border border-hairline bg-surface p-6 text-center"
      >
        <p class="m-0 text-[14px] font-medium text-ink">会话已失效或权限不足</p>
        <div class="mt-4 flex justify-center">
          <RouterLink
            class="btn-primary"
            :to="{ name: 'console-login', query: { next: route.fullPath } }"
          >
            重新登录
          </RouterLink>
        </div>
      </div>

      <!-- Unified Single-Sidebar Authenticated Workspace (Zero Double-Header Stack) -->
      <div
        v-else-if="state.session && !isPublicAuthRoute"
        class="grid grid-cols-1 gap-6 lg:grid-cols-[220px_minmax(0,1fr)]"
      >
        <aside class="lg:sticky lg:top-[68px] lg:self-start">
          <nav
            class="rounded-[var(--radius-md)] border border-hairline bg-surface p-2.5"
            aria-label="工作台导航"
          >
            <!-- Personal Workspace Group -->
            <div>
              <div class="flex items-center justify-between px-2.5 pb-1.5">
                <span class="text-[11px] font-semibold tracking-wider text-ink-muted uppercase">
                  个人工作台
                </span>
                <span v-if="mockEnabled" class="tag tag-warn px-1.5 py-0 text-[10px]">Mock</span>
              </div>
              <div class="flex flex-wrap gap-1 lg:flex-col">
                <RouterLink
                  :to="{ name: 'console-home' }"
                  :class="[
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 text-[13px] font-medium no-underline transition-colors',
                    route.name === 'console-home'
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <LayoutDashboard class="h-3.5 w-3.5 shrink-0" />
                  <span>概览</span>
                </RouterLink>

                <RouterLink
                  :to="{ name: 'console-portal' }"
                  :class="[
                    'flex items-center justify-between gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 text-[13px] font-medium no-underline transition-colors',
                    route.name === 'console-portal'
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <span class="flex items-center gap-2">
                    <UserCircle2 class="h-3.5 w-3.5 shrink-0" />
                    <span>我的门户</span>
                  </span>
                  <span
                    v-if="state.session.active_bindings.length"
                    class="font-mono text-[11px] text-ink-muted tabular-nums"
                  >
                    {{ state.session.active_bindings.length }}
                  </span>
                </RouterLink>

                <RouterLink
                  :to="{ name: 'console-claims' }"
                  :class="[
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 text-[13px] font-medium no-underline transition-colors',
                    route.path.startsWith('/console/claims')
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <UserCheck class="h-3.5 w-3.5 shrink-0" />
                  <span>门户认领</span>
                </RouterLink>

                <RouterLink
                  :to="{ name: 'console-submissions' }"
                  :class="[
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 text-[13px] font-medium no-underline transition-colors',
                    route.name === 'console-submissions' && !isNotificationsTab
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <Inbox class="h-3.5 w-3.5 shrink-0" />
                  <span>补录与更正</span>
                </RouterLink>

                <RouterLink
                  :to="{ name: 'console-submissions', query: { tab: 'notifications' } }"
                  :class="[
                    'flex items-center justify-between gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 text-[13px] font-medium no-underline transition-colors',
                    isNotificationsTab
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <span class="flex items-center gap-2">
                    <Bell class="h-3.5 w-3.5 shrink-0" />
                    <span>站内通知</span>
                  </span>
                  <span
                    v-if="unreadCount > 0"
                    class="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-sem-danger px-1 font-mono text-[10.5px] font-semibold text-white tabular-nums"
                  >
                    {{ unreadCount > 99 ? '99+' : unreadCount }}
                  </span>
                </RouterLink>
              </div>
            </div>

            <!-- Admin Groups (only for admin) -->
            <template v-if="state.isAdmin">
              <div
                v-for="group in adminGroups"
                :key="group.title"
                class="mt-3 border-t border-hairline pt-3"
              >
                <div class="px-2.5 pb-1.5 text-[11px] font-semibold tracking-wider text-ink-muted uppercase">
                  {{ group.title }}
                </div>
                <div class="flex flex-wrap gap-1 lg:flex-col">
                  <RouterLink
                    v-for="item in group.items"
                    :key="item.path"
                    :to="`/console/admin/${item.path}`"
                    :class="[
                      'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 text-[13px] font-medium no-underline transition-colors',
                      route.path === `/console/admin/${item.path}`
                        ? 'bg-brand-soft font-semibold text-brand-ink'
                        : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                    ]"
                  >
                    <component :is="item.icon" class="h-3.5 w-3.5 shrink-0" />
                    <span class="truncate">{{ item.label }}</span>
                  </RouterLink>
                </div>
              </div>
            </template>

            <!-- Compact Account Footer -->
            <div class="mt-3 border-t border-hairline pt-3">
              <div class="mb-2 flex items-center justify-between gap-2 px-2.5">
                <span class="truncate text-[12.5px] font-semibold text-ink">
                  {{ state.session.account.display_name }}
                </span>
                <span class="tag tag-neutral shrink-0 px-1.5 py-0 text-[10.5px]">
                  {{ state.isAdmin ? '管理员' : '科研人员' }}
                </span>
              </div>
              <div class="flex flex-wrap gap-1 lg:flex-col">
                <RouterLink
                  :to="{ name: 'console-change-password' }"
                  :class="[
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 text-[12.5px] font-medium no-underline transition-colors',
                    route.name === 'console-change-password'
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <KeyRound class="h-3.5 w-3.5 shrink-0" />
                  <span>修改密码</span>
                </RouterLink>
                <button
                  type="button"
                  :disabled="pending"
                  class="flex w-full cursor-pointer items-center gap-2 rounded-[var(--radius-sm)] border-0 bg-transparent px-2.5 py-1.5 text-left text-[12.5px] font-medium text-ink-secondary transition-colors hover:bg-sem-danger-bg hover:text-sem-danger"
                  @click="signOut"
                >
                  <LogOut class="h-3.5 w-3.5 shrink-0" />
                  <span>退出登录</span>
                </button>
              </div>
            </div>
          </nav>
        </aside>

        <div class="min-w-0">
          <RouterView v-slot="{ Component, route: page }">
            <component :is="Component" :key="String(page.name) + ':' + (state.session?.account.id ?? '')" />
          </RouterView>
        </div>
      </div>

      <!-- Unauthenticated Clean Container -->
      <div v-else class="min-w-0">
        <RouterView v-slot="{ Component, route: page }">
          <component :is="Component" :key="String(page.name)" />
        </RouterView>
      </div>
    </div>
  </div>
</template>
