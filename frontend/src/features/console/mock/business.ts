import type { paths } from '../../../api/generated/schema'
import { adminId, failure, iso, memberId, page, reply, scholarId, type MockContext, type Schema } from './core'

type Submission = Schema['Resp_Submission']
type Correction = Schema['Resp_Correction']
type Notification = Schema['Resp_Notification']
type PrivacyRequest = Schema['Resp_PrivacyRequest']
type ChangeRecord = Submission | Correction
type RecordType = 'submission' | 'correction'
type RequestBody<P extends '/submissions' | '/corrections' | '/privacy-requests'> =
  paths[P]['post']['requestBody']['content']['application/json']

export const mockBusinessIds = {
  submission: '30010000-0000-4000-8000-000000000001',
  correction: '30010000-0000-4000-8000-000000000002',
  privacy: '30010000-0000-4000-8000-000000000003',
  notification: '30010000-0000-4000-8000-000000000004',
  achievement: '30010000-0000-4000-8000-000000000005',
}

// Fixed public fixture for local demos. Real anonymous requests use an emailed one-time token.
export const mockPrivacyWithdrawalCode = 'share-mock-withdraw-only'
const exampleUrl = 'https://example.org/research/paper'
const materials: Schema['Material'][] = [
  { kind: 'achievement', url: exampleUrl, explanation: '成果来源演示材料' },
]
const sourceEvidence: Schema['Evidence'][] = [
  { kind: 'public_url', url: exampleUrl, explanation: '成果来源演示材料' },
]
const sampleSpec: Schema['AchievementSpec'] = {
  type: 'paper', title: '开放科研数据复用研究', statistical_year: 2025, date_precision: 'year', data_scope: 'real',
  source_url: exampleUrl, source_explanation: '演示论文公开详情',
  type_details: { type: 'paper', paper_kind: 'article', doi: null, venue: null, published_on: null, abstract: null, open_access_url: null },
  people: [], organizations: [], topic_ids: [], keywords: ['开放数据'],
}
const seeded = { submitter_id: memberId, materials, status: 'submitted', version: 2, reason: null, created_at: iso(), updated_at: iso() }
const submissions = new Map<string, Submission>([[mockBusinessIds.submission, {
  ...seeded, id: mockBusinessIds.submission, scholar_id: scholarId, achievement_spec: sampleSpec, result_achievement_id: null,
}]])
const corrections = new Map<string, Correction>([[mockBusinessIds.correction, {
  ...seeded, id: mockBusinessIds.correction, target_type: 'scholar', target_id: scholarId, target_version: 1,
  patch: [{ field_name: 'biography', current_value: '', proposed_value: '研究方向为开放数据与学术传播。', evidence: sourceEvidence }],
}]])
const privacy = new Map<string, { requester: string | null; record: PrivacyRequest }>([[mockBusinessIds.privacy, {
  requester: memberId,
  record: { id: mockBusinessIds.privacy, scholar_id: scholarId, type: 'correct_profile', status: 'submitted',
    decision: null, reason: '请更正个人简介。', materials, version: 1, created_at: iso() },
}]])
const notifications = new Map<string, Notification>([[mockBusinessIds.notification, {
  id: mockBusinessIds.notification, event_id: '30010000-0000-4000-8000-000000000006',
  recipient_id: memberId, summary: '成果补录已提交，请留意审核结果。',
  target_type: 'submission', target_id: mockBusinessIds.submission, created_at: iso(), read_at: null,
}]])

function addNotification(recipient: string, targetType: string, targetId: string, summary: string) {
  const id = crypto.randomUUID()
  notifications.set(id, {
    id, event_id: crypto.randomUUID(), recipient_id: recipient, summary,
    target_type: targetType, target_id: targetId, created_at: iso(), read_at: null,
  })
}

function isRecordType(value: string | null): value is RecordType {
  return value === 'submission' || value === 'correction'
}

function findRecord(type: RecordType, id: string): ChangeRecord | undefined {
  return type === 'submission' ? submissions.get(id) : corrections.get(id)
}

function storeRecord(record: ChangeRecord) {
  if ('achievement_spec' in record) submissions.set(record.id, record)
  else corrections.set(record.id, record)
}

function canEdit(record: ChangeRecord) {
  return record.status === 'draft' || record.status === 'needs_changes'
}

function hasMaterials(value: unknown): boolean {
  return Array.isArray(value) && value.length >= 1 && value.length <= 5 && value.every((item) =>
    item && ['institution_page', 'achievement', 'other_public'].includes(item.kind) &&
    typeof item.url === 'string' && /^https:\/\/[^\s]+$/.test(item.url) && item.url.length <= 2048 &&
    typeof item.explanation === 'string' && item.explanation.trim() && item.explanation.length <= 1000)
}

function missing() {
  return failure(404, 'NOT_FOUND', '未找到该记录。')
}

function unnamed() {
  return failure(401, 'UNAUTHENTICATED', '请登录后继续。')
}

function conflict() {
  return failure(409, 'VERSION_CONFLICT', '记录版本或状态已变化，请刷新后重试。')
}

