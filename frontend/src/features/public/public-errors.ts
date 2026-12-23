import type { ErrorResponse } from './public-types'

type ErrorOptions = {
  code?: string
  status?: number
  requestId?: string
  retryable?: boolean
  details?: Record<string, unknown>
}

/** Normalized public API failure. Only redacted error envelopes are retained. */
export class PublicApiError extends Error {
  readonly code: string
  readonly status?: number
  readonly requestId?: string
  readonly retryable: boolean
  readonly details?: Record<string, unknown>

  constructor(message: string, options: ErrorOptions = {}) {
    super(message)
    this.name = 'PublicApiError'
    this.code = options.code ?? 'REQUEST_FAILED'
    this.status = options.status
    this.requestId = options.requestId
    this.retryable = options.retryable ?? false
    this.details = options.details
  }
}

function sanitizeMessage(raw: string | undefined, status: number | undefined): string {
  const msg = raw?.trim() ?? ''
  const looksInternal =
    msg.includes('{"error":') ||
    msg.includes('rejected_execution_exception') ||
    msg.includes('point_in_time') ||
    msg.includes('opensearch') ||
    msg.includes('sqlx') ||
    msg.length > 260
  if (looksInternal || (status !== undefined && status >= 500 && (!msg || /^[\x20-\x7E]+$/.test(msg)))) {
    return '检索服务暂时繁忙，请稍后重试。'
  }
  return msg || `请求失败${status ? `（HTTP ${status}）` : ''}`
}

export function errorFromEnvelope(
  envelope: ErrorResponse | undefined,
  status: number | undefined,
  requestIdHeader?: string | null,
): PublicApiError {
  return new PublicApiError(sanitizeMessage(envelope?.message, status), {
    code: envelope?.code,
    status,
    requestId: envelope?.request_id ?? requestIdHeader ?? undefined,
    retryable: envelope?.retryable ?? (status === 503),
    details: envelope?.details,
  })
}

export function toPublicApiError(cause: unknown): PublicApiError {
  if (cause instanceof PublicApiError) return cause
  if (cause instanceof TypeError) {
    return new PublicApiError('无法完成请求，请检查网络连接后重试。', {
      code: 'NETWORK_ERROR',
      retryable: true,
    })
  }
  return new PublicApiError('请求未完成，请稍后重试。', { code: 'REQUEST_FAILED' })
}

export function isViewRebuildingError(error: unknown): boolean {
  return (
    error instanceof PublicApiError &&
    error.status === 503 &&
    error.code.toUpperCase() === 'VIEW_REBUILDING'
  )
}

export function isNotFoundError(error: unknown): boolean {
  return error instanceof PublicApiError && error.status === 404
}

export function isCursorError(error: unknown): boolean {
  if (!(error instanceof PublicApiError)) return false
  const code = error.code.toUpperCase()
  return (
    error.status === 410 ||
    code.includes('CURSOR') ||
    code.includes('QUERY_CHANGED') ||
    code.includes('SNAPSHOT')
  )
}

export function userFacingError(error: unknown, fallback = '请求未完成，请稍后重试。'): string {
  if (error instanceof PublicApiError) {
    return error.requestId ? `${error.message}（请求编号 ${error.requestId}）` : error.message
  }
  return error instanceof Error ? error.message : fallback
}
