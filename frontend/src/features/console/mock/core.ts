import type { components } from '../../../api/generated/schema'

export type Schema = components['schemas']
export type MockRole = 'researcher' | 'admin'
export type MockContext = {
  request: Request
  method: string
  path: string
  url: URL
  body: Record<string, unknown>
  role: MockRole | null
  accountId: string
}

export const memberId = '20000000-0000-4000-8000-000000000001'
export const adminId = '20000000-0000-4000-8000-000000000002'
export const scholarId = '10000000-0000-4000-8000-000000000001'
export const bindingId = '30000000-0000-4000-8000-000000000001'
export const memberBindings: Schema['Resp_SessionView']['active_bindings'] = [
  { id: bindingId, scholar_id: scholarId, version: 1 },
]

export function iso(offsetMs = 0) {
  return new Date(Date.now() + offsetMs).toISOString()
}

export function reply(body: unknown, status = 200, headers?: HeadersInit) {
  const responseHeaders = new Headers(headers)
  responseHeaders.set('X-Request-Id', responseHeaders.get('X-Request-Id') ?? crypto.randomUUID())
  responseHeaders.set('Cache-Control', 'no-store')
  return Response.json(body, { status, headers: responseHeaders })
}

export function failure(status: number, code: string, message: string, details?: Record<string, unknown>) {
  const requestId = crypto.randomUUID()
  return reply({ code, message, request_id: requestId, retryable: false, details }, status, { 'X-Request-Id': requestId })
}

export function page<T>(rows: T[], url: URL) {
  const limit = Number(url.searchParams.get('page_size')) || 20
  const pageSize = Math.max(1, Math.min(100, limit))
  const start = Math.max(0, Number(url.searchParams.get('cursor')) || 0)
  const end = start + pageSize
  return {
    items: rows.slice(start, end), next_cursor: end < rows.length ? String(end) : null,
    page_size: pageSize, total: rows.length,
  }
}
