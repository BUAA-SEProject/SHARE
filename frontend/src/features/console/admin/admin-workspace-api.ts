import { API_BASE_URL, generateIdempotencyKey, getCsrfToken, setCsrfToken } from '../../../api/client'
import { ConsoleApiError } from '../console-http'

async function requestJson<T>(
  path: string,
  options?: { method?: string; body?: unknown; idempotent?: boolean; signal?: AbortSignal },
): Promise<T> {
  const method = (options?.method ?? 'GET').toUpperCase()
  const headers = new Headers({ Accept: 'application/json' })
  if (options?.body !== undefined) {
    headers.set('Content-Type', 'application/json')
  }
  if (method !== 'GET' && method !== 'HEAD') {
    const csrf = getCsrfToken()
    if (csrf) headers.set('X-CSRF-Token', csrf)
    if (options?.idempotent) {
      headers.set('Idempotency-Key', generateIdempotencyKey('admin'))
    }
  }
  const resp = await fetch(`${API_BASE_URL}${path}`, {
    method,
    credentials: 'include',
    headers,
    body: options?.body !== undefined ? JSON.stringify(options.body) : undefined,
    signal: options?.signal,
  })
  const nextCsrf = resp.headers.get('X-CSRF-Token')
  if (nextCsrf) setCsrfToken(nextCsrf)
  const data = await resp.json().catch(() => null)
  if (!resp.ok) {
    const msg =
      (data && typeof data === 'object' && typeof (data as { message?: string }).message === 'string'
        ? (data as { message: string }).message
        : `请求失败（HTTP ${resp.status}）`)
    throw new ConsoleApiError(msg, resp.status)
  }
  return data as T
}

export interface AdminAccountBinding {
  scholar_id: string
  scholar_name: string
  publication_status: string
  bound_at: string
}

export interface AdminAccountRow {
  id: string
  username: string
  display_name: string
  email: string
  role: string
  status: string
  version: number
  created_at: string
  active_bindings?: AdminAccountBinding[]
}

export interface AdminAccountPage {
  items: AdminAccountRow[]
  next_cursor: string | null
  page_size: number
  total: number
}

export async function listAdminAccounts(params: {
  q?: string
  role?: 'admin' | 'user'
  status?: 'pending' | 'active' | 'disabled'
  cursor?: string
  page_size?: number
}): Promise<AdminAccountPage> {
  const qs = new URLSearchParams()
  if (params.q?.trim()) qs.set('q', params.q.trim())
  if (params.role) qs.set('role', params.role)
  if (params.status) qs.set('status', params.status)
  if (params.cursor) qs.set('cursor', params.cursor)
  qs.set('page_size', String(params.page_size ?? 20))
  return requestJson<AdminAccountPage>(`/admin/accounts?${qs.toString()}`)
}

export async function setAdminAccountRole(
  accountId: string,
  body: { role: 'admin' | 'user'; expected_version: number; reason: string },
): Promise<AdminAccountRow> {
  return requestJson<AdminAccountRow>(`/admin/accounts/${encodeURIComponent(accountId)}/role`, {
    method: 'POST',
    body,
    idempotent: true,
  })
}

export async function setAdminAccountStatus(
  accountId: string,
  body: { account_status: 'active' | 'disabled'; expected_version: number; reason: string },
): Promise<AdminAccountRow> {
  return requestJson<AdminAccountRow>(`/admin/accounts/${encodeURIComponent(accountId)}/status`, {
    method: 'POST',
    body,
    idempotent: true,
  })
}

export type InboxKind = 'all' | 'claim' | 'submission' | 'correction' | 'privacy' | 'dispute'

export interface InboxItem {
  id: string
  kind: Exclude<InboxKind, 'all'>
  status: string
  status_label: string
  version: number
  title: string
  subtitle: string
  summary: string
  applicant_name: string
  applicant_username: string | null
  target_id: string
  target_type: string
  target_name: string
  created_at: string
  self_submitted: boolean
  allowed_actions: string[]
  blocked_reason: string | null
  detail: Record<string, unknown>
}

export interface InboxPage {
  items: InboxItem[]
  total: number
  offset: number
  limit: number
  counts: {
    all: number
    claim: number
    submission: number
    correction: number
    privacy: number
    dispute: number
  }
}

