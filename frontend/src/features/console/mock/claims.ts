import type { paths } from '../../../api/generated/schema'
import { validMaterials, validUuid, type Material } from '../personal/claims'
import { failure, iso, memberBindings, memberId, page, reply, scholarId, type MockContext, type Schema } from './core'

type Claim = Schema['Resp_ClaimApplication']
type Scholar = Schema['Resp_Scholar']
type Work = Schema['Resp_AchievementSummary']
type Topic = Schema['Resp_Topic']
type SessionBinding = Schema['Resp_SessionView']['active_bindings'][number]
type DisputeBody = paths['/ownership-disputes']['post']['requestBody']['content']['application/json']

const otherScholar = '10000000-0000-4000-8000-000000000002'
const reviewScholar = '10000000-0000-4000-8000-000000000003'
const boundPortal = {
  id: '30000000-0000-4000-8000-000000000004',
  scholar_id: '10000000-0000-4000-8000-000000000004',
  ownerId: '20000000-0000-4000-8000-000000000003',
  version: 2,
}
const initialClaim = '40000000-0000-4000-8000-000000000001'
const topicId = '50000000-0000-4000-8000-000000000001'
const secondTopicId = '50000000-0000-4000-8000-000000000002'
const workId = '60000000-0000-4000-8000-000000000001'
const secondWorkId = '60000000-0000-4000-8000-000000000002'
const proofLifetime = 7 * 24 * 60 * 60 * 1000
const openStatuses = new Set(['submitted', 'verifying', 'needs_supplement', 'pending_review'])
const verifyStatuses = new Set(['submitted', 'verifying', 'needs_supplement'])

function sampleScholar(id: string, name: string): Scholar {
  return {
    id, name, aliases: [], biography: '', topic_ids: [], status: 'published', version: 1,
    source_refs: [], claim_state: 'unclaimed', public_updated_at: iso(), ordered_achievement_ids: [], portal_version: 1,
  }
}

const scholars = [
  { ...sampleScholar(scholarId, '张明远'), biography: '研究方向为学术信息服务与知识图谱。', topic_ids: [topicId], ordered_achievement_ids: [workId] },
  sampleScholar(otherScholar, '林知远'),
  sampleScholar(reviewScholar, '陈佳宁'),
  sampleScholar(boundPortal.scholar_id, '周明哲'),
]

const topics: Topic[] = [
  { id: topicId, name: '知识图谱', system: 'topic', system_version: 'topic-v1', code: 'knowledge-graph', parent_id: null, active: true, version: 1 },
  { id: secondTopicId, name: '学术信息服务', system: 'topic', system_version: 'topic-v1', code: 'academic-information', parent_id: null, active: true, version: 1 },
]

const works: Work[] = [
  { id: workId, title: '学术知识图谱的构建与应用', statistical_year: 2025 },
  { id: secondWorkId, title: '科研成果检索与可视化分析', statistical_year: 2024 },
].map((work) => ({
  ...work, type: 'paper', data_scope: 'real', authors_display: ['张明远'], confirmed_scholar_ids: [scholarId],
  organization_roles: [], source_names: ['演示数据'], missing_fields: [],
}))

const claims: Claim[] = [{
  id: initialClaim, account_id: memberId, scholar_id: reviewScholar, claim_status: 'pending_review', control_status: 'verified',
  version: 3, evidence_version: 1, control_channel: 'orcid',
  materials: [{ kind: 'institution_page', url: 'https://example.edu/scholars/chen', explanation: '公开团队介绍中列出我的科研成果。' }],
  proof_expires_at: iso(proofLifetime), reason: null, multi_portal_reason: '申请人有独立维护的历史署名记录。', ownership_conflict: false,
  created_at: iso(-120000), updated_at: iso(), manual_verification_requested_at: null, manual_verification_requested_by: null,
}]

const emailByClaim = new Map<string, string>()
const challenges = new Map<string, { id: string; evidenceVersion: number; expiresAt: number; retryAt: number }>()

function bindingFor(id: string): SessionBinding | undefined {
  return memberBindings.find(({ scholar_id }) => scholar_id === id)
}

function activeBindingFor(id: string) {
  if (id === boundPortal.scholar_id) return boundPortal
  const binding = bindingFor(id)
  return binding ? { ...binding, ownerId: memberId } : undefined
}

export function mockDisputeBindingVersion(id: string): number | undefined {
  return id === boundPortal.scholar_id ? boundPortal.version : undefined
}

