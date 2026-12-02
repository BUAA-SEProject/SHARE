<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import { useConsoleSession } from '../session'
import ChangeRequests from './ChangeRequests.vue'
import NotificationsView from './NotificationsView.vue'
import PrivacyRequests from './PrivacyRequests.vue'

const route = useRoute()
const session = useConsoleSession()
const tabs = {
  submissions: '成果补录',
  corrections: '信息更正',
  notifications: '站内通知',
  privacy: '隐私异议',
}
type Tab = keyof typeof tabs

const tab = computed<Tab>(() => {
  const picked = route.query.tab
  return typeof picked === 'string' && Object.hasOwn(tabs, picked) ? picked as Tab : 'submissions'
})
const recordId = computed(() => typeof route.query.record_id === 'string' ? route.query.record_id : undefined)
const scholarId = computed(() => typeof route.query.scholar_id === 'string' ? route.query.scholar_id : undefined)
const privacyRequestId = computed(() => typeof route.query.privacy_request_id === 'string' ? route.query.privacy_request_id : undefined)
const correctionTargetType = computed(() => route.query.target_type === 'scholar' ? 'scholar' : 'achievement')
const correctionTargetId = computed(() => typeof route.query.target_id === 'string' ? route.query.target_id : undefined)
</script>

<template>
  <section class="console-stack">
    <h1>{{ session.session ? '申请与通知' : '个人信息异议' }}</h1>
    <nav v-if="session.session" class="console-actions subsection-nav" aria-label="申请与通知">
      <RouterLink v-for="(label, key) in tabs" :key="key" :to="{ path: '/console/submissions', query: { tab: key } }"
        :aria-current="tab === key ? 'page' : undefined"
      >{{ label }}</RouterLink>
    </nav>
    <PrivacyRequests v-if="tab === 'privacy'" :request-id="privacyRequestId" :scholar-id="scholarId" />
    <template v-else-if="session.session">
      <NotificationsView v-if="tab === 'notifications'" />
      <ChangeRequests v-else :key="tab" :type="tab === 'corrections' ? 'correction' : 'submission'"
        :record-id="recordId" :target-type="correctionTargetType" :target-id="correctionTargetId"
      />
    </template>
    <div v-else class="console-card console-stack">
      <h2>登录后查看申请与通知</h2>
      <div class="console-actions">
        <RouterLink :to="{ name: 'console-login', query: { next: route.fullPath } }">登录</RouterLink>
        <RouterLink :to="{ name: 'console-submissions', query: { tab: 'privacy' } }">提交或撤回隐私异议</RouterLink>
      </div>
    </div>
  </section>
</template>

<style scoped>
.subsection-nav a {
  border-radius: 0.375rem;
  padding: 0.375rem 0.75rem;
}

.subsection-nav a[aria-current="page"] {
  background: #e3f0f2;
  color: #173839;
  font-weight: 600;
}
</style>