export async function fetchAdminInbox(
  params: {
    kind?: InboxKind
    q?: string
    offset?: number
    limit?: number
  },
  signal?: AbortSignal,
): Promise<InboxPage> {
  const qs = new URLSearchParams()
  if (params.kind && params.kind !== 'all') qs.set('kind', params.kind)
  if (params.q?.trim()) qs.set('q', params.q.trim())
  if (params.offset) qs.set('offset', String(params.offset))
  qs.set('limit', String(params.limit ?? 20))
  return requestJson<InboxPage>(`/admin/inbox?${qs.toString()}`, { signal })
}

export interface AiGovernanceRun {
  id: string
  mode: 'dry_run' | 'apply'
  status: 'queued' | 'running' | 'completed' | 'completed_with_errors' | 'failed' | 'cancelled'
  scope_type: 'all_active_orgs' | 'organization'
  organization_id: string | null
  organization_name: string | null
  tasks: string[]
  policy_version: string
  min_confidence: number
  max_items: number
  trigger_source: string
  operator_label: string
  cancel_requested: boolean
  current_phase: string
  discovered_total: number
  processed_total: number
  applied_total: number
  linked_contributions: number
  merged_scholars: number
  resolved_review_cases: number
  dismissed_total: number
  manual_remaining: number
  failed_total: number
  error_message: string | null
  started_at: string | null
  finished_at: string | null
  created_at: string
  updated_at: string
}

export interface AiGovernanceRunItem {
  id: string
  run_id: string
  item_kind: 'contribution_group' | 'scholar_pair' | 'review_case'
  item_key: string
  organization_id: string | null
  organization_name: string | null
  display_label: string
  status: string
  decision: string | null
  confidence: number | null
  used_llm: boolean
  model_name: string | null
  rationale: string
  error_message: string | null
  attempts: number
  result_payload: Record<string, unknown>
  created_at: string
  updated_at: string
}

export interface AiGroupedScholar {
  id: string
  version: number
  name: string
  aliases: string[]
  work_count: number
  sample_titles: string[]
  match_reason: string
}

export interface AiGroupedWorkSample {
  contribution_id: string
  version: number
  achievement_id: string
  achievement_type: string
  achievement_title: string
  statistical_year: number | null
  role_code: string
}

export interface AiGroupedCandidateCard {
  kind: 'contribution_link' | 'scholar_merge'
  group_key: string
  organization_id: string
  organization_name: string
  raw_name?: string
  contribution_count?: number
  work_type_counts?: Record<string, number>
  sample_works?: AiGroupedWorkSample[]
  contribution_ids?: string[]
  candidates?: AiGroupedScholar[]
  primary_scholar?: AiGroupedScholar
  secondary_scholar?: AiGroupedScholar
  match_reason?: string
}

export interface AiGroupedCandidatesPage {
  ai_configured: boolean
  model: string | null
  total: number
  offset: number
  limit: number
  items: AiGroupedCandidateCard[]
}

export async function createAiGovernanceRun(body: {
  mode: 'apply' | 'dry_run'
  scope_type: 'all_active_orgs' | 'organization'
  organization_id?: string | null
  tasks: string[]
  min_confidence: number
  max_items: number
}): Promise<AiGovernanceRun> {
  return requestJson<AiGovernanceRun>('/admin/ai/runs', {
    method: 'POST',
    body: {
      mode: body.mode,
      scope_type: body.scope_type,
      ...(body.organization_id ? { organization_id: body.organization_id } : {}),
      tasks: body.tasks,
      min_confidence: body.min_confidence,
      max_items: body.max_items,
    },
  })
}

export async function listAiGovernanceRuns(limit = 15, offset = 0): Promise<{
  total: number
  offset: number
  limit: number
  items: AiGovernanceRun[]
}> {
  return requestJson(`/admin/ai/runs?limit=${limit}&offset=${offset}`)
}

export async function getAiGovernanceRun(runId: string): Promise<AiGovernanceRun> {
  return requestJson<AiGovernanceRun>(`/admin/ai/runs/${encodeURIComponent(runId)}`)
}

export async function listAiGovernanceRunItems(
  runId: string,
  params?: { status?: string; item_kind?: string; offset?: number; limit?: number },
): Promise<{ total: number; offset: number; limit: number; items: AiGovernanceRunItem[] }> {
  const qs = new URLSearchParams()
  if (params?.status) qs.set('status', params.status)
  if (params?.item_kind) qs.set('item_kind', params.item_kind)
  if (params?.offset) qs.set('offset', String(params.offset))
  qs.set('limit', String(params?.limit ?? 20))
  return requestJson(`/admin/ai/runs/${encodeURIComponent(runId)}/items?${qs.toString()}`)
}

