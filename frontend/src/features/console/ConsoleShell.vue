<script setup lang="ts">
import { computed, onMounted, onUnmounted, watch } from 'vue'
import { RouterLink, RouterView, useRoute, useRouter } from 'vue-router'
import {
  Activity,
  Bell,
  Building2,
  CheckSquare,
  Gauge,
  Inbox,
  KeyRound,
  LayoutDashboard,
  LogOut,
  Sparkles,
  UserCheck,
  UserCircle2,
  Users,
} from '@lucide/vue'
import { mockEnabled, useRequest } from './console-api'
import { useConsoleSession } from './session'
import './console.css'

const state = useConsoleSession()
const route = useRoute()
const router = useRouter()
const { pending, error, run } = useRequest()

const inAdmin = computed(() => route.meta.consoleAccess === 'admin' || route.path.startsWith('/console/admin'))
const isPublicAuthRoute = computed(() =>
  ['console-login', 'console-register', 'console-activate', 'console-reset'].includes(
    String(route.name ?? ''),
  ),
)
const isNotificationsTab = computed(
  () => route.name === 'console-submissions' && route.query.tab === 'notifications',
)

const adminNav = [
  { path: '/console/admin/overview', label: '运行总览', icon: Gauge },
  { path: '/console/admin/collection', label: '采集与导入', icon: Activity },
  { path: '/console/admin/inbox', label: '统一审批', icon: CheckSquare },
  { path: '/console/admin/ai-governance', label: 'AI 自动治理', icon: Sparkles },
  { path: '/console/admin/users', label: '用户管理', icon: Users },
  { path: '/console/admin/catalog', label: '机构与运维', icon: Building2 },
] as const

async function signOut() {
  await run(async () => {
    await state.signOut()
    await router.replace({ name: 'console-login' })
  })
}

function refreshOnFocus() {
  if (state.session) {
    void state.refreshSession()
    void state.refreshUnreadCount()
  }
}

watch(
  () => state.session?.account.id,
  () => {
    void state.refreshUnreadCount()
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

      <!-- Streamlined Single-Sidebar Authenticated Workspace (No 18-row menu wall!) -->
      <div
        v-else-if="state.session && !isPublicAuthRoute"
        class="grid grid-cols-1 gap-6 lg:grid-cols-[224px_minmax(0,1fr)]"
      >
        <aside class="lg:sticky lg:top-[68px] lg:self-start">
          <nav
            class="rounded-[var(--radius-md)] border border-hairline bg-surface p-2.5"
            aria-label="工作台导航"
          >
            <!-- Clean Mode Switcher for Admin Accounts -->
            <div
              v-if="state.isAdmin"
              class="mb-3 grid grid-cols-2 gap-1 rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
              role="tablist"
              aria-label="切换工作区"
            >
              <RouterLink
                to="/console"
                :class="[
                  'inline-flex h-7 items-center justify-center rounded-[4px] text-[12px] font-semibold no-underline transition-colors',
                  !inAdmin
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
              >
                个人工作台
              </RouterLink>
              <RouterLink
                to="/console/admin/overview"
                :class="[
                  'inline-flex h-7 items-center justify-center rounded-[4px] text-[12px] font-semibold no-underline transition-colors',
                  inAdmin
                    ? 'bg-surface text-brand shadow-xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
              >
                管理后台
              </RouterLink>
            </div>

            <!-- Admin 4-Workspace Navigation (only 6 concise items) -->
            <div v-if="state.isAdmin && inAdmin">
              <div class="flex items-center justify-between px-2.5 pb-1.5">
                <span class="text-[11px] font-semibold tracking-wider text-ink-muted uppercase">
                  平台管理
                </span>
                <span v-if="mockEnabled" class="tag tag-warn px-1.5 py-0 text-[10px]">Mock</span>
              </div>
              <div class="flex flex-wrap gap-1 lg:flex-col">
                <RouterLink
                  v-for="item in adminNav"
                  :key="item.path"
                  :to="item.path"
                  :class="[
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-2 text-[13px] font-medium no-underline transition-colors',
                    route.path === item.path
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <component :is="item.icon" class="h-4 w-4 shrink-0" />
                  <span class="truncate">{{ item.label }}</span>
                </RouterLink>
              </div>
            </div>

            <!-- Personal Researcher Workspace Navigation (5 concise items) -->
            <div v-else>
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
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-2 text-[13px] font-medium no-underline transition-colors',
                    route.name === 'console-home'
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <LayoutDashboard class="h-4 w-4 shrink-0" />
                  <span>概览</span>
                </RouterLink>

                <RouterLink
                  :to="{ name: 'console-portal' }"
                  :class="[
                    'flex items-center justify-between gap-2 rounded-[var(--radius-sm)] px-2.5 py-2 text-[13px] font-medium no-underline transition-colors',
                    route.name === 'console-portal'
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <span class="flex items-center gap-2">
                    <UserCircle2 class="h-4 w-4 shrink-0" />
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
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-2 text-[13px] font-medium no-underline transition-colors',
                    route.path.startsWith('/console/claims')
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <UserCheck class="h-4 w-4 shrink-0" />
                  <span>门户认领</span>
                </RouterLink>

                <RouterLink
                  :to="{ name: 'console-submissions' }"
                  :class="[
                    'flex items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-2 text-[13px] font-medium no-underline transition-colors',
                    route.name === 'console-submissions' && !isNotificationsTab
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <Inbox class="h-4 w-4 shrink-0" />
                  <span>补录与更正</span>
                </RouterLink>

                <RouterLink
                  :to="{ name: 'console-submissions', query: { tab: 'notifications' } }"
                  :class="[
                    'flex items-center justify-between gap-2 rounded-[var(--radius-sm)] px-2.5 py-2 text-[13px] font-medium no-underline transition-colors',
                    isNotificationsTab
                      ? 'bg-brand-soft font-semibold text-brand-ink'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <span class="flex items-center gap-2">
                    <Bell class="h-4 w-4 shrink-0" />
                    <span>站内通知</span>
                  </span>
                  <span
                    v-if="state.unreadCount > 0"
                    class="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-sem-danger px-1 font-mono text-[10.5px] font-semibold text-white tabular-nums"
                  >
                    {{ state.unreadCount > 99 ? '99+' : state.unreadCount }}
                  </span>
                </RouterLink>
              </div>
            </div>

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
