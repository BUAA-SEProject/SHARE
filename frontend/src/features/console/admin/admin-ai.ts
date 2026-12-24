import { apiClient } from '../../../api/client'
import { expectData } from '../console-api'
import type { components } from '../../../api/generated/schema'

type Schemas = components['schemas']

export type AiExtractAwardsResponse = Schemas['Resp_AiExtractAwardsResult']
export type AiExtractedAwardRecord = AiExtractAwardsResponse['records'][number]
export type AiScholarBrief = Schemas['AiCandidateScholar']
export type AiUnlinkedContribution = Schemas['AiUnlinkedContribution']
export type AiScholarCandidate = Schemas['AiScholarCandidate']
export type AiScholarCandidatesResponse = Schemas['Resp_AiScholarCandidatesResult']
export type AiDisambiguateResponse = Extract<Schemas['Resp_AiDisambiguateResult'], { verdict: string }>
export type AiDismissCandidateResponse = Schemas['Resp_AiDismissCandidateResult']
export type CollectionLookupItem = Schemas['Resp_CollectionLookupResult']['items'][number]
export type CollectionEstimateResult = Schemas['Resp_CollectionEstimateResult']

export type DismissCandidatePayload =
  | {
      pair_kind: 'scholar_merge'
      primary_scholar_id: string
      secondary_scholar_id: string
      reason?: string | null
    }
  | {
      pair_kind: 'contribution_link'
      primary_scholar_id: string
      organization_id: string
      raw_name: string
      reason?: string | null
    }

export const matchReasonLabels: Record<string, string> = {
  exact_name: '姓名完全一致',
  reversed_name: '英文姓名倒序匹配',
  alias: '别名匹配',
  source_mapping: '来源标识匹配',
  exact_full: '拼音全名精确匹配',
  exact_pinyin: '拼音精确匹配',
  initial_match: '姓氏与首字母匹配',
  review_candidate: '复核单候选',
  none: '无规则命中',
}

export const achievementTypeLabelsShort: Record<string, string> = {
  paper: '论文',
  patent: '专利',
  project: '项目',
  award: '获奖',
}

export const roleCodeLabelsShort: Record<string, string> = {
  author: '作者',
  inventor: '发明人',
  individual_applicant: '个人申请人',
  individual_rightsholder: '个人权利人',
  principal_investigator: '项目负责人',
  participant: '参与人',
  recipient: '获奖人',
}

export function formatMatchReason(raw: string | undefined | null): string {
  if (!raw) return '规则召回'
  return matchReasonLabels[raw] ?? raw
}

export function formatRuleScore(score: number | undefined | null): string {
  if (typeof score !== 'number' || Number.isNaN(score)) return '—'
  const normalized = score <= 1 ? Math.round(score * 100) : Math.round(score)
  return `${normalized} 分`
}

export async function extractAwardsWithAi(body: {
  raw_text: string
  announcement_url: string
  award_system?: string
  award_year?: number
  source_code?: string
}): Promise<AiExtractAwardsResponse> {
  return expectData(
    await apiClient.POST('/admin/ai/extract-awards', {
      body: {
        raw_text: body.raw_text,
        announcement_url: body.announcement_url,
        award_system: body.award_system ?? null,
        award_year: body.award_year ?? null,
        source_code: body.source_code ?? null,
      },
    }),
  )
}

export async function listAiScholarCandidates(params?: {
  organization_id?: string
  pair_kind?: 'scholar_merge' | 'contribution_link'
  limit?: number
}): Promise<AiScholarCandidatesResponse> {
  return expectData(
    await apiClient.GET('/admin/ai/scholar-candidates', {
      params: {
        query: {
          organization_id: params?.organization_id || undefined,
          pair_kind: params?.pair_kind || undefined,
          limit: params?.limit,
        },
      },
    }),
  )
}

export async function disambiguateScholarsWithAi(body: {
  primary_scholar_id: string
  secondary_scholar_id?: string
  contribution_ids?: string[]
  raw_name?: string
}): Promise<AiDisambiguateResponse> {
  const payload = body.secondary_scholar_id
    ? {
        primary_scholar_id: body.primary_scholar_id,
        secondary_scholar_id: body.secondary_scholar_id,
      }
    : {
        primary_scholar_id: body.primary_scholar_id,
        contribution_ids: body.contribution_ids ?? [],
        raw_name: body.raw_name ?? null,
      }
  const result = expectData(
    await apiClient.POST('/admin/ai/disambiguate-scholars', {
      body: payload as never,
    }),
  )
  return result as AiDisambiguateResponse
}

export async function dismissAiCandidate(
  body: DismissCandidatePayload,
): Promise<AiDismissCandidateResponse> {
  return expectData(await apiClient.POST('/admin/ai/dismiss-candidate', { body }))
}

export async function lookupCollectionEntities(params: {
  kind: 'institution' | 'funder' | 'field'
  q: string
  limit?: number
}): Promise<CollectionLookupItem[]> {
  const data = expectData(
    await apiClient.GET('/admin/collection/lookup', {
      params: { query: params },
    }),
  )
  return data.items
}

export async function estimateCollectionScope(body: {
  source_id: string
  scope: Record<string, unknown>
}): Promise<CollectionEstimateResult> {
  return expectData(await apiClient.POST('/admin/collection/estimate', { body }))
}
