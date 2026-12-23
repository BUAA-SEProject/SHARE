<script setup lang="ts">
import { ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { apiClient } from '../../api/client'
import { expectData } from './console-api'
import { useConsoleSession } from './session'

const route = useRoute()
const state = useConsoleSession()
const unreadCount = ref<number | null>(null)

watch(() => state.session?.account.id, async (id) => {
  if (!id) {
    unreadCount.value = null
    return
  }
  try {
    const page = expectData(await apiClient.GET('/notifications', {
      params: { query: { unread_only: true, page_size: 1 } },
    }))
    unreadCount.value = page.total ?? 0
  } catch {
    unreadCount.value = null
  }
}, { immediate: true })
</script>

<template>
  <section class="console-stack">
    <div class="console-overview">
      <div class="console-stack" style="gap: 0.4rem">
        <h1>{{ state.session ? `${state.session.account.display_name}的工作台` : '科研人员工作台' }}</h1>
        <p class="console-muted">
          {{ state.session
            ? (state.isAdmin ? '管理数据来源、采集任务、业务审核与学者门户。' : '管理学者门户、维护公开成果，并跟踪申请进度。')
            : '登录后可认领学者门户、维护公开资料与成果条目，并跟踪审核进度。' }}
        </p>
      </div>
      <div class="console-actions">
        <template v-if="state.session">
          <RouterLink v-if="state.isAdmin" class="console-primary" to="/console/admin">进入管理后台</RouterLink>
          <RouterLink :class="state.isAdmin ? 'console-secondary' : 'console-primary'" :to="{ name: 'console-claim-new' }">
            发起门户认领
          </RouterLink>
        </template>
        <template v-else>
          <RouterLink class="console-primary" :to="{ name: 'console-login' }">登录工作台</RouterLink>
          <RouterLink v-if="state.capabilities?.registration" class="console-secondary" :to="{ name: 'console-register' }">
            创建账号
          </RouterLink>
        </template>
      </div>
    </div>
    <p v-if="route.query.notice === 'admin-required'" class="console-error" role="alert">此功能需要管理员权限。</p>
    <div v-if="state.session" class="console-home-grid">
      <article class="console-card console-home-card">
        <div class="console-home-card-body">
          <div class="console-section-heading">
            <h2>门户维护</h2>
            <span class="console-badge" :class="state.session.active_bindings.length ? 'console-badge--success' : 'console-badge--muted'">
              已绑定 {{ state.session.active_bindings.length }} 个
            </span>
          </div>
          <p class="console-muted">维护个人公开简介、展示主题及代表成果排序。</p>
        </div>
        <div class="console-actions">
          <RouterLink class="console-secondary" :to="{ name: 'console-portal' }">查看我的门户</RouterLink>
        </div>
      </article>
      <article class="console-card console-home-card">
        <div class="console-home-card-body">
          <h2>补录与更正</h2>
          <p class="console-muted">提交成果补录、信息更正或个人信息异议申请。</p>
        </div>
        <div class="console-actions">
          <RouterLink class="console-secondary" :to="{ name: 'console-submissions' }">办理业务</RouterLink>
        </div>
      </article>
      <article class="console-card console-home-card">
        <div class="console-home-card-body">
          <div class="console-section-heading">
            <h2>站内通知</h2>
            <span v-if="unreadCount !== null" class="console-badge" :class="unreadCount > 0 ? 'console-badge--warning' : 'console-badge--muted'">
              {{ unreadCount }} 条未读
            </span>
          </div>
          <p class="console-muted">及时查看门户认领、补录更正审核结果与系统提醒。</p>
        </div>
        <div class="console-actions">
          <RouterLink class="console-secondary" :to="{ name: 'console-submissions', query: { tab: 'notifications' } }">查看通知</RouterLink>
        </div>
      </article>
      <article v-if="state.isAdmin" class="console-card console-home-card">
        <div class="console-home-card-body">
          <h2>治理与运维</h2>
          <p class="console-muted">管理数据源、采集任务、复核队列与审计日志。</p>
        </div>
        <div class="console-actions">
          <RouterLink class="console-secondary" to="/console/admin">进入管理后台</RouterLink>
        </div>
      </article>
    </div>
    <div v-else class="console-home-grid">
      <article class="console-card console-home-card">
        <div class="console-home-card-body">
          <h2>学者门户与成果维护</h2>
          <p class="console-muted">注册并登录科研账号后，可认领本人公开学者门户、补录成果与维护展示顺序。</p>
        </div>
        <div class="console-actions">
          <RouterLink v-if="state.capabilities?.registration" class="console-secondary" :to="{ name: 'console-register' }">创建账号</RouterLink>
          <RouterLink class="console-pill-link" :to="{ name: 'console-login' }">已有账号登录</RouterLink>
        </div>
      </article>
      <article class="console-card console-home-card">
        <div class="console-home-card-body">
          <h2>免登录隐私异议通道</h2>
          <p class="console-muted">若对公开学者门户的展示或个人信息有异议，无需登录即可直接提交或凭令牌撤回。</p>
        </div>
        <div class="console-actions">
          <RouterLink class="console-secondary" :to="{ name: 'console-submissions', query: { tab: 'privacy' } }">提交隐私异议</RouterLink>
        </div>
      </article>
    </div>
  </section>
</template>