function publicScholar(scholar: Scholar, canEdit: boolean) {
  const value: Schema['PublicScholar'] = {
    id: scholar.id, name: scholar.name, aliases: scholar.aliases, biography: scholar.biography,
    topic_ids: scholar.topic_ids, claim_state: activeBindingFor(scholar.id) ? 'claimed' : 'unclaimed', public_updated_at: scholar.public_updated_at,
  }
  return canEdit ? { ...value, portal_version: scholar.portal_version, ordered_achievement_ids: scholar.ordered_achievement_ids } : value
}

function searchResults<T>(rows: T[], query: Record<string, unknown>) {
  const sent = Number(query.page_size ?? 20)
  const size = Math.max(1, Math.min(50, Number.isInteger(sent) ? sent : 20))
  const index = Math.max(0, Number(query.cursor || 0)) || 0
  return {
    results: rows.slice(index, index + size), total: rows.length, page_size: size, snapshot_id: 'mock-snapshot',
    expires_at: iso(600000), next_cursor: index + size < rows.length ? String(index + size) : null,
    applied_filters: {}, sort_explanation: {}, data_scope: query.data_scope ?? 'real', data_version: 1,
    real_count: rows.length, simulated_count: 0, generated_at: iso(), cutoff_at: iso(), visibility_adjusted: false, removed_in_page: 0,
  }
}

function asRecord(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? value as Record<string, unknown> : {}
}

function parseMaterials(materials: unknown) {
  if (!Array.isArray(materials)) return undefined
  const links: Material[] = []
  for (const raw of materials) {
    const { kind, url, explanation } = asRecord(raw)
    if ((kind !== 'institution_page' && kind !== 'achievement' && kind !== 'other_public')
      || typeof url !== 'string' || typeof explanation !== 'string') return undefined
    links.push({ kind, url, explanation })
  }
  return validMaterials(links) ? links : undefined
}

function claimPayload(body: MockContext['body']) {
  const { control_channel: channel, materials, email } = body
  if (channel !== 'email' && channel !== 'orcid' && channel !== 'manual') return undefined
  const links = parseMaterials(materials)
  if (!links || (channel === 'email' && (typeof email !== 'string' || !email.includes('@')))) return undefined
  return { channel, links, email: channel === 'email' ? String(email) : '' }
}

function expireProof(claim: Claim) {
  if (claim.claim_status === 'pending_review' && claim.proof_expires_at && Date.parse(claim.proof_expires_at) <= Date.now()) {
    claim.claim_status = 'needs_supplement'
    claim.control_status = 'expired'
    advance(claim)
  }
}

function advance(claim: Claim) {
  claim.version += 1
  claim.updated_at = iso()
}

function verify(claim: Claim, status = 'verified') {
  claim.claim_status = 'pending_review'
  claim.control_status = status
  claim.proof_expires_at = iso(proofLifetime)
  advance(claim)
  return reply(claim)
}

function createClaim(ctx: MockContext): Response {
  const payload = claimPayload(ctx.body)
  const target = scholars.find(({ id }) => id === ctx.body.scholar_id)
  const reason = typeof ctx.body.multi_portal_reason === 'string' ? ctx.body.multi_portal_reason.trim() : ''
  if (!payload || reason.length > 1000) return failure(422, 'INVALID_INPUT', '请核对材料和验证信息。')
  if (!target) return failure(404, 'SCHOLAR_NOT_FOUND', '该学者门户不存在。')
  if (activeBindingFor(target.id)) return failure(409, 'PORTAL_ALREADY_CLAIMED', '该门户已有有效绑定。')
  for (const claim of claims) expireProof(claim)
  const existing = claims.find((item) => item.account_id === ctx.accountId && item.scholar_id === target.id && openStatuses.has(item.claim_status))
  if (existing) {
    return failure(409, 'EXISTING_PENDING_CLAIM', '你已提交该门户的未决申请。', { claim_id: existing.id })
  }
  if (ctx.accountId === memberId && memberBindings.length > 0 && !reason) return failure(422, 'MISSING_MULTI_PORTAL_REASON', '请填写多门户认领原因。')
  const claim: Claim = {
    id: crypto.randomUUID(), account_id: ctx.accountId, scholar_id: target.id, claim_status: 'submitted', control_status: 'unverified',
    version: 1, evidence_version: 1, control_channel: payload.channel, materials: payload.links,
    proof_expires_at: null, reason: null, multi_portal_reason: reason || null, ownership_conflict: false,
    created_at: iso(), updated_at: iso(), manual_verification_requested_at: null, manual_verification_requested_by: null,
  }
  if (payload.email) emailByClaim.set(claim.id, payload.email)
  claims.unshift(claim)
  return reply(claim, 201)
}

