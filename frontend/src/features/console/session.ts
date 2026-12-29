import { computed, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { apiClient, setCsrfToken } from '../../api/client'
import type { components } from '../../api/generated/schema'
import { ConsoleApiError, expectData, prepareConsoleApi } from './console-http'

type Session = components['schemas']['Resp_SessionView']
type Capabilities = components['schemas']['Resp_Capabilities']

/** 非敏感会话存在性提示位（仅存 '1'，绝不存放任何凭据或令牌），用于避免未登录访客在公开页触发 401。 */
export const SESSION_HINT_STORAGE_KEY = 'share_console_session_hint'

function hasSessionHint(): boolean {
  if (typeof window === 'undefined') return false
  try {
    return window.localStorage.getItem(SESSION_HINT_STORAGE_KEY) === '1'
  } catch {
    return false
  }
}

function writeSessionHint(): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(SESSION_HINT_STORAGE_KEY, '1')
  } catch {
    // Ignore storage quota or privacy restrictions
  }
}

function clearSessionHint(): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.removeItem(SESSION_HINT_STORAGE_KEY)
  } catch {
    // Ignore storage quota or privacy restrictions
  }
}

export const useConsoleSession = defineStore('console-session', () => {
  const session = shallowRef<Session | null>(null)
  const capabilities = shallowRef<Capabilities | null>(null)
  const sessionError = shallowRef('')
  const capabilitiesError = shallowRef('')
  const unreadCount = shallowRef(0)
  const isAdmin = computed(() => session.value?.account.role === 'admin')
  let apiPreparation: Promise<void> | undefined
  let capabilitiesInitialLoad: Promise<void> | undefined
  let sessionInitialLoad: Promise<void> | undefined
  let recheck: { sessionId: string; promise: Promise<void> } | undefined
  let sessionRevision = 0

  function setSession(value: Session | null) {
    sessionRevision += 1
    session.value = value
    sessionError.value = ''
    setCsrfToken(value?.csrf_token ?? null)
    if (value) {
      writeSessionHint()
    } else {
      clearSessionHint()
    }
  }

  async function refreshSession(afterUnauthorized = false) {
    const revision = sessionRevision
    try {
      const current = expectData(await apiClient.GET('/auth/session'))
      if (revision === sessionRevision) setSession(current)
    } catch (cause) {
      if (revision !== sessionRevision) return
      if (cause instanceof ConsoleApiError && cause.status === 401) {
        setSession(null)
      } else {
        if (afterUnauthorized) setSession(null)
        sessionError.value = '暂时无法恢复会话。'
      }
    }
  }

  async function recheckSession(sessionId: string) {
    // A late 401 must not affect a subsequent login. Share one check across concurrent failures.
    if (session.value?.session_id !== sessionId) return
    if (recheck?.sessionId === sessionId) return recheck.promise
    const promise = refreshSession(true)
    recheck = { sessionId, promise }
    try {
      await promise
    } finally {
      if (recheck?.promise === promise) recheck = undefined
    }
  }

  async function refreshCapabilities() {
    try {
      capabilities.value = expectData(await apiClient.GET('/capabilities'))
      capabilitiesError.value = ''
    } catch {
      capabilities.value = null
      capabilitiesError.value = '暂时无法获取服务能力。'
    }
  }

  function initialize(options?: { force?: boolean }) {
    const force = options?.force === true
    const shouldLoad = force || hasSessionHint()
    if (!shouldLoad) {
      return Promise.resolve()
    }
    const prep = (apiPreparation ??= prepareConsoleApi())
    return prep.then(async () => {
      const tasks: Promise<void>[] = []
      if (!capabilitiesInitialLoad) {
        capabilitiesInitialLoad = refreshCapabilities()
      }
      tasks.push(capabilitiesInitialLoad)
      const needsRetry =
        force && !session.value && (Boolean(sessionError.value) || hasSessionHint())
      if (!sessionInitialLoad || needsRetry) {
        sessionError.value = ''
        sessionInitialLoad = refreshSession()
      }
      if (sessionInitialLoad) {
        tasks.push(sessionInitialLoad)
      }
      await Promise.all(tasks)
    })
  }

  async function signIn(username: string, password: string) {
    const result = expectData(await apiClient.POST('/auth/login', { body: { username, password } }))
    setSession(result)
    return result
  }

  async function refreshUnreadCount() {
    if (!session.value) {
      unreadCount.value = 0
      return
    }
    try {
      const page = expectData(
        await apiClient.GET('/notifications', {
          params: { query: { unread_only: true, page_size: 1 } },
        }),
      )
      unreadCount.value = page.total ?? 0
    } catch {
      // Non-blocking badge refresh
    }
  }

  async function signOut() {
    const result = await apiClient.POST('/auth/logout')
    if (result.response.status !== 401) expectData(result)
    setSession(null)
    unreadCount.value = 0
  }

  return {
    session, capabilities, isAdmin, sessionError, capabilitiesError, unreadCount,
    initialize, refreshSession, recheckSession, refreshCapabilities, refreshUnreadCount, setSession, signIn, signOut,
  }
})
