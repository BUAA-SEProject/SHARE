<script setup lang="ts">
import { ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  Activity,
  AlertTriangle,
  ArrowRight,
  Bell,
  FileEdit,
  GitMerge,
  ShieldAlert,
  ShieldCheck,
  UserCheck,
  UserCircle2,
} from '@lucide/vue'
import { apiClient } from '../../api/client'
import { expectData } from './console-api'
import { useConsoleSession } from './session'

const route = useRoute()
const state = useConsoleSession()
const unreadCount = ref<number | null>(null)

watch(
  () => state.session?.account.id,
  async (id) => {
    if (!id) {
      unreadCount.value = null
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
      unreadCount.value = null
    }
  },
  { immediate: true },
)
</script>

<template>
  <div class="space-y-5">
    <!-- Clean Editorial Header Row -->
    <div class="flex flex-wrap items-center justify-between gap-4 border-b border-hairline pb-4">
      <div>
        <div class="mb-1 flex items-center gap-2">
          <span class="tag tag-brand">
            {{ state.session ? (state.isAdmin ? '治理与科研双角色' : '科研人员') : '访客入口' }}
          </span>
        </div>
        <h1 class="m-0 text-[22px] font-semibold tracking-tight text-ink">
          {{ state.session ? `${state.session.account.display_name}的工作台` : '科研人员工作台' }}
        </h1>
        <p class="mt-1 mb-0 text-[13px] text-ink-secondary">
          {{
            state.session
              ? state.isAdmin
                ? '统一处理数据裁决、实体治理、采集流水线以及个人学者门户事务。'
                : '管理已认领的学者门户，办理成果补录与更正，并跟踪站内审核进度。'
              : '登录后可认领学者门户、维护公开资料与成果条目，或直接免登录提交隐私异议。'
          }}
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <template v-if="state.session">
          <RouterLink v-if="state.isAdmin" class="btn-primary" to="/console/admin/claims">
            <ShieldCheck class="h-4 w-4" />
            <span>进入治理台</span>
          </RouterLink>
          <RouterLink
            :class="state.isAdmin ? 'btn-secondary' : 'btn-primary'"
            :to="{ name: 'console-claim-new' }"
          >
            <UserCheck class="h-4 w-4" />
            <span>发起门户认领</span>
          </RouterLink>
        </template>
        <template v-else>
          <RouterLink class="btn-primary" :to="{ name: 'console-login' }">登录工作台</RouterLink>
          <RouterLink
            v-if="state.capabilities?.registration"
            class="btn-secondary"
            :to="{ name: 'console-register' }"
          >
            创建账号
          </RouterLink>
        </template>
      </div>
    </div>

    <p
      v-if="route.query.notice === 'admin-required'"
      class="m-0 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3.5 py-2.5 text-[13px] text-sem-danger"
      role="alert"
    >
      此功能需要管理员权限。
    </p>

    <!-- Authenticated Workspace Grid -->
    <template v-if="state.session">
      <div class="grid grid-cols-1 gap-4 md:grid-cols-3">
        <RouterLink
          :to="{ name: 'console-portal' }"
          class="group flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-5 no-underline transition-colors hover:border-brand/40"
        >
          <div>
            <div class="flex items-center justify-between gap-2">
              <span class="flex h-8 w-8 items-center justify-center rounded-[var(--radius-sm)] bg-brand-soft text-brand">
                <UserCircle2 class="h-4 w-4" />
              </span>
              <span
                :class="[
                  'tag tabular-nums',
                  state.session.active_bindings.length ? 'tag-success' : 'tag-neutral',
                ]"
              >
                已绑定 {{ state.session.active_bindings.length }} 个
              </span>
            </div>
            <h2 class="mt-3 mb-1 text-[15px] font-semibold text-ink">我的学术档案</h2>
            <p class="m-0 text-[12.5px] leading-relaxed text-ink-secondary">
              维护已绑定门户的公开简介、研究主题及代表成果展示排序。
            </p>
          </div>
          <span class="mt-4 inline-flex items-center gap-1 text-[12.5px] font-medium text-brand">
            <span>管理门户</span>
            <ArrowRight class="h-3.5 w-3.5 transition-transform group-hover:translate-x-0.5" />
          </span>
        </RouterLink>

        <RouterLink
          :to="{ name: 'console-submissions' }"
          class="group flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-5 no-underline transition-colors hover:border-brand/40"
        >
          <div>
            <div class="flex items-center justify-between gap-2">
              <span class="flex h-8 w-8 items-center justify-center rounded-[var(--radius-sm)] bg-subtle text-ink-secondary">
                <FileEdit class="h-4 w-4" />
              </span>
              <span class="tag tag-neutral">补录 · 更正 · 隐私</span>
            </div>
            <h2 class="mt-3 mb-1 text-[15px] font-semibold text-ink">业务办理</h2>
            <p class="m-0 text-[12.5px] leading-relaxed text-ink-secondary">
              提交成果补录草稿、字段信息更正或个人信息隐私异议，实时跟进审核结果。
            </p>
          </div>
          <span class="mt-4 inline-flex items-center gap-1 text-[12.5px] font-medium text-brand">
            <span>前往办理</span>
            <ArrowRight class="h-3.5 w-3.5 transition-transform group-hover:translate-x-0.5" />
          </span>
        </RouterLink>

        <RouterLink
          :to="{ name: 'console-submissions', query: { tab: 'notifications' } }"
          class="group flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-5 no-underline transition-colors hover:border-brand/40"
        >
          <div>
            <div class="flex items-center justify-between gap-2">
              <span class="flex h-8 w-8 items-center justify-center rounded-[var(--radius-sm)] bg-subtle text-ink-secondary">
                <Bell class="h-4 w-4" />
              </span>
              <span
                v-if="unreadCount !== null"
                :class="['tag tabular-nums', unreadCount > 0 ? 'tag-warn' : 'tag-neutral']"
              >
                {{ unreadCount }} 条未读
              </span>
            </div>
            <h2 class="mt-3 mb-1 text-[15px] font-semibold text-ink">站内通知</h2>
            <p class="m-0 text-[12.5px] leading-relaxed text-ink-secondary">
              接收门户认领、成果补录更正审核反馈与平台系统状态提醒。
            </p>
          </div>
          <span class="mt-4 inline-flex items-center gap-1 text-[12.5px] font-medium text-brand">
            <span>查看通知</span>
            <ArrowRight class="h-3.5 w-3.5 transition-transform group-hover:translate-x-0.5" />
          </span>
        </RouterLink>
      </div>

      <!-- Admin Quick Launch Strip -->
      <section
        v-if="state.isAdmin"
        class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5"
      >
        <div class="mb-3 flex items-center justify-between gap-2">
          <div>
            <h2 class="m-0 text-[15px] font-semibold text-ink">治理台高频入口</h2>
            <p class="mt-0.5 mb-0 text-[12.5px] text-ink-secondary">
              直达人工裁决队列、对象化治理与数据流水线运维。
            </p>
          </div>
          <RouterLink class="btn-secondary btn-sm" to="/console/admin">全部治理模块</RouterLink>
        </div>

        <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-4">
          <RouterLink
            to="/console/admin/claims"
            class="flex items-center gap-2.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 px-3.5 py-2.5 text-[13px] font-medium text-ink no-underline hover:border-brand/40 hover:bg-brand-soft/40"
          >
            <UserCheck class="h-4 w-4 text-brand" />
            <span>门户认领审核</span>
          </RouterLink>
          <RouterLink
            to="/console/admin/reviews"
            class="flex items-center gap-2.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 px-3.5 py-2.5 text-[13px] font-medium text-ink no-underline hover:border-brand/40 hover:bg-brand-soft/40"
          >
            <AlertTriangle class="h-4 w-4 text-sem-warn" />
            <span>质量复核队列</span>
          </RouterLink>
          <RouterLink
            to="/console/admin/governance"
            class="flex items-center gap-2.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 px-3.5 py-2.5 text-[13px] font-medium text-ink no-underline hover:border-brand/40 hover:bg-brand-soft/40"
          >
            <GitMerge class="h-4 w-4 text-brand" />
            <span>对象合并与覆写</span>
          </RouterLink>
          <RouterLink
            to="/console/admin/tasks"
            class="flex items-center gap-2.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 px-3.5 py-2.5 text-[13px] font-medium text-ink no-underline hover:border-brand/40 hover:bg-brand-soft/40"
          >
            <Activity class="h-4 w-4 text-ink-secondary" />
            <span>采集任务与进度</span>
          </RouterLink>
        </div>
      </section>
    </template>

    <!-- Unauthenticated Entry Cards -->
    <div v-else class="grid grid-cols-1 gap-4 md:grid-cols-2">
      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
        <div class="flex h-8 w-8 items-center justify-center rounded-[var(--radius-sm)] bg-brand-soft text-brand">
          <UserCircle2 class="h-4 w-4" />
        </div>
        <h2 class="mt-3 mb-1 text-[15px] font-semibold text-ink">学者门户与成果维护</h2>
        <p class="m-0 text-[13px] leading-relaxed text-ink-secondary">
          注册并登录科研账号后，可认领本人公开学者门户、补录成果、提交更正与维护展示顺序。
        </p>
        <div class="mt-4 flex flex-wrap gap-2">
          <RouterLink class="btn-primary btn-sm" :to="{ name: 'console-login' }">已有账号登录</RouterLink>
          <RouterLink
            v-if="state.capabilities?.registration"
            class="btn-secondary btn-sm"
            :to="{ name: 'console-register' }"
          >
            创建账号
          </RouterLink>
        </div>
      </div>

      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
        <div class="flex h-8 w-8 items-center justify-center rounded-[var(--radius-sm)] bg-subtle text-ink-secondary">
          <ShieldAlert class="h-4 w-4" />
        </div>
        <h2 class="mt-3 mb-1 text-[15px] font-semibold text-ink">免登录隐私异议通道</h2>
        <p class="m-0 text-[13px] leading-relaxed text-ink-secondary">
          若对公开学者门户的展示或个人信息有异议，无需登录即可直接提交或凭一次性令牌撤回。
        </p>
        <div class="mt-4">
          <RouterLink
            class="btn-secondary btn-sm"
            :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
          >
            提交隐私异议
          </RouterLink>
        </div>
      </div>
    </div>
  </div>
</template>
