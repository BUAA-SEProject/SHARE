import { adminId, failure, iso, page, reply, scholarId } from './core'
import type { MockContext, Schema } from './core'

type Source = Schema['Resp_DataSource']
type Task = Schema['Resp_CollectionTask']
type StoredFile = Schema['Resp_StoredImportFile']
type Preview = Schema['Resp_ImportPreview']
const fileSourceId = '50000000-0000-4000-8000-000000000001'
const apiSourceId = '50000000-0000-4000-8000-000000000002'
const sourceDefaults = {
  allowed_types: ['paper', 'patent', 'project', 'award'], allowed_hosts: [], entrypoints: [],
  review_note: null, use_basis: '公开资料，供本地演示', credential_configured: false,
  mapping_version: 'v1', schedule: {}, budget: { requests_per_minute: 30, daily_requests: 100, timeout_seconds: 10 },
  status: 'enabled', stale: false, version: 1, last_success_at: iso(), last_reviewed_at: iso(), next_due_at: iso(),
}
const sources = new Map<string, Source>([
  [fileSourceId, { ...sourceDefaults, id: fileSourceId, name: '演示归档文件', kind: 'file' }],
  [apiSourceId, { ...sourceDefaults, id: apiSourceId, name: '演示公开数据源', kind: 'api', allowed_hosts: ['api.openalex.org'], entrypoints: ['https://api.openalex.org/works'] }],
])

function newTask(body: Record<string, unknown>, source: Source): Task {
  return {
    id: crypto.randomUUID(), source_id: source.id, parent_id: null, status: 'queued',
    scope: (body.scope ?? {}) as Task['scope'], batch_size: Number(body.batch_size), data_scope: String(body.data_scope),
    processed_count: 0, new_count: 0, updated_count: 0, duplicate_count: 0, quarantined_count: 0,
    quarantine_reason_counts: {}, auxiliary_entity_counts: {}, cursor: '', execution_version: 1, version: 1,
    error: null, created_at: iso(), ended_at: null, publication_progress: {},
  }
}

const queued = newTask({ scope: {}, batch_size: 100, data_scope: 'real' }, sources.get(apiSourceId)!)
const tasks = new Map<string, Task>([[queued.id, { ...queued, status: 'running', processed_count: 12, new_count: 10, duplicate_count: 2 }]])
const imports = new Map<string, { stored: StoredFile; sample: Preview['sample_rows']; count: number | null }>()
const previews = new Map<string, Preview & { fileRef: string; dataScope: string }>()

const reviewId = '60000000-0000-4000-8000-000000000001'
const reviews = new Map<string, Schema['Resp_ReviewCase']>([
  [reviewId, {
    id: reviewId, severity: 'S2', case_type: 'field_missing', type: 'field_missing',
    target_id: scholarId, source_record_version: 1, candidates: [], evidence: [],
    status: 'open', decision: null, reason: null, version: 1, created_at: iso(), resolved_at: null,
    submitted_by: null, target_type: 'scholar', target_version: 1, proposal: null, decision_payload: null,
    source_record_ids: [], quarantine_reason: '待核对来源字段',
  }],
])
const deadId = '70000000-0000-4000-8000-000000000001'
const deadLetters = new Map<string, Schema['Resp_DeliveryAttempt']>([
  [deadId, {
    id: deadId, event_id: reviewId, recipient_id: adminId, channel: 'email', status: 'dead',
    attempt_count: 5, last_error_code: 'SMTP_UNAVAILABLE', next_attempt_at: null, created_at: iso(),
  }],
])
const retriedDeadLetters = new Set<string>()
const audit = Array.from({ length: 24 }, (_, index): Schema['Resp_AuditEntry'] => ({
  id: crypto.randomUUID(), actor_id: adminId, role: 'admin', target_type: 'source', target_id: fileSourceId,
  action: 'save_source', reason: '本地演示审计记录', before_version: index, after_version: index + 1,
  field_diff: { status: 'enabled' }, request_id: crypto.randomUUID(), occurred_at: iso(-index * 60_000),
}))
const missing = () => failure(404, 'NOT_FOUND', '记录不存在。')
const conflict = () => failure(409, 'VERSION_CONFLICT', '版本已更新，请刷新后重试。')
const invalid = (message: string) => failure(422, 'VALIDATION_ERROR', message)

