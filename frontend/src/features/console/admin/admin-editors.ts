import { parseIds, type Schemas } from './admin-data'

export type PatchInput = {
  field: string
  current: string
  proposed: string
  evidenceUrl: string
  evidenceNote: string
}

export function newPatch(): PatchInput {
  return { field: '', current: '', proposed: '', evidenceUrl: '', evidenceNote: '' }
}

export function parseJsonObject(value: string, label: string): Record<string, unknown> {
  const object: unknown = parseJsonValue(value, label)
  if (!object || typeof object !== 'object' || Array.isArray(object)) throw new Error(label + '必须是 JSON 对象。')
  return object as Record<string, unknown>
}

export function parseJsonValue(value: string, label: string): unknown {
  try {
    return JSON.parse(value)
  } catch {
    throw new Error(label + '格式有误，请输入有效的 JSON。')
  }
}

export function publicEvidence(url: string, explanation: string): Schemas['Evidence'] {
  let link: URL
  try {
    link = new URL(url)
  } catch {
    throw new Error('证据链接必须是公开 HTTPS 地址。')
  }
  if (link.protocol !== 'https:' || link.username || link.password) throw new Error('证据链接必须是公开 HTTPS 地址。')
  if (!explanation.trim()) throw new Error('请填写证据说明。')
  return { kind: 'public_url', url: url.trim(), explanation: explanation.trim() }
}

export function buildPatch(fields: PatchInput[]): Schemas['FieldPatch'] {
  if (new Set(fields.map((item) => item.field.trim())).size !== fields.length) throw new Error('同一字段只能修改一次。')
  return fields.map((item) => ({
    field_name: item.field.trim(),
    current_value: parseJsonValue(item.current, '当前值'),
    proposed_value: parseJsonValue(item.proposed, '建议值'),
    evidence: [publicEvidence(item.evidenceUrl, item.evidenceNote)],
  }))
}

export type ChoiceInput = {
  field: string
  kind: 'source' | 'manual'
  sourceId: string
  version: number
  value: string
  evidenceUrl: string
  evidenceNote: string
}

export function newChoice(): ChoiceInput {
  return { field: '', kind: 'source', sourceId: '', version: 1, value: '', evidenceUrl: '', evidenceNote: '' }
}

export function buildChoices(entries: ChoiceInput[]): Schemas['FieldChoices'] {
  const choices = new Map<string, Schemas['ValueChoice']>()
  for (const entry of entries) {
    const field = entry.field.trim()
    if (!field || choices.has(field)) throw new Error('每个冲突字段须填写名称，且只能选择一次。')
    if (entry.kind === 'source') {
      const [sourceId] = parseIds(entry.sourceId)
      if (!sourceId) throw new Error('请输入冲突字段对应的来源记录 ID。')
      choices.set(field, { kind: 'source', source_record_id: sourceId, source_version: entry.version })
    } else {
      const value = parseJsonValue(entry.value, '人工值')
      if (value !== null && typeof value === 'object' && !Array.isArray(value)) throw new Error('人工值仅支持字符串、数字、布尔值、数组或 null。')
      choices.set(field, {
        kind: 'manual',
        value: value as Extract<Schemas['ValueChoice'], { kind: 'manual' }>['value'],
        evidence: [publicEvidence(entry.evidenceUrl, entry.evidenceNote)],
      })
    }
  }
  return Object.fromEntries(choices)
}
