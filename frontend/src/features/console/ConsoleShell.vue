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
  ListChecks,
  LogOut,
  MailWarning,
  ScrollText,
  ShieldAlert,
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
const isAuthPage = computed(() =>
  ['console-login', 'console-register', 'console-activate', 'console-reset'].includes(
    String(route.name),
  ),
)

const adminGroups = [
  {
    title: '工作台总览',
    items: [
      { path: 'overview', label: '运行总览', icon: Gauge },
    ],
  },
  {
    title: '数据采集',
    items: [
      { path: 'sources', label: '数据源管理', icon: Database },
      { path: 'tasks', label: '采集任务', icon: Activity },
      { path: 'import', label: '离线导入与 AI', icon: FileUp },
    ],
  },
  {
    title: '审核与治理',
    items: [
      { path: 'claims', label: '认领审核', icon: UserCheck },
      { path: 'changes', label: '变更与隐私', icon: FileCheck2 },
      { path: 'reviews', label: '质量复核', icon: AlertTriangle },
      { path: 'governance', label: '治理与 AI 消歧', icon: GitMerge },
      { path: 'organizations', label: '标准机构字典', icon: Building2 },
    ],
  },
  {
    title: '系统运维',
    items: [
      { path: 'audit', label: '审计日志', icon: ScrollText },
      { path: 'dead-letters', label: '邮件投递死信', icon: MailWarning },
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
    <!-- Secondary Console Sub-header (clean, compact, 1-line) -->
    <div class="border-b border-hairline bg-surface">
      <div class="mx-auto flex max-w-[1440px] flex-wrap items-center justify-between gap-3 px-4 py-2 lg:px-6">
        <div class="flex flex-wrap items-center gap-3">
          <RouterLink
            class="inline-flex items-center gap-1.5 text-[13.5px] font-semibold text-ink no-underline hover:text-brand"
            :to="{ name: 'console-home' }"
          >
            <LayoutDashboard class="h-4 w-4 text-brand" />
            <span>工作台</span>
          </RouterLink>
          <span v-if="mockEnabled" class="tag tag-warn">本地 Mock</span>

          <span class="h-3.5 w-px bg-hairline" aria-hidden="true" />

          <nav class="flex flex-wrap items-center gap-1" aria-label="工作台">
            <RouterLink
              :to="{ name: 'console-home' }"
              :class="[
                'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-2.5 py-1 text-[13px] font-medium no-underline transition-colors',
                route.name === 'console-home'
                  ? 'bg-brand-soft text-brand-ink'
                  : 'text-ink-secondary hover:bg-subtle hover:text-ink',
              ]"
            >
              概览
            </RouterLink>

            <template v-if="state.session">
              <RouterLink
                :to="{ name: 'console-claims' }"
                :class="[
                  'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-2.5 py-1 text-[13px] font-medium no-underline transition-colors',
                  route.path.startsWith('/console/claims')
                    ? 'bg-brand-soft text-brand-ink'
                    : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                ]"
              >
                <UserCheck class="h-3.5 w-3.5" />
                <span>门户认领</span>
              </RouterLink>

              <RouterLink
                :to="{ name: 'console-portal' }"
                :class="[
                  'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-2.5 py-1 text-[13px] font-medium no-underline transition-colors',
                  route.name === 'console-portal'
                    ? 'bg-brand-soft text-brand-ink'
                    : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                ]"
              >
                <UserCircle2 class="h-3.5 w-3.5" />
                <span>我的门户</span>
              </RouterLink>

              <RouterLink
                :to="{ name: 'console-submissions' }"
                :class="[
                  'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-2.5 py-1 text-[13px] font-medium no-underline transition-colors',
                  route.name === 'console-submissions'
                    ? 'bg-brand-soft text-brand-ink'
                    : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                ]"
              >
                <Inbox class="h-3.5 w-3.5" />
                <span>业务办理</span>
                <span
                  v-if="unreadCount > 0"
                  class="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-sem-danger px-1 font-mono text-[10.5px] font-semibold text-white tabular-nums"
                  aria-hidden="true"
                >
                  {{ unreadCount > 99 ? '99+' : unreadCount }}
                </span>
              </RouterLink>

              <RouterLink
                v-if="state.isAdmin"
                to="/console/admin"
                :class="[
                  'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-2.5 py-1 text-[13px] font-medium no-underline transition-colors',
                  inAdmin
                    ? 'bg-brand text-white'
                    : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                ]"
              >
                <ListChecks class="h-3.5 w-3.5" />
                <span>管理后台</span>
              </RouterLink>
            </template>

            <RouterLink
              v-else
              :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
              :class="[
                'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-2.5 py-1 text-[13px] font-medium no-underline transition-colors',
                route.name === 'console-submissions'
                  ? 'bg-brand-soft text-brand-ink'
                  : 'text-ink-secondary hover:bg-subtle hover:text-ink',
              ]"
            >
              <ShieldAlert class="h-3.5 w-3.5" />
              <span>隐私异议</span>
            </RouterLink>
          </nav>
        </div>

        <div v-if="state.session" class="flex flex-wrap items-center gap-2">
          <RouterLink
            :to="{ name: 'console-submissions', query: { tab: 'notifications' } }"
            class="btn-ghost btn-sm relative h-7 w-7 p-0"
            title="站内通知"
            aria-label="查看站内通知"
          >
            <Bell class="h-3.5 w-3.5" />
            <span
              v-if="unreadCount > 0"
              class="absolute top-1 right-1 h-1.5 w-1.5 rounded-full bg-sem-danger"
              aria-hidden="true"
            />
          </RouterLink>

          <span class="text-[12.5px] font-medium text-ink">{{ state.session.account.display_name }}</span>
          <span class="tag tag-neutral">{{ state.isAdmin ? '管理员' : '科研人员' }}</span>

          <RouterLink
            class="btn-secondary btn-sm gap-1"
            :to="{ name: 'console-change-password' }"
          >
            <KeyRound class="h-3 w-3" />
            <span>修改密码</span>
          </RouterLink>

          <button
            class="btn-ghost btn-sm gap-1 text-ink-secondary hover:text-sem-danger"
            type="button"
            :disabled="pending"
            @click="signOut"
          >
            <LogOut class="h-3 w-3" />
            <span>退出</span>
          </button>
        </div>
        <RouterLink
          v-else-if="!isAuthPage"
          class="btn-primary btn-sm"
          :to="{ name: 'console-login' }"
        >
          登录
        </RouterLink>
      </div>
    </div>

    <!-- System Notices -->
    <div
      v-if="state.capabilities?.maintenance || state.capabilitiesError || state.sessionError || error"
      class="mx-auto max-w-[1440px] space-y-2 px-4 pt-4 lg:px-6"
    >
      <p v-if="state.capabilities?.maintenance" class="console-warning m-0" role="status">
        平台正在维护，部分服务可能暂时不可用。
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

    <!-- Main Console Body: Grouped Sidebar for Admin vs Clean Container for Member/Auth -->
    <div class="mx-auto max-w-[1440px] px-4 py-5 lg:px-6">
      <div
        v-if="route.meta.consoleAccess && (!state.session || (inAdmin && !state.isAdmin))"
        class="mx-auto max-w-md rounded-[var(--radius-md)] border border-hairline bg-surface p-6 text-center"
      >
        <p class="m-0 text-[14px] font-medium text-ink">会话已失效或权限不可用。</p>
        <div class="mt-4 flex justify-center">
          <RouterLink
            class="btn-primary"
            :to="{ name: 'console-login', query: { next: route.fullPath } }"
          >
            重新登录
          </RouterLink>
        </div>
      </div>

      <div
        v-else-if="inAdmin && state.isAdmin"
        class="grid grid-cols-1 gap-6 lg:grid-cols-[220px_minmax(0,1fr)]"
      >
        <aside class="lg:sticky lg:top-[68px] lg:self-start">
          <nav
            class="rounded-[var(--radius-md)] border border-hairline bg-surface p-2.5"
            aria-label="管理后台"
          >
            <div
              v-for="(group, idx) in adminGroups"
              :key="group.title"
              :class="idx > 0 ? 'mt-3 border-t border-hairline pt-3' : ''"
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
                      ? 'bg-brand-soft text-brand-ink font-semibold'
                      : 'text-ink-secondary hover:bg-subtle hover:text-ink',
                  ]"
                >
                  <component :is="item.icon" class="h-3.5 w-3.5 shrink-0" />
                  <span class="truncate">{{ item.label }}</span>
                </RouterLink>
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

      <div v-else class="min-w-0">
        <RouterView v-slot="{ Component, route: page }">
          <component :is="Component" :key="String(page.name) + ':' + (state.session?.account.id ?? '')" />
        </RouterView>
      </div>
    </div>
  </div>
</template>