export async function handleUpload({ request, accountId }: MockContext) {
  let form: FormData
  try {
    form = await request.formData()
  } catch {
    return invalid('请使用 multipart/form-data 上传文件。')
  }
  const file = form.get('file_bytes')
  const format = form.get('declared_format')
  if (!(file instanceof File) || !file.size || file.size > 20 * 1024 * 1024 || (format !== 'jsonl' && format !== 'pdf')) {
    return invalid('请选择合规的 JSONL 或文本 PDF 文件。')
  }
  const size = file.size
  const bytes = await file.arrayBuffer()
  const digest = await crypto.subtle.digest('SHA-256', bytes)
  const sha = Array.from(new Uint8Array(digest), (value) => value.toString(16).padStart(2, '0')).join('')
  const sample: Preview['sample_rows'] = []
  let count: number | null = null
  if (format === 'jsonl') {
    const rows = new TextDecoder().decode(bytes).split(/\r?\n/).filter((line) => line.trim())
    count = rows.length
    for (const [index, line] of rows.slice(0, 20).entries()) {
      try {
        const record = JSON.parse(line)
        if (!record || typeof record !== 'object' || Array.isArray(record)) throw new Error('Invalid row')
        sample.push({ locator: `第 ${index + 1} 行`, raw_fields: record, mapped_fields: null, issues: [], disposition: 'ready' })
      } catch {
        sample.push({ locator: `第 ${index + 1} 行`, raw_fields: {}, mapped_fields: null, issues: [], disposition: 'quarantine' })
      }
    }
  } else {
    if (!new TextDecoder().decode(bytes.slice(0, 5)).startsWith('%PDF-')) return invalid('文件无法识别为 PDF。')
    sample.push({ locator: file.name, raw_fields: {}, mapped_fields: null, issues: [], disposition: 'ready' })
  }
  const stored: StoredFile = {
    file_ref: crypto.randomUUID(), sha256: sha, size_bytes: size, format, uploaded_by: accountId, expires_at: iso(24 * 60 * 60_000),
  }
  imports.set(stored.file_ref, { stored, sample, count })
  return reply(stored, 201)
}

