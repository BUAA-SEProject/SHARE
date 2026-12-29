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
  CollaborationTeamDetail,
  CollaborationTeamGranularity,
  CollaborationTeams,
  DataScope,
  DirectCollaborationPath,
  ErrorResponse,
  GraphQuery,
  GraphResult,
  KeywordInsightsInput,
  KeywordInsightsQuery,
  KeywordInsightsResult,
  OrganizationOption,
  OrganizationPage,
  PathResult,
  PublicHomeOverview,
  ScholarCollaborationGraph,
  ScholarDetailResponse,
  ScholarSearchResult,
  ScholarSelection,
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

export async function searchAchievements(
  query: SearchQuery,
  signal?: AbortSignal,
): Promise<AchievementSearchResult> {
  if (mockEnabled) return (await loadMocks()).mockSearchAchievements(query)
  return expectData(() =>
    apiClient.POST('/search/achievements', { body: { search_query: query }, signal }),
  )
}

export async function searchScholars(
  query: SearchQuery,
  signal?: AbortSignal,
): Promise<ScholarSearchResult> {
  if (mockEnabled) return (await loadMocks()).mockSearchScholars(query)
  return expectData(() =>
    apiClient.POST('/search/scholars', { body: { search_query: query }, signal }),
  )
}

export async function getAchievement(
  achievementId: string,
  dataScope: DataScope,
  signal?: AbortSignal,
): Promise<AchievementDetailResponse> {
  if (mockEnabled) return (await loadMocks()).mockGetAchievement(achievementId, dataScope)
  return expectData(() =>
    apiClient.GET('/achievements/{achievement_id}', {
      params: { path: { achievement_id: achievementId }, query: { data_scope: dataScope } },
      signal,
    }),
  )
}

export async function getScholar(
  scholarId: string,
  dataScope: DataScope,
  signal?: AbortSignal,
): Promise<ScholarDetailResponse> {
  if (mockEnabled) return (await loadMocks()).mockGetScholar(scholarId, dataScope)
  return expectData(() =>
    apiClient.GET('/scholars/{scholar_id}', {
      params: { path: { scholar_id: scholarId }, query: { data_scope: dataScope } },
      signal,
    }),
  )
}

export async function searchScholarAchievements(
  scholarId: string,
  query: SearchQuery,
  signal?: AbortSignal,
): Promise<AchievementSearchResult> {
  if (mockEnabled) return (await loadMocks()).mockSearchScholarAchievements(scholarId, query)
  return expectData(() =>
    apiClient.POST('/scholars/{scholar_id}/achievements/search', {
      params: { path: { scholar_id: scholarId } },
      body: { search_query: query },
      signal,
    }),
  )
}

const SHORT_PUBLIC_CACHE_TTL_MS = 30_000
const SHORT_PUBLIC_CACHE_MAX_ENTRIES = 32
const statisticsCache = new Map<string, TimedCacheEntry<StatisticsResult>>()
const keywordInsightsCache = new Map<string, TimedCacheEntry<KeywordInsightsResult>>()
const scholarCollaborationCache = new Map<string, TimedCacheEntry<ScholarCollaborationGraph>>()

function fetchWithTimedCache<T>(
  cache: Map<string, TimedCacheEntry<T>>,
  key: string,
  loader: (signal: AbortSignal) => Promise<T>,
  signal?: AbortSignal,
  ttlMs = SHORT_PUBLIC_CACHE_TTL_MS,
  maxEntries = SHORT_PUBLIC_CACHE_MAX_ENTRIES,
): Promise<T> {
  const now = Date.now()
  const existing = cache.get(key)
  if (existing?.data && existing.expiresAt > now) {
    if (signal?.aborted) return Promise.reject(abortError(signal.reason))
    return Promise.resolve(existing.data)
  }
  if (existing?.inFlight) {
    return attachCallerSignal(existing.inFlight, signal)
  }
  const controller = new AbortController()
  const inFlight: SharedInFlight<T> = {
    controller,
    activeWaiters: 0,
    promise: null as unknown as Promise<T>,
  }
  inFlight.promise = loader(controller.signal)
    .then((result) => {
      cache.set(key, {
        data: result,
        expiresAt: Date.now() + ttlMs,
      })
      trimCacheMap(cache, maxEntries)
      return result
    })
    .catch((error) => {
      if (cache.get(key)?.inFlight === inFlight) {
        cache.delete(key)
      }
      throw error
    })
  cache.set(key, {
    expiresAt: 0,
    inFlight,
  })
  trimCacheMap(cache, maxEntries)
  return attachCallerSignal(inFlight, signal)
}

