<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Eye, EyeOff } from '@lucide/vue'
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

const title = computed(
  () =>
    ({
      login: '登录 SHARE',
      register: '注册账号',
      activate: '激活账号',
      reset: token.value ? '设置新密码' : '找回密码',
      change: '修改密码',
    })[props.mode],
)

const subtitle = computed(
  () =>
    ({
      login: '',
      register: '提交后将向绑定邮箱发送激活链接',
      activate: token.value ? '确认完成账号激活' : '输入注册邮箱重新获取激活邮件',
      reset: token.value ? '设置新密码后返回登录' : '输入绑定邮箱获取密码重置链接',
      change: '修改后需使用新密码重新登录',
    })[props.mode],
)

const setsPassword = computed(
  () =>
    props.mode === 'register' ||
    props.mode === 'change' ||
    (props.mode === 'reset' && !!token.value),
)

const passwordLabel = computed(() =>
  props.mode === 'login' || props.mode === 'register' ? '密码' : '新密码',
)
const confirmLabel = computed(() => (props.mode === 'register' ? '确认密码' : '确认新密码'))

watch(
  () => route.query.token,
  (value) => {
    if ((props.mode !== 'activate' && props.mode !== 'reset') || typeof value !== 'string' || !value) {
      return
    }
    token.value = value
    const query = { ...route.query }
    delete query.token
    void router.replace({ path: route.path, query, hash: route.hash })
  },
  { immediate: true },
)

function validatePassword() {
  if (!setsPassword.value) return
  const length = [...password.value].length
  if (length < 12 || length > 128) throw new Error('密码长度须为 12 至 128 个字符。')
  const accountName = props.mode === 'register' ? username.value : session.session?.account.username
  if (accountName && password.value.toLowerCase() === accountName.toLowerCase()) {
    throw new Error('密码不能与用户名相同。')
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
        const target =
          typeof next === 'string' &&
          next.startsWith('/console/') &&
          !next.startsWith('/console/login')
            ? next
            : '/console'
        await router.replace(target)
        break
      }
      case 'register': {
        if (session.capabilities?.registration !== true) throw new Error('当前暂停注册。')
        const cleanUser = username.value.trim()
        const result = expectData(
          await apiClient.POST('/auth/register', {
            body: {
              username: cleanUser,
              email: email.value.trim(),
              display_name: displayName.value.trim() || cleanUser,
              password: password.value,
            },
          }),
        )
        password.value = ''
        confirmation.value = ''
        message.value = `注册申请已提交，请在 ${new Date(result.activation_expires_at).toLocaleString('zh-CN')} 前查收激活邮件。`
        break
      }
      case 'activate': {
        if (resend.value || !token.value) {
          const result = expectData(
            await apiClient.POST('/auth/resend-activation', {
              body: { email: email.value.trim() },
            }),
          )
          message.value = result.message
          break
        }
        const result = expectData(
          await apiClient.POST('/auth/activate', { body: { activation_token: token.value } }),
        )
        token.value = ''
        message.value = `${result.display_name}，账号已激活，请登录。`
        break
      }
      case 'reset': {
        if (!token.value) {
          const result = expectData(
            await apiClient.POST('/auth/password/reset-request', {
              body: { email: email.value.trim() },
            }),
          )
          message.value = result.message
          break
        }
        expectData(
          await apiClient.POST('/auth/password/reset-confirm', {
            body: { reset_token: token.value, new_password: password.value },
          }),
        )
        token.value = ''
        session.setSession(null)
        await router.replace({ name: 'console-login', query: { notice: 'password-updated' } })
        break
      }
      case 'change':
        expectData(
          await apiClient.POST('/auth/password/change', {
            params: { header: { 'Idempotency-Key': generateIdempotencyKey() } },
            body: { old_password: oldPassword.value, new_password: password.value },
          }),
        )
        session.setSession(null)
        await router.replace({ name: 'console-login', query: { notice: 'password-updated' } })
        break
    }
  })
}
</script>

