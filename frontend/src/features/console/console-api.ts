import { ref, shallowRef } from 'vue'
import { generateIdempotencyKey } from '../../api/client'
import { ConsoleApiError } from './console-http'
import { useConsoleSession } from './session'

export { ConsoleApiError, expectData, mockEnabled } from './console-http'

function errorMessage(error: unknown): string {
  if (error instanceof ConsoleApiError && error.requestId) {
    return `${error.message}（请求编号 ${error.requestId}）`
  }
  if (error instanceof TypeError) return '无法完成请求，请检查网络连接后重试。'
  return error instanceof Error ? error.message : '请求未完成，请稍后重试。'
}

export function useRequest({ recheckOn401 = true } = {}) {
  const state = useConsoleSession()
  const pending = shallowRef(false)
  const error = ref('')

  async function run<T>(action: () => Promise<T>): Promise<T | undefined> {
    if (pending.value) return undefined
    const sessionId = state.session?.session_id
    pending.value = true
    error.value = ''
    try {
      return await action()
    } catch (cause) {
      error.value = errorMessage(cause)
      if (recheckOn401 && sessionId && cause instanceof ConsoleApiError && cause.status === 401) {
        await state.recheckSession(sessionId)
      }
      return undefined
    } finally {
      pending.value = false
    }
  }

  return { pending, error, run }
}

export function useMutation() {
  const request = useRequest()
  function runWrite<T>(action: (idempotencyKey: string) => Promise<T>): Promise<T | undefined> {
    return request.run(() => action(generateIdempotencyKey()))
  }
  return { ...request, runWrite }
}