function invalid(message: string) {
  return failure(422, 'INVALID_INPUT', message)
}

function saveDraft(ctx: MockContext, type: RecordType): Response {
  if (!ctx.role) return unnamed()
  const { body, accountId } = ctx
  const idField = type === 'submission' ? 'submission_id' : 'correction_id'
  const id = body[idField]
  const previous = typeof id === 'string' ? findRecord(type, id) : undefined
  if (id !== undefined && (!previous || previous.submitter_id !== accountId)) return missing()
  if (previous && !canEdit(previous) || body.expected_version !== (previous?.version ?? 0)) return conflict()
  if (!hasMaterials(body.materials)) return invalid('请提供 1–5 条公开 HTTPS 证明材料。')
  const base = {
    id: previous?.id ?? crypto.randomUUID(), submitter_id: accountId, status: previous?.status ?? 'draft',
    reason: previous?.reason ?? null, version: (previous?.version ?? 0) + 1,
    created_at: previous?.created_at ?? iso(), updated_at: iso(),
  }
  let record: ChangeRecord
  if (type === 'submission') {
    const payload = body as RequestBody<'/submissions'>
    if (payload.scholar_id !== scholarId || !payload.achievement_spec?.title ||
      payload.achievement_spec.type_details?.type !== payload.achievement_spec.type) {
      return invalid('请选择演示学者门户并提供匹配的成果类型和题名。')
    }
    record = { ...base, scholar_id: payload.scholar_id, materials: payload.materials,
      achievement_spec: payload.achievement_spec, result_achievement_id: null }
  } else {
    const payload = body as RequestBody<'/corrections'>
    if (!['achievement', 'scholar'].includes(payload.target_type) || !payload.target_id ||
      !Number.isInteger(payload.target_version) || payload.target_version < 1 ||
      !Array.isArray(payload.patch) || !payload.patch.length || payload.patch.length > 30) {
      return invalid('请提供更正目标、当前版本及结构化补丁。')
    }
    record = { ...base, target_type: payload.target_type, target_id: payload.target_id, target_version: payload.target_version,
      patch: payload.patch, materials: payload.materials }
  }
  storeRecord(record)
  if (!previous) addNotification(accountId, type, record.id, '草稿已保存。')
  return reply(record)
}

function changeRecord(ctx: MockContext, type: RecordType, id: string, action: 'submit' | 'withdraw' | 'decision'): Response {
  if (!ctx.role) return unnamed()
  const record = findRecord(type, id)
  if (!record) return missing()
  const decision = ctx.body.decision
  let status
  if (action === 'decision') {
    if (ctx.role !== 'admin' || ctx.accountId === record.submitter_id) {
      return failure(403, 'FORBIDDEN', '此记录需要另一名管理员审核。')
    }
    if (record.status !== 'submitted' ||
      'target_version' in record && ctx.body.target_version !== record.target_version) return conflict()
    if (typeof ctx.body.reason !== 'string' || !ctx.body.reason.trim() ||
      (decision !== 'approve' && decision !== 'reject' && decision !== 'request_changes')) {
      return invalid('请选择审核决定并说明理由。')
    }
    status = decision === 'approve' ? 'approved' : decision === 'reject' ? 'rejected' : 'needs_changes'
  } else {
    if (record.submitter_id !== ctx.accountId) return missing()
    if (!canEdit(record) && !(action === 'withdraw' && record.status === 'submitted')) return conflict()
    status = action === 'submit' ? 'submitted' : 'withdrawn'
  }
  if (ctx.body.expected_version !== record.version) return conflict()
  record.status = status
  record.version += 1
  record.updated_at = iso()
  if (action === 'decision') record.reason = String(ctx.body.reason)
  if ('achievement_spec' in record && status === 'approved') record.result_achievement_id = mockBusinessIds.achievement
  addNotification(record.submitter_id, type, record.id, '申请状态已更新。')
  if (action === 'submit' && record.submitter_id !== adminId) addNotification(adminId, type, record.id, '有一条新的待审核申请。')
  return reply(record)
}

function createPrivacy(ctx: MockContext): Response {
  const body = ctx.body as RequestBody<'/privacy-requests'>
  if (body.scholar_id !== scholarId) return missing()
  if (!['hide_portal', 'correct_profile', 'other'].includes(body.privacy_request_type) ||
    !['email', 'orcid', 'manual'].includes(body.control_channel) ||
    typeof body.contact_email !== 'string' || !body.contact_email.includes('@') || body.contact_email.length > 254 ||
    typeof body.reason !== 'string' || !body.reason.trim() || body.reason.length > 1000 || !hasMaterials(body.materials)) {
    return invalid('请填写异议类型、联系邮箱、核实渠道、理由和证明材料。')
  }
  const record: PrivacyRequest = {
    id: crypto.randomUUID(), scholar_id: body.scholar_id, type: body.privacy_request_type, status: 'submitted',
    decision: null, reason: body.reason, materials: body.materials, version: 1, created_at: iso(),
  }
  privacy.set(record.id, { requester: ctx.role ? ctx.accountId : null, record })
  if (ctx.accountId !== adminId) addNotification(adminId, 'privacy_request', record.id, '有一条新的个人信息异议。')
  return reply(record, 201)
}