<template>
  <div :class="mode === 'change' ? 'max-w-lg' : 'mx-auto max-w-[420px] py-8'">
    <section
      class="rounded-[var(--radius-lg)] border border-hairline bg-surface p-6 shadow-xs sm:p-7"
      :aria-label="title"
    >
      <div class="mb-5 space-y-1">
        <h1 class="m-0 text-[20px] font-semibold tracking-tight text-ink">{{ title }}</h1>
        <p v-if="subtitle" class="m-0 text-[13px] text-ink-secondary">{{ subtitle }}</p>
      </div>

      <p
        v-if="route.query.notice === 'password-updated'"
        class="mb-4 rounded-[var(--radius-sm)] border border-sem-success/25 bg-sem-success-bg px-3 py-2 text-[12.5px] text-sem-success"
        role="status"
      >
        密码已更新，请重新登录。
      </p>
      <p
        v-if="error"
        class="mb-4 rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg px-3 py-2 text-[12.5px] text-sem-danger"
        role="alert"
      >
        {{ error }}
        <RouterLink
          v-if="mode === 'login' && error.includes('激活')"
          class="ml-1.5 font-medium underline"
          :to="{ name: 'console-activate' }"
        >
          重发激活邮件
        </RouterLink>
      </p>
      <div
        v-if="message"
        class="mb-4 space-y-2.5 rounded-[var(--radius-sm)] border border-sem-success/25 bg-sem-success-bg px-3.5 py-2.5 text-[12.5px] text-sem-success"
        role="status"
      >
        <p class="m-0">{{ message }}</p>
        <RouterLink
          v-if="mode === 'activate' && !resend && !token"
          class="btn-primary btn-sm inline-flex no-underline"
          :to="{ name: 'console-login', query: route.query.next ? { next: String(route.query.next) } : undefined }"
        >
          立即前往登录
        </RouterLink>
      </div>

      <p
        v-if="mockEnabled && mode === 'login'"
        class="mb-4 rounded-[var(--radius-sm)] border border-hairline bg-subtle px-3 py-2 text-[12px] text-ink-secondary"
      >
        本地演示账号：<code class="font-mono">researcher</code> 或 <code class="font-mono">admin</code>，密码填任意非空值。
      </p>

      <p
        v-if="mode === 'register' && session.capabilities?.registration !== true"
        class="m-0 text-[13px] text-ink-muted"
      >
        当前暂停注册。
      </p>

      <form
        v-else-if="!(message && (mode === 'register' || (mode === 'activate' && !resend && !token)))"
        class="space-y-4"
        @submit.prevent="submit"
      >
        <div v-if="mode === 'login' || mode === 'register'" class="space-y-1">
          <label for="auth-username" class="block text-[12.5px] font-medium text-ink">
            {{ mode === 'login' ? '用户名 / 账号' : '用户名' }}
          </label>
          <input
            id="auth-username"
            v-model="username"
            name="username"
            autocomplete="username"
            required
            :minlength="mode === 'register' ? 3 : 1"
            :maxlength="mode === 'register' ? 32 : 254"
            :pattern="mode === 'register' ? '[A-Za-z][A-Za-z0-9_]{2,31}' : undefined"
            :placeholder="mode === 'register' ? '3–32 位字母、数字或下划线' : '输入用户名'"
            class="field-input"
          />
        </div>

        <div v-if="mode === 'register'" class="space-y-1">
          <label for="auth-display-name" class="block text-[12.5px] font-medium text-ink">姓名 / 显示名（选填）</label>
          <input
            id="auth-display-name"
            v-model="displayName"
            name="display_name"
            autocomplete="name"
            maxlength="80"
            placeholder="留空则默认使用用户名"
            class="field-input"
          />
        </div>

        <div
          v-if="
            mode === 'register' ||
            (mode === 'activate' && (resend || !token)) ||
            (mode === 'reset' && !token)
          "
          class="space-y-1"
        >
          <label for="auth-email" class="block text-[12.5px] font-medium text-ink">邮箱</label>
          <input
            id="auth-email"
            v-model="email"
            name="email"
            type="email"
            autocomplete="email"
            required
            maxlength="254"
            placeholder="name@institution.edu.cn"
            class="field-input"
          />
        </div>

        <div v-if="mode === 'change'" class="space-y-1">
          <label for="auth-old-password" class="block text-[12.5px] font-medium text-ink">当前密码</label>
          <div class="relative">
            <input
              id="auth-old-password"
              v-model="oldPassword"
              name="old_password"
              :type="showOldPassword ? 'text' : 'password'"
              autocomplete="current-password"
              required
              class="field-input pr-9"
            />
            <button
              type="button"
              class="absolute inset-y-0 right-0 flex w-9 cursor-pointer items-center justify-center border-0 bg-transparent text-ink-muted hover:text-ink"
              :aria-label="showOldPassword ? '隐藏当前密码' : '显示当前密码'"
              @click="showOldPassword = !showOldPassword"
            >
              <EyeOff v-if="showOldPassword" class="h-4 w-4" />
              <Eye v-else class="h-4 w-4" />
            </button>
          </div>
        </div>

        <div v-if="mode === 'login' || setsPassword" class="space-y-1">
          <label for="auth-password" class="block text-[12.5px] font-medium text-ink">
            {{ passwordLabel }}
          </label>
          <div class="relative">
            <input
              id="auth-password"
              v-model="password"
              name="password"
              :type="showPassword ? 'text' : 'password'"
              :autocomplete="mode === 'login' ? 'current-password' : 'new-password'"
              required
              class="field-input pr-9"
            />
            <button
              type="button"
              class="absolute inset-y-0 right-0 flex w-9 cursor-pointer items-center justify-center border-0 bg-transparent text-ink-muted hover:text-ink"
              :aria-label="showPassword ? '隐藏密码' : '显示密码'"
              @click="showPassword = !showPassword"
            >
              <EyeOff v-if="showPassword" class="h-4 w-4" />
              <Eye v-else class="h-4 w-4" />
            </button>
          </div>
          <p v-if="setsPassword" class="m-0 text-[11.5px] text-ink-muted">
            需 12–128 位字符，且不能与用户名相同
          </p>
        </div>

        <div v-if="setsPassword" class="space-y-1">
          <label for="auth-confirm-password" class="block text-[12.5px] font-medium text-ink">
            {{ confirmLabel }}
          </label>
          <div class="relative">
            <input
              id="auth-confirm-password"
              v-model="confirmation"
              name="confirm_password"
              :type="showConfirmPassword ? 'text' : 'password'"
              autocomplete="new-password"
              required
              class="field-input pr-9"
            />
            <button
              type="button"
              class="absolute inset-y-0 right-0 flex w-9 cursor-pointer items-center justify-center border-0 bg-transparent text-ink-muted hover:text-ink"
              :aria-label="showConfirmPassword ? '隐藏确认密码' : '显示确认密码'"
              @click="showConfirmPassword = !showConfirmPassword"
            >
              <EyeOff v-if="showConfirmPassword" class="h-4 w-4" />
              <Eye v-else class="h-4 w-4" />
            </button>
          </div>
        </div>

        <div class="pt-1">
          <button type="submit" class="btn-primary w-full" :disabled="pending">
            {{
              pending
                ? '提交中…'
                : mode === 'activate' && (resend || !token)
                  ? '发送激活邮件'
                  : mode === 'reset' && !token
                    ? '发送重置邮件'
                    : mode === 'login'
                      ? '登录'
                      : title
            }}
          </button>
        </div>
      </form>

      <div
        v-if="mode !== 'change'"
        class="mt-5 flex flex-wrap items-center justify-between gap-2 border-t border-hairline pt-4 text-[12.5px]"
      >
        <div class="flex flex-wrap items-center gap-3">
          <RouterLink
            v-if="mode !== 'login'"
            class="font-medium text-brand no-underline hover:underline"
            :to="{ name: 'console-login' }"
          >
            返回登录
          </RouterLink>
          <template v-else>
            <RouterLink
              v-if="session.capabilities?.registration"
              class="font-medium text-brand no-underline hover:underline"
              :to="{ name: 'console-register' }"
            >
              注册账号
            </RouterLink>
            <RouterLink
              class="text-ink-secondary no-underline hover:text-brand hover:underline"
              :to="{ name: 'console-reset' }"
            >
              忘记密码
            </RouterLink>
          </template>
          <button
            v-if="mode === 'activate' && token && !resend"
            class="btn-secondary btn-sm"
            type="button"
            @click="resend = true"
          >
            重新发送激活邮件
          </button>
        </div>

        <RouterLink
          class="inline-flex items-center gap-1 text-ink-muted no-underline hover:text-ink"
          :to="{ name: 'public-home' }"
        >
          <ArrowLeft class="h-3.5 w-3.5" />
          <span>返回首页</span>
        </RouterLink>
      </div>
    </section>

    <div
      v-if="mode === 'login'"
      class="mt-3.5 flex items-center justify-between gap-2 px-1 text-[12.5px] text-ink-muted"
    >
      <span>对公开信息有异议？</span>
      <RouterLink
        class="shrink-0 font-medium text-brand no-underline hover:underline"
        :to="{ name: 'console-submissions', query: { tab: 'privacy' } }"
      >
        免登录隐私申诉 →
      </RouterLink>
    </div>
  </div>
</template>
