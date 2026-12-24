<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  ArrowRight,
  Bell,
  Check,
  ExternalLink,
  FileEdit,
  ShieldAlert,
  Sparkles,
  UserCheck,
  UserCircle2,
  X,
} from '@lucide/vue'
import { apiClient } from '../../api/client'
import type { components } from '../../api/generated/schema'
import {
  listPortalSuggestedContributions,
  respondPortalSuggestedContribution,
  type PortalSuggestedContributionCase,
} from './admin/admin-workspace-api'
import { achievementTypeLabelsShort } from './admin/admin-ai'
import { expectData } from './console-api'
import { useConsoleSession } from './session'
import { displayTime } from './submissions/records'

type Notification = components['schemas']['Resp_Notification']
type BoundScholar = { id: string; name: string; affiliation: string }

const route = useRoute()
const state = useConsoleSession()
const notifications = ref<Notification[]>([])
const unreadCount = computed(() => state.unreadCount)
const boundScholars = ref<BoundScholar[]>([])
const pendingClaimsCount = ref(0)
const suggestedCases = ref<PortalSuggestedContributionCase[]>([])
const actingSuggestedId = ref<string | null>(null)
const suggestedNotice = ref('')

const hasBoundPortals = computed(() => (state.session?.active_bindings.length ?? 0) > 0)

async function respondSuggested(item: PortalSuggestedContributionCase, action: 'confirm' | 'reject') {
  actingSuggestedId.value = item.id
  suggestedNotice.value = ''
  try {
    await respondPortalSuggestedContribution(item.id, { action, scholar_id: item.scholar_id })
    suggestedCases.value = suggestedCases.value.filter((c) => c.id !== item.id)
    suggestedNotice.value =
      action === 'confirm'
        ? `已将 ${item.works.length} 项成果关联到您的学者门户`
        : '已排除该组成果，后续不再推送'
  } catch (err) {
    suggestedNotice.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    actingSuggestedId.value = null
  }
}

watch(
  () => state.session?.account.id,
  async (id) => {
    if (!id || !state.session) {
      notifications.value = []
      boundScholars.value = []
      pendingClaimsCount.value = 0
      suggestedCases.value = []
      return
    }
    const bindings = state.session.active_bindings
    void Promise.all([
      state.refreshUnreadCount(),
      (async () => {
        if (!bindings.length) {
          suggestedCases.value = []
          return
        }
        try {
          const res = await listPortalSuggestedContributions()
          suggestedCases.value = res.items.slice(0, 6)
        } catch {
          suggestedCases.value = []
        }
      })(),
      (async () => {
        try {
          const page = expectData(
            await apiClient.GET('/notifications', { params: { query: { page_size: 5 } } }),
          )
          notifications.value = page.items
        } catch {
          notifications.value = []
        }
      })(),
      (async () => {
        try {
          const claims = expectData(
            await apiClient.GET('/claims', { params: { query: { scope: 'mine', page_size: 20 } } }),
          )
          pendingClaimsCount.value = claims.items.filter((c) =>
            ['submitted', 'verifying', 'needs_supplement', 'pending_review'].includes(c.claim_status),
          ).length
        } catch {
          pendingClaimsCount.value = 0
        }
      })(),
      (async () => {
        const resolved: BoundScholar[] = []
        for (const b of bindings.slice(0, 3)) {
          try {
            const detail = expectData(
              await apiClient.GET('/scholars/{scholar_id}', {
                params: { path: { scholar_id: b.scholar_id }, query: { data_scope: 'real' } },
              }),
            )
            if (detail.scholar) {
              resolved.push({
                id: b.scholar_id,
                name: detail.scholar.name,
                affiliation: detail.scholar.affiliations?.[0]?.name ?? '',
              })
            }
          } catch {
            // fallback
          }
        }
        boundScholars.value = resolved
      })(),
    ])
  },
  { immediate: true },
)
</script>

