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
const title = computed(() => ({
  login: '登录工作台', register: '注册科研账号', activate: '激活账号',
  reset: token.value ? '重置密码' : '找回密码', change: '修改密码',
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
  <div class="console-auth">
    <section class="console-auth-intro">
      <span class="console-auth-brand">SHARE</span>
      <h1>科研人员工作台</h1>
      <p>认领学者门户，维护成果与公开资料，并查看审核进度。</p>
    </section>
    <section class="console-card console-stack" :aria-label="title">
      <h2>{{ title }}</h2>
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
          <input v-model="username" autocomplete="username" required minlength="3" maxlength="32" pattern="[A-Za-z][A-Za-z0-9_]{2,31}">
        </label>
        <label v-if="mode === 'register'">
          显示名
          <input v-model="displayName" autocomplete="name" required maxlength="80">
        </label>
        <label v-if="mode === 'register' || (mode === 'activate' && (resend || !token)) || (mode === 'reset' && !token)">
          邮箱
          <input v-model="email" type="email" autocomplete="email" required maxlength="254">
        </label>
        <label v-if="mode === 'change'">
          当前密码
          <input v-model="oldPassword" type="password" autocomplete="current-password" required>
        </label>
        <label v-if="mode === 'login' || setsPassword">
          {{ mode === 'login' ? '密码' : '新密码' }}
          <input v-model="password" type="password" :autocomplete="mode === 'login' ? 'current-password' : 'new-password'" required>
        </label>
        <p v-if="setsPassword" class="console-muted">使用 12 至 128 个字符，保留输入的空格。</p>
        <label v-if="setsPassword">
          确认新密码
          <input v-model="confirmation" type="password" autocomplete="new-password" required>
        </label>
        <button type="submit" :disabled="pending">
          {{ pending ? '提交中…' : mode === 'activate' && (resend || !token) ? '重发激活邮件' :
            mode === 'reset' && !token ? '发送重置邮件' : title }}
        </button>
      </form>
      <div class="console-actions">
        <RouterLink v-if="mode !== 'login'" :to="{ name: 'console-login' }">返回登录</RouterLink>
        <template v-else>
          <RouterLink v-if="session.capabilities?.registration" :to="{ name: 'console-register' }">注册</RouterLink>
          <RouterLink :to="{ name: 'console-reset' }">忘记密码</RouterLink>
          <RouterLink v-if="session.capabilities?.registration" :to="{ name: 'console-activate' }">重发激活邮件</RouterLink>
        </template>
        <button v-if="mode === 'activate' && token && !resend" class="console-secondary" type="button" @click="resend = true">
          重新获取激活邮件
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.console-auth { display: grid; grid-template-columns: 1fr 1fr; gap: 1.25rem; max-width: 58rem; margin-inline: auto; }
.console-auth-intro { display: grid; align-content: center; gap: 1rem; color: #fff; background: #143c36; border-radius: 1rem; padding: clamp(1.5rem, 5vw, 3rem); }
.console-auth-brand { font-size: .83rem; font-weight: 700; letter-spacing: .15em; color: #abddd0; }
.console-auth-intro h1 { font-size: clamp(1.7rem, 4vw, 2.55rem); }
.console-auth-intro p { line-height: 1.7; color: #d3ebe4; }
.console-auth .console-card { padding: clamp(1.25rem, 4vw, 2.25rem); align-content: start; }
.console-auth form button { justify-self: start; }
@media (max-width: 690px) { .console-auth { grid-template-columns: 1fr; } }
</style>