export function getStatistics(
  query: StatisticsQuery,
  signal?: AbortSignal,
): Promise<StatisticsResult> {
  const key = JSON.stringify(query)
  return fetchWithTimedCache(
    statisticsCache,
    key,
    async (innerSignal) => {
      if (mockEnabled) return (await loadMocks()).mockGetStatistics(query)
      return expectData(() =>
        apiClient.POST('/statistics/query', { body: { statistics_query: query }, signal: innerSignal }),
      )
    },
    signal,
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

export function getScholarCollaboration(
  scholarId: string,
  params?: {
    year_from?: number
    year_to?: number
    topic_id?: string
    org_id?: string
    limit?: number
  },
  signal?: AbortSignal,
): Promise<ScholarCollaborationGraph> {
  const key = JSON.stringify({
    scholarId,
    year_from: params?.year_from ?? null,
    year_to: params?.year_to ?? null,
    topic_id: params?.topic_id ?? null,
    org_id: params?.org_id ?? null,
    limit: params?.limit ?? null,
  })
  return fetchWithTimedCache(
    scholarCollaborationCache,
    key,
    async (innerSignal) => {
      if (mockEnabled) return (await loadMocks()).mockGetScholarCollaboration(scholarId, params)
      return expectData(() =>
        apiClient.GET('/collaboration/scholars/{scholar_id}', {
          params: {
            path: { scholar_id: scholarId },
            query: params,
          },
          signal: innerSignal,
        }),
      )
    },
    signal,
  )
}

export async function findDirectCollaborationPath(
  body: {
    from_scholar_id: string
    to_scholar_id: string
    year_from?: number | null
    year_to?: number | null
    topic_id?: string | null
    org_id?: string | null
    max_hops?: number | null
  },
  signal?: AbortSignal,
): Promise<DirectCollaborationPath> {
  if (mockEnabled) return (await loadMocks()).mockFindDirectCollaborationPath(body)
  return expectData(() =>
    apiClient.POST('/collaboration/path-direct', {
      body,
      signal,
    }),
  )
}

export async function getCollaborationOverview(
  params?: {
    org_id?: string
    topic_id?: string
    year_from?: number
    year_to?: number
  },
  signal?: AbortSignal,
): Promise<CollaborationOverview> {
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
      signal,
    }),
  )
}

export interface CollaborationTeamsQueryParams {
  org_id?: string
  topic_id?: string
  year_from?: number
  year_to?: number
  granularity?: CollaborationTeamGranularity
  max_teams?: number
  q?: string
}

const TEAMS_CACHE_TTL_MS = 60 * 1000
const TEAMS_CACHE_MAX_ENTRIES = 24
const TEAM_DETAIL_CACHE_TTL_MS = 60 * 1000
const TEAM_DETAIL_CACHE_MAX_ENTRIES = 24

interface SharedInFlight<T> {
  promise: Promise<T>
  controller: AbortController
  activeWaiters: number
}

interface TimedCacheEntry<T> {
  data?: T
  expiresAt: number
  inFlight?: SharedInFlight<T>
}

const collaborationTeamsCache = new Map<string, TimedCacheEntry<CollaborationTeams>>()
const collaborationTeamDetailCache = new Map<string, TimedCacheEntry<CollaborationTeamDetail>>()

function trimCacheMap<T>(map: Map<string, TimedCacheEntry<T>>, maxEntries: number) {
  while (map.size > maxEntries) {
    const oldestKey = map.keys().next().value
    if (oldestKey === undefined) break
    map.delete(oldestKey)
  }
}

