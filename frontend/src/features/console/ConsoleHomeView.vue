<script setup lang="ts">
import { RouterLink, useRoute } from 'vue-router'
import { useConsoleSession } from './session'

const route = useRoute()
const state = useConsoleSession()
</script>

<template>
  <section class="console-stack">
    <div class="console-overview">
      <div class="console-stack">
        <h1>{{ state.session ? `${state.session.account.display_name}的工作台` : '科研人员工作台' }}</h1>
        <p>{{ state.session ? '管理学者门户，或查看已提交的业务申请。' : '登录后可认领学者门户、维护公开资料和跟踪申请。' }}</p>
      </div>
      <RouterLink v-if="state.session" class="console-primary" :to="{ name: 'console-claim-new' }">发起门户认领</RouterLink>
      <RouterLink v-else class="console-primary" :to="{ name: 'console-login' }">登录工作台</RouterLink>
    </div>
    <p v-if="route.query.notice === 'admin-required'" class="console-error" role="alert">此功能需要管理员权限。</p>
    <div v-if="state.session" class="console-home-grid">
      <article class="console-card console-stack">
        <h2>门户维护</h2>
        <p class="console-muted">已绑定 {{ state.session.active_bindings.length }} 个学者门户。</p>
        <RouterLink :to="{ name: 'console-portal' }">查看我的门户</RouterLink>
      </article>
      <article class="console-card console-stack">
        <h2>补录与更正</h2>
        <p class="console-muted">维护成果条目和已提交的申请。</p>
        <RouterLink :to="{ name: 'console-submissions' }">办理业务</RouterLink>
      </article>
      <article class="console-card console-stack">
        <h2>站内通知</h2>
        <p class="console-muted">查看审核结果和平台消息。</p>
        <RouterLink :to="{ name: 'console-submissions', query: { tab: 'notifications' } }">查看通知</RouterLink>
      </article>
      <article v-if="state.isAdmin" class="console-card console-stack">
        <h2>治理与运维</h2>
        <p class="console-muted">管理来源、采集任务、业务审核和审计。</p>
        <RouterLink to="/console/admin">进入管理后台</RouterLink>
      </article>
    </div>
    <div v-else class="console-actions">
      <RouterLink v-if="state.capabilities?.registration" :to="{ name: 'console-register' }">创建账号</RouterLink>
      <RouterLink :to="{ name: 'console-submissions', query: { tab: 'privacy' } }">提交隐私异议</RouterLink>
    </div>
  </section>
</template>
