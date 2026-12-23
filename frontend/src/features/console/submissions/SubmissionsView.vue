<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import { Bell, FileEdit, FilePlus2, ShieldAlert } from '@lucide/vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import { useConsoleSession } from '../session'
import ChangeRequests from './ChangeRequests.vue'
import NotificationsView from './NotificationsView.vue'
import PrivacyRequests from './PrivacyRequests.vue'

const route = useRoute()
const session = useConsoleSession()
const tabs = {
  submissions: { label: '成果补录', icon: FilePlus2 },
  corrections: { label: '信息更正', icon: FileEdit },
  notifications: { label: '站内通知', icon: Bell },
  privacy: { label: '隐私异议', icon: ShieldAlert },
} as const
type Tab = keyof typeof tabs

const tab = computed<Tab>(() => {
  const picked = route.query.tab
  return typeof picked === 'string' && Object.hasOwn(tabs, picked) ? (picked as Tab) : 'submissions'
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
  <section class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">
          {{ session.session ? '业务办理与通知' : '个人信息异议' }}
        </h1>
        <InfoTip
          :text="
            session.session
              ? '提交成果补录、信息更正与隐私异议，并查看站内审核通知。'
              : '无需登录即可提交或凭令牌撤回个人信息异议；登录后可办理成果补录与信息更正。'
          "
          label="业务办理说明"
        />
      </div>

      <nav
        v-if="session.session"
        class="inline-flex h-[34px] flex-wrap items-center rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
        aria-label="申请与通知"
      >
        <RouterLink
          v-for="(item, key) in tabs"
          :key="key"
          :to="{ path: '/console/submissions', query: { tab: key } }"
          :aria-current="tab === key ? 'page' : undefined"
          :class="[
            'inline-flex h-full items-center gap-1.5 rounded-[4px] px-3 text-[13px] font-medium leading-none no-underline transition-colors',
            tab === key
              ? 'bg-surface text-brand shadow-xs'
              : 'text-ink-secondary hover:text-ink',
          ]"
        >
          <component :is="item.icon" class="h-3.5 w-3.5" />
          <span>{{ item.label }}</span>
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
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-6 space-y-3"
    >
      <h2 class="m-0 text-[16px] font-semibold text-ink">登录后查看申请与通知</h2>
      <p class="m-0 text-[13px] text-ink-secondary">
        成果补录、信息更正与站内通知需要登录科研账号后办理；个人信息异议可免登录提交。
      </p>
      <div class="flex flex-wrap gap-2 pt-1">
        <RouterLink
          class="btn-primary"
          :to="{ name: 'console-login', query: { next: route.fullPath } }"
        >
          登录
        </RouterLink>
        <RouterLink
          class="btn-secondary"
          :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
        >
          提交或撤回隐私异议
        </RouterLink>
      </div>
    </div>
  </section>
</template>
