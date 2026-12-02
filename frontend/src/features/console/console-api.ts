import { ref, shallowRef } from 'vue'
import { apiClient, generateIdempotencyKey } from '../../api/client'

type ApiResult<T> = {
  data?: T
  error?: { code?: string; message?: string; request_id?: string }
  response?: Response
  status?: number
}

export class ConsoleApiError extends Error {
  constructor(
    message: string,
    readonly status?: number,
    readonly requestId?: string,
  ) {
    super(message)
    this.name = 'ConsoleApiError'
  }
}

export function expectData<T>(result: ApiResult<T>): T {
  if (result.data !== undefined) return result.data
  const status = result.response?.status ?? result.status
  const message = result.error?.message || (status ? `请求失败（HTTP ${status}）` : '服务器未返回数据。')
  throw new ConsoleApiError(
    message, status, result.error?.request_id ?? result.response?.headers.get('X-Request-Id') ?? undefined,
  )
}

function errorMessage(error: unknown): string {
  if (error instanceof ConsoleApiError && error.requestId) {
    return `${error.message}（请求编号 ${error.requestId}）`
  }
  if (error instanceof TypeError) return '无法完成请求，请检查网络连接后重试。'
  return error instanceof Error ? error.message : '请求未完成，请稍后重试。'
}

export function useRequest() {
  const pending = shallowRef(false)
  const error = ref('')

  async function run<T>(action: () => Promise<T>): Promise<T | undefined> {
    if (pending.value) return undefined
    pending.value = true
    error.value = ''
    try {
      return await action()
    } catch (cause) {
      error.value = errorMessage(cause)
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

export const mockEnabled = import.meta.env.DEV && import.meta.env.VITE_USE_MOCK === 'true'
let startingMock: Promise<void> | undefined

export function prepareConsoleApi(): Promise<void> {
  if (!mockEnabled) return Promise.resolve()
  return startingMock ??= import('./mock/index').then(({ installConsoleMock }) => installConsoleMock(apiClient))
}