function abortError(reason?: unknown): Error {
  if (reason instanceof Error) return reason
  const err = new Error('The operation was aborted.')
  err.name = 'AbortError'
  return err
}

/**
 * 将单个调用方的 AbortSignal 与共享在途请求解耦：
 * - 任一调用方取消时仅拒绝自身 Promise，不会连带取消共享该缓存键的其他调用方；
 * - 只有当所有等待者均已取消时，才真正中止底层 HTTP 请求。
 */
function attachCallerSignal<T>(inFlight: SharedInFlight<T>, signal?: AbortSignal): Promise<T> {
  if (signal?.aborted) {
    return Promise.reject(abortError(signal.reason))
  }
  inFlight.activeWaiters += 1
  if (!signal) {
    return inFlight.promise.finally(() => {
      inFlight.activeWaiters = Math.max(0, inFlight.activeWaiters - 1)
    })
  }
  return new Promise<T>((resolve, reject) => {
    let settled = false
    const onAbort = () => {
      if (settled) return
      settled = true
      inFlight.activeWaiters = Math.max(0, inFlight.activeWaiters - 1)
      if (inFlight.activeWaiters === 0) {
        inFlight.controller.abort(signal.reason)
      }
      reject(abortError(signal.reason))
    }
    signal.addEventListener('abort', onAbort, { once: true })
    inFlight.promise.then(
      (value) => {
        if (settled) return
        settled = true
        signal.removeEventListener('abort', onAbort)
        inFlight.activeWaiters = Math.max(0, inFlight.activeWaiters - 1)
        resolve(value)
      },
      (error) => {
        if (settled) return
        settled = true
        signal.removeEventListener('abort', onAbort)
        inFlight.activeWaiters = Math.max(0, inFlight.activeWaiters - 1)
        reject(error)
      },
    )
  })
}

export function clearCollaborationTeamsCache(): void {
  collaborationTeamsCache.clear()
  collaborationTeamDetailCache.clear()
}

function canonicalTeamsCacheKey(params?: CollaborationTeamsQueryParams): string {
  const q = params?.q?.trim() ?? ''
  return JSON.stringify({
    org_id: params?.org_id ?? null,
    topic_id: params?.topic_id ?? null,
    year_from: params?.year_from ?? null,
    year_to: params?.year_to ?? null,
    granularity: params?.granularity ?? 'standard',
    max_teams: params?.max_teams ?? 2000,
    q,
  })
}

export function fetchCollaborationTeams(
  params?: CollaborationTeamsQueryParams,
  options?: { force?: boolean; signal?: AbortSignal },
): Promise<CollaborationTeams> {
  const cleanQuery: CollaborationTeamsQueryParams = {}
  if (params?.org_id) cleanQuery.org_id = params.org_id
  if (params?.topic_id) cleanQuery.topic_id = params.topic_id
  if (params?.year_from !== undefined) cleanQuery.year_from = params.year_from
  if (params?.year_to !== undefined) cleanQuery.year_to = params.year_to
  if (params?.granularity) cleanQuery.granularity = params.granularity
  if (params?.max_teams !== undefined) cleanQuery.max_teams = params.max_teams
  const trimmedQ = params?.q?.trim()
  if (trimmedQ) cleanQuery.q = trimmedQ

  const key = canonicalTeamsCacheKey(cleanQuery)
  const now = Date.now()
  const existing = collaborationTeamsCache.get(key)
  if (!options?.force) {
    if (existing?.data && existing.expiresAt > now) {
      return Promise.resolve(existing.data)
    }
    if (existing?.inFlight) {
      return attachCallerSignal(existing.inFlight, options?.signal)
    }
  }

  const controller = new AbortController()
  const inFlight: SharedInFlight<CollaborationTeams> = {
    controller,
    activeWaiters: 0,
    promise: null as unknown as Promise<CollaborationTeams>,
  }
  inFlight.promise = (async (): Promise<CollaborationTeams> => {
    const result = mockEnabled
      ? await (await loadMocks()).mockGetCollaborationTeams(cleanQuery)
      : await expectData(() =>
          apiClient.GET('/collaboration/teams', {
            params: { query: cleanQuery },
            signal: controller.signal,
          }),
        )
    collaborationTeamsCache.set(key, {
      data: result,
      expiresAt: Date.now() + TEAMS_CACHE_TTL_MS,
    })
    trimCacheMap(collaborationTeamsCache, TEAMS_CACHE_MAX_ENTRIES)
    return result
  })().catch((error) => {
    if (collaborationTeamsCache.get(key)?.inFlight === inFlight) {
      collaborationTeamsCache.delete(key)
    }
    throw error
  })

  collaborationTeamsCache.set(key, {
    expiresAt: 0,
    inFlight,
  })
  trimCacheMap(collaborationTeamsCache, TEAMS_CACHE_MAX_ENTRIES)
  return attachCallerSignal(inFlight, options?.signal)
}

