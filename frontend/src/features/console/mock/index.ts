import { API_BASE_URL, type apiClient } from '../../../api/client'
import { adminId, failure, iso, memberBindings, memberId, reply } from './core'
import type { MockContext, MockRole, Schema } from './core'
import { handleBusiness } from './business'
import { handleClaims } from './claims'
import { handleAdmin, handleUpload } from './admin'

// Dev-only session marker. It selects a fake account and carries no production credential.
const roleMarker = 'share_console_mock_role'
const mockCsrf = crypto.randomUUID()
let registered: Pick<Schema['Resp_AccountView'], 'username' | 'display_name'> | undefined
let pending = false

function getRole(): MockRole | null {
  const value = document.cookie.split('; ').find((item) => item.startsWith(`${roleMarker}=`))?.split('=')[1]
  return value === 'researcher' || value === 'admin' ? value : null
}

function setRole(role: MockRole | null) {
  document.cookie = `${roleMarker}=${role ?? ''}; Path=/; SameSite=Strict; Max-Age=${role ? 43200 : 0}`
}

function sessionReply(role: MockRole, profile = { username: role as string, display_name: role === 'admin' ? '演示管理员' : '演示科研人员' }) {
  const data: Schema['Resp_SessionView'] = {
    account: { ...profile, id: role === 'admin' ? adminId : memberId, email: `${role}@example.org`, role, status: 'active', version: 1, created_at: iso() },
    session_id: role === 'admin' ? '40000000-0000-4000-8000-000000000002' : '40000000-0000-4000-8000-000000000001',
    created_at: iso(), idle_expires_at: iso(30 * 60_000), absolute_expires_at: iso(12 * 60 * 60_000),
    active_bindings: role === 'admin' ? [] : memberBindings, csrf_token: mockCsrf,
  }
  return reply(data, 200, { 'X-CSRF-Token': mockCsrf })
}

function acknowledge(message: string) {
  const id = crypto.randomUUID()
  return reply({ request_id: id, message }, 200, { 'X-Request-Id': id })
}

function handleAuth({ path, body, role }: MockContext) {
  switch (path) {
    case '/capabilities':
      return reply({
        registration: true, claim_email: true, claim_orcid: true, claim_manual: true, maintenance: false,
      } satisfies Schema['Resp_Capabilities'])
    case '/auth/session':
      return role ? sessionReply(role) : failure(401, 'UNAUTHENTICATED', '请先登录。')
    case '/auth/register':
      registered = { username: String(body.username), display_name: String(body.display_name) }
      pending = true
      return reply({
        id: memberId, status: 'pending', activation_expires_at: iso(30 * 60_000), reservation_expires_at: iso(24 * 60 * 60_000),
      } satisfies Schema['Resp_AccountPending'], 201)
    case '/auth/activate':
      if (!body.activation_token) return failure(422, 'INVALID_TOKEN', '激活链接无效或已过期。')
      pending = false
      return reply({
        id: memberId, status: 'active',
        ...(registered ?? { username: 'researcher', display_name: '演示科研人员' }),
      } satisfies Schema['Resp_AccountActive'])
    case '/auth/login': {
      if (!body.username || !body.password) return failure(401, 'INVALID_LOGIN', '账号或密码错误。')
      if (pending && body.username === registered?.username) return failure(403, 'ACCOUNT_PENDING', '请先激活账号。')
      const nextRole = body.username === 'admin' ? 'admin' : 'researcher'
      setRole(nextRole)
      return sessionReply(nextRole, body.username === registered?.username ? registered : undefined)
    }
    case '/auth/logout':
    case '/auth/password/change':
    case '/auth/password/reset-confirm':
      if (path !== '/auth/password/reset-confirm' && !role) return failure(401, 'UNAUTHENTICATED', '请先登录。')
      setRole(null)
      return acknowledge(path.endsWith('/logout') ? '已退出登录。' : '密码已更新。')
    case '/auth/password/reset-request':
      return acknowledge('若账号可恢复，将发送重置邮件。')
    case '/auth/resend-activation':
      return acknowledge('若账号可激活，将发送新的激活邮件。')
  }
}

const publicReads = [
  '/search/scholars', '/search/achievements',
]
const consolePaths = /^\/(?:auth|admin|claims|scholars|topics|submissions|corrections|change-requests|notifications|privacy-requests|review-cases|ownership-disputes)(?:\/|$)/

async function respond(request: Request): Promise<Response | undefined> {
  const url = new URL(request.url)
  if (url.origin !== window.location.origin || !url.pathname.startsWith(`${API_BASE_URL}/`)) return
  const path = url.pathname.slice(API_BASE_URL.length)
  if (path !== '/capabilities' && !consolePaths.test(path) && !publicReads.includes(path)) return
  const method = request.method.toUpperCase()
  const role = getRole()
  const writing = method === 'POST' || method === 'PATCH'
  const authWithoutKey = path.startsWith('/auth/') && path !== '/auth/password/change'
  const readPost = publicReads.includes(path) || path.endsWith('/achievements/search')
  const idempotentWrite = writing && !authWithoutKey && !readPost
  const sessionWrite = idempotentWrite || path === '/auth/logout'

  if (path.startsWith('/auth/') && request.credentials !== 'include') {
    return failure(403, 'COOKIE_SESSION_REQUIRED', '账号接口须使用 Cookie 会话。')
  }
  if (writing && authWithoutKey && request.headers.has('Idempotency-Key')) {
    return failure(422, 'UNEXPECTED_IDEMPOTENCY_KEY', '此账号操作无需幂等键。')
  }
  if (path.startsWith('/admin/') && role !== 'admin') {
    return failure(role ? 403 : 401, 'ADMIN_REQUIRED', '此操作需要管理员权限。')
  }
  if (role && sessionWrite && request.headers.get('X-CSRF-Token') !== mockCsrf) {
    return failure(403, 'INVALID_CSRF', '会话校验失败，请刷新页面后重试。')
  }
  if (idempotentWrite && !/^[!-~]{16,128}$/.test(request.headers.get('Idempotency-Key') ?? '')) {
    return failure(422, 'INVALID_IDEMPOTENCY_KEY', '请求缺少有效幂等键。')
  }
  const body: Record<string, unknown> = request.headers.get('Content-Type')?.includes('application/json')
    ? await request.clone().json() : {}
  const ctx = { request, method, path, url, body, role, accountId: role === 'admin' ? adminId : memberId }
  if (path === '/admin/import-files' && method === 'POST') return handleUpload(ctx)
  return handleAuth(ctx) ?? handleBusiness(ctx) ?? handleClaims(ctx) ?? handleAdmin(ctx)
    ?? (path.startsWith('/admin/') ? failure(404, 'NOT_FOUND', '本地 Mock 未配置此操作。') : undefined)
}

export function installConsoleMock(client: typeof apiClient) {
  client.use({ onRequest: ({ request }) => respond(request) })

  // The shared multipart helper calls fetch directly.
  const fetch = window.fetch.bind(window)
  window.fetch = (input, init) => {
    const url = new URL(input instanceof Request ? input.url : String(input), window.location.origin)
    if (url.origin !== window.location.origin || url.pathname !== `${API_BASE_URL}/admin/import-files`) {
      return fetch(input, init)
    }
    const request = new Request(url, init)
    return respond(request).then((response) => response ?? fetch(request))
  }
}
