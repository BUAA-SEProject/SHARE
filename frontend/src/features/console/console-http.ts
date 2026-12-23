import { apiClient } from '../../api/client'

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

export const mockEnabled = import.meta.env.DEV && import.meta.env.VITE_USE_MOCK === 'true'
let startingMock: Promise<void> | undefined

export function prepareConsoleApi(): Promise<void> {
  if (!mockEnabled) return Promise.resolve()
  return startingMock ??= import('./mock/index').then(({ installConsoleMock }) => installConsoleMock(apiClient))
}