export function fetchCollaborationTeamDetail(
  teamId: string,
  params: { data_version: number; limit?: number },
  options?: { force?: boolean; signal?: AbortSignal },
): Promise<CollaborationTeamDetail> {
  const cleanQuery: { data_version: number; limit?: number } = {
    data_version: params.data_version,
  }
  if (params.limit !== undefined) cleanQuery.limit = params.limit

  const key = `${teamId}|${cleanQuery.data_version}|${cleanQuery.limit ?? 120}`
  const now = Date.now()
  const existing = collaborationTeamDetailCache.get(key)
  if (!options?.force) {
    if (existing?.data && existing.expiresAt > now) {
      return Promise.resolve(existing.data)
    }
    if (existing?.inFlight) {
      return attachCallerSignal(existing.inFlight, options?.signal)
    }
  }

  const controller = new AbortController()
  const inFlight: SharedInFlight<CollaborationTeamDetail> = {
    controller,
    activeWaiters: 0,
    promise: null as unknown as Promise<CollaborationTeamDetail>,
  }
  inFlight.promise = (async (): Promise<CollaborationTeamDetail> => {
    const result = mockEnabled
      ? await (await loadMocks()).mockGetCollaborationTeamDetail(teamId, cleanQuery)
      : await expectData(() =>
          apiClient.GET('/collaboration/teams/{team_id}', {
            params: {
              path: { team_id: teamId },
              query: cleanQuery,
            },
            signal: controller.signal,
          }),
        )
    collaborationTeamDetailCache.set(key, {
      data: result,
      expiresAt: Date.now() + TEAM_DETAIL_CACHE_TTL_MS,
    })
    trimCacheMap(collaborationTeamDetailCache, TEAM_DETAIL_CACHE_MAX_ENTRIES)
    return result
  })().catch((error) => {
    if (collaborationTeamDetailCache.get(key)?.inFlight === inFlight) {
      collaborationTeamDetailCache.delete(key)
    }
    throw error
  })

  collaborationTeamDetailCache.set(key, {
    expiresAt: 0,
    inFlight,
  })
  trimCacheMap(collaborationTeamDetailCache, TEAM_DETAIL_CACHE_MAX_ENTRIES)
  return attachCallerSignal(inFlight, options?.signal)
}

