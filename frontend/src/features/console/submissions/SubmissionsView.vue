<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import { Bell, FileEdit, FilePlus2, ShieldAlert } from '@lucide/vue'
import { useConsoleSession } from '../session'
import ChangeRequests from './ChangeRequests.vue'
import NotificationsView from './NotificationsView.vue'
import PrivacyRequests from './PrivacyRequests.vue'

const route = useRoute()
const session = useConsoleSession()
const tabs = {
  submissions: { label: '成果补录', icon: FilePlus2 },
  corrections: { label: '信息更正', icon: FileEdit },
  privacy: { label: '隐私异议', icon: ShieldAlert },
  notifications: { label: '站内通知', icon: Bell },
} as const
type Tab = keyof typeof tabs

const tab = computed<Tab>(() => {
  const picked = route.query.tab
  return typeof picked === 'string' && Object.hasOwn(tabs, picked) ? (picked as Tab) : 'submissions'
})
const pageHeading = computed(() => {
  if (!session.session) return '个人信息异议'
  if (tab.value === 'notifications') return '站内通知'
  return '补录与更正'
})
const recordId = computed(() =>
  typeof route.query.record_id === 'string' ? route.query.record_id : undefined,
)
const scholarId = computed(() =>
  typeof route.query.scholar_id === 'string' ? route.query.scholar_id : undefined,
)
const privacyRequestId = computed(() =>
  typeof route.query.privacy_request_id === 'string' ? route.query.privacy_request_id : undefined,
)
const correctionTargetType = computed(() =>
  route.query.target_type === 'scholar' ? 'scholar' : 'achievement',
)
const correctionTargetId = computed(() =>
  typeof route.query.target_id === 'string' ? route.query.target_id : undefined,
)
</script>

<template>
  <section :class="['space-y-4', !session.session ? 'mx-auto max-w-3xl' : '']">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">
        {{ pageHeading }}
      </h1>

      <nav
        v-if="session.session && tab !== 'notifications'"
        class="inline-flex h-[34px] flex-wrap items-center rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
        aria-label="申请类型"
      >
        <RouterLink
          v-for="key in (['submissions', 'corrections', 'privacy'] as const)"
          :key="key"
          :to="{ path: '/console/submissions', query: { tab: key } }"
          :aria-current="tab === key ? 'page' : undefined"
          :class="[
            'inline-flex h-full items-center gap-1.5 rounded-[4px] px-3 text-[13px] font-medium leading-none no-underline transition-colors',
            tab === key
              ? 'bg-brand text-white'
              : 'text-ink-secondary hover:text-ink',
          ]"
        >
          <component :is="tabs[key].icon" class="h-3.5 w-3.5" />
          <span>{{ tabs[key].label }}</span>
        </RouterLink>
      </nav>
    </div>

    <PrivacyRequests v-if="tab === 'privacy'" :request-id="privacyRequestId" :scholar-id="scholarId" />
    <template v-else-if="session.session">
      <NotificationsView v-if="tab === 'notifications'" />
      <ChangeRequests
        v-else
        :key="tab"
        :type="tab === 'corrections' ? 'correction' : 'submission'"
        :record-id="recordId"
        :target-type="correctionTargetType"
        :target-id="correctionTargetId"
      />
    </template>
    <div
      v-else
      class="max-w-lg rounded-[var(--radius-md)] border border-hairline bg-surface p-6 space-y-3"
    >
      <h2 class="m-0 text-[16px] font-semibold text-ink">请先登录</h2>
      <p class="m-0 text-[13px] text-ink-secondary">
        成果补录与信息更正需要登录科研账号；隐私异议可免登录提交。
      </p>
      <div class="flex flex-wrap gap-2 pt-1">
        <RouterLink
          class="btn-primary btn-sm"
          :to="{ name: 'console-login', query: { next: route.fullPath } }"
        >
          登录
        </RouterLink>
        <RouterLink
          class="btn-secondary btn-sm"
          :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
        >
          免登录隐私异议
        </RouterLink>
      </div>
    </div>
  </section>
</template>
