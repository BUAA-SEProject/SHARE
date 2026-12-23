/**
 * SHARE 统一强类型 API 客户端（00-foundation 冻结底座，ADR08）。
 *
 * 约定：
 * 1. 基于 `docs/dev/contracts/openapi.json` 自动生成的 `schema.d.ts` 提供端到端编译期类型校验；
 * 2. 同源 Cookie 会话（`credentials: 'include'`），不将凭据写入 localStorage/URL；
 * 3. 自动从响应头 `X-CSRF-Token` 捕获并缓存 CSRF Token（仅存内存），所有非安全写方法自动回传；
 * 4. 幂等写操作使用 `generateIdempotencyKey()` 生成满足 DI17（16–128 可见 ASCII）的键。
 */
import createClient, { type Middleware } from 'openapi-fetch'
import type { components, paths } from './generated/schema'

export type ApiErrorResponse = components['schemas']['ErrorResponse']
export type StoredImportFile = components['schemas']['Resp_StoredImportFile']
export type DeclaredImportFormat = 'jsonl' | 'pdf'
export const API_BASE_URL = '/api/v1'

let csrfTokenMemory: string | null = null

export function setCsrfToken(token: string | null): void {
  csrfTokenMemory = token && token.trim().length > 0 ? token.trim() : null
}

export function getCsrfToken(): string | null {
  return csrfTokenMemory
}

/** 生成符合 DI17 长度（16–128 可见 ASCII）的 24 小时幂等键。 */
export function generateIdempotencyKey(prefix = 'share'): string {
  const rand =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`
  return `${prefix}-${rand}`
}

const csrfMiddleware: Middleware = {
  async onRequest({ request }) {
    const method = request.method.toUpperCase()
    if (method !== 'GET' && method !== 'HEAD' && method !== 'OPTIONS' && csrfTokenMemory) {
      request.headers.set('X-CSRF-Token', csrfTokenMemory)
    }
    return request
  },
  async onResponse({ response }) {
    const headerToken = response.headers.get('X-CSRF-Token')
    if (headerToken) {
      setCsrfToken(headerToken)
    }
    return response
  },
}

export const apiClient = createClient<paths>({
  baseUrl: API_BASE_URL,
  credentials: 'include',
})

apiClient.use(csrfMiddleware)

/**
 * 强类型 multipart 上传辅助（对应 `POST /api/v1/admin/import-files` / `upload_import_file`）。
 * 浏览器侧直接发送真实 `File` -> `FormData`（不强行序列化为 string），自动携带 Cookie、CSRF 与 24 小时幂等键。
 */
export async function uploadImportFile(params: {
  file: File
  declaredFormat: DeclaredImportFormat
  idempotencyKey?: string
}): Promise<{ data?: StoredImportFile; error?: ApiErrorResponse; status: number }> {
  const formData = new FormData()
  formData.append('file_bytes', params.file, params.file.name)
  formData.append('declared_format', params.declaredFormat)

  const headers = new Headers()
  headers.set('Idempotency-Key', params.idempotencyKey ?? generateIdempotencyKey('upload'))
  if (csrfTokenMemory) {
    headers.set('X-CSRF-Token', csrfTokenMemory)
  }

  const response = await fetch(`${API_BASE_URL}/admin/import-files`, {
    method: 'POST',
    credentials: 'include',
    headers,
    body: formData,
  })

  const headerToken = response.headers.get('X-CSRF-Token')
  if (headerToken) {
    setCsrfToken(headerToken)
  }

  const payload = await response.json().catch(() => null)
  if (response.ok) {
    return { data: payload as StoredImportFile, status: response.status }
  }
  return { error: (payload ?? undefined) as ApiErrorResponse | undefined, status: response.status }
}

/**
 * ORCID OAuth 启动入口必须使用浏览器顶层导航（`GET /api/v1/claims/{claim_id}/orcid/start` 返回 302），
 * 不能通过 `fetch` / `apiClient` 后台拉取，避免跨源交互页无法跳转。
 */
export function buildOrcidStartUrl(claimId: string, evidenceVersion?: number): string {
  const base = `${API_BASE_URL}/claims/${encodeURIComponent(claimId)}/orcid/start`
  if (evidenceVersion !== undefined) {
    return `${base}?evidence_version=${encodeURIComponent(String(evidenceVersion))}`
  }
  return base
}

export function startOrcidNavigation(claimId: string, evidenceVersion?: number): void {
  window.location.assign(buildOrcidStartUrl(claimId, evidenceVersion))
}