export async function cancelAiGovernanceRun(runId: string): Promise<AiGovernanceRun> {
  return requestJson<AiGovernanceRun>(`/admin/ai/runs/${encodeURIComponent(runId)}/cancel`, {
    method: 'POST',
  })
}

export async function retryAiGovernanceRun(runId: string): Promise<AiGovernanceRun> {
  return requestJson<AiGovernanceRun>(`/admin/ai/runs/${encodeURIComponent(runId)}/retry`, {
    method: 'POST',
  })
}

export async function listGroupedAiCandidates(params: {
  kind?: 'all' | 'contribution_link' | 'scholar_merge'
  organization_id?: string
  q?: string
  offset?: number
  limit?: number
}): Promise<AiGroupedCandidatesPage> {
  const qs = new URLSearchParams()
  if (params.kind && params.kind !== 'all') qs.set('kind', params.kind)
  if (params.organization_id) qs.set('organization_id', params.organization_id)
  if (params.q?.trim()) qs.set('q', params.q.trim())
  if (params.offset) qs.set('offset', String(params.offset))
  qs.set('limit', String(params.limit ?? 15))
  return requestJson<AiGroupedCandidatesPage>(`/admin/ai/scholar-candidates?${qs.toString()}`)
}

export async function linkContributionsBatch(body: {
  scholar_id: string
  contribution_ids: string[]
  reason: string
  evidence_note: string
}): Promise<{ succeeded_count: number }> {
  return requestJson('/admin/contributions/batch-link', {
    method: 'POST',
    body,
    idempotent: true,
  })
}

// ===== AI Governance v4 APIs =====

export interface AiGovernanceCoverageMetric {
  confirmed: number
  unresolved: number
  coverage_rate: number
}

export interface AiGovernancePolicy {
  auto_enabled: boolean
  auto_link_min_confidence: number
  auto_merge_min_confidence: number
  daily_token_limit: number
  daily_cost_limit_fen: number
  max_concurrency: number
}

export interface AiGovernanceOverview {
  coverage: Record<'paper' | 'patent' | 'project' | 'award', AiGovernanceCoverageMetric>
  cases: {
    unassessed: number
    awaiting_evidence: number
    needs_human_review: number
    resolved: number
    dirty_buckets?: number
    failed_buckets?: number
  }
  today: {
    prompt_tokens: number
    completion_tokens: number
    estimated_cost_fen: number
    estimated_cost_yuan?: number | string
    request_count: number
    auto_decisions: number
  }
  llm: {
    configured: boolean
    model: string | null
  }
  embedding: {
    configured: boolean
    model: string | null
    dimensions: number | null
  }
  policy: AiGovernancePolicy
}

export interface AiGovernanceWorkItem {
  contribution_id: string
  achievement_id: string
  type: string
  title: string
  year: number | null
  name: string
  coauthors: string[]
}

export interface AiGovernanceCandidateScholar {
  id: string
  name: string
  orcid: string | null
  organization_name: string | null
  coauthor_overlap: string[]
  embedding_similarity: number | null
  sample_titles: string[]
}

export interface AiGovernanceCase {
  id: string
  case_kind: 'contribution_micro_cluster' | 'scholar_pair'
  state: 'unassessed' | 'awaiting_evidence' | 'needs_human_review' | 'resolved'
  display_label: string
  name_key: string
  defer_reason: string | null
  waiting_reason: string | null
  priority_score: number
  candidate_count: number
  evidence_version: number
  attempts: number
  last_error: string | null
  updated_at: string
  organization_id: string | null
  organization_name: string | null
  works: AiGovernanceWorkItem[]
  candidates: AiGovernanceCandidateScholar[]
}

export interface AiGovernanceCasesPage {
  items: AiGovernanceCase[]
  total: number
  limit: number
  offset: number
}