export async function fetchCollaborationTeamEdgeEvidence(
  sourceTeamId: string,
  targetTeamId: string,
  params: { data_version: number; page_size?: number; cursor?: string },
): Promise<AchievementPage> {
  if (mockEnabled) {
    return (await loadMocks()).mockGetCollaborationTeamEdgeEvidence(
      sourceTeamId,
      targetTeamId,
      params,
    )
  }
  const query: { data_version: number; page_size?: number; cursor?: string } = {
    data_version: params.data_version,
  }
  if (params.page_size !== undefined) query.page_size = params.page_size
  if (params.cursor) query.cursor = params.cursor
  return expectData(() =>
    apiClient.GET('/collaboration/team-edges/{source_team_id}/{target_team_id}/evidence', {
      params: {
        path: {
          source_team_id: sourceTeamId,
          target_team_id: targetTeamId,
        },
        query,
      },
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
  signal?: AbortSignal,
): Promise<OrganizationPage> {
  if (mockEnabled) return (await loadMocks()).mockSearchOrganizations(q, pageSize, cursor)
  const query: { q: string; page_size: number; cursor?: string } = { q, page_size: pageSize }
  if (cursor) query.cursor = cursor
  return expectData(() =>
    apiClient.GET('/organizations', {
      params: { query },
      signal,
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

const SESSION_CACHE_TTL_MS = 5 * 60 * 1000

interface SessionCacheEntry<T> {
  data?: T
  expiresAt: number
  pending?: Promise<T>
}

const popularOrganizationsCache = new Map<number, SessionCacheEntry<OrganizationOption[]>>()

/**
 * 读取热门机构排行（按机构论文数），失败或为空时回退至机构目录前 N 项；
 * 内置并发请求合并与 5 分钟会话缓存，出错时清除缓存以便后续重试。
 */
export function loadPopularOrganizations(topN = 8): Promise<OrganizationOption[]> {
  const now = Date.now()
  const existing = popularOrganizationsCache.get(topN)
  if (existing?.data && existing.expiresAt > now) {
    return Promise.resolve(existing.data)
  }
  if (existing?.pending) {
    return existing.pending
  }

  // Reuse already-cached home overview top organizations to save an extra round-trip
  if (homeOverviewCache?.data && homeOverviewCache.expiresAt > now) {
    const fromOverview = homeOverviewCache.data.top_organizations
      .slice(0, topN)
      .map((o) => ({ id: o.organization_id, name: o.name }))
    if (fromOverview.length > 0) {
      popularOrganizationsCache.set(topN, {
        data: fromOverview,
        expiresAt: Math.min(homeOverviewCache.expiresAt, now + SESSION_CACHE_TTL_MS),
      })
      return Promise.resolve(fromOverview)
    }
  }

  const pending = (async (): Promise<OrganizationOption[]> => {
    try {
      const stats = await getStatistics({
        statistic: 'institution_ranking',
        type: 'paper',
        institution_role: 'affiliation',
        data_scope: 'real',
        top_n: topN,
      })
      const ranked = stats.rows
        .filter(
          (r): r is Extract<typeof r, { kind: 'institution_ranking' }> =>
            r.kind === 'institution_ranking',
        )
        .map((r) => ({ id: r.organization_id, name: r.name }))
      if (ranked.length > 0) {
        popularOrganizationsCache.set(topN, {
          data: ranked,
          expiresAt: Date.now() + SESSION_CACHE_TTL_MS,
        })
        return ranked
      }
    } catch {
      // Fallback to organization directory below
    }

    const page = await searchOrganizations('', topN)
    const items = page.items.map((o) => ({ id: o.id, name: o.name }))
    if (items.length > 0) {
      popularOrganizationsCache.set(topN, {
        data: items,
        expiresAt: Date.now() + SESSION_CACHE_TTL_MS,
      })
    } else {
      popularOrganizationsCache.delete(topN)
    }
    return items
  })().catch((error) => {
    popularOrganizationsCache.delete(topN)
    throw error
  })

  popularOrganizationsCache.set(topN, {
    expiresAt: 0,
    pending,
  })
  return pending
}

const FEATURED_SCHOLARS_TTL_MS = 30_000
const featuredScholarsCache = new Map<
  number,
  { expiresAt: number; data?: ScholarSelection[]; pending?: Promise<ScholarSelection[]> }
>()

/**
 * 读取合著工作台推荐学者列表；
 * 合并并发在途请求并做 30s 短缓存（严格在 DI21 ≤60s 下架窗口内），避免重复触发学者空浏览查询。
 */
export function loadFeaturedScholars(limit = 6): Promise<ScholarSelection[]> {
  const now = Date.now()
  const existing = featuredScholarsCache.get(limit)
  if (existing?.data && existing.expiresAt > now) {
    return Promise.resolve(existing.data)
  }
  if (existing?.pending) {
    return existing.pending
  }

  const pageSize = Math.max(8, limit)
  const pending = searchScholars({
    mode: 'scholar',
    q: '',
    page_size: pageSize,
    data_scope: 'real',
    sort: 'time',
  })
    .then((res) => {
      const data = res.results.slice(0, limit).map((s) => ({ id: s.id, name: s.name }))
      featuredScholarsCache.set(limit, {
        expiresAt: Date.now() + FEATURED_SCHOLARS_TTL_MS,
        data,
      })
      return data
    })
    .catch((err) => {
      if (featuredScholarsCache.get(limit)?.pending === pending) {
        featuredScholarsCache.delete(limit)
      }
      throw err
    })

  featuredScholarsCache.set(limit, { expiresAt: 0, pending })
  return pending
}

const HOME_OVERVIEW_CACHE_TTL_MS = 30_000
let homeOverviewCache: TimedCacheEntry<PublicHomeOverview> | null = null

export function clearPublicHomeOverviewCache(): void {
  homeOverviewCache = null
}

/**
 * 读取公开门户首页聚合概览（`GET /api/v1/public/home-overview`）。
 * 内置 30s 模块级会话缓存 + 并发在途请求合并，切回首页秒开不闪屏；失败自动清除缓存。
 */
export function getPublicHomeOverview(
  signal?: AbortSignal,
  options?: { force?: boolean },
): Promise<PublicHomeOverview> {
  const now = Date.now()
  if (!options?.force && homeOverviewCache) {
    if (homeOverviewCache.data && homeOverviewCache.expiresAt > now) {
      if (signal?.aborted) {
        return Promise.reject(abortError(signal.reason))
      }
      return Promise.resolve(homeOverviewCache.data)
    }
    if (homeOverviewCache.inFlight) {
      return attachCallerSignal(homeOverviewCache.inFlight, signal)
    }
  }

  const controller = new AbortController()
  const inFlight: SharedInFlight<PublicHomeOverview> = {
    controller,
    activeWaiters: 0,
    promise: null as unknown as Promise<PublicHomeOverview>,
  }
  inFlight.promise = (async (): Promise<PublicHomeOverview> => {
    const result = mockEnabled
      ? await (await loadMocks()).mockGetPublicHomeOverview()
      : await expectData(() =>
          apiClient.GET('/public/home-overview', {
            signal: controller.signal,
          }),
        )
    homeOverviewCache = {
      data: result,
      expiresAt: Date.now() + HOME_OVERVIEW_CACHE_TTL_MS,
    }
    return result
  })().catch((error) => {
    if (homeOverviewCache?.inFlight === inFlight) {
      homeOverviewCache = null
    }
    throw error
  })

  homeOverviewCache = {
    expiresAt: 0,
    inFlight,
  }
  return attachCallerSignal(inFlight, signal)
}

/**
 * 读取清洗归一化后的热词洞察与完整年度趋势序列（`POST /api/v1/statistics/keyword-insights`）。
 * 严格按契约字段构造请求体，满足后端 `#[serde(deny_unknown_fields)]`。
 */
export function getKeywordInsights(
  query: KeywordInsightsInput,
  signal?: AbortSignal,
): Promise<KeywordInsightsResult> {
  const cleanBody: KeywordInsightsQuery = {
    type: query.type ?? 'paper',
    data_scope: query.data_scope ?? 'real',
    sort_by: query.sort_by ?? 'total',
    top_n: query.top_n ?? 20,
  }
  if (query.year_from !== undefined) cleanBody.year_from = query.year_from
  if (query.year_to !== undefined) cleanBody.year_to = query.year_to
  if (query.topic_ids !== undefined) cleanBody.topic_ids = query.topic_ids
  if (query.organization_ids !== undefined) cleanBody.organization_ids = query.organization_ids

  const key = JSON.stringify(cleanBody)
  return fetchWithTimedCache(
    keywordInsightsCache,
    key,
    async (innerSignal) => {
      if (mockEnabled) {
        return (await loadMocks()).mockGetKeywordInsights(cleanBody)
      }
      return expectData(() =>
        apiClient.POST('/statistics/keyword-insights', {
          body: cleanBody,
          signal: innerSignal,
        }),
      )
    },
    signal,
  )
}