function createOwnershipDispute(ctx: MockContext): Response {
  if (!ctx.role) return failure(401, 'SESSION_REQUIRED', '请先登录。')
  const { scholar_id, expected_binding_version, reason } = ctx.body
  const materials = parseMaterials(ctx.body.materials)
  const fields = ['scholar_id', 'expected_binding_version', 'materials', 'reason']
  if (typeof scholar_id !== 'string' || !validUuid(scholar_id)
    || typeof expected_binding_version !== 'number' || !Number.isInteger(expected_binding_version) || expected_binding_version < 1
    || typeof reason !== 'string' || !reason.trim() || reason.length > 1000
    || !materials || Object.keys(ctx.body).some((field) => !fields.includes(field))) {
    return failure(422, 'INVALID_INPUT', '请核对学者门户、绑定版本、公开材料和争议理由。')
  }
  const input: DisputeBody = { scholar_id, expected_binding_version, materials, reason: reason.trim() }
  const binding = activeBindingFor(input.scholar_id)
  if (!binding || binding.version !== input.expected_binding_version) {
    return failure(409, 'VERSION_CONFLICT', '门户的有效绑定或版本已变化。')
  }
  if (binding.ownerId === ctx.accountId) {
    return failure(409, 'BINDING_OWNED_BY_REQUESTER', '这是你自己的绑定，可在我的门户中解除。')
  }
  const dispute: Schema['Resp_OwnershipDispute'] = {
    ...input, id: crypto.randomUUID(), claimant_id: ctx.accountId, binding_id: binding.id,
    status: 'open', decision: null, version: 1, created_at: iso(),
  }
  return reply(dispute, 201)
}

function reviewClaim(ctx: MockContext, claim: Claim, action: string): Response {
  const { body } = ctx
  if (ctx.role !== 'admin' || claim.account_id === ctx.accountId) return failure(403, 'REVIEW_CONFLICT', '需要另一名管理员。')
  if (body.expected_version !== claim.version) return failure(409, 'VERSION_CONFLICT', '申请版本已变化，请刷新。')
  if (action === 'manual-control-evidence') {
    if (claim.control_channel !== 'manual' || !verifyStatuses.has(claim.claim_status) || body.evidence_version !== claim.evidence_version) {
      return failure(409, 'STATE_CONFLICT', '材料版本或验证渠道已变化。')
    }
    const checkedAt = Date.parse(String(body.checked_at))
    const now = Date.now()
    if (!Number.isFinite(checkedAt) || checkedAt > now || now - checkedAt > 24 * 60 * 60 * 1000) {
      return failure(422, 'INVALID_INPUT', '核实时刻须在最近 24 小时内。')
    }
    claim.manual_verification_requested_at = iso()
    claim.manual_verification_requested_by = ctx.accountId
    return verify(claim, 'manual_verified')
  }
  if (claim.claim_status !== 'pending_review') return failure(409, 'STATE_CONFLICT', '申请当前不在待审核状态。')
  const { decision, reason } = body
  if (typeof reason !== 'string' || !reason.trim()) return failure(422, 'INVALID_INPUT', '请填写审核理由。')
  if (decision === 'approve') {
    if (activeBindingFor(claim.scholar_id)) {
      claim.ownership_conflict = true
      return failure(409, 'PORTAL_ALREADY_CLAIMED', '该门户已有有效绑定。')
    }
    if (!['verified', 'manual_verified'].includes(claim.control_status)) return failure(409, 'CONTROL_NOT_VERIFIED', '当前没有有效控制证明。')
    if (claim.account_id === memberId) memberBindings.push({ id: crypto.randomUUID(), scholar_id: claim.scholar_id, version: 1 })
    claim.claim_status = 'approved'
  } else if (decision === 'reject') {
    claim.claim_status = 'rejected'
  } else if (decision === 'request_supplement') {
    claim.claim_status = 'needs_supplement'
  } else {
    return failure(422, 'INVALID_INPUT', '审核决定无效。')
  }
  claim.reason = reason
  advance(claim)
  return reply(claim)
}