function privacyById(ctx: MockContext, id: string, action: 'read' | 'withdraw' | 'decision'): Response {
  if (!ctx.role && action !== 'withdraw') return unnamed()
  const item = privacy.get(id)
  if (!item) return missing()
  const { requester, record } = item
  const isRequester = !!ctx.role && requester === ctx.accountId
  const isReviewer = ctx.role === 'admin' && !isRequester
  if (action === 'read') return isRequester || isReviewer ? reply(record) : missing()
  if (action === 'withdraw') {
    const validDemoCode = requester === null && ctx.body.withdraw_token === mockPrivacyWithdrawalCode
    if (!isRequester && !validDemoCode) return failure(403, 'FORBIDDEN', '需要本人会话或有效的一次性撤回令牌。')
  } else if (!isReviewer) {
    return failure(403, 'FORBIDDEN', '此异议需要另一名管理员处理。')
  }
  if (record.status !== 'submitted' || ctx.body.expected_version !== record.version) return conflict()
  if (action === 'decision') {
    const { decision, reason, patch } = ctx.body
    if ((decision !== 'approve' && decision !== 'reject') || typeof reason !== 'string' || !reason.trim() ||
      (record.type === 'correct_profile' && decision === 'approve' && (!Array.isArray(patch) || !patch.length))) {
      return invalid('请填写审核决定和理由。批准个人信息更正需提供字段补丁。')
    }
    record.decision = decision
    record.status = decision === 'approve' ? 'approved' : 'rejected'
  } else {
    record.status = 'withdrawn'
  }
  record.version += 1
  if (typeof ctx.body.reason === 'string' && ctx.body.reason.trim()) record.reason = ctx.body.reason
  if (requester) addNotification(requester, 'privacy_request', id, '个人信息异议状态已更新。')
  return reply(record)
}

export function handleBusiness(ctx: MockContext): Response | undefined {
  const { path, method, url, role, accountId } = ctx
  if (path === '/change-requests' && method === 'GET') {
    if (!role) return unnamed()
    const type = url.searchParams.get('record_type')
    if (!isRecordType(type)) return invalid('请选择补录或更正。')
    const status = url.searchParams.get('status')
    const rows: ChangeRecord[] = type === 'submission' ? [...submissions.values()] : [...corrections.values()]
    return reply(page(rows.filter((row) =>
      (row.submitter_id === accountId || role === 'admin' && row.status !== 'draft') && (!status || row.status === status))
      .sort((a, b) => b.updated_at.localeCompare(a.updated_at)), url))
  }
  const detail = /^\/change-requests\/(submission|correction)\/([^/]+)$/.exec(path)
  if (detail && method === 'GET') {
    if (!role) return unnamed()
    const type = detail[1] as RecordType
    const record = findRecord(type, detail[2])
    return record && (record.submitter_id === accountId || role === 'admin' && record.status !== 'draft')
      ? reply({ record_type: type, record }) : missing()
  }
  if (method === 'POST') {
    if (path === '/submissions' || path === '/corrections') return saveDraft(ctx, path === '/submissions' ? 'submission' : 'correction')
    const versionChange = /^\/(submissions|corrections)\/([^/]+)\/(submit|withdraw)$/.exec(path)
    if (versionChange) {
      return changeRecord(ctx, versionChange[1] === 'submissions' ? 'submission' : 'correction', versionChange[2], versionChange[3] === 'submit' ? 'submit' : 'withdraw')
    }
    const decision = /^\/admin\/(submissions|corrections)\/([^/]+)\/decision$/.exec(path)
    if (decision) return changeRecord(ctx, decision[1] === 'submissions' ? 'submission' : 'correction', decision[2], 'decision')
    if (path === '/privacy-requests') return createPrivacy(ctx)
    const withdraw = /^\/privacy-requests\/([^/]+)\/withdraw$/.exec(path)
    if (withdraw) return privacyById(ctx, withdraw[1], 'withdraw')
    const privacyDecision = /^\/admin\/privacy-requests\/([^/]+)\/decision$/.exec(path)
    if (privacyDecision) return privacyById(ctx, privacyDecision[1], 'decision')
    const read = /^\/notifications\/([^/]+)\/read$/.exec(path)
    if (read) {
      if (!role) return unnamed()
      const notification = notifications.get(read[1])
      if (!notification || notification.recipient_id !== accountId) return missing()
      notification.read_at ??= iso()
      return reply(notification)
    }
  }
  if (method === 'GET' && path === '/notifications') {
    if (!role) return unnamed()
    const unreadOnly = url.searchParams.get('unread_only') === 'true'
    return reply(page([...notifications.values()].filter((item) => item.recipient_id === accountId && (!unreadOnly || item.read_at === null))
      .sort((a, b) => b.created_at.localeCompare(a.created_at)), url))
  }
  const privacyDetail = /^\/privacy-requests\/([^/]+)$/.exec(path)
  if (method === 'GET' && privacyDetail) return privacyById(ctx, privacyDetail[1], 'read')
}