export interface AiGovernanceDecisionItem {
  id: string
  case_id: string | null
  display_label?: string
  target_scholar_id?: string | null
  target_scholar_name?: string | null
  decision_kind: 'link_contributions' | 'merge_scholar' | 'keep_separate' | 'enrich_name' | 'exclude' | 'undo'
  decided_by_kind: 'rule' | 'ai' | 'human' | 'scholar_self'
  actor: string | null
  actor_id: string | null
  model: string | null
  prompt_tokens: number
  completion_tokens: number
  confidence: number | null
  rationale: string
  created_at: string
  undone: boolean
  target_summary: Record<string, unknown>
  projection_status: 'synced' | 'syncing'
}

export interface AiGovernanceDecisionsPage {
  items: AiGovernanceDecisionItem[]
  total: number
  limit: number
  offset: number
}

export interface PortalSuggestedContributionCase {
  id: string
  scholar_id: string
  name: string
  organization_name: string | null
  works: AiGovernanceWorkItem[]
}

export async function getAiGovernanceOverview(): Promise<AiGovernanceOverview> {
  return requestJson<AiGovernanceOverview>('/admin/ai/governance/overview')
}

export async function updateAiGovernancePolicy(
  body: AiGovernancePolicy,
): Promise<AiGovernancePolicy> {
  return requestJson<AiGovernancePolicy>('/admin/ai/governance/policy', {
    method: 'PUT',
    body,
  })
}

export async function triggerAiGovernanceSweep(): Promise<{
  started?: boolean
  running?: boolean
  backfill?: Record<string, unknown>
  reset: number
}> {
  return requestJson('/admin/ai/governance/sweep', {
    method: 'POST',
  })
}

export async function listAiGovernanceCases(params: {
  state?: string
  case_kind?: string
  organization_id?: string
  q?: string
  limit?: number
  offset?: number
}): Promise<AiGovernanceCasesPage> {
  const qs = new URLSearchParams()
  if (params.state) qs.set('state', params.state)
  if (params.case_kind) qs.set('case_kind', params.case_kind)
  if (params.organization_id) qs.set('organization_id', params.organization_id)
  if (params.q?.trim()) qs.set('q', params.q.trim())
  qs.set('limit', String(params.limit ?? 12))
  if (params.offset) qs.set('offset', String(params.offset))
  return requestJson<AiGovernanceCasesPage>(`/admin/ai/governance/cases?${qs.toString()}`)
}

export async function decideAiGovernanceCase(
  caseId: string,
  body: {
    action: 'link' | 'merge' | 'keep_separate' | 'defer'
    target_scholar_id?: string
    reason?: string
  },
): Promise<Record<string, unknown>> {
  return requestJson(`/admin/ai/governance/cases/${encodeURIComponent(caseId)}/decide`, {
    method: 'POST',
    body,
  })
}

export async function listAiGovernanceDecisions(params: {
  sort?: 'confidence_asc' | 'newest'
  decided_by_kind?: string
  decision_kind?: string
  undone?: boolean
  q?: string
  limit?: number
  offset?: number
}): Promise<AiGovernanceDecisionsPage> {
  const qs = new URLSearchParams()
  if (params.sort) qs.set('sort', params.sort)
  if (params.decided_by_kind) qs.set('decided_by_kind', params.decided_by_kind)
  if (params.decision_kind) qs.set('decision_kind', params.decision_kind)
  if (params.undone !== undefined) qs.set('undone', String(params.undone))
  if (params.q?.trim()) qs.set('q', params.q.trim())
  qs.set('limit', String(params.limit ?? 20))
  if (params.offset) qs.set('offset', String(params.offset))
  return requestJson<AiGovernanceDecisionsPage>(`/admin/ai/governance/decisions?${qs.toString()}`)
}

export async function undoAiGovernanceDecision(
  decisionId: string,
  body: { add_exclusion: boolean; reason?: string },
): Promise<{
  undo_decision_id: string
  restored_contributions: number
  restored_scholars: string[]
  affected_achievements: string[]
}> {
  return requestJson(`/admin/ai/governance/decisions/${encodeURIComponent(decisionId)}/undo`, {
    method: 'POST',
    body,
  })
}

export async function listPortalSuggestedContributions(): Promise<{
  items: PortalSuggestedContributionCase[]
}> {
  return requestJson('/portal/suggested-contributions')
}

export async function respondPortalSuggestedContribution(
  caseId: string,
  body: { action: 'confirm' | 'reject'; scholar_id?: string },
): Promise<Record<string, unknown>> {
  return requestJson(`/portal/suggested-contributions/${encodeURIComponent(caseId)}/respond`, {
    method: 'POST',
    body,
  })
}