function supplementClaim(ctx: MockContext, claim: Claim): Response {
  const payload = claimPayload(ctx.body)
  if (!payload) return failure(422, 'INVALID_INPUT', '请核对材料和验证信息。')
  if (ctx.body.expected_version !== claim.version || !['needs_supplement', 'pending_review'].includes(claim.claim_status)) {
    return failure(409, 'VERSION_CONFLICT', '当前状态或版本已变化，请刷新。')
  }
  if (claim.control_channel === payload.channel && (!payload.email || emailByClaim.get(claim.id) === payload.email)
    && JSON.stringify(claim.materials) === JSON.stringify(payload.links)) return reply(claim)
  claim.control_channel = payload.channel
  claim.materials = payload.links
  claim.evidence_version += 1
  claim.claim_status = 'verifying'
  claim.control_status = 'unverified'
  claim.proof_expires_at = null
  claim.manual_verification_requested_at = null
  claim.manual_verification_requested_by = null
  challenges.delete(claim.id)
  if (payload.email) emailByClaim.set(claim.id, payload.email)
  else emailByClaim.delete(claim.id)
  advance(claim)
  return reply(claim)
}

function handleClaim(ctx: MockContext, id: string, action: string | undefined): Response | undefined {
  const claim = claims.find((item) => item.id === id)
  if (!claim || (claim.account_id !== ctx.accountId && ctx.role !== 'admin')) return failure(404, 'CLAIM_NOT_FOUND', '未找到该认领申请。')
  expireProof(claim)
  if (ctx.method === 'GET' && !action) return reply(claim)
  if (ctx.method === 'POST' && (action === 'decision' || action === 'manual-control-evidence')) return reviewClaim(ctx, claim, action)
  if (claim.account_id !== ctx.accountId) return failure(403, 'NOT_CLAIM_OWNER', '此操作仅申请人可执行。')
  if (ctx.method === 'POST' && action === 'evidence') return supplementClaim(ctx, claim)
  if (ctx.method === 'POST' && action === 'withdraw') {
    if (!openStatuses.has(claim.claim_status) || ctx.body.expected_version !== claim.version) return failure(409, 'VERSION_CONFLICT', '申请版本已变化，请刷新。')
    claim.claim_status = 'withdrawn'
    challenges.delete(claim.id)
    advance(claim)
    return reply(claim)
  }
  if (ctx.method === 'GET' && action === 'orcid/start') {
    if (claim.control_channel !== 'orcid' || !verifyStatuses.has(claim.claim_status)
      || Number(ctx.url.searchParams.get('evidence_version')) !== claim.evidence_version) return failure(409, 'VERSION_CONFLICT', '证据版本已变化，请刷新。')
    verify(claim)
    return reply({ simulated: true })
  }
  if (ctx.method === 'POST' && (action === 'email-challenges' || action === 'email-verifications')) {
    if (claim.control_channel !== 'email' || !verifyStatuses.has(claim.claim_status) || ctx.body.evidence_version !== claim.evidence_version) {
      return failure(409, 'VERSION_CONFLICT', '证据版本已变化，请刷新。')
    }
    const before = challenges.get(id)
    if (action === 'email-challenges') {
      if (ctx.body.email !== emailByClaim.get(id)) return failure(422, 'WRONG_EMAIL', '请输入提交认领时使用的机构邮箱。')
      if (before && before.retryAt > Date.now()) return failure(429, 'RATE_LIMITED', '请稍后重发验证码。')
      const challenge = { id: crypto.randomUUID(), evidenceVersion: claim.evidence_version, expiresAt: Date.now() + 300000, retryAt: Date.now() + 60000 }
      challenges.set(id, challenge)
      if (claim.claim_status !== 'verifying') {
        claim.claim_status = 'verifying'
        advance(claim)
      }
      return reply({ challenge_id: challenge.id, expires_at: new Date(challenge.expiresAt).toISOString(), retry_after_seconds: 60 })
    }
    if (!before || ctx.body.challenge_id !== before.id || before.evidenceVersion !== claim.evidence_version) return failure(409, 'STALE_CHALLENGE', '验证码挑战已失效。')
    if (before.expiresAt <= Date.now()) return failure(410, 'EXPIRED_CHALLENGE', '验证码已过期，请重新发送。')
    if (ctx.body.code !== '123456') return failure(422, 'WRONG_CODE', '验证码错误。')
    challenges.delete(id)
    return verify(claim)
  }
  return undefined
}

