import type { components } from '../../../api/generated/schema'

type Schema = components['schemas']

export type ChangeRecord = Schema['Resp_Submission'] | Schema['Resp_Correction']
export type RecordType = 'submission' | 'correction'
export type Material = Schema['Material']

export const uuidPattern = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
export const httpsPattern = 'https://[^\\s]+'

export const changeStates: Record<string, string> = {
  draft: '草稿', submitted: '待审核', needs_changes: '待补充',
  approved: '已通过', rejected: '已驳回', withdrawn: '已撤回',
}

export const achievementTypes: Record<Schema['AchievementSpec']['type'], string> = {
  paper: '论文', patent: '专利', project: '项目', award: '获奖',
}

export function emptyMaterial(): Material {
  return { kind: 'other_public', url: '', explanation: '' }
}

export function copyMaterials(materials?: ChangeRecord['materials']): Material[] {
  return materials?.length ? materials.map(({ kind, url, explanation }) => ({
    kind: kind === 'institution_page' || kind === 'achievement' ? kind : 'other_public',
    url: typeof url === 'string' ? url : '',
    explanation: typeof explanation === 'string' ? explanation : '',
  })) : [emptyMaterial()]
}

export function validPublicLink(url: string): boolean {
  if (!/^https:\/\/[^\s]+$/.test(url)) return false
  try {
    const address = new URL(url)
    if (address.username || address.password) return false
    const host = address.hostname.toLowerCase().replace(/\.$/, '')
    if (host.startsWith('[')) return /^\[[23][0-9a-f]{3}:/.test(host)
    return host.includes('.') && host !== 'localhost.localdomain' &&
      !host.endsWith('.localhost') && !host.endsWith('.local') &&
      !/^(?:0\.|10\.|127\.|169\.254\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.)/.test(host)
  } catch {
    return false
  }
}

export function cleanMaterials(materials: Material[]): Material[] {
  const cleaned = materials.map(({ kind, url, explanation }) => ({
    kind, url: url.trim(), explanation: explanation.trim(),
  }))
  if (cleaned.length < 1 || cleaned.length > 5 || cleaned.some((item) =>
    !validPublicLink(item.url) || item.url.length > 2048 ||
    !item.explanation || item.explanation.length > 1000)) {
    throw new Error('请填写 1–5 条公开 HTTPS 材料，每条附有来源说明。')
  }
  return cleaned
}

export function displayTime(value: string): string {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString('zh-CN')
}

export function lines(value: string): string[] {
  return value.split('\n').map((part) => part.trim()).filter(Boolean)
}
