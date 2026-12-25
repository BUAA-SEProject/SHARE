import { apiClient } from '../../api/client'
import {
  errorFromEnvelope,
  PublicApiError,
  toPublicApiError,
} from './public-errors.ts'
import type {
  AchievementDetailResponse,
  AchievementPage,
  AchievementSearchResult,
  CollaborationOverview,
  DataScope,
  DirectCollaborationPath,
  ErrorResponse,
  GraphQuery,
  GraphResult,
  OrganizationPage,
  PathResult,
  ScholarCollaborationGraph,
  ScholarDetailResponse,
  ScholarSearchResult,
  SearchQuery,
  StatisticsQuery,
  StatisticsResult,
  TopicOption,
  TopicPage,
  TopicSystem,
} from './public-types'
import { topicSystemVersions } from './public-format.ts'

export { PublicApiError }

/** 仅开发服务器 + 显式开关启用；生产构建不会意外切到 Mock。 */
export const mockEnabled = import.meta.env.DEV && import.meta.env.VITE_USE_MOCK === 'true'

type OpenApiResult<T> = {
  data?: T
  error?: ErrorResponse
  response?: Response
}

let mockModule: Promise<typeof import('./mocks')> | undefined
function loadMocks(): Promise<typeof import('./mocks')> {
  return (mockModule ??= import('./mocks'))
}

async function expectData<T>(call: () => Promise<OpenApiResult<T>>): Promise<T> {
  try {
    const result = await call()
    if (result.data !== undefined) return result.data
    const status = result.response?.status
    const requestId = result.response?.headers.get('X-Request-Id')
    throw errorFromEnvelope(result.error, status, requestId)
  } catch (cause) {
    throw toPublicApiError(cause)
  }
}

export async function searchAchievements(query: SearchQuery): Promise<AchievementSearchResult> {
  if (mockEnabled) return (await loadMocks()).mockSearchAchievements(query)
  return expectData(() =>
    apiClient.POST('/search/achievements', { body: { search_query: query } }),
  )
}

export async function searchScholars(query: SearchQuery): Promise<ScholarSearchResult> {
  if (mockEnabled) return (await loadMocks()).mockSearchScholars(query)
  return expectData(() => apiClient.POST('/search/scholars', { body: { search_query: query } }))
}

export async function getAchievement(
  achievementId: string,
  dataScope: DataScope,
): Promise<AchievementDetailResponse> {
  if (mockEnabled) return (await loadMocks()).mockGetAchievement(achievementId, dataScope)
  return expectData(() =>
    apiClient.GET('/achievements/{achievement_id}', {
      params: { path: { achievement_id: achievementId }, query: { data_scope: dataScope } },
    }),
  )
}

export async function getScholar(
  scholarId: string,
  dataScope: DataScope,
): Promise<ScholarDetailResponse> {
  if (mockEnabled) return (await loadMocks()).mockGetScholar(scholarId, dataScope)
  return expectData(() =>
    apiClient.GET('/scholars/{scholar_id}', {
      params: { path: { scholar_id: scholarId }, query: { data_scope: dataScope } },
    }),
  )
}

export async function searchScholarAchievements(
  scholarId: string,
  query: SearchQuery,
): Promise<AchievementSearchResult> {
  if (mockEnabled) return (await loadMocks()).mockSearchScholarAchievements(scholarId, query)
  return expectData(() =>
    apiClient.POST('/scholars/{scholar_id}/achievements/search', {
      params: { path: { scholar_id: scholarId } },
      body: { search_query: query },
    }),
  )
}

export async function getStatistics(query: StatisticsQuery): Promise<StatisticsResult> {
  if (mockEnabled) return (await loadMocks()).mockGetStatistics(query)
  return expectData(() =>
    apiClient.POST('/statistics/query', { body: { statistics_query: query } }),
  )
}

export async function getCollaborationGraph(query: GraphQuery): Promise<GraphResult> {
  if (mockEnabled) return (await loadMocks()).mockGetCollaborationGraph(query)
  return expectData(() =>
    apiClient.POST('/collaboration/graph', { body: { graph_query: query } }),
  )
}

export async function getShortestPath(
  sourceScholarId: string,
  targetScholarId: string,
  graphQuery: GraphQuery,
): Promise<PathResult> {
  if (mockEnabled) {
    return (await loadMocks()).mockGetShortestPath(sourceScholarId, targetScholarId, graphQuery)
  }
  return expectData(() =>
    apiClient.POST('/collaboration/shortest-path', {
      body: {
        source_scholar_id: sourceScholarId,
        target_scholar_id: targetScholarId,
        graph_query: graphQuery,
      },
    }),
  )
}

