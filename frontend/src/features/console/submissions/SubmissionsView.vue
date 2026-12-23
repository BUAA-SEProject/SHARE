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
    <div class="console-section-heading">
      <div class="console-heading-copy">
        <h1>{{ session.session ? '业务办理与通知' : '个人信息异议' }}</h1>
        <p>{{ session.session ? '提交成果补录、信息更正与隐私异议，并查看站内审核通知。' : '无需登录即可提交或凭令牌撤回个人信息异议；登录后可办理成果补录与信息更正。' }}</p>
      </div>
    </div>
    <nav v-if="session.session" class="subsection-nav" aria-label="申请与通知">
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
      <p class="console-muted">成果补录、信息更正与站内通知需要登录科研账号后办理；个人信息异议可免登录提交。</p>
      <div class="console-actions">
        <RouterLink class="console-primary" :to="{ name: 'console-login', query: { next: route.fullPath } }">登录</RouterLink>
        <RouterLink class="console-secondary" :to="{ name: 'console-submissions', query: { tab: 'privacy' } }">提交或撤回隐私异议</RouterLink>
      </div>
    </div>
  </section>
</template>

<style scoped>
.subsection-nav {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 0.28rem;
  width: fit-content;
  padding: 0.25rem;
  border: 1px solid #d2e0da;
  border-radius: 999px;
  background: #edf5f1;
}

.subsection-nav a {
  border-radius: 999px;
  padding: 0.38rem 0.9rem;
  color: #426056;
  font-size: 0.9rem;
  font-weight: 600;
  text-decoration: none;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.subsection-nav a:hover {
  background: rgba(255, 255, 255, 0.72);
  color: #124839;
  text-decoration: none;
}

.subsection-nav a[aria-current="page"] {
  background: #14634f;
  color: #fff;
  font-weight: 650;
}
</style>
