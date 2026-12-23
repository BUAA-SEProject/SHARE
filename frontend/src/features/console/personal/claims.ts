import type { components } from '../../../api/generated/schema'

export type Claim = components['schemas']['Resp_ClaimApplication']
export type Material = components['schemas']['Material']
export type Capabilities = components['schemas']['Resp_Capabilities']
export type Channel = 'email' | 'orcid' | 'manual'

export const claimStatuses = {
  submitted: '已提交',
  verifying: '验证中',
  needs_supplement: '待补充',
  pending_review: '待审核',
  approved: '已通过',
  rejected: '已驳回',
  withdrawn: '已撤回',
} as const

export const controlStatuses: Readonly<Record<string, string>> = {
  unverified: '未验证',
  verified: '已验证',
  expired: '已过期',
  failed: '验证失败',
  manual_verified: '人工核实通过',
}

const channelOptions = [
  { value: 'email', label: '机构邮箱', capability: 'claim_email' },
  { value: 'orcid', label: 'ORCID 授权', capability: 'claim_orcid' },
  { value: 'manual', label: '人工核实', capability: 'claim_manual' },
] as const

const materialKinds: readonly Material['kind'][] = ['institution_page', 'achievement', 'other_public']

export function claimStatusLabel(status: string): string {
  return claimStatuses[status as keyof typeof claimStatuses] ?? status
}

export function availableChannels(capabilities: Capabilities | null | undefined) {
  return channelOptions.filter(({ capability }) => capabilities?.[capability])
}

export function channelLabel(channel: string): string {
  return channelOptions.find(({ value }) => value === channel)?.label ?? channel
}

export function emptyMaterial(): Material {
  return { kind: 'institution_page', url: '', explanation: '' }
}

export function materialDraft(materials: Claim['materials']): Material[] {
  const draft: Material[] = []
  for (const { kind, url, explanation } of materials) {
    if (materialKinds.includes(kind as Material['kind']) && typeof url === 'string' && typeof explanation === 'string') {
      draft.push({ kind: kind as Material['kind'], url, explanation })
    }
  }
  return draft.length ? draft : [emptyMaterial()]
}

export function cleanedMaterials(materials: Material[]): Material[] {
  return materials.map(({ kind, url, explanation }) => ({ kind, url: url.trim(), explanation: explanation.trim() }))
}

export function validMaterials(materials: Material[]): boolean {
  return materials.length >= 1 && materials.length <= 5 && materials.every(({ url, explanation }) => {
    try {
      const parsed = new URL(url)
      return parsed.protocol === 'https:' && !!parsed.hostname && !parsed.username && !parsed.password
        && /^https:\/\/[^\s]+$/.test(url) && url.length <= 2048 && explanation.length >= 1 && explanation.length <= 1000
    } catch {
      return false
    }
  })
}

export function validUuid(id: string): boolean {
  return /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(id)
}