export async function getScholarCollaboration(
  scholarId: string,
  params?: {
    year_from?: number
    year_to?: number
    topic_id?: string
    org_id?: string
    limit?: number
  },
): Promise<ScholarCollaborationGraph> {
  if (mockEnabled) return (await loadMocks()).mockGetScholarCollaboration(scholarId, params)
  return expectData(() =>
    apiClient.GET('/collaboration/scholars/{scholar_id}', {
      params: {
        path: { scholar_id: scholarId },
        query: params,
      },
    }),
  )
}

export async function findDirectCollaborationPath(body: {
  from_scholar_id: string
  to_scholar_id: string
  year_from?: number | null
  year_to?: number | null
  topic_id?: string | null
  org_id?: string | null
  max_hops?: number | null
}): Promise<DirectCollaborationPath> {
  if (mockEnabled) return (await loadMocks()).mockFindDirectCollaborationPath(body)
  return expectData(() =>
    apiClient.POST('/collaboration/path-direct', {
      body,
    }),
  )
}

export async function getCollaborationOverview(params?: {
  org_id?: string
  topic_id?: string
  year_from?: number
  year_to?: number
}): Promise<CollaborationOverview> {
  if (mockEnabled) {
    const mocks = (await loadMocks()) as {
      mockGetCollaborationOverview?: (query?: {
        org_id?: string
        topic_id?: string
        year_from?: number
        year_to?: number
      }) => Promise<CollaborationOverview> | CollaborationOverview
    }
    if (typeof mocks.mockGetCollaborationOverview === 'function') {
      return mocks.mockGetCollaborationOverview(params)
    }
  }
  return expectData(() =>
    apiClient.GET('/collaboration/overview', {
      params: { query: params },
    }),
  )
}

export async function getEdgeEvidence(
  sourceScholarId: string,
  targetScholarId: string,
  dataVersion: string,
  pageSize = 20,
  cursor?: string | null,
): Promise<AchievementPage> {
  if (mockEnabled) {
    return (await loadMocks()).mockGetEdgeEvidence(
      sourceScholarId,
      targetScholarId,
      dataVersion,
      pageSize,
      cursor,
    )
  }
  const query: { data_version: string; page_size: number; cursor?: string } = {
    data_version: dataVersion,
    page_size: pageSize,
  }
  if (cursor) query.cursor = cursor
  return expectData(() =>
    apiClient.GET('/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence', {
      params: {
        path: {
          source_scholar_id: sourceScholarId,
          target_scholar_id: targetScholarId,
        },
        query,
      },
    }),
  )
}

export async function listTopics(system: TopicSystem, systemVersion: string): Promise<TopicPage> {
  if (mockEnabled) return (await loadMocks()).mockListTopics(system, systemVersion)
  return expectData(() =>
    apiClient.GET('/topics', {
      params: { query: { system, system_version: systemVersion } },
    }),
  )
}

export async function searchOrganizations(
  q = '',
  pageSize = 20,
  cursor?: string | null,
): Promise<OrganizationPage> {
  if (mockEnabled) return (await loadMocks()).mockSearchOrganizations(q, pageSize, cursor)
  const query: { q: string; page_size: number; cursor?: string } = { q, page_size: pageSize }
  if (cursor) query.cursor = cursor
  return expectData(() =>
    apiClient.GET('/organizations', {
      params: { query },
    }),
  )
}

let topicCatalogRequest: Promise<TopicOption[]> | undefined

/** 读取两套公开分类体系，供筛选器与学者门户显示领域名称。 */
export function loadTopicCatalog(): Promise<TopicOption[]> {
  if (!topicCatalogRequest) {
    topicCatalogRequest = Promise.all([
      listTopics('topic', topicSystemVersions.topic),
      listTopics('moe-2022', topicSystemVersions['moe-2022']),
    ])
      .then(([topic, moe]) => [
        ...topic.items
          .filter((item) => item.active)
          .map((item) => ({
            id: item.id,
            name: item.name,
            system: 'topic' as const,
            systemVersion: item.system_version,
            code: item.code,
          })),
        ...moe.items
          .filter((item) => item.active)
          .map((item) => ({
            id: item.id,
            name: item.name,
            system: 'moe-2022' as const,
            systemVersion: item.system_version,
            code: item.code,
          })),
      ])
      .catch((error) => {
        topicCatalogRequest = undefined
        throw error
      })
  }
  return topicCatalogRequest
}
