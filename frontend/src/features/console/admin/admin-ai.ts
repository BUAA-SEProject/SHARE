import { apiClient } from '../../../api/client'
import { expectData } from '../console-api'
import type { Schemas } from './admin-data'

export interface AiExtractedAwardRecord {
  index: number
  title: string
  award_system: string
  award_year: number | null
  category: string
  grade: string | null
  official_entry_id: string | null
  issuer: string | null
  recipients: string[]
  completing_organizations: string[]
  status: 'ready' | 'needs_review' | 'invalid'
  issues: string[]
}

export interface AiExtractAwardsResponse {
  used_llm: boolean
  model: string | null
  total: number
  ready_count: number
  records: AiExtractedAwardRecord[]
  jsonl: string
  notice: string | null
}

export interface AiScholarBrief {
  id: string
  version: number
  name: string
  aliases: string[]
  work_count: number
  sample_titles: string[]
}

export interface AiUnlinkedContribution {
  contribution_id: string
  version: number
  achievement_id: string
  achievement_title: string
  achievement_type: string
  year: number | null
  raw_name: string
  role: string
  source_url: string | null
}

export interface AiScholarCandidate {
  pair_kind: 'scholar_merge' | 'contribution_link'
  organization_id: string
  organization_name: string
  match_reason: string
  deterministic_score: number
  primary_scholar: AiScholarBrief
  secondary_scholar: AiScholarBrief | null
  unlinked_contributions: AiUnlinkedContribution[]
}

export interface AiScholarCandidatesResponse {
  ai_configured: boolean
  model: string | null
  items: AiScholarCandidate[]
}

export interface AiDisambiguateResponse {
  used_llm: boolean
  model: string | null
  verdict: 'likely_same' | 'uncertain' | 'different'
  confidence: number
  recommended_name: string
  reasons: string[]
  signals: {
    name_score: number
    shared_organizations: string[]
    shared_topics: string[]
    shared_coauthors: string[]
    year_overlap: boolean
  }
}

export type CollectionLookupItem = Schemas['Resp_CollectionLookupResult']['items'][number]
export type CollectionEstimateResult = Schemas['Resp_CollectionEstimateResult']

export async function extractAwardsWithAi(body: {
  raw_text: string
  announcement_url: string
  award_system?: string
  award_year?: number
  source_code?: string
}): Promise<AiExtractAwardsResponse> {
  const data = expectData(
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
  return data as unknown as AiExtractAwardsResponse
}

export async function listAiScholarCandidates(params?: {
  organization_id?: string
  limit?: number
}): Promise<AiScholarCandidatesResponse> {
  const data = expectData(
    await apiClient.GET('/admin/ai/scholar-candidates', {
      params: {
        query: {
          organization_id: params?.organization_id,
          limit: params?.limit,
        },
      },
    }),
  )
  return data as unknown as AiScholarCandidatesResponse
}

export async function disambiguateScholarsWithAi(body: {
  primary_scholar_id: string
  secondary_scholar_id?: string
  contribution_ids?: string[]
  raw_name?: string
}): Promise<AiDisambiguateResponse> {
  const data = expectData(
    await apiClient.POST('/admin/ai/disambiguate-scholars', {
      body: {
        primary_scholar_id: body.primary_scholar_id,
        secondary_scholar_id: body.secondary_scholar_id ?? null,
        contribution_ids: body.contribution_ids,
        raw_name: body.raw_name ?? null,
      },
    }),
  )
  return data as unknown as AiDisambiguateResponse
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
  return expectData(
    await apiClient.POST('/admin/collection/estimate', {
      body,
    }),
  )
}
