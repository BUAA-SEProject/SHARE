<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { apiClient, generateIdempotencyKey } from '../../api/client'
import { expectData, mockEnabled, useRequest } from './console-api'
import { useConsoleSession } from './session'

type Mode = 'login' | 'register' | 'activate' | 'reset' | 'change'
const props = defineProps<{ mode: Mode }>()
const route = useRoute()
const router = useRouter()
const session = useConsoleSession()
const { pending, error, run } = useRequest({ recheckOn401: props.mode === 'change' })

const username = ref('')
const displayName = ref('')
const email = ref('')
const password = ref('')
const oldPassword = ref('')
const confirmation = ref('')
const token = ref('')
const message = ref('')
const resend = ref(false)
const showPassword = ref(false)
const showConfirmPassword = ref(false)
const showOldPassword = ref(false)
const title = computed(() => ({
  login: '登录工作台', register: '注册科研账号', activate: '激活账号',
  reset: token.value ? '重置密码' : '找回密码', change: '修改密码',
})[props.mode])
const helperText = computed(() => ({
  login: '使用已激活的科研账号登录，进入门户维护、业务办理或管理后台。',
  register: '填写基本信息提交注册，系统将向你的邮箱发送激活链接。',
  activate: token.value ? '点击下方按钮完成账号激活。' : '未收到激活邮件或链接已过期？输入注册邮箱可重新获取激活邮件。',
  reset: token.value ? '请输入新的安全密码，确认后将返回登录页。' : '输入账号绑定邮箱，系统将发送一次性密码重置链接。',
  change: '修改密码后当前登录会话将失效，需要使用新密码重新登录。',
})[props.mode])
const setsPassword = computed(() => props.mode === 'register' || props.mode === 'change' || (props.mode === 'reset' && !!token.value))

watch(() => route.query.token, (value) => {
  if ((props.mode !== 'activate' && props.mode !== 'reset') || typeof value !== 'string' || !value) return
  token.value = value
  const query = { ...route.query }
  delete query.token
  void router.replace({ path: route.path, query, hash: route.hash })
}, { immediate: true })

function validatePassword() {
  if (!setsPassword.value) return
  const length = [...password.value].length
  if (length < 12 || length > 128) throw new Error('密码长度须为 12 至 128 个字符。')
  const accountName = props.mode === 'register' ? username.value : session.session?.account.username
  if (accountName && password.value.toLowerCase() === accountName.toLowerCase()) {
    throw new Error('密码须与用户名不同。')
  }
  if (password.value !== confirmation.value) throw new Error('两次输入的密码不一致。')
}

async function submit() {
  message.value = ''
  await run(async () => {
    validatePassword()
    switch (props.mode) {
      case 'login': {
        await session.signIn(username.value.trim(), password.value)
        password.value = ''
        const next = route.query.next
        const target = typeof next === 'string' && next.startsWith('/console/') && !next.startsWith('/console/login')
          ? next : '/console'
        await router.replace(target)
        break
      }
      case 'register': {
        if (session.capabilities?.registration !== true) throw new Error('当前暂停注册。')
        const result = expectData(await apiClient.POST('/auth/register', {
          body: {
            username: username.value.trim(),
            email: email.value.trim(),
            display_name: displayName.value.trim(),
            password: password.value,
          },
        }))
        password.value = ''
        confirmation.value = ''
        message.value = `注册申请已提交。请在 ${new Date(result.activation_expires_at).toLocaleString('zh-CN')} 前打开激活邮件。`
        break
      }
      case 'activate': {
        if (resend.value || !token.value) {
          const result = expectData(await apiClient.POST('/auth/resend-activation', { body: { email: email.value.trim() } }))
          message.value = result.message
          break
        }
        const result = expectData(await apiClient.POST('/auth/activate', { body: { activation_token: token.value } }))
        token.value = ''
        message.value = `${result.display_name}，账号已激活，可以登录。`
        break
      }
      case 'reset': {
        if (!token.value) {
          const result = expectData(await apiClient.POST('/auth/password/reset-request', { body: { email: email.value.trim() } }))
          message.value = result.message
          break
        }
        expectData(await apiClient.POST('/auth/password/reset-confirm', {
          body: { reset_token: token.value, new_password: password.value },
        }))
        token.value = ''
        session.setSession(null)
        await router.replace({ name: 'console-login', query: { notice: 'password-updated' } })
        break
      }
      case 'change':
        expectData(await apiClient.POST('/auth/password/change', {
          params: { header: { 'Idempotency-Key': generateIdempotencyKey() } },
          body: { old_password: oldPassword.value, new_password: password.value },
        }))
        session.setSession(null)
        await router.replace({ name: 'console-login', query: { notice: 'password-updated' } })
        break
    }
  })
}
</script>

