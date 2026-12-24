import { computed, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { apiClient, setCsrfToken } from '../../api/client'
import type { components } from '../../api/generated/schema'
import { ConsoleApiError, expectData, prepareConsoleApi } from './console-http'

type Session = components['schemas']['Resp_SessionView']
type Capabilities = components['schemas']['Resp_Capabilities']

export const useConsoleSession = defineStore('console-session', () => {
  const session = shallowRef<Session | null>(null)
  const capabilities = shallowRef<Capabilities | null>(null)
  const sessionError = shallowRef('')
  const capabilitiesError = shallowRef('')
  const unreadCount = shallowRef(0)
  const isAdmin = computed(() => session.value?.account.role === 'admin')
  let initialization: Promise<void> | undefined
  let recheck: { sessionId: string; promise: Promise<void> } | undefined
  let sessionRevision = 0

  function setSession(value: Session | null) {
    sessionRevision += 1
    session.value = value
    sessionError.value = ''
    setCsrfToken(value?.csrf_token ?? null)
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

  function initialize() {
    return initialization ??= prepareConsoleApi()
      .then(() => Promise.all([refreshSession(), refreshCapabilities()]))
      .then(() => undefined)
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