export function handleAdmin({ path, method, body, url, role }: MockContext): Response | undefined {
  const [, prefix, collection, id, action] = path.split('/')
  if (prefix === 'review-cases' && method === 'GET') {
    const review = reviews.get(collection)
    return review && role === 'admin' ? reply(review) : missing()
  }
  if (prefix === 'ownership-disputes' && method === 'GET') {
    return reply({ items: [], next_cursor: null })
  }
  if (prefix !== 'admin') return
  const read = method === 'GET'
  switch (collection) {
    case 'overview': {
      return reply({
        catalog: {
          total_achievements: 93282,
          papers: 50475,
          patents: 41304,
          projects: 1117,
          awards: 386,
          total_scholars: 214345,
          total_organizations: 30,
        },
        pending_queues: {
          claims: 1,
          disputes: 0,
          changes: 1,
          privacy: 0,
          reviews: reviews.size,
          dead_letters: deadLetters.size,
        },
        pipeline: {
          active_tasks: 1,
          enabled_sources: 2,
          total_sources: sources.size,
          pending_search_events: 0,
          pending_stats_events: 0,
          failed_tasks_24h: 0,
        },
        recent_tasks: [...tasks.values()].slice(0, 5).map((t) => ({
          ...t,
          source_name: sources.get(t.source_id)?.name ?? '未知数据源',
        })),
        sources: [...sources.values()],
        generated_at: iso(),
      })
    }
    case 'ai': {
      if (id === 'scholar-candidates' && read) {
        return reply({ ai_configured: false, model: null, items: [] })
      }
      if (id === 'dismiss-candidate' && !read) {
        return reply({ dismissed: true })
      }
      if (id === 'extract-awards' && !read) {
        return reply({ used_llm: false, model: null, total: 0, ready_count: 0, records: [], jsonl: '', notice: '本地 Mock 模式未接入实时 LLM。' })
      }
      return reply({ items: [], total: 0 })
    }
    case 'ownership-disputes': {
      return reply({ items: [], next_cursor: null })
    }
    case 'sources': {
      if (read) return reply(page([...sources.values()], url))
      const current = sources.get(id ?? String(body.source_id))
      if ((id || body.source_id) && !current) return missing()
      if (body.expected_version !== (current?.version ?? 0)) return conflict()
      if (action === 'status' && current) {
        current.status = String(body.source_status)
        current.version += 1
        return reply(current)
      }
      const spec = body.source_spec as Schema['SourceSpec']
      const source: Source = {
        ...sourceDefaults, ...current, id: current?.id ?? crypto.randomUUID(), name: spec.name, kind: spec.kind,
        allowed_types: spec.allowed_types, entrypoints: spec.entrypoints, allowed_hosts: spec.allowed_hosts, use_basis: spec.use_basis,
        credential_configured: Boolean(spec.credential_ref), mapping_version: spec.mapping_version,
        schedule: spec.schedule ?? {}, budget: spec.budget, version: (current?.version ?? 0) + 1,
        status: current?.status ?? 'disabled',
      }
      sources.set(source.id, source)
      return reply(source)
    }
    case 'import-previews': {
      const upload = imports.get(String(body.file_ref))
      const source = sources.get(String(body.source_id))
      if (!upload || !source || source.kind !== 'file' || source.status !== 'enabled') return invalid('文件或来源不可用。')
      if (source.mapping_version !== body.mapping_version) return conflict()
      const preview: Preview = {
        preview_id: crypto.randomUUID(), source_id: source.id, file_sha256: upload.stored.sha256, format: upload.stored.format,
        mapping_version: source.mapping_version, sample_rows: upload.sample, invalid_rows: upload.sample.filter((row) => row.disposition === 'quarantine').length,
        estimated_records: upload.count, expires_at: iso(30 * 60_000),
      }
      previews.set(preview.preview_id, { ...preview, fileRef: upload.stored.file_ref, dataScope: String(body.data_scope) })
      return reply(preview)
    }
    case 'collection-tasks': {
      if (!id && read) {
        const { searchParams } = url
        const sourceFilter = searchParams.get('source_id')
        const statusFilter = searchParams.get('task_status')
        const states: Record<string, string> = { 待执行: 'queued', 运行中: 'running', 重试: 'retrying', 成功: 'succeeded', 失败: 'failed', 已停止: 'stopped' }
        return reply(page([...tasks.values()].reverse().filter((task) =>
          (!sourceFilter || task.source_id === sourceFilter) && (!statusFilter || task.status === (states[statusFilter] ?? statusFilter))), url))
      }
      if (!id) {
        const source = sources.get(String(body.source_id))
        if (!source || source.status !== 'enabled') return invalid('所选来源尚未启用。')
        if (source.kind === 'file') {
          const preview = previews.get(String(body.preview_id))
          const scope = body.scope as { file_ref?: unknown }
          if (!preview || Date.parse(preview.expires_at) <= Date.now() || preview.source_id !== source.id ||
            preview.dataScope !== body.data_scope || preview.mapping_version !== body.mapping_version || preview.fileRef !== scope?.file_ref) {
            return invalid('预览已过期、已使用或与任务不匹配。')
          }
          previews.delete(preview.preview_id)
        }
        const task = newTask(body, source)
        tasks.set(task.id, task)
        return reply(task, 202)
      }
      const task = tasks.get(id)
      if (!task) return missing()
      if (read) return reply(task)
      if (task.version !== body.expected_version) return conflict()
      if (action === 'stop' && ['queued', 'running', 'retrying'].includes(task.status)) {
        task.status = 'stopped'
        task.version += 1
        task.ended_at = iso()
        return reply(task)
      }
      if (action === 'resume' && ['stopped', 'failed'].includes(task.status)) {
        const next: Task = { ...task, id: crypto.randomUUID(), parent_id: task.id, status: 'queued', version: 1, ended_at: null, created_at: iso() }
        tasks.set(next.id, next)
        return reply(next)
      }
      return conflict()
    }
    case 'review-cases': {
      if (read) {
        const kind = url.searchParams.get('case_type')
        const severity = url.searchParams.get('severity')
        return reply(page([...reviews.values()].filter((item) => (!kind || item.case_type === kind) && (!severity || item.severity === severity)), url))
      }
      const item = reviews.get(id)
      if (!item) return missing()
      if (item.version !== body.expected_version || item.status === 'resolved') return conflict()
      item.decision = String(body.decision)
      item.reason = String(body.reason)
      item.status = 'resolved'
      item.resolved_at = iso()
      item.version += 1
      return reply(item)
    }
    case 'audit-logs': {
      const filters = url.searchParams
      return reply(page(audit.filter((item) =>
        (!filters.get('actor_id') || filters.get('actor_id') === item.actor_id) &&
        (!filters.get('target_id') || filters.get('target_id') === item.target_id) &&
        (!filters.get('action') || filters.get('action') === item.action) &&
        (!filters.get('time_from') || Date.parse(item.occurred_at) >= Date.parse(filters.get('time_from')!)) &&
        (!filters.get('time_to') || Date.parse(item.occurred_at) <= Date.parse(filters.get('time_to')!)),
      ), url))
    }
    case 'delivery-dead-letters': {
      if (read) return reply(page([...deadLetters.values()].filter((item) => item.status === 'dead' && !retriedDeadLetters.has(item.id)), url))
      const item = deadLetters.get(id)
      if (!item) return missing()
      if (item.status !== 'dead' || retriedDeadLetters.has(id)) return conflict()
      const next: Schema['Resp_DeliveryAttempt'] = {
        ...item, id: crypto.randomUUID(), status: 'pending', attempt_count: 0,
        last_error_code: null, next_attempt_at: iso(), created_at: iso(),
      }
      retriedDeadLetters.add(id)
      deadLetters.set(next.id, next)
      return reply(next)
    }
    case 'organizations':
    case 'scholars':
    case 'achievements': {
      if (id === 'merge') {
        return reply({
          survivor_id: String(body.survivor_id),
          absorbed_ids: (body.absorbed_ids ?? (body.organization_ids as string[] | undefined)?.filter((value) => value !== body.survivor_id) ?? []) as string[],
          new_version: 2, change_id: crypto.randomUUID(), public_visibility_version: 2,
        } satisfies Schema['Resp_MergeResult'])
      }
      if (action === 'split') {
        return reply({
          original_id: id, replacement_ids: [crypto.randomUUID(), crypto.randomUUID()],
          change_id: crypto.randomUUID(), public_visibility_version: 2,
        } satisfies Schema['Resp_SplitResult'])
      }
    }
  }
}