<template>
  <div :class="mode === 'change' ? 'console-auth-single' : 'console-auth'">
    <section v-if="mode !== 'change'" class="console-auth-intro">
      <span class="console-auth-brand">SHARE · 学术治理</span>
      <h1>科研人员工作台</h1>
      <p>认领个人学者门户，维护公开成果与展示排序，实时跟踪补录、更正与审核进度。</p>
      <ul class="console-auth-points">
        <li>学者门户认领与多通道身份核验</li>
        <li>成果补录、字段更正与站内进度通知</li>
        <li>管理员数据采集、复核与实体治理后台</li>
      </ul>
    </section>
    <section class="console-card console-stack" :aria-label="title">
      <div class="console-heading-copy">
        <h2>{{ title }}</h2>
        <p class="console-muted">{{ helperText }}</p>
      </div>
      <p v-if="route.query.notice === 'password-updated'" class="console-notice" role="status">
        密码已更新，请重新登录。
      </p>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-if="message" class="console-notice" role="status">{{ message }}</p>
      <p v-if="mockEnabled && mode === 'login'" class="console-muted">
        本地演示可使用 researcher 或 admin，密码栏填写任意非空演示值。
      </p>
      <p v-if="mode === 'register' && session.capabilities?.registration !== true" class="console-muted">
        当前暂停注册。
      </p>
      <form
        v-else-if="!(message && (mode === 'register' || (mode === 'activate' && !resend && !token)))"
        class="console-form" @submit.prevent="submit"
      >
        <label v-if="mode === 'login' || mode === 'register'">
          用户名
          <input
            v-model="username"
            autocomplete="username"
            required
            minlength="3"
            maxlength="32"
            pattern="[A-Za-z][A-Za-z0-9_]{2,31}"
            placeholder="字母开头，3–32 位字母/数字/下划线"
          >
        </label>
        <label v-if="mode === 'register'">
          显示名
          <input v-model="displayName" autocomplete="name" required maxlength="80" placeholder="例如：张明远">
        </label>
        <label v-if="mode === 'register' || (mode === 'activate' && (resend || !token)) || (mode === 'reset' && !token)">
          邮箱
          <input v-model="email" type="email" autocomplete="email" required maxlength="254" placeholder="name@institution.edu.cn">
        </label>
        <div v-if="mode === 'change'" class="password-field">
          <label>
            当前密码
            <input v-model="oldPassword" :type="showOldPassword ? 'text' : 'password'" autocomplete="current-password" required>
          </label>
          <button type="button" class="console-pill-link password-toggle" @click="showOldPassword = !showOldPassword">
            {{ showOldPassword ? '隐藏' : '显示' }}
          </button>
        </div>
        <div v-if="mode === 'login' || setsPassword" class="password-field">
          <label>
            {{ mode === 'login' ? '密码' : '新密码' }}
            <input
              v-model="password"
              :type="showPassword ? 'text' : 'password'"
              :autocomplete="mode === 'login' ? 'current-password' : 'new-password'"
              required
            >
          </label>
          <button type="button" class="console-pill-link password-toggle" @click="showPassword = !showPassword">
            {{ showPassword ? '隐藏' : '显示' }}
          </button>
        </div>
        <p v-if="setsPassword" class="console-muted">使用 12 至 128 个字符，保留输入的空格。</p>
        <div v-if="setsPassword" class="password-field">
          <label>
            确认新密码
            <input v-model="confirmation" :type="showConfirmPassword ? 'text' : 'password'" autocomplete="new-password" required>
          </label>
          <button type="button" class="console-pill-link password-toggle" @click="showConfirmPassword = !showConfirmPassword">
            {{ showConfirmPassword ? '隐藏' : '显示' }}
          </button>
        </div>
        <div class="console-actions">
          <button type="submit" class="auth-submit" :disabled="pending">
            {{ pending ? '提交中…' : mode === 'activate' && (resend || !token) ? '重发激活邮件' :
              mode === 'reset' && !token ? '发送重置邮件' : title }}
          </button>
          <RouterLink v-if="mode === 'change'" class="console-secondary" :to="{ name: 'console-home' }">返回工作台</RouterLink>
        </div>
      </form>
      <div v-if="mode !== 'change'" class="console-actions auth-links">
        <RouterLink v-if="mode !== 'login'" class="console-pill-link" :to="{ name: 'console-login' }">返回登录</RouterLink>
        <template v-else>
          <RouterLink v-if="session.capabilities?.registration" class="console-pill-link" :to="{ name: 'console-register' }">注册</RouterLink>
          <RouterLink class="console-pill-link" :to="{ name: 'console-reset' }">忘记密码</RouterLink>
          <RouterLink v-if="session.capabilities?.registration" class="console-pill-link" :to="{ name: 'console-activate' }">重发激活邮件</RouterLink>
        </template>
        <button v-if="mode === 'activate' && token && !resend" class="console-secondary" type="button" @click="resend = true">
          重新获取激活邮件
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.console-auth {
  display: grid;
  grid-template-columns: minmax(0, 0.95fr) minmax(0, 1.1fr);
  gap: 1.25rem;
  max-width: 60rem;
  margin: 0.75rem auto 0;
  align-items: stretch;
}
.console-auth-single {
  max-width: 36rem;
  margin: 0.75rem auto 0;
}
.console-auth-intro {
  display: grid;
  align-content: center;
  gap: 0.9rem;
  color: #fff;
  background: linear-gradient(145deg, #103b34 0%, #165145 100%);
  border-radius: 1rem;
  padding: clamp(1.5rem, 4vw, 2.5rem);
  box-shadow: 0 18px 42px -30px rgba(10, 42, 34, 0.65);
}
.console-auth-brand { font-size: .82rem; font-weight: 700; letter-spacing: .14em; color: #e2b86d; }
.console-auth-intro h1 { font-size: clamp(1.65rem, 3.6vw, 2.25rem); }
.console-auth-intro p { line-height: 1.65; color: #d3ebe4; font-size: .95rem; }
.console-auth-points {
  display: grid;
  gap: 0.45rem;
  margin: 0.25rem 0 0;
  padding-left: 1.1rem;
  color: #bce0d5;
  font-size: 0.88rem;
}
.console-auth .console-card,
.console-auth-single .console-card {
  padding: clamp(1.25rem, 3.5vw, 2rem);
  align-content: start;
}
.password-field {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 0.5rem;
  align-items: end;
}
.password-toggle {
  min-height: 2.38rem !important;
  border-radius: 0.46rem !important;
}
.auth-submit {
  min-width: 9.5rem;
}
.auth-links {
  padding-top: 0.35rem;
  border-top: 1px solid #e4ece8;
}
@media (max-width: 720px) { .console-auth { grid-template-columns: 1fr; } }
</style>