<template>
  <div class="space-y-5">
    <!-- Clean Header -->
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3.5">
      <h1 class="m-0 text-[20px] font-semibold tracking-tight text-ink">
        {{ state.session ? `你好，${state.session.account.display_name}` : '科研工作台' }}
      </h1>

      <div class="flex flex-wrap items-center gap-2">
        <template v-if="state.session">
          <RouterLink
            v-if="!hasBoundPortals"
            class="btn-primary btn-sm"
            :to="{ name: 'console-claim-new' }"
          >
            <UserCheck class="h-3.5 w-3.5" />
            <span>认领学者门户</span>
          </RouterLink>
          <RouterLink
            v-else
            class="btn-primary btn-sm"
            :to="{ name: 'console-portal' }"
          >
            <UserCircle2 class="h-3.5 w-3.5" />
            <span>维护我的门户</span>
          </RouterLink>
          <RouterLink
            class="btn-secondary btn-sm"
            :to="{ name: 'console-submissions' }"
          >
            <FileEdit class="h-3.5 w-3.5" />
            <span>补录 / 纠错</span>
          </RouterLink>
        </template>
        <template v-else>
          <RouterLink class="btn-primary btn-sm" :to="{ name: 'console-login' }">登录</RouterLink>
          <RouterLink
            v-if="state.capabilities?.registration"
            class="btn-secondary btn-sm"
            :to="{ name: 'console-register' }"
          >
            注册账号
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

    <!-- Authenticated Actionable Dashboard -->
    <template v-if="state.session">
      <!-- Compact Status KPI Strip -->
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <RouterLink
          :to="{ name: 'console-portal' }"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3.5 no-underline transition-colors hover:border-brand/40"
        >
          <div class="text-[12px] text-ink-muted">已绑定门户</div>
          <div class="mt-1 text-[22px] font-semibold text-brand tabular-nums">
            {{ state.session.active_bindings.length }}
          </div>
        </RouterLink>
        <RouterLink
          :to="{ name: 'console-claims' }"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3.5 no-underline transition-colors hover:border-brand/40"
        >
          <div class="text-[12px] text-ink-muted">进行中的认领</div>
          <div class="mt-1 text-[22px] font-semibold text-ink tabular-nums">
            {{ pendingClaimsCount }}
          </div>
        </RouterLink>
        <RouterLink
          :to="{ name: 'console-submissions', query: { tab: 'notifications' } }"
          class="rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3.5 no-underline transition-colors hover:border-brand/40"
        >
          <div class="text-[12px] text-ink-muted">未读通知</div>
          <div
            :class="[
              'mt-1 text-[22px] font-semibold tabular-nums',
              unreadCount > 0 ? 'text-sem-warn' : 'text-ink',
            ]"
          >
            {{ unreadCount }}
          </div>
        </RouterLink>
      </div>

      <!-- Scholar Self-Claim Suggested Contributions -->
      <section
        v-if="hasBoundPortals && (suggestedCases.length || suggestedNotice)"
        class="rounded-[var(--radius-md)] border border-brand/25 bg-surface p-5"
      >
        <div class="mb-3 flex items-center justify-between gap-2">
          <h2 class="m-0 flex items-center gap-1.5 text-[15px] font-semibold text-ink">
            <Sparkles class="h-4 w-4 text-brand" />
            <span>疑似您的未归属成果</span>
          </h2>
          <span v-if="suggestedNotice" class="text-[12px] text-sem-success">
            {{ suggestedNotice }}
          </span>
        </div>

        <div v-if="suggestedCases.length" class="divide-y divide-hairline">
          <div
            v-for="item in suggestedCases"
            :key="item.id"
            class="flex flex-wrap items-start justify-between gap-3 py-3 first:pt-0 last:pb-0"
          >
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-[13.5px] font-medium text-ink">
                  {{ item.works[0]?.title ?? item.name }}
                </span>
                <span
                  v-if="item.works.length > 1"
                  class="rounded bg-surface-2 px-1.5 py-0.5 text-[11px] text-ink-muted"
                >
                  共 {{ item.works.length }} 项同团队成果
                </span>
              </div>
              <div class="text-[12px] text-ink-muted">
                <span>{{ achievementTypeLabelsShort[item.works[0]?.type ?? ''] ?? '成果' }}</span>
                <template v-if="item.works[0]?.year"> · {{ item.works[0]?.year }}</template>
                <template v-if="item.organization_name"> · {{ item.organization_name }}</template>
              </div>
            </div>
            <div class="flex shrink-0 items-center gap-2">
              <button
                type="button"
                class="btn-primary btn-sm"
                :disabled="actingSuggestedId === item.id"
                @click="respondSuggested(item, 'confirm')"
              >
                <Check class="h-3.5 w-3.5" />
                <span>是我的</span>
              </button>
              <button
                type="button"
                class="btn-ghost btn-sm"
                :disabled="actingSuggestedId === item.id"
                @click="respondSuggested(item, 'reject')"
              >
                <X class="h-3.5 w-3.5" />
                <span>不是我的</span>
              </button>
            </div>
          </div>
        </div>
      </section>

      <!-- Two-Column Actionable Panels -->
      <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <!-- Bound Scholar Portal Panel -->
        <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
          <div class="mb-3 flex items-center justify-between gap-2">
            <h2 class="m-0 text-[15px] font-semibold text-ink">我的学者门户</h2>
            <RouterLink
              :to="{ name: 'console-portal' }"
              class="inline-flex items-center gap-1 text-[12.5px] font-medium text-brand no-underline hover:underline"
            >
              <span>管理</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </RouterLink>
          </div>

          <div v-if="boundScholars.length" class="divide-y divide-hairline">
            <div
              v-for="s in boundScholars"
              :key="s.id"
              class="flex items-center justify-between gap-3 py-2.5 first:pt-0 last:pb-0"
            >
              <div class="min-w-0">
                <div class="truncate text-[14px] font-semibold text-ink">{{ s.name }}</div>
                <div v-if="s.affiliation" class="truncate text-[12px] text-ink-muted">
                  {{ s.affiliation }}
                </div>
              </div>
              <div class="flex shrink-0 items-center gap-2">
                <RouterLink :to="`/scholars/${s.id}`" class="btn-ghost btn-sm">
                  <span>公开主页</span>
                  <ExternalLink class="h-3 w-3" />
                </RouterLink>
                <RouterLink :to="{ name: 'console-portal' }" class="btn-secondary btn-sm">
                  编辑
                </RouterLink>
              </div>
            </div>
          </div>

          <div v-else class="py-4 text-center">
            <p class="m-0 text-[13px] text-ink-muted">尚未绑定学者门户</p>
            <RouterLink class="btn-primary btn-sm mt-3" :to="{ name: 'console-claim-new' }">
              <UserCheck class="h-3.5 w-3.5" />
              <span>立即认领</span>
            </RouterLink>
          </div>
        </section>

        <!-- Recent Notifications Panel -->
        <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
          <div class="mb-3 flex items-center justify-between gap-2">
            <h2 class="m-0 flex items-center gap-1.5 text-[15px] font-semibold text-ink">
              <Bell class="h-4 w-4 text-ink-muted" />
              <span>最新通知</span>
            </h2>
            <RouterLink
              :to="{ name: 'console-submissions', query: { tab: 'notifications' } }"
              class="inline-flex items-center gap-1 text-[12.5px] font-medium text-brand no-underline hover:underline"
            >
              <span>全部</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </RouterLink>
          </div>

          <div v-if="notifications.length" class="divide-y divide-hairline">
            <div
              v-for="item in notifications"
              :key="item.id"
              class="flex items-start justify-between gap-3 py-2.5 first:pt-0 last:pb-0"
            >
              <div class="min-w-0">
                <div class="flex items-center gap-1.5">
                  <span
                    v-if="!item.read_at"
                    class="h-1.5 w-1.5 shrink-0 rounded-full bg-brand"
                    aria-hidden="true"
                  />
                  <span class="truncate text-[13px] font-medium text-ink">{{ item.summary }}</span>
                </div>
              </div>
              <span class="shrink-0 font-mono text-[11px] text-ink-muted tabular-nums">
                {{ displayTime(item.created_at) }}
              </span>
            </div>
          </div>
          <p v-else class="m-0 py-4 text-center text-[13px] text-ink-muted">暂无新通知</p>
        </section>
      </div>
    </template>

    <!-- Unauthenticated Entry Cards -->
    <div v-else class="grid max-w-3xl grid-cols-1 gap-4 md:grid-cols-2">
      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
        <h2 class="m-0 text-[15px] font-semibold text-ink">科研账号登录</h2>
        <p class="mt-1.5 mb-4 text-[13px] text-ink-secondary">
          认领学者主页、维护个人资料与成果补录。
        </p>
        <div class="flex flex-wrap gap-2">
          <RouterLink class="btn-primary btn-sm" :to="{ name: 'console-login' }">登录</RouterLink>
          <RouterLink
            v-if="state.capabilities?.registration"
            class="btn-secondary btn-sm"
            :to="{ name: 'console-register' }"
          >
            注册
          </RouterLink>
        </div>
      </div>

      <div class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
        <div class="flex items-center gap-1.5">
          <ShieldAlert class="h-4 w-4 text-ink-muted" />
          <h2 class="m-0 text-[15px] font-semibold text-ink">隐私与信息异议</h2>
        </div>
        <p class="mt-1.5 mb-4 text-[13px] text-ink-secondary">
          免登录提交公开门户隐藏或个人信息更正申请。
        </p>
        <RouterLink
          class="btn-secondary btn-sm"
          :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
        >
          前往提交
        </RouterLink>
      </div>
    </div>
  </div>
</template>