function handleScholar(ctx: MockContext, id: string, action: string | undefined): Response | undefined {
  const { method, body } = ctx
  const scholar = scholars.find((item) => item.id === id)
  if (!scholar) return failure(404, 'SCHOLAR_NOT_FOUND', '该学者门户不存在。')
  const binding = ctx.role === 'researcher' && ctx.accountId === memberId ? bindingFor(scholar.id) : undefined
  if (method === 'GET' && !action) return reply({ kind: 'detail', scholar: publicScholar(scholar, !!binding), replacement_ids: [], public_message: null })
  if (method === 'POST' && action === 'achievements/search') {
    const query = asRecord(body.search_query)
    const matches = query.data_scope === 'simulated' ? [] : works.filter(({ confirmed_scholar_ids }) => confirmed_scholar_ids.includes(id))
    return reply(searchResults(matches, query))
  }
  if (method === 'PATCH' && action === 'portal') {
    if (!binding) return failure(403, 'NOT_PORTAL_OWNER', '只有当前门户所有者可以编辑。')
    if (body.expected_version !== scholar.portal_version) return failure(409, 'VERSION_CONFLICT', '门户版本已变化，请重新读取。')
    const { biography, display_topic_ids: displayTopics, ordered_achievement_ids: order } = body
    if (typeof biography !== 'string' || biography.length > 2000 || !Array.isArray(displayTopics) || !Array.isArray(order)
      || displayTopics.length > 100 || order.length > 200 || new Set(order).size !== order.length
      || !displayTopics.every((topic) => topics.some((item) => item.id === topic))
      || !order.every((work) => works.some((item) => item.id === work && item.confirmed_scholar_ids.includes(id)))) {
      return failure(422, 'INVALID_INPUT', '请核对简介、展示主题与已确认关联的成果。')
    }
    Object.assign(scholar, { biography, topic_ids: displayTopics, ordered_achievement_ids: order, portal_version: scholar.portal_version + 1, public_updated_at: iso() })
    return reply({ ...scholar, claim_state: 'claimed' })
  }
  if (method === 'POST' && action === 'binding/release') {
    if (!binding) return failure(403, 'NOT_PORTAL_OWNER', '只有当前门户所有者可以解除绑定。')
    if (body.expected_binding_version !== binding.version) return failure(409, 'VERSION_CONFLICT', '绑定版本已变化，请重新读取。')
    if (typeof body.reason !== 'string' || !body.reason.trim()) return failure(422, 'INVALID_INPUT', '请填写解除原因。')
    memberBindings.splice(memberBindings.indexOf(binding), 1)
    return reply({ ...binding, account_id: ctx.accountId, status: 'revoked', revoke_reason: 'released', version: binding.version + 1, created_at: iso(), revoked_at: iso() })
  }
  return undefined
}

export function handleClaims(ctx: MockContext): Response | undefined {
  const { method, path, url, body, role, accountId } = ctx
  if (method === 'POST' && path === '/ownership-disputes') return createOwnershipDispute(ctx)
  if (method === 'GET' && path === '/topics') return reply({ items: topics, next_cursor: null, total: topics.length, page_size: topics.length })
  if (method === 'POST' && path === '/search/scholars') {
    const query = asRecord(body.search_query)
    const name = typeof query.q === 'string' ? query.q.trim() : ''
    const matches = query.data_scope === 'simulated' ? [] : scholars.filter((scholar) => scholar.name.includes(name))
    const results: Schema['Resp_ScholarSummary'][] = matches.map((scholar) => ({
      id: scholar.id, name: scholar.name, aliases: [], source_affiliation_and_years: ['演示研究机构'], representative_achievements: [],
      claim_state: activeBindingFor(scholar.id) ? 'claimed' : 'unclaimed', portal_url: '/scholars/' + scholar.id, missing_fields: [],
    }))
    return reply(searchResults(results, query))
  }
  const scholarMatch = /^\/scholars\/([^/]+)(?:\/(portal|achievements\/search|binding\/release))?$/.exec(path)
  if (scholarMatch) return handleScholar(ctx, scholarMatch[1], scholarMatch[2])
  if (path === '/claims' || path.startsWith('/claims/')) {
    if (!role) return failure(401, 'SESSION_REQUIRED', '请先登录。')
    if (path === '/claims' && method === 'POST') return createClaim(ctx)
    if (path === '/claims' && method === 'GET') {
      for (const claim of claims) expireProof(claim)
      const status = url.searchParams.get('claim_status')
      return reply(page(claims.filter((claim) => (role === 'admin' ? claim.account_id !== accountId : claim.account_id === accountId) && (!status || claim.claim_status === status)), url))
    }
    const match = /^\/claims\/([^/]+)(?:\/(.+))?$/.exec(path)
    if (match) return handleClaim(ctx, match[1], match[2])
  }
  return undefined
}
