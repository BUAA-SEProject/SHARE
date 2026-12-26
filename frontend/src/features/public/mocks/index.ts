import { PublicApiError } from '../public-errors.ts'
import {
  achievementTypeOrder,
  defaultOrganizationRole,
  rolesForAchievementType,
  topicSystemLabels,
  topicSystemVersions,
} from '../public-format.ts'
import type { SortMode } from '../public-format.ts'
import type {
  AchievementDetailResponse,
  AchievementPage,
  AchievementSearchResult,
  AchievementType,
  CollaborationTeamDetail,
  CollaborationTeamDetailNode,
  CollaborationTeamEdge,
  CollaborationTeamGranularity,
  CollaborationTeams,
  CollaborationTeamSummary,
  DataScope,
  GraphEdge,
  GraphNode,
  GraphQuery,
  GraphResult,
  KeywordInsightItem,
  KeywordInsightsInput,
  KeywordInsightsResult,
  KeywordSortBy,
  KeywordTrendTag,
  OrganizationPage,
  OrganizationRole,
  PathEdge,
  PathResult,
  PublicHomeOverview,
  Schema,
  ScholarCollaborationGraph,
  ScholarDetailResponse,
  ScholarSearchResult,
  SearchQuery,
  StatisticsQuery,
  StatisticsResult,
  StatisticsRow,
  TopicPage,
  TopicSystem,
} from '../public-types.ts'
import {
  mockAchievementById,
  mockAchievementIds,
  mockAchievements,
  mockAchievementsForScholar,
  mockAchievementSummary,
  mockEnglishMinorWords,
  mockKeywordAcronyms,
  mockKeywordCoverage,
  mockKeywordSynonyms,
  mockNoiseKeywords,
  mockOrganizations,
  mockRedirectIds,
  mockScholarAffiliation,
  mockScholarById,
  mockScholarIds,
  mockScholarName,
  mockScholarScopeBucket,
  mockScholarSummary,
  mockScholars,
  mockScopeMatches,
  mockTopicCatalog,
  mockTopicNames,
  mockTopicOptions,
} from './data.ts'
import type { MockAchievement, MockScholar } from './data.ts'

const DEFAULT_PAGE_SIZE = 20
const MOCK_DATA_VERSION = 12
const MOCK_CUTOFF_AT = '2026-12-01T00:00:00.000Z'
const SNAPSHOT_TTL_MS = 10 * 60 * 1000
const MAX_DISPLAY_NODES = 200
const MAX_GRAPH_NODES = 5000
const MAX_GRAPH_EDGES = 200000
const graphQueryPattern = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

function fail(
  status: number,
  code: string,
  message: string,
  retryable = false,
): never {
  throw new PublicApiError(message, { code, status, retryable })
}

function nowIso(): string {
  return new Date().toISOString()
}

function snapshotInfo(family: string): { snapshot_id: string; expires_at: string } {
  return {
    snapshot_id: `mock-${family}-v${MOCK_DATA_VERSION}`,
    expires_at: new Date(Date.now() + SNAPSHOT_TTL_MS).toISOString(),
  }
}

function withoutCursor<T extends object & { cursor?: string }>(query: T): Record<string, unknown> {
  const copy: Record<string, unknown> = { ...query }
  delete copy.cursor
  return copy
}

function cursorOffset(cursor: string | undefined, pageSize: number): number {
  if (!cursor) return 0
  if (!/^\d+$/.test(cursor)) {
    fail(400, 'BAD_CURSOR', '查询游标格式无效，请从第一页重新检索。')
  }
  const offset = Number(cursor)
  if (!Number.isSafeInteger(offset) || offset % pageSize !== 0) {
    fail(400, 'BAD_CURSOR', '查询游标与当前页大小不匹配，请从第一页重新检索。')
  }
  return offset
}

function validatePageSize(pageSize: number | undefined): number {
  const effective = pageSize ?? DEFAULT_PAGE_SIZE
  if (!Number.isInteger(effective) || effective < 1 || effective > 50) {
    fail(422, 'INVALID_INPUT', '每页条数须为 1—50。')
  }
  return effective
}

function validateYearRange(yearFrom: number | undefined, yearTo: number | undefined): void {
  if (
    yearFrom !== undefined &&
    (!Number.isInteger(yearFrom) || yearFrom < 1000 || yearFrom > 9999)
  ) {
    fail(422, 'INVALID_INPUT', '起始年份须为 1000—9999 的整数。')
  }
  if (
    yearTo !== undefined &&
    (!Number.isInteger(yearTo) || yearTo < 1000 || yearTo > 9999)
  ) {
    fail(422, 'INVALID_INPUT', '结束年份须为 1000—9999 的整数。')
  }
  if (yearFrom !== undefined && yearTo !== undefined && yearFrom > yearTo) {
    fail(422, 'INVALID_INPUT', '起始年份不能晚于结束年份。')
  }
}

function validateIdList(ids: string[] | undefined, label: string): void {
  if (ids && ids.length > 20) fail(422, 'INVALID_INPUT', `${label}最多选择 20 项。`)
}

function validateScope(scope: DataScope | undefined): void {
  if (scope && !['real', 'simulated', 'mixed'].includes(scope)) {
    fail(422, 'INVALID_INPUT', '数据范围取值无效。')
  }
}

function validateSearchQuery(query: SearchQuery, expectedMode: 'achievement' | 'scholar'): void {
  if (query.mode !== expectedMode) {
    fail(
      422,
      'MODE_MISMATCH',
      expectedMode === 'scholar'
        ? '学者检索请求的 mode 必须为 scholar。'
        : '成果检索请求的 mode 必须为 achievement。',
    )
  }
  if (query.q !== undefined && query.q.length > 200) {
    fail(422, 'INVALID_INPUT', '关键词不能超过 200 个字符。')
  }
  validateYearRange(query.year_from, query.year_to)
  validateScope(query.data_scope)
  validateIdList(query.topic_ids, '领域')
  validateIdList(query.organization_ids, '机构')
  validatePageSize(query.page_size)
  if (query.types && query.types.length > 4) {
    fail(422, 'INVALID_INPUT', '成果类型最多选择 4 项。')
  }
  if (query.types && query.types.some((type) => !achievementTypeOrder.includes(type))) {
    fail(422, 'INVALID_INPUT', '成果类型取值无效。')
  }
  if (query.sort && !['relevance', 'time'].includes(query.sort)) {
    fail(422, 'INVALID_INPUT', '排序方式取值无效。')
  }
  if (query.organization_role) {
    if (query.types?.length !== 1) {
      fail(422, 'INVALID_INPUT', '指定机构角色时只能选择一种成果类型。')
    }
    if (!rolesForAchievementType(query.types[0]).includes(query.organization_role)) {
      fail(422, 'INVALID_INPUT', '机构角色与成果类型不相容。')
    }
  }
}

function normalizedText(value: string): string {
  return value.normalize('NFKC').toLocaleLowerCase('zh-CN')
}

function achievementSearchScore(achievement: MockAchievement, q: string): number {
  const needle = normalizedText(q.trim())
  if (!needle) return 0
  const item = achievement.public
  const title = normalizedText(item.title)
  const identifiers = Object.values(item.identifiers).map(normalizedText)
  const keywords = item.keywords.map(normalizedText)
  const authors = item.authors_display.map(normalizedText)
  const organizations = item.organization_relations.map((relation) => normalizedText(relation.name))
  const details = normalizedText(JSON.stringify(item.type_details))

  let score = 0
  if (identifiers.includes(needle)) score += 1000
  if (title === needle) score += 900
  if (title.includes(needle)) score += 160
  score += keywords.filter((keyword) => keyword === needle).length * 80
  score += keywords.filter((keyword) => keyword.includes(needle)).length * 24
  score += authors.filter((author) => author.includes(needle)).length * 18
  score += organizations.filter((organization) => organization.includes(needle)).length * 12
  if (details.includes(needle)) score += 6
  if (score > 0) return score

  const tokens = needle.split(/\s+/).filter(Boolean)
  if (tokens.length > 1) {
    const all = [title, details, ...keywords, ...authors, ...organizations].join(' ')
    if (tokens.every((token) => all.includes(token))) return tokens.length
  }
  return 0
}

function scholarSearchScore(scholar: MockScholar, q: string): number {
  const needle = normalizedText(q.trim())
  if (!needle) return 0
  const item = scholar.public
  const name = normalizedText(item.name)
  const aliases = item.aliases.map(normalizedText)
  const topics = mockTopicNames(item.topic_ids).map(normalizedText)
  const affiliations = scholar.affiliationLabels.map(normalizedText)
  const biographies = normalizedText(item.biography)
  let score = 0
  if (name === needle) score += 300
  if (aliases.includes(needle)) score += 260
  if (name.includes(needle)) score += 120
  score += aliases.filter((alias) => alias.includes(needle)).length * 70
  score += topics.filter((topic) => topic.includes(needle)).length * 20
  score += affiliations.filter((affiliation) => affiliation.includes(needle)).length * 16
  if (biographies.includes(needle)) score += 8
  return score
}

function achievementMatches(achievement: MockAchievement, query: SearchQuery): boolean {
  const item = achievement.public
  if (query.types?.length && !query.types.includes(item.type)) return false
  if (query.year_from !== undefined && (item.statistical_year === null || item.statistical_year < query.year_from)) {
    return false
  }
  if (query.year_to !== undefined && (item.statistical_year === null || item.statistical_year > query.year_to)) {
    return false
  }
  if (query.topic_ids?.length && !query.topic_ids.some((id) => achievement.topicIds.includes(id))) {
    return false
  }
  if (query.organization_ids?.length) {
    const role = query.organization_role ?? defaultOrganizationRole(item.type)
    const matched = item.organization_relations.some(
      (relation) => relation.role === role && relation.id !== null && query.organization_ids?.includes(relation.id),
    )
    if (!matched) return false
  }
  if (!mockScopeMatches(item.data_scope, query.data_scope)) return false
  if (query.q?.trim() && achievementSearchScore(achievement, query.q) === 0) return false
  return true
}

function scholarMatches(scholar: MockScholar, query: SearchQuery): boolean {
  const item = scholar.public
  const scopedAchievements = mockAchievementsForScholar(item.id).filter((achievement) =>
    mockScopeMatches(achievement.public.data_scope, query.data_scope),
  )
  if (query.types?.length || query.year_from !== undefined || query.year_to !== undefined) {
    if (!scopedAchievements.some((achievement) => {
      const achievementItem = achievement.public
      if (query.types?.length && !query.types.includes(achievementItem.type)) return false
      if (query.year_from !== undefined && (achievementItem.statistical_year === null || achievementItem.statistical_year < query.year_from)) {
        return false
      }
      if (query.year_to !== undefined && (achievementItem.statistical_year === null || achievementItem.statistical_year > query.year_to)) {
        return false
      }
      return true
    })) return false
  }
  if (scopedAchievements.length === 0 && mockAchievementsForScholar(item.id).length > 0) return false
  if (query.topic_ids?.length && !query.topic_ids.some((id) => item.topic_ids.includes(id))) return false
  if (query.organization_ids?.length && !query.organization_ids.some((id) => scholar.affiliationOrgIds.includes(id))) {
    return false
  }
  if (query.q?.trim() && scholarSearchScore(scholar, query.q) === 0) return false
  return true
}

function compareYearDesc(left: number | null, right: number | null): number {
  if (left === right) return 0
  if (left === null) return 1
  if (right === null) return -1
  return right - left
}

function achievementSort(
  left: MockAchievement,
  right: MockAchievement,
  sort: SortMode | undefined,
  q: string,
): number {
  if ((sort ?? 'relevance') === 'relevance' && q.trim()) {
    const score = achievementSearchScore(right, q) - achievementSearchScore(left, q)
    if (score !== 0) return score
  } else {
    const year = compareYearDesc(left.public.statistical_year, right.public.statistical_year)
    if (year !== 0) return year
  }
  return left.public.id.localeCompare(right.public.id)
}

function latestAchievementYear(scholar: MockScholar): number | null {
  const years = mockAchievementsForScholar(scholar.public.id)
    .map((achievement) => achievement.public.statistical_year)
    .filter((year): year is number => year !== null)
  return years.length ? Math.max(...years) : null
}

function scholarSort(left: MockScholar, right: MockScholar, sort: SortMode | undefined, q: string): number {
  if ((sort ?? 'relevance') === 'relevance' && q.trim()) {
    const score = scholarSearchScore(right, q) - scholarSearchScore(left, q)
    if (score !== 0) return score
  } else if (sort === 'time') {
    const year = compareYearDesc(latestAchievementYear(left), latestAchievementYear(right))
    if (year !== 0) return year
  }
  return left.public.id.localeCompare(right.public.id)
}

function countsForAchievements(items: MockAchievement[]): { real_count: number; simulated_count: number } {
  return {
    real_count: items.filter((item) => item.public.data_scope === 'real').length,
    simulated_count: items.filter((item) => item.public.data_scope === 'simulated').length,
  }
}

function countsForScholars(items: MockScholar[], scope: DataScope): { real_count: number; simulated_count: number } {
  return {
    real_count: items.filter((item) => mockScholarScopeBucket(item, scope) === 'real').length,
    simulated_count: items.filter((item) => mockScholarScopeBucket(item, scope) === 'simulated').length,
  }
}

function achievementSortExplanation(q: string, sort: SortMode | undefined): Record<string, unknown> {
  if ((sort ?? 'relevance') === 'relevance' && q.trim()) {
    return {
      mode: 'relevance',
      rule: '先做精确 DOI / 题名置顶，再按题名、摘要、关键词、作者与机构字段加权相关性排序',
      fields: ['题名', '摘要', '关键词', '作者', '机构'],
      tie_breaker: '平台 UUID 规范小写字符串升序',
    }
  }
  return {
    mode: sort ?? 'relevance',
    rule: '空查询浏览或年份优先时，按统计年份降序；未知年份置后',
    tie_breaker: '平台 UUID 规范小写字符串升序',
  }
}

function scholarSortExplanation(q: string, sort: SortMode | undefined): Record<string, unknown> {
  if ((sort ?? 'relevance') === 'relevance' && q.trim()) {
    return {
      mode: 'relevance',
      rule: '姓名、别名精确匹配优先，其次姓名/别名包含、领域与机构文本匹配',
      tie_breaker: '平台 UUID 规范小写字符串升序',
    }
  }
  return {
    mode: sort ?? 'relevance',
    rule: '学者浏览按代表成果最近统计年份降序，同年按平台 UUID 升序',
    tie_breaker: '平台 UUID 规范小写字符串升序',
  }
}

function removeOneForVisibility<T>(items: T[], offset: number): { items: T[]; removed: number } {
  if (offset <= 0 || items.length === 0) return { items, removed: 0 }
  const visible = [...items]
  visible.pop()
  return { items: visible, removed: 1 }
}

export function mockSearchAchievements(query: SearchQuery): AchievementSearchResult {
  validateSearchQuery(query, 'achievement')
  const pageSize = validatePageSize(query.page_size)
  const offset = cursorOffset(query.cursor, pageSize)
  const q = query.q ?? ''
  const sort = query.sort ?? 'relevance'
  const matched = mockAchievements
    .filter((achievement) => achievementMatches(achievement, query))
    .sort((left, right) => achievementSort(left, right, sort, q))
  const page = matched.slice(offset, offset + pageSize)
  const nextCursor = offset + pageSize < matched.length ? String(offset + pageSize) : null
  const { items, removed } = removeOneForVisibility(page, offset)
  const counts = countsForAchievements(matched)
  return {
    results: items.map((achievement) => mockAchievementSummary(achievement)),
    total: matched.length,
    page_size: pageSize,
    ...snapshotInfo('achievement-search'),
    next_cursor: nextCursor,
    applied_filters: withoutCursor(query),
    sort_explanation: achievementSortExplanation(q, sort),
    data_scope: query.data_scope ?? 'real',
    data_version: MOCK_DATA_VERSION,
    real_count: counts.real_count,
    simulated_count: counts.simulated_count,
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    visibility_adjusted: removed > 0,
    removed_in_page: removed,
  }
}

export function mockSearchScholars(query: SearchQuery): ScholarSearchResult {
  validateSearchQuery(query, 'scholar')
  const pageSize = validatePageSize(query.page_size)
  const offset = cursorOffset(query.cursor, pageSize)
  const q = query.q ?? ''
  const sort = query.sort ?? 'relevance'
  const scope = query.data_scope ?? 'real'
  const matched = mockScholars
    .filter((scholar) => scholarMatches(scholar, query))
    .sort((left, right) => scholarSort(left, right, sort, q))
  const page = matched.slice(offset, offset + pageSize)
  const nextCursor = offset + pageSize < matched.length ? String(offset + pageSize) : null
  const { items, removed } = removeOneForVisibility(page, offset)
  const counts = countsForScholars(matched, scope)
  return {
    results: items.map((scholar) => mockScholarSummary(scholar, scope)),
    total: matched.length,
    page_size: pageSize,
    ...snapshotInfo('scholar-search'),
    next_cursor: nextCursor,
    applied_filters: withoutCursor(query),
    sort_explanation: scholarSortExplanation(q, sort),
    data_scope: scope,
    data_version: MOCK_DATA_VERSION,
    real_count: counts.real_count,
    simulated_count: counts.simulated_count,
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    visibility_adjusted: removed > 0,
    removed_in_page: removed,
  }
}

export function mockSearchScholarAchievements(
  scholarId: string,
  query: SearchQuery,
): AchievementSearchResult {
  validateSearchQuery(query, 'achievement')
  const scholar = mockScholars.find((item) => item.public.id === scholarId)
  if (!scholar) fail(404, 'HIDDEN_OR_MISSING', '该学者公开门户不可见或不存在。')
  const pageSize = validatePageSize(query.page_size)
  const offset = cursorOffset(query.cursor, pageSize)
  const q = query.q ?? ''
  const sort = query.sort ?? 'relevance'
  const matched = mockAchievementsForScholar(scholarId)
    .filter((achievement) => achievementMatches(achievement, query))
    .sort((left, right) => achievementSort(left, right, sort, q))
  const page = matched.slice(offset, offset + pageSize)
  const nextCursor = offset + pageSize < matched.length ? String(offset + pageSize) : null
  const { items, removed } = removeOneForVisibility(page, offset)
  const counts = countsForAchievements(matched)
  return {
    results: items.map((achievement) => mockAchievementSummary(achievement)),
    total: matched.length,
    page_size: pageSize,
    ...snapshotInfo(`scholar-${scholarId}-search`),
    next_cursor: nextCursor,
    applied_filters: withoutCursor(query),
    sort_explanation: achievementSortExplanation(q, sort),
    data_scope: query.data_scope ?? 'real',
    data_version: MOCK_DATA_VERSION,
    real_count: counts.real_count,
    simulated_count: counts.simulated_count,
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    visibility_adjusted: removed > 0,
    removed_in_page: removed,
  }
}

function validateDataScope(scope: DataScope | undefined): DataScope {
  validateScope(scope)
  return scope ?? 'real'
}

export function mockGetAchievement(
  achievementId: string,
  dataScope: DataScope,
): AchievementDetailResponse {
  validateScope(dataScope)
  if (achievementId === mockRedirectIds.mergedWork) {
    return {
      kind: 'merged',
      achievement: null,
      replacement_ids: [mockAchievementIds.paperRanking],
      public_message: '该成果已合并到规范实体，请查看更正后的成果。',
    }
  }
  if (achievementId === mockRedirectIds.splitWork) {
    return {
      kind: 'split',
      achievement: null,
      replacement_ids: [mockAchievementIds.paperCoauthor, mockAchievementIds.paperRanking],
      public_message: '该成果已拆分为多个规范实体，请查看拆分后的成果。',
    }
  }
  const achievement = mockAchievementById.get(achievementId)
  if (!achievement || !mockScopeMatches(achievement.public.data_scope, dataScope)) {
    fail(404, 'HIDDEN_OR_MISSING', '该成果已下架或不存在。')
  }
  return {
    kind: 'detail',
    achievement: achievement.public,
    replacement_ids: [],
    public_message: null,
  }
}

export function mockGetScholar(scholarId: string, dataScope: DataScope): ScholarDetailResponse {
  validateScope(dataScope)
  if (scholarId === mockRedirectIds.mergedScholar) {
    return {
      kind: 'merged',
      scholar: null,
      replacement_ids: [mockScholarIds.lin],
      public_message: '该学者门户已合并至规范学者实体，请查看保留的门户。',
    }
  }
  const scholar = mockScholars.find((item) => item.public.id === scholarId)
  if (!scholar) fail(404, 'HIDDEN_OR_MISSING', '该学者公开门户不可见或不存在。')
  const achievements = mockAchievementsForScholar(scholarId)
  const hasScoped = achievements.some((achievement) =>
    mockScopeMatches(achievement.public.data_scope, dataScope),
  )
  if (achievements.length > 0 && !hasScoped) {
    fail(404, 'HIDDEN_OR_MISSING', '该学者公开门户不可见或不存在。')
  }
  return {
    kind: 'detail',
    scholar: scholar.public,
    replacement_ids: [],
    public_message: null,
  }
}

function validateStatisticsQuery(query: StatisticsQuery): {
  pageSize: number
  scope: DataScope
  organizationRole: OrganizationRole
} {
  validateYearRange(query.year_from, query.year_to)
  validateScope(query.data_scope)
  validateIdList(query.topic_ids, '领域')
  validateIdList(query.organization_ids, '机构')
  if (!['institution_ranking', 'topic_distribution', 'keyword_trend'].includes(query.statistic)) {
    fail(422, 'INVALID_INPUT', '统计指标取值无效。')
  }
  if (query.type && !achievementTypeOrder.includes(query.type)) {
    fail(422, 'INVALID_INPUT', '成果类型取值无效。')
  }
  const type = query.type ?? 'paper'
  const organizationRole = query.institution_role ?? defaultOrganizationRole(type)
  if (!rolesForAchievementType(type).includes(organizationRole)) {
    fail(422, 'INVALID_INPUT', '机构角色与成果类型不相容。')
  }
  if (query.institution_role && !rolesForAchievementType(type).includes(query.institution_role)) {
    fail(422, 'INVALID_INPUT', '机构角色与成果类型不相容。')
  }
  if (query.system && !['topic', 'moe-2022'].includes(query.system)) {
    fail(422, 'INVALID_INPUT', '分类体系取值无效。')
  }
  if (query.system_version && !query.system_version.trim()) {
    fail(422, 'INVALID_INPUT', '分类体系版本不能为空。')
  }
  return {
    pageSize: validatePageSize(query.top_n),
    scope: validateDataScope(query.data_scope),
    organizationRole,
  }
}

function statisticsAchievements(
  query: StatisticsQuery,
  role: OrganizationRole,
): MockAchievement[] {
  const type = query.type ?? 'paper'
  const scope = query.data_scope ?? 'real'
  return mockAchievements.filter((achievement) => {
    const item = achievement.public
    if (item.type !== type) return false
    if (!mockScopeMatches(item.data_scope, scope)) return false
    if (query.year_from !== undefined && (item.statistical_year === null || item.statistical_year < query.year_from)) {
      return false
    }
    if (query.year_to !== undefined && (item.statistical_year === null || item.statistical_year > query.year_to)) {
      return false
    }
    if (query.topic_ids?.length && !query.topic_ids.some((id) => achievement.topicIds.includes(id))) {
      return false
    }
    if (query.organization_ids?.length) {
      const matched = item.organization_relations.some(
        (relation) => relation.role === role && relation.id !== null && query.organization_ids?.includes(relation.id),
      )
      if (!matched) return false
    }
    return true
  })
}

function statisticsBase(
  query: StatisticsQuery,
  filtered: MockAchievement[],
  role: OrganizationRole,
): Omit<StatisticsResult, 'rows' | 'has_more'> {
  const scope = query.data_scope ?? 'real'
  const counts = countsForAchievements(filtered)
  const keywordCoverage = query.statistic === 'keyword_trend'
    ? mockKeywordCoverage(filtered.map((item) => item.public.keywords))
    : null
  return {
    statistic: query.statistic,
    total_achievements: filtered.length,
    real_count: counts.real_count,
    simulated_count: counts.simulated_count,
    unknown_year_count: filtered.filter((item) => item.public.statistical_year === null).length,
    unknown_organization_count: filtered.filter((item) =>
      !item.public.organization_relations.some((relation) => relation.role === role),
    ).length,
    keyword_coverage: keywordCoverage,
    filters: withoutCursor(query),
    data_scope: scope,
    data_version: MOCK_DATA_VERSION,
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    affected_partitions_rebuilt_at: nowIso(),
  }
}

function statisticsInstitutionRows(
  filtered: MockAchievement[],
  role: OrganizationRole,
  topN: number,
): { rows: StatisticsRow[]; hasMore: boolean } {
  const counts = new Map<string, { name: string; count: number }>()
  for (const achievement of filtered) {
    const seen = new Set<string>()
    for (const relation of achievement.public.organization_relations) {
      if (relation.role !== role || relation.id === null || seen.has(relation.id)) continue
      seen.add(relation.id)
      const current = counts.get(relation.id)
      if (current) current.count += 1
      else counts.set(relation.id, { name: relation.name, count: 1 })
    }
  }
  const ordered = [...counts.entries()]
    .map(([organizationId, value]) => ({ organizationId, ...value }))
    .sort((left, right) => right.count - left.count || left.organizationId.localeCompare(right.organizationId))
  let previousCount: number | null = null
  let previousRank = 0
  const allRows: StatisticsRow[] = ordered.map((row, index) => {
    const rank = previousCount === row.count ? previousRank : index + 1
    previousCount = row.count
    previousRank = rank
    return {
      kind: 'institution_ranking',
      organization_id: row.organizationId,
      name: row.name,
      role,
      count: row.count,
      rank,
    }
  })
  return { rows: allRows.slice(0, topN), hasMore: allRows.length > topN }
}

function statisticsTopicRows(
  filtered: MockAchievement[],
  query: StatisticsQuery,
  topN: number,
): { rows: StatisticsRow[]; hasMore: boolean } {
  const system = (query.system ?? 'topic') as TopicSystem
  const systemVersion = query.system_version ?? topicSystemVersions[system]
  const counts = new Map<string, { id: string | null; name: string; count: number }>()
  let unclassified = 0
  for (const achievement of filtered) {
    const seen = new Set<string>()
    let found = false
    for (const classification of achievement.public.classifications) {
      if (classification.system !== system || classification.version !== systemVersion) continue
      found = true
      const key = `${classification.code}|${classification.name}`
      if (seen.has(key)) continue
      seen.add(key)
      const topic = mockTopicCatalog.find(
        (item) =>
          item.system === system &&
          item.systemVersion === systemVersion &&
          item.code === classification.code,
      )
      const current = counts.get(key)
      if (current) current.count += 1
      else counts.set(key, { id: topic?.id ?? null, name: classification.name, count: 1 })
    }
    if (!found) unclassified += 1
  }
  const ordered = [...counts.values()].sort(
    (left, right) => right.count - left.count || left.name.localeCompare(right.name),
  )
  type TopicRow = Extract<StatisticsRow, { kind: 'topic_distribution' }>
  const rows: TopicRow[] = ordered.map((row) => ({
    kind: 'topic_distribution',
    topic_id: row.id,
    name: row.name,
    system,
    system_version: systemVersion,
    count: row.count,
  }))
  if (unclassified > 0) {
    rows.push({
      kind: 'topic_distribution',
      topic_id: null,
      name: '未分类',
      system,
      system_version: systemVersion,
      count: unclassified,
    })
  }
  rows.sort((left, right) => right.count - left.count || left.name.localeCompare(right.name))
  return { rows: rows.slice(0, topN), hasMore: rows.length > topN }
}

function statisticsKeywordRows(
  filtered: MockAchievement[],
  topN: number,
): { rows: StatisticsRow[]; hasMore: boolean } {
  const byYear = new Map<number, { total: number; covered: number; keywords: Map<string, number> }>()
  for (const achievement of filtered) {
    const year = achievement.public.statistical_year
    if (year === null) continue
    let bucket = byYear.get(year)
    if (!bucket) {
      bucket = { total: 0, covered: 0, keywords: new Map() }
      byYear.set(year, bucket)
    }
    bucket.total += 1
    const keywords = [...new Set(achievement.public.keywords)]
    if (keywords.length) bucket.covered += 1
    for (const keyword of keywords) {
      bucket.keywords.set(keyword, (bucket.keywords.get(keyword) ?? 0) + 1)
    }
  }
  const rows: StatisticsRow[] = []
  let hasMore = false
  const years = [...byYear.keys()].sort((left, right) => left - right)
  for (const year of years) {
    const bucket = byYear.get(year)!
    const coverage = bucket.total > 0 ? bucket.covered / bucket.total : null
    const ordered = [...bucket.keywords.entries()].sort(
      (left, right) => right[1] - left[1] || left[0].localeCompare(right[0]),
    )
    if (ordered.length > topN) hasMore = true
    let previousCount: number | null = null
    let previousRank = 0
    ordered.slice(0, topN).forEach(([keyword, count], index) => {
      const rank = previousCount === count ? previousRank : index + 1
      previousCount = count
      previousRank = rank
      rows.push({
        kind: 'keyword_trend',
        keyword,
        year,
        count,
        year_total: bucket.total,
        keyword_coverage: coverage ?? 0,
        rank,
      })
    })
  }
  return { rows, hasMore }
}

export function mockGetStatistics(query: StatisticsQuery): StatisticsResult {
  const { pageSize: topN, organizationRole } = validateStatisticsQuery(query)
  const filtered = statisticsAchievements(query, organizationRole)
  const base = statisticsBase(query, filtered, organizationRole)
  if (query.statistic === 'institution_ranking') {
    const { rows, hasMore } = statisticsInstitutionRows(filtered, organizationRole, topN)
    return { ...base, rows, has_more: hasMore }
  }
  if (query.statistic === 'topic_distribution') {
    const { rows, hasMore } = statisticsTopicRows(filtered, query, topN)
    return { ...base, rows, has_more: hasMore }
  }
  const { rows, hasMore } = statisticsKeywordRows(filtered, topN)
  return { ...base, rows, has_more: hasMore }
}

type GraphBuild = {
  nodes: GraphNode[]
  edges: GraphEdge[]
  edgePapers: Map<string, MockAchievement[]>
  papers: MockAchievement[]
}

function pairKey(left: string, right: string): string {
  return left.localeCompare(right) <= 0 ? `${left}|${right}` : `${right}|${left}`
}

function validateGraphQuery(query: GraphQuery): DataScope {
  validateYearRange(query.year_from, query.year_to)
  validateScope(query.data_scope)
  validateIdList(query.topic_ids, '领域')
  validateIdList(query.organization_ids, '机构')
  return validateDataScope(query.data_scope)
}

function graphPapers(query: GraphQuery): MockAchievement[] {
  const scope = query.data_scope ?? 'real'
  return mockAchievements.filter((achievement) => {
    const item = achievement.public
    if (item.type !== 'paper') return false
    if (!mockScopeMatches(item.data_scope, scope)) return false
    if (query.year_from !== undefined && (item.statistical_year === null || item.statistical_year < query.year_from)) {
      return false
    }
    if (query.year_to !== undefined && (item.statistical_year === null || item.statistical_year > query.year_to)) {
      return false
    }
    if (query.topic_ids?.length && !query.topic_ids.some((id) => achievement.topicIds.includes(id))) {
      return false
    }
    if (query.organization_ids?.length) {
      const matched = item.organization_relations.some(
        (relation) =>
          relation.role === 'affiliation' &&
          relation.id !== null &&
          query.organization_ids?.includes(relation.id),
      )
      if (!matched) return false
    }
    return true
  })
}

function buildGraph(papers: MockAchievement[]): GraphBuild {
  type NodeStat = { id: string; name: string; neighbors: Set<string> }
  const nodes = new Map<string, NodeStat>()
  const edges = new Map<string, { sourceId: string; targetId: string; papers: MockAchievement[] }>()
  for (const paper of papers) {
    const authors = [...new Set(paper.confirmedScholarIds)]
    for (const author of authors) {
      if (!nodes.has(author)) {
        nodes.set(author, { id: author, name: mockScholarName(author), neighbors: new Set() })
      }
    }
    for (let first = 0; first < authors.length; first += 1) {
      for (let second = first + 1; second < authors.length; second += 1) {
        const left = authors[first]
        const right = authors[second]
        if (left === right) continue
        const key = pairKey(left, right)
        let edge = edges.get(key)
        if (!edge) {
          edge = { sourceId: left, targetId: right, papers: [] }
          edges.set(key, edge)
        }
        edge.papers.push(paper)
        nodes.get(left)?.neighbors.add(right)
        nodes.get(right)?.neighbors.add(left)
      }
    }
  }
  const graphNodes: GraphNode[] = [...nodes.values()]
    .map((node) => ({ id: node.id, name: node.name, degree: node.neighbors.size }))
    .sort((left, right) => right.degree - left.degree || left.id.localeCompare(right.id))
  const graphEdges: GraphEdge[] = [...edges.entries()]
    .map(([key, edge]) => ({
      source_id: edge.sourceId,
      target_id: edge.targetId,
      weight: edge.papers.length,
      key,
    }))
    .sort((left, right) => left.key.localeCompare(right.key))
    .map(({ key: _key, ...edge }) => edge)
  const edgePapers = new Map<string, MockAchievement[]>()
  for (const [key, edge] of edges) edgePapers.set(key, edge.papers)
  return { nodes: graphNodes, edges: graphEdges, edgePapers, papers }
}

function graphDisplay(
  graph: GraphBuild,
  priorityIds: string[] = [],
): {
  nodes: GraphNode[]
  edges: GraphEdge[]
  displayTruncated: boolean
} {
  const byId = new Map(graph.nodes.map((node) => [node.id, node]))
  const priority = [...new Set(priorityIds)].filter((id) => byId.has(id))
  const prioritySet = new Set(priority)
  const rest = graph.nodes
    .filter((node) => !prioritySet.has(node.id))
    .sort((left, right) => right.degree - left.degree || left.id.localeCompare(right.id))
  const selectedIdsList = [...priority, ...rest.map((node) => node.id)].slice(0, MAX_DISPLAY_NODES)
  const selectedIds = new Set(selectedIdsList)
  // 契约要求先放最短路径上的节点，再按度数/UUID 补齐，不能只把路径节点“选进来”。
  const nodes = selectedIdsList
    .map((id) => byId.get(id))
    .filter((node): node is GraphNode => Boolean(node))
  const edges = graph.edges.filter(
    (edge) => selectedIds.has(edge.source_id) && selectedIds.has(edge.target_id),
  )
  return {
    nodes,
    edges,
    displayTruncated: graph.nodes.length > nodes.length || graph.edges.length > edges.length,
  }
}

function graphCounts(papers: MockAchievement[], scope: DataScope): {
  real_count: number
  simulated_count: number
} {
  const filtered = papers.filter((paper) => mockScopeMatches(paper.public.data_scope, scope))
  return {
    real_count: filtered.filter((paper) => paper.public.data_scope === 'real').length,
    simulated_count: filtered.filter((paper) => paper.public.data_scope === 'simulated').length,
  }
}

function graphResult(
  graph: GraphBuild,
  query: GraphQuery,
): GraphResult {
  const display = graphDisplay(graph)
  const scope = query.data_scope ?? 'real'
  const counts = graphCounts(graph.papers, scope)
  return {
    nodes: display.nodes,
    edges: display.edges,
    total_nodes: graph.nodes.length,
    total_edges: graph.edges.length,
    display_truncated: display.displayTruncated,
    data_version: MOCK_DATA_VERSION,
    filters: withoutCursor(query),
    data_scope: scope,
    ...counts,
    ...snapshotInfo('collaboration-graph'),
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    affected_partitions_rebuilt_at: nowIso(),
  }
}

function validateGraphSize(graph: GraphBuild): void {
  if (graph.nodes.length > MAX_GRAPH_NODES || graph.edges.length > MAX_GRAPH_EDGES) {
    fail(422, 'RANGE_TOO_LARGE', '筛选范围内的合作网络规模过大，请缩小年份、领域或机构范围。')
  }
}

let latestGraphQuery: GraphQuery = { data_scope: 'real' }

export function mockGetCollaborationGraph(query: GraphQuery): GraphResult {
  validateGraphQuery(query)
  latestGraphQuery = { ...query }
  const papers = graphPapers(query)
  const graph = buildGraph(papers)
  validateGraphSize(graph)
  return graphResult(graph, query)
}

function shortestPath(
  sourceId: string,
  targetId: string,
  graph: GraphBuild,
): string[] | null {
  if (sourceId === targetId) return [sourceId]
  const adjacency = new Map<string, string[]>()
  for (const node of graph.nodes) adjacency.set(node.id, [])
  for (const edge of graph.edges) {
    adjacency.get(edge.source_id)?.push(edge.target_id)
    adjacency.get(edge.target_id)?.push(edge.source_id)
  }
  for (const neighbors of adjacency.values()) neighbors.sort((left, right) => left.localeCompare(right))
  const queue: string[] = [sourceId]
  const parent = new Map<string, string | null>([[sourceId, null]])
  let head = 0
  while (head < queue.length) {
    const current = queue[head]
    head += 1
    if (current === targetId) break
    for (const neighbor of adjacency.get(current) ?? []) {
      if (parent.has(neighbor)) continue
      parent.set(neighbor, current)
      queue.push(neighbor)
    }
  }
  if (!parent.has(targetId)) return null
  const path: string[] = []
  let cursor: string | null = targetId
  while (cursor !== null) {
    path.push(cursor)
    cursor = parent.get(cursor) ?? null
  }
  path.reverse()
  return path
}

export function mockGetShortestPath(
  sourceScholarId: string,
  targetScholarId: string,
  query: GraphQuery,
): PathResult {
  validateGraphQuery(query)
  latestGraphQuery = { ...query }
  if (!graphQueryPattern.test(sourceScholarId) || !graphQueryPattern.test(targetScholarId)) {
    fail(422, 'INVALID_INPUT', '起止学者标识格式无效。')
  }
  const papers = graphPapers(query)
  const graph = buildGraph(papers)
  validateGraphSize(graph)
  const nodeIds = new Set(graph.nodes.map((node) => node.id))
  if (!nodeIds.has(sourceScholarId) || !nodeIds.has(targetScholarId)) {
    fail(422, 'ENDPOINT_OUTSIDE_SCOPE', '所选学者不在当前筛选范围内的合作网络中。')
  }
  const path = shortestPath(sourceScholarId, targetScholarId, graph)
  const found = path !== null
  const ordered = path ?? []
  const edgeByKey = new Map(graph.edges.map((edge) => [pairKey(edge.source_id, edge.target_id), edge]))
  const pathEdges: PathEdge[] = []
  for (let index = 0; index + 1 < ordered.length; index += 1) {
    const edge = edgeByKey.get(pairKey(ordered[index], ordered[index + 1]))
    if (!edge) {
      fail(409, 'STATE_CONFLICT', '最短路径与合作网络快照不一致，请重新查询。')
    }
    pathEdges.push({
      source_id: ordered[index],
      target_id: ordered[index + 1],
      evidence_total: edge.weight,
    })
  }
  const scope = query.data_scope ?? 'real'
  const counts = graphCounts(papers, scope)
  const graphOmitted = found && ordered.length > MAX_DISPLAY_NODES
  const display = found
    ? graphDisplay(graph, ordered)
    : graphDisplay(graph)
  const displayGraph: GraphResult | null = graphOmitted
    ? null
    : {
        nodes: display.nodes,
        edges: display.edges,
        total_nodes: graph.nodes.length,
        total_edges: graph.edges.length,
        display_truncated: display.displayTruncated,
        data_version: MOCK_DATA_VERSION,
        filters: withoutCursor(query),
        data_scope: scope,
        ...counts,
        ...snapshotInfo('collaboration-path'),
        generated_at: nowIso(),
        cutoff_at: MOCK_CUTOFF_AT,
        affected_partitions_rebuilt_at: nowIso(),
      }
  return {
    found,
    ordered_scholar_ids: ordered,
    edges: pathEdges,
    hops: found ? Math.max(ordered.length - 1, 0) : null,
    graph_omitted: graphOmitted,
    display_graph: displayGraph,
    data_version: MOCK_DATA_VERSION,
    public_visibility_version: MOCK_DATA_VERSION,
    data_scope: scope,
    ...counts,
    ...snapshotInfo('collaboration-path'),
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
  }
}

function edgePaperMatch(paper: MockAchievement, sourceId: string, targetId: string): boolean {
  return paper.confirmedScholarIds.includes(sourceId) && paper.confirmedScholarIds.includes(targetId)
}

export function mockGetEdgeEvidence(
  sourceScholarId: string,
  targetScholarId: string,
  dataVersion: string,
  pageSizeInput = 20,
  cursor?: string | null,
): AchievementPage {
  if (!dataVersion) fail(422, 'INVALID_INPUT', '边证据请求缺少数据版本。')
  const pageSize = validatePageSize(pageSizeInput)
  const offset = cursorOffset(cursor ?? undefined, pageSize)
  const papers = graphPapers(latestGraphQuery)
    .filter((paper) => edgePaperMatch(paper, sourceScholarId, targetScholarId))
    .sort((left, right) => {
      const year = compareYearDesc(left.public.statistical_year, right.public.statistical_year)
      return year !== 0 ? year : left.public.id.localeCompare(right.public.id)
    })
  const page = papers.slice(offset, offset + pageSize)
  const nextCursor = offset + pageSize < papers.length ? String(offset + pageSize) : null
  const scope = latestGraphQuery.data_scope ?? 'real'
  const counts = graphCounts(papers, scope)
  return {
    items: page.map((paper) => paper.public),
    next_cursor: nextCursor,
    page_size: pageSize,
    total: papers.length,
    data_scope: scope,
    ...counts,
    data_version: MOCK_DATA_VERSION,
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    visibility_adjusted: false,
    removed_in_page: 0,
  }
}

export function mockListTopics(system: TopicSystem, systemVersion: string): TopicPage {
  if (!['topic', 'moe-2022'].includes(system)) {
    fail(422, 'UNKNOWN_SYSTEM', `未知的分类体系 ${system}。`)
  }
  if (systemVersion !== topicSystemVersions[system]) {
    fail(422, 'UNKNOWN_SYSTEM', `分类体系 ${topicSystemLabels[system]} 的版本 ${systemVersion} 无效。`)
  }
  const items = mockTopicCatalog
    .filter((topic) => topic.system === system && topic.systemVersion === systemVersion)
    .map((topic) => ({
      id: topic.id,
      system: topic.system,
      system_version: topic.systemVersion,
      code: topic.code,
      name: topic.name,
      parent_id: topic.parentId,
      active: topic.active,
      version: topic.version,
    }))
  return {
    items,
    next_cursor: null,
    page_size: items.length,
    total: items.length,
  }
}

export function mockSearchOrganizations(
  q = '',
  pageSizeInput = 20,
  cursor?: string | null,
): OrganizationPage {
  if (q.length > 200) fail(422, 'INVALID_INPUT', '机构检索关键词不能超过 200 个字符。')
  const pageSize = validatePageSize(pageSizeInput)
  const offset = cursorOffset(cursor ?? undefined, pageSize)
  const needle = normalizedText(q.trim())
  const matched = mockOrganizations.filter((organization) =>
    normalizedText(organization.name).includes(needle),
  )
  const page = matched.slice(offset, offset + pageSize)
  return {
    items: page.map((organization) => ({
      id: organization.id,
      name: organization.name,
      source_mappings: organization.sourceMappings,
      version: organization.version,
    })),
    next_cursor: offset + pageSize < matched.length ? String(offset + pageSize) : null,
    page_size: pageSize,
    total: matched.length,
  }
}

export function mockGetCollaborationOverview(params?: {
  org_id?: string
  topic_id?: string
  year_from?: number
  year_to?: number
}): Schema['Resp_CollaborationOverview'] {
  const query: GraphQuery = {
    data_scope: 'real',
    year_from: params?.year_from,
    year_to: params?.year_to,
    topic_ids: params?.topic_id ? [params.topic_id] : undefined,
    organization_ids: params?.org_id ? [params.org_id] : undefined,
  }
  validateGraphQuery(query)
  latestGraphQuery = { ...query }
  const papers = graphPapers(query)
  const graph = buildGraph(papers)
  validateGraphSize(graph)

  const paperCountByScholar = new Map<string, number>()
  for (const paper of papers) {
    for (const scholarId of new Set(paper.confirmedScholarIds)) {
      paperCountByScholar.set(scholarId, (paperCountByScholar.get(scholarId) ?? 0) + 1)
    }
  }

  const selectedNodes = [...graph.nodes]
    .sort((left, right) => {
      if (right.degree !== left.degree) return right.degree - left.degree
      const pcDiff = (paperCountByScholar.get(right.id) ?? 0) - (paperCountByScholar.get(left.id) ?? 0)
      if (pcDiff !== 0) return pcDiff
      return left.id.localeCompare(right.id)
    })
    .slice(0, MAX_DISPLAY_NODES)
  const selectedIds = new Set(selectedNodes.map((node) => node.id))
  const edges = graph.edges.filter(
    (edge) => selectedIds.has(edge.source_id) && selectedIds.has(edge.target_id),
  )

  return {
    selection: 'representative_clusters',
    nodes: selectedNodes.map((node) => ({
      id: node.id,
      name: node.name,
      affiliation: mockScholarAffiliation(node.id),
      degree: node.degree,
      paper_count: paperCountByScholar.get(node.id) ?? 0,
    })),
    edges: edges.map((edge) => ({
      source_id: edge.source_id,
      target_id: edge.target_id,
      weight: edge.weight,
    })),
    displayed_nodes: selectedNodes.length,
    displayed_edges: edges.length,
    eligible_scholar_count: graph.nodes.length,
    filters: {
      org_id: params?.org_id ?? null,
      topic_id: params?.topic_id ?? null,
      year_from: params?.year_from ?? null,
      year_to: params?.year_to ?? null,
    },
    data_scope: 'real',
    real_count: papers.length,
    simulated_count: 0,
    data_version: MOCK_DATA_VERSION,
    ...snapshotInfo('collaboration-overview'),
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
  }
}

export function mockGetScholarCollaboration(
  scholarId: string,
  params?: {
    year_from?: number
    year_to?: number
    topic_id?: string
    org_id?: string
    limit?: number
  },
): ScholarCollaborationGraph {
  const scholar = mockScholarById.get(scholarId)
  if (!scholar) {
    fail(404, 'HIDDEN_OR_MISSING', '该学者公开门户不可见或不存在。')
  }
  const limit = params?.limit ?? 50
  if (!Number.isInteger(limit) || limit < 1 || limit > 200) {
    fail(422, 'INVALID_INPUT', '合作者数量上限须为 1—200 的整数。')
  }
  const query: GraphQuery = {
    data_scope: 'real',
    year_from: params?.year_from,
    year_to: params?.year_to,
    topic_ids: params?.topic_id ? [params.topic_id] : undefined,
    organization_ids: params?.org_id ? [params.org_id] : undefined,
  }
  validateGraphQuery(query)
  latestGraphQuery = { ...query }
  const papers = graphPapers(query)
  const graph = buildGraph(papers)
  const centerPapers = papers.filter((paper) => paper.confirmedScholarIds.includes(scholarId))

  const collabStats = new Map<
    string,
    { count: number; latestYear: number | null; papers: MockAchievement[] }
  >()
  for (const paper of centerPapers) {
    const year = paper.public.statistical_year
    for (const coauthorId of new Set(paper.confirmedScholarIds)) {
      if (coauthorId === scholarId) continue
      const current = collabStats.get(coauthorId)
      if (!current) {
        collabStats.set(coauthorId, { count: 1, latestYear: year, papers: [paper] })
      } else {
        current.count += 1
        if (year !== null && (current.latestYear === null || year > current.latestYear)) {
          current.latestYear = year
        }
        current.papers.push(paper)
      }
    }
  }

  const collaborators = [...collabStats.entries()]
    .map(([id, stat]) => {
      const sortedSamples = [...stat.papers].sort((left, right) => {
        const yearDiff = compareYearDesc(left.public.statistical_year, right.public.statistical_year)
        return yearDiff !== 0 ? yearDiff : left.public.id.localeCompare(right.public.id)
      })
      return {
        scholar_id: id,
        name: mockScholarName(id),
        affiliation: mockScholarAffiliation(id),
        collaboration_count: stat.count,
        latest_year: stat.latestYear,
        sample_achievement_ids: sortedSamples.slice(0, 5).map((paper) => paper.public.id),
      }
    })
    .sort((left, right) => {
      if (right.collaboration_count !== left.collaboration_count) {
        return right.collaboration_count - left.collaboration_count
      }
      const yearDiff = compareYearDesc(left.latest_year, right.latest_year)
      if (yearDiff !== 0) return yearDiff
      return left.scholar_id.localeCompare(right.scholar_id)
    })
    .slice(0, limit)

  const selectedIds = new Set<string>([scholarId, ...collaborators.map((c) => c.scholar_id)])
  const nodes = [
    { id: scholarId, name: scholar.public.name },
    ...collaborators.map((c) => ({ id: c.scholar_id, name: c.name })),
  ]
  const edges = graph.edges
    .filter((edge) => selectedIds.has(edge.source_id) && selectedIds.has(edge.target_id))
    .map((edge) => ({
      source_id: edge.source_id,
      target_id: edge.target_id,
      weight: edge.weight,
    }))

  return {
    center_scholar: {
      scholar_id: scholarId,
      name: scholar.public.name,
      affiliation: mockScholarAffiliation(scholarId),
    },
    collaborators,
    nodes,
    edges,
    stats_version: MOCK_DATA_VERSION,
    data_version: MOCK_DATA_VERSION,
    ...snapshotInfo(`scholar-collaboration-${scholarId}`),
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    data_scope: 'real',
    real_count: centerPapers.length,
    simulated_count: 0,
  }
}

export function mockFindDirectCollaborationPath(body: {
  from_scholar_id: string
  to_scholar_id: string
  year_from?: number | null
  year_to?: number | null
  topic_id?: string | null
  org_id?: string | null
  max_hops?: number | null
}): Schema['Resp_DirectCollaborationPath'] {
  if (!graphQueryPattern.test(body.from_scholar_id) || !graphQueryPattern.test(body.to_scholar_id)) {
    fail(422, 'INVALID_INPUT', '起止学者标识格式无效。')
  }
  if (body.max_hops !== undefined && body.max_hops !== null) {
    if (!Number.isInteger(body.max_hops) || body.max_hops < 0 || body.max_hops > 10) {
      fail(422, 'INVALID_INPUT', '最大跳数须为 0—10 的整数。')
    }
  }
  const query: GraphQuery = {
    data_scope: 'real',
    year_from: body.year_from ?? undefined,
    year_to: body.year_to ?? undefined,
    topic_ids: body.topic_id ? [body.topic_id] : undefined,
    organization_ids: body.org_id ? [body.org_id] : undefined,
  }
  validateGraphQuery(query)
  const papers = graphPapers(query)
  const graph = buildGraph(papers)
  validateGraphSize(graph)

  const nodeIds = new Set(graph.nodes.map((node) => node.id))
  if (!nodeIds.has(body.from_scholar_id) || !nodeIds.has(body.to_scholar_id)) {
    return {
      found: false,
      hops: null,
      path_nodes: [],
      path_edges: [],
      stats_version: MOCK_DATA_VERSION,
      reason: 'endpoint_outside_scope',
    }
  }

  const path = shortestPath(body.from_scholar_id, body.to_scholar_id, graph)
  if (!path) {
    return {
      found: false,
      hops: null,
      path_nodes: [],
      path_edges: [],
      stats_version: MOCK_DATA_VERSION,
      reason: 'no_path_in_scope',
    }
  }

  const hops = Math.max(path.length - 1, 0)
  if (body.max_hops !== undefined && body.max_hops !== null && hops > body.max_hops) {
    return {
      found: false,
      hops: null,
      path_nodes: [],
      path_edges: [],
      stats_version: MOCK_DATA_VERSION,
      reason: 'exceeds_max_hops',
    }
  }

  const pathNodes = path.map((id) => ({
    scholar_id: id,
    name: mockScholarName(id),
    affiliation: mockScholarAffiliation(id),
  }))

  const pathEdges: Schema['Resp_DirectCollaborationPath']['path_edges'] = []
  for (let index = 0; index + 1 < path.length; index += 1) {
    const sourceId = path[index]
    const targetId = path[index + 1]
    const key = pairKey(sourceId, targetId)
    const edgePapers = [...(graph.edgePapers.get(key) ?? [])].sort((left, right) => {
      const yearDiff = compareYearDesc(left.public.statistical_year, right.public.statistical_year)
      return yearDiff !== 0 ? yearDiff : left.public.id.localeCompare(right.public.id)
    })
    pathEdges.push({
      source_id: sourceId,
      target_id: targetId,
      weight: edgePapers.length,
      evidence: edgePapers.map((paper) => ({
        achievement_id: paper.public.id,
        title: paper.public.title,
        statistical_year: paper.public.statistical_year,
      })),
    })
  }

  return {
    found: true,
    hops,
    path_nodes: pathNodes,
    path_edges: pathEdges,
    stats_version: MOCK_DATA_VERSION,
    reason: null,
  }
}

interface MockTeamSnapshotState {
  dataVersion: number
  granularity: CollaborationTeamGranularity
  teams: CollaborationTeamSummary[]
  edges: CollaborationTeamEdge[]
  memberIdsByTeam: Map<string, string[]>
  papers: MockAchievement[]
}

let nextMockTeamVersion = MOCK_DATA_VERSION
const mockTeamVersionBySliceKey = new Map<string, number>()
const mockTeamSnapshotsByVersion = new Map<number, MockTeamSnapshotState>()

function mockTeamSliceKey(params?: {
  org_id?: string
  topic_id?: string
  year_from?: number
  year_to?: number
  granularity?: CollaborationTeamGranularity
}): string {
  return JSON.stringify({
    org_id: params?.org_id ?? null,
    topic_id: params?.topic_id ?? null,
    year_from: params?.year_from ?? null,
    year_to: params?.year_to ?? null,
    granularity: params?.granularity ?? 'standard',
  })
}

function allocateMockTeamVersion(sliceKey: string): number {
  const existing = mockTeamVersionBySliceKey.get(sliceKey)
  if (existing !== undefined) return existing
  const assigned = nextMockTeamVersion
  nextMockTeamVersion += 1
  mockTeamVersionBySliceKey.set(sliceKey, assigned)
  return assigned
}

function resolveMockTopicRef(topicId: string | undefined): { id: string; name: string } | null {
  if (!topicId) return null
  const hit = mockTopicCatalog.find((item) => item.id === topicId)
  return hit ? { id: hit.id, name: hit.name } : null
}

function resolveMockOrgRef(orgId: string | undefined): { id: string; name: string } | null {
  if (!orgId) return null
  const hit = mockOrganizations.find((item) => item.id === orgId)
  return hit ? { id: hit.id, name: hit.name } : null
}

function buildMockTeamSnapshot(params?: {
  org_id?: string
  topic_id?: string
  year_from?: number
  year_to?: number
  granularity?: CollaborationTeamGranularity
}): MockTeamSnapshotState {
  const granularity: CollaborationTeamGranularity = params?.granularity ?? 'standard'
  const query: GraphQuery = {
    data_scope: 'real',
    year_from: params?.year_from,
    year_to: params?.year_to,
    topic_ids: params?.topic_id ? [params.topic_id] : undefined,
    organization_ids: params?.org_id ? [params.org_id] : undefined,
  }
  validateGraphQuery(query)
  const papers = graphPapers(query)
  const graph = buildGraph(papers)
  const activeScholarIds = new Set(graph.nodes.map((node) => node.id))

  // Granularity-aware deterministic team partition over the mock scholar graph
  const rawGroups: string[][] =
    granularity === 'coarse'
      ? [
          [
            mockScholarIds.lin,
            mockScholarIds.zhou,
            mockScholarIds.su,
            mockScholarIds.shen,
            mockScholarIds.gu,
            mockScholarIds.xu,
          ],
          [mockScholarIds.chen, mockScholarIds.lu],
        ]
      : granularity === 'fine'
        ? [
            [mockScholarIds.lin, mockScholarIds.zhou],
            [mockScholarIds.shen, mockScholarIds.gu],
            [mockScholarIds.shen, mockScholarIds.xu].filter((id) => id !== mockScholarIds.shen),
            [mockScholarIds.su, mockScholarIds.lu],
            [mockScholarIds.chen, mockScholarIds.lu].filter((id) => id !== mockScholarIds.lu),
          ].filter((g) => g.length >= 2)
        : [
            [mockScholarIds.lin, mockScholarIds.zhou, mockScholarIds.su],
            [mockScholarIds.shen, mockScholarIds.gu, mockScholarIds.xu],
            [mockScholarIds.chen, mockScholarIds.lu],
          ]

  // In fine mode keep clean disjoint 2-person teams over all 8 scholars
  const effectiveGroups: string[][] =
    granularity === 'fine'
      ? [
          [mockScholarIds.lin, mockScholarIds.zhou],
          [mockScholarIds.shen, mockScholarIds.gu],
          [mockScholarIds.su, mockScholarIds.lu],
          [mockScholarIds.chen, mockScholarIds.xu],
        ]
      : rawGroups

  const assigned = new Set<string>()
  const memberIdsByTeam = new Map<string, string[]>()
  const teamOfScholar = new Map<string, string>()

  const filteredGroups = effectiveGroups
    .map((group) =>
      group.filter((id) => {
        if (!activeScholarIds.has(id) || assigned.has(id)) return false
        assigned.add(id)
        return true
      }),
    )
    .filter((group) => group.length >= 2)

  // Add any remaining active scholars as an extra cluster if >= 2
  const leftovers = [...activeScholarIds].filter((id) => !assigned.has(id)).sort()
  if (leftovers.length >= 2) {
    filteredGroups.push(leftovers)
  }

  const paperCountByScholar = new Map<string, number>()
  for (const paper of papers) {
    for (const sid of new Set(paper.confirmedScholarIds)) {
      paperCountByScholar.set(sid, (paperCountByScholar.get(sid) ?? 0) + 1)
    }
  }

  const prelimTeams = filteredGroups.map((members, idx) => {
    const memberSet = new Set(members)
    const internalDeg = new Map<string, number>()
    for (const id of members) internalDeg.set(id, 0)
    for (const edge of graph.edges) {
      if (memberSet.has(edge.source_id) && memberSet.has(edge.target_id)) {
        internalDeg.set(edge.source_id, (internalDeg.get(edge.source_id) ?? 0) + 1)
        internalDeg.set(edge.target_id, (internalDeg.get(edge.target_id) ?? 0) + 1)
      }
    }

    const sortedMembers = [...members].sort((a, b) => {
      const da = internalDeg.get(a) ?? 0
      const db = internalDeg.get(b) ?? 0
      if (db !== da) return db - da
      const pa = paperCountByScholar.get(a) ?? 0
      const pb = paperCountByScholar.get(b) ?? 0
      if (pb !== pa) return pb - pa
      return a.localeCompare(b)
    })

    const teamId = sortedMembers[0]!
    memberIdsByTeam.set(teamId, sortedMembers)
    for (const sid of sortedMembers) {
      teamOfScholar.set(sid, teamId)
    }

    // Internal papers: papers with >= 2 authors in this team (or >=1 if only cross-team)
    const internalPapers = papers.filter((paper) => {
      const inTeamCount = paper.confirmedScholarIds.filter((id) => memberSet.has(id)).length
      return inTeamCount >= 2
    })
    const teamPapers = internalPapers.length
      ? internalPapers
      : papers.filter((paper) => paper.confirmedScholarIds.some((id) => memberSet.has(id)))

    // Dominant primary_topic (prefer topic-v1)
    const topicCounts = new Map<string, number>()
    for (const paper of teamPapers) {
      for (const tid of paper.topicIds) {
        const topic = mockTopicCatalog.find((t) => t.id === tid && t.system === 'topic')
        if (!topic) continue
        topicCounts.set(tid, (topicCounts.get(tid) ?? 0) + 1)
      }
    }
    const topTopicId = [...topicCounts.entries()].sort(
      (a, b) => b[1] - a[1] || a[0].localeCompare(b[0]),
    )[0]?.[0]

    // Dominant primary_org
    const orgCounts = new Map<string, number>()
    for (const sid of sortedMembers) {
      const orgId = mockScholarById.get(sid)?.affiliationOrgIds[0]
      if (orgId) orgCounts.set(orgId, (orgCounts.get(orgId) ?? 0) + 1)
    }
    const topOrgId = [...orgCounts.entries()].sort(
      (a, b) => b[1] - a[1] || a[0].localeCompare(b[0]),
    )[0]?.[0]

    const leaders = sortedMembers.slice(0, 3).map((sid) => ({
      scholar_id: sid,
      name: mockScholarName(sid),
      affiliation: mockScholarAffiliation(sid),
      paper_count: paperCountByScholar.get(sid) ?? 0,
      internal_degree: internalDeg.get(sid) ?? 0,
    }))
    const title =
      leaders.length >= 2
        ? `${leaders[0]!.name}、${leaders[1]!.name} 团队`
        : `${leaders[0]?.name ?? '研究'} 团队`

    const angle = (idx / Math.max(1, filteredGroups.length)) * Math.PI * 2
    const radius = filteredGroups.length <= 1 ? 0 : 120

    return {
      team_id: teamId,
      title,
      member_count: sortedMembers.length,
      paper_count: teamPapers.length,
      bridge_degree: 0,
      primary_topic: resolveMockTopicRef(topTopicId),
      primary_org: resolveMockOrgRef(topOrgId),
      leaders,
      x: Math.round(Math.cos(angle) * radius * 1.65 * 100) / 100,
      y: Math.round(Math.sin(angle) * radius * 100) / 100,
    } satisfies CollaborationTeamSummary
  })

  // Compute cross-team edges from papers bridging two distinct teams
  const edgePapers = new Map<string, Set<string>>()
  for (const paper of papers) {
    const involvedTeams = [
      ...new Set(
        paper.confirmedScholarIds
          .map((sid) => teamOfScholar.get(sid))
          .filter((tid): tid is string => Boolean(tid)),
      ),
    ].sort()
    for (let i = 0; i < involvedTeams.length; i += 1) {
      for (let j = i + 1; j < involvedTeams.length; j += 1) {
        const key = pairKey(involvedTeams[i]!, involvedTeams[j]!)
        let set = edgePapers.get(key)
        if (!set) {
          set = new Set()
          edgePapers.set(key, set)
        }
        set.add(paper.public.id)
      }
    }
  }

  const bridgeCounts = new Map<string, number>()
  const edges: CollaborationTeamEdge[] = [...edgePapers.entries()]
    .map(([key, pids]) => {
      const [sourceTeamId, targetTeamId] = key.split('|') as [string, string]
      bridgeCounts.set(sourceTeamId, (bridgeCounts.get(sourceTeamId) ?? 0) + 1)
      bridgeCounts.set(targetTeamId, (bridgeCounts.get(targetTeamId) ?? 0) + 1)
      return {
        source_team_id: sourceTeamId,
        target_team_id: targetTeamId,
        weight: pids.size,
        in_backbone: true,
      }
    })
    .sort(
      (a, b) =>
        b.weight - a.weight ||
        a.source_team_id.localeCompare(b.source_team_id) ||
        a.target_team_id.localeCompare(b.target_team_id),
    )

  const teams: CollaborationTeamSummary[] = prelimTeams
    .map((team) => ({
      ...team,
      bridge_degree: bridgeCounts.get(team.team_id) ?? 0,
    }))
    .sort(
      (a, b) =>
        b.member_count - a.member_count ||
        b.paper_count - a.paper_count ||
        b.bridge_degree - a.bridge_degree ||
        a.team_id.localeCompare(b.team_id),
    )

  const sliceKey = mockTeamSliceKey(params)
  const dataVersion = allocateMockTeamVersion(sliceKey)

  const snapshot: MockTeamSnapshotState = {
    dataVersion,
    granularity,
    teams,
    edges,
    memberIdsByTeam,
    papers,
  }
  mockTeamSnapshotsByVersion.set(dataVersion, snapshot)
  return snapshot
}

export function mockGetCollaborationTeams(params?: {
  org_id?: string
  topic_id?: string
  year_from?: number
  year_to?: number
  granularity?: CollaborationTeamGranularity
  max_teams?: number
  q?: string
}): CollaborationTeams {
  if (params?.max_teams !== undefined) {
    if (!Number.isInteger(params.max_teams) || params.max_teams < 1 || params.max_teams > 3500) {
      fail(400, 'INVALID_REQUEST', 'max_teams 须为 1—3500 的整数。')
    }
  }
  if (params?.q !== undefined && params.q.length > 100) {
    fail(400, 'INVALID_REQUEST', 'q 检索词长度不能超过 100 个字符。')
  }
  const snapshot = buildMockTeamSnapshot(params)
  const maxTeams = params?.max_teams ?? 2000
  const needle = normalizedText((params?.q ?? '').trim())

  let matchedTeamIds: string[] | null = null
  if (needle) {
    matchedTeamIds = snapshot.teams
      .filter((team) => {
        if (normalizedText(team.title).includes(needle)) return true
        if (team.primary_topic && normalizedText(team.primary_topic.name).includes(needle)) return true
        if (team.primary_org && normalizedText(team.primary_org.name).includes(needle)) return true
        const memberIds = snapshot.memberIdsByTeam.get(team.team_id) ?? []
        return memberIds.some((sid) => {
          const s = mockScholarById.get(sid)
          if (!s) return false
          return (
            normalizedText(s.public.name).includes(needle) ||
            s.public.aliases.some((alias) => normalizedText(alias).includes(needle)) ||
            s.affiliationLabels.some((aff) => normalizedText(aff).includes(needle))
          )
        })
      })
      .map((team) => team.team_id)
  }

  const displayedTeams = snapshot.teams.slice(0, maxTeams)
  const displayedIdSet = new Set(displayedTeams.map((t) => t.team_id))
  if (matchedTeamIds?.length) {
    for (const id of matchedTeamIds.slice(0, 50)) {
      if (!displayedIdSet.has(id)) {
        const hit = snapshot.teams.find((t) => t.team_id === id)
        if (hit) {
          displayedTeams.push(hit)
          displayedIdSet.add(id)
        }
      }
    }
  }

  const displayedEdges = snapshot.edges.filter(
    (e) => displayedIdSet.has(e.source_team_id) && displayedIdSet.has(e.target_team_id),
  )

  const eligibleScholars = new Set<string>()
  for (const paper of snapshot.papers) {
    for (const sid of paper.confirmedScholarIds) eligibleScholars.add(sid)
  }
  const coveredScholars = displayedTeams.reduce((sum, t) => sum + t.member_count, 0)
  const sizeHistogram = [2, 5, 10, 20].map((minSize) => {
    const qualified = snapshot.teams.filter((t) => t.member_count >= minSize)
    return {
      min_size: minSize,
      team_count: qualified.length,
      scholar_count: qualified.reduce((sum, t) => sum + t.member_count, 0),
    }
  })

  return {
    teams: displayedTeams,
    edges: displayedEdges,
    granularity: snapshot.granularity,
    source: !params?.topic_id && params?.year_from === undefined && params?.year_to === undefined && snapshot.granularity === 'standard'
      ? 'atlas'
      : 'realtime',
    filters: {
      org_id: params?.org_id ?? null,
      topic_id: params?.topic_id ?? null,
      year_from: params?.year_from ?? null,
      year_to: params?.year_to ?? null,
    },
    total_teams: snapshot.teams.length,
    displayed_teams: displayedTeams.length,
    total_edges: snapshot.edges.length,
    displayed_edges: displayedEdges.length,
    eligible_scholar_count: eligibleScholars.size,
    covered_scholar_count: coveredScholars,
    matched_team_ids: matchedTeamIds,
    size_histogram: sizeHistogram,
    data_scope: 'real',
    real_count: snapshot.papers.length,
    simulated_count: 0,
    data_version: snapshot.dataVersion,
    ...snapshotInfo('collaboration-teams'),
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
  }
}

export function mockGetCollaborationTeamDetail(
  teamId: string,
  params: { data_version: number; limit?: number },
): CollaborationTeamDetail {
  const snapshot = Number.isInteger(params.data_version)
    ? mockTeamSnapshotsByVersion.get(params.data_version)
    : undefined
  if (!snapshot) {
    fail(410, 'CURSOR_EXPIRED', '团队超图快照已过期，请刷新后重试。')
  }
  const limit = params.limit ?? 120
  if (!Number.isInteger(limit) || limit < 10 || limit > 200) {
    fail(400, 'INVALID_REQUEST', 'limit 须为 10—200 的整数。')
  }
  const team = snapshot.teams.find((t) => t.team_id === teamId)
  if (!team) {
    fail(404, 'RESOURCE_NOT_FOUND', '未找到对应的研究团队。')
  }
  const allMembers = snapshot.memberIdsByTeam.get(teamId) ?? []
  const selectedMembers = allMembers.slice(0, limit)
  const selectedSet = new Set(selectedMembers)
  const graph = buildGraph(snapshot.papers)

  const leaderSet = new Set(team.leaders.map((l) => l.scholar_id))
  const teamOfScholar = new Map<string, string>()
  for (const [tid, mids] of snapshot.memberIdsByTeam.entries()) {
    for (const mid of mids) teamOfScholar.set(mid, tid)
  }
  const titleByTeamId = new Map(snapshot.teams.map((t) => [t.team_id, t.title]))

  const internalEdges = graph.edges
    .filter((edge) => selectedSet.has(edge.source_id) && selectedSet.has(edge.target_id))
    .map((edge) => ({
      source_id: edge.source_id,
      target_id: edge.target_id,
      weight: edge.weight,
    }))

  const degMap = new Map<string, number>()
  for (const sid of selectedMembers) degMap.set(sid, 0)
  for (const e of internalEdges) {
    degMap.set(e.source_id, (degMap.get(e.source_id) ?? 0) + 1)
    degMap.set(e.target_id, (degMap.get(e.target_id) ?? 0) + 1)
  }

  const nodes: CollaborationTeamDetailNode[] = selectedMembers.map((sid) => {
    const paperCount = snapshot.papers.filter((p) => p.confirmedScholarIds.includes(sid)).length
    const bridgeMap = new Map<string, Set<string>>()
    for (const paper of snapshot.papers) {
      if (!paper.confirmedScholarIds.includes(sid)) continue
      for (const coId of paper.confirmedScholarIds) {
        const otherTeam = teamOfScholar.get(coId)
        if (!otherTeam || otherTeam === teamId) continue
        let set = bridgeMap.get(otherTeam)
        if (!set) {
          set = new Set()
          bridgeMap.set(otherTeam, set)
        }
        set.add(paper.public.id)
      }
    }
    const bridgeTeams = [...bridgeMap.entries()]
      .map(([otherTeamId, pids]) => ({
        team_id: otherTeamId,
        title: titleByTeamId.get(otherTeamId) ?? otherTeamId,
        weight: pids.size,
      }))
      .sort((a, b) => b.weight - a.weight || a.team_id.localeCompare(b.team_id))

    return {
      id: sid,
      name: mockScholarName(sid),
      affiliation: mockScholarAffiliation(sid),
      degree: degMap.get(sid) ?? 0,
      paper_count: paperCount,
      is_leader: leaderSet.has(sid),
      bridge_teams: bridgeTeams,
    }
  })

  return {
    team,
    displayed_members: nodes.length,
    truncated: allMembers.length > nodes.length,
    nodes,
    edges: internalEdges,
    data_scope: 'real',
    real_count: snapshot.papers.length,
    simulated_count: 0,
    data_version: MOCK_DATA_VERSION,
    ...snapshotInfo(`collaboration-team-${teamId}`),
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
  }
}

export function mockGetCollaborationTeamEdgeEvidence(
  sourceTeamId: string,
  targetTeamId: string,
  params: { data_version: number; page_size?: number; cursor?: string },
): AchievementPage {
  const snapshot = Number.isInteger(params.data_version)
    ? mockTeamSnapshotsByVersion.get(params.data_version)
    : undefined
  if (!snapshot) {
    fail(410, 'CURSOR_EXPIRED', '跨团证据快照已过期，请刷新后重试。')
  }
  const pageSize = validatePageSize(params.page_size)
  const offset = cursorOffset(params.cursor, pageSize)
  const sourceMembers = snapshot.memberIdsByTeam.get(sourceTeamId)
  const targetMembers = snapshot.memberIdsByTeam.get(targetTeamId)
  if (!sourceMembers || !targetMembers) {
    fail(404, 'RESOURCE_NOT_FOUND', '未找到对应的研究团队连线。')
  }
  const sourceSet = new Set(sourceMembers)
  const targetSet = new Set(targetMembers)
  const matched = snapshot.papers
    .filter(
      (paper) =>
        paper.confirmedScholarIds.some((id) => sourceSet.has(id)) &&
        paper.confirmedScholarIds.some((id) => targetSet.has(id)),
    )
    .sort((left, right) => {
      const year = compareYearDesc(left.public.statistical_year, right.public.statistical_year)
      return year !== 0 ? year : left.public.id.localeCompare(right.public.id)
    })

  const page = matched.slice(offset, offset + pageSize)
  const nextCursor = offset + pageSize < matched.length ? String(offset + pageSize) : null
  const counts = graphCounts(matched, 'real')
  return {
    items: page.map((paper) => paper.public),
    next_cursor: nextCursor,
    page_size: pageSize,
    total: matched.length,
    data_scope: 'real',
    ...counts,
    data_version: MOCK_DATA_VERSION,
    generated_at: nowIso(),
    cutoff_at: MOCK_CUTOFF_AT,
    visibility_adjusted: false,
    removed_in_page: 0,
  }
}

function isMockNoiseKeyword(raw: string): boolean {
  const trimmed = raw.trim()
  if (trimmed.length <= 1 || trimmed.length > 60) return true
  if (/^\d+$/.test(trimmed)) return true
  return mockNoiseKeywords.has(trimmed.toLowerCase())
}

function canonicalizeMockKeyword(raw: string): string {
  const collapsed = raw.trim().replace(/\s+/g, ' ')
  if (/[\u4e00-\u9fff]/.test(collapsed)) {
    return mockKeywordSynonyms[collapsed] ?? collapsed
  }
  const lowered = collapsed.toLowerCase()
  return mockKeywordSynonyms[lowered] ?? lowered
}

function formatMockDisplayLabel(canonical: string): string {
  if (/[\u4e00-\u9fff]/.test(canonical)) return canonical
  const words = canonical.split(' ').filter(Boolean)
  return words
    .map((word, idx) => {
      const lower = word.toLowerCase()
      if (mockKeywordAcronyms[lower]) return mockKeywordAcronyms[lower]
      if (idx > 0 && idx < words.length - 1 && mockEnglishMinorWords.has(lower)) {
        return lower
      }
      return lower.charAt(0).toUpperCase() + lower.slice(1)
    })
    .join(' ')
}

function classifyMockTrendTag(latestCount: number, prevCount: number): KeywordTrendTag {
  if (prevCount === 0 && latestCount > 0) return 'emerging'
  if (prevCount <= 0) return 'steady'
  const g = (latestCount - prevCount) / prevCount
  if (g >= 0.35) return 'surging'
  if (g >= 0.1) return 'rising'
  if (g <= -0.15) return 'cooling'
  return 'steady'
}

export function mockGetKeywordInsights(query: KeywordInsightsInput = {}): KeywordInsightsResult {
  const type: AchievementType = query.type ?? 'paper'
  if (!achievementTypeOrder.includes(type)) {
    fail(422, 'INVALID_INPUT', '成果类型取值无效。')
  }
  const scope: DataScope = query.data_scope ?? 'real'
  validateScope(scope)

  const yearFrom = query.year_from === null ? undefined : query.year_from
  const yearTo = query.year_to === null ? undefined : query.year_to
  validateYearRange(yearFrom, yearTo)

  const sortBy: KeywordSortBy = query.sort_by ?? 'total'
  if (!['total', 'latest', 'growth'].includes(sortBy)) {
    fail(422, 'INVALID_INPUT', '排序方式取值无效。')
  }

  const topN = query.top_n ?? 20
  if (!Number.isInteger(topN) || topN < 1 || topN > 50) {
    fail(422, 'INVALID_INPUT', 'top_n 须为 1—50 的整数。')
  }

  validateIdList(query.topic_ids, '领域')
  validateIdList(query.organization_ids, '机构')
  for (const tid of query.topic_ids ?? []) {
    if (!graphQueryPattern.test(tid)) fail(422, 'INVALID_INPUT', '领域标识须为有效 UUID。')
  }
  for (const oid of query.organization_ids ?? []) {
    if (!graphQueryPattern.test(oid)) fail(422, 'INVALID_INPUT', '机构标识须为有效 UUID。')
  }

  const filtered = mockAchievements.filter((achievement) => {
    const item = achievement.public
    if (item.type !== type) return false
    if (!mockScopeMatches(item.data_scope, scope)) return false
    if (item.statistical_year === null || item.statistical_year <= 0) return false
    if (yearFrom !== undefined && item.statistical_year < yearFrom) return false
    if (yearTo !== undefined && item.statistical_year > yearTo) return false
    if (query.topic_ids?.length && !query.topic_ids.some((id) => achievement.topicIds.includes(id))) {
      return false
    }
    if (query.organization_ids?.length) {
      const matched = item.organization_relations.some(
        (rel) => rel.id !== null && query.organization_ids?.includes(rel.id),
      )
      if (!matched) return false
    }
    return true
  })

  const yearBucket = new Map<number, { total: number; covered: number }>()
  type CanonicalAgg = {
    canonical: string
    rawTermCounts: Map<string, number>
    byYear: Map<number, number>
    totalCount: number
  }
  const keywordAggMap = new Map<string, CanonicalAgg>()

  for (const achievement of filtered) {
    const yr = achievement.public.statistical_year!
    const yb = yearBucket.get(yr) ?? { total: 0, covered: 0 }
    yb.total += 1

    const rawKeywords = achievement.public.keywords.filter((kw) => !isMockNoiseKeyword(kw))
    if (achievement.public.keywords.length > 0) {
      yb.covered += 1
    }
    yearBucket.set(yr, yb)

    const seenCanonicalInWork = new Set<string>()
    for (const rawKw of rawKeywords) {
      const canonical = canonicalizeMockKeyword(rawKw)
      let entry = keywordAggMap.get(canonical)
      if (!entry) {
        entry = {
          canonical,
          rawTermCounts: new Map(),
          byYear: new Map(),
          totalCount: 0,
        }
        keywordAggMap.set(canonical, entry)
      }
      entry.rawTermCounts.set(rawKw, (entry.rawTermCounts.get(rawKw) ?? 0) + 1)
      if (!seenCanonicalInWork.has(canonical)) {
        seenCanonicalInWork.add(canonical)
        entry.totalCount += 1
        entry.byYear.set(yr, (entry.byYear.get(yr) ?? 0) + 1)
      }
    }
  }

  const years = [...yearBucket.keys()].sort((a, b) => a - b)
  const yearTotals = years.map((year) => {
    const b = yearBucket.get(year)!
    return {
      year,
      total_achievements: b.total,
      covered_achievements: b.covered,
    }
  })

  const totalAchievements = filtered.length
  const totalCovered = yearTotals.reduce((acc, y) => acc + y.covered_achievements, 0)
  const keywordCoverage = totalAchievements > 0 ? totalCovered / totalAchievements : 0

  const latestYear = years.length > 0 ? years[years.length - 1]! : 0
  const prevYear = years.length >= 2 ? years[years.length - 2]! : null
  const latestYearTotal = latestYear > 0 ? (yearBucket.get(latestYear)?.total ?? 0) : 0

  const minLatestForGrowth =
    totalAchievements >= 4500
      ? Math.min(80, Math.max(3, Math.floor(totalAchievements / 1500)))
      : 1

  const prelimItems: Omit<KeywordInsightItem, 'rank'>[] = []
  for (const entry of keywordAggMap.values()) {
    const sortedRawTerms = [...entry.rawTermCounts.entries()]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .map(([term]) => term)
    const primaryQueryTerm = sortedRawTerms[0] ?? entry.canonical
    const latestCount = latestYear > 0 ? (entry.byYear.get(latestYear) ?? 0) : 0
    const prevCount = prevYear !== null ? (entry.byYear.get(prevYear) ?? 0) : 0

    if (sortBy === 'growth' && latestCount < minLatestForGrowth) {
      continue
    }

    const yoyGrowth = prevCount > 0 ? (latestCount - prevCount) / prevCount : null
    const latestShare = latestYearTotal > 0 ? latestCount / latestYearTotal : 0
    const trendTag = classifyMockTrendTag(latestCount, prevCount)

    const series = years.map((year) => {
      const count = entry.byYear.get(year) ?? 0
      const yt = yearBucket.get(year)?.total ?? 0
      return {
        year,
        count,
        share: yt > 0 ? count / yt : 0,
      }
    })

    prelimItems.push({
      keyword: primaryQueryTerm,
      display_label: formatMockDisplayLabel(entry.canonical),
      query_terms: sortedRawTerms,
      total_count: entry.totalCount,
      latest_year: latestYear,
      latest_count: latestCount,
      prev_year: prevYear,
      prev_count: prevCount,
      yoy_growth: yoyGrowth,
      latest_share: latestShare,
      trend_tag: trendTag,
      series,
    })
  }

  prelimItems.sort((a, b) => {
    if (sortBy === 'latest') {
      return (
        b.latest_count - a.latest_count ||
        b.total_count - a.total_count ||
        a.keyword.localeCompare(b.keyword, 'zh-CN')
      )
    }
    if (sortBy === 'growth') {
      const scoreA = (a.latest_count + 5) / (a.prev_count + 5)
      const scoreB = (b.latest_count + 5) / (b.prev_count + 5)
      if (Math.abs(scoreB - scoreA) > 1e-9) return scoreB - scoreA
      return (
        b.latest_count - a.latest_count ||
        b.total_count - a.total_count ||
        a.keyword.localeCompare(b.keyword, 'zh-CN')
      )
    }
    return (
      b.total_count - a.total_count ||
      b.latest_count - a.latest_count ||
      a.keyword.localeCompare(b.keyword, 'zh-CN')
    )
  })

  const items: KeywordInsightItem[] = prelimItems.slice(0, topN).map((item, idx) => ({
    rank: idx + 1,
    ...item,
  }))

  return {
    type,
    data_scope: scope,
    sort_by: sortBy,
    years,
    year_totals: yearTotals,
    total_achievements: totalAchievements,
    keyword_coverage: keywordCoverage,
    items,
    data_version: MOCK_DATA_VERSION,
    generated_at: nowIso(),
  }
}

function extractMockVenueOrMeta(item: MockAchievement['public']): string | null {
  const details = item.type_details
  switch (details.type) {
    case 'paper':
      return details.venue ?? null
    case 'patent':
      return details.publication_numbers?.[0] ?? details.application_number ?? null
    case 'project':
      return details.program ?? details.funder ?? null
    case 'award':
      return [details.award_system, details.grade].filter(Boolean).join(' · ') || null
  }
}

export function mockGetPublicHomeOverview(): PublicHomeOverview {
  const realAchievements = mockAchievements.filter((a) => a.public.data_scope === 'real')
  const papers = realAchievements.filter((a) => a.public.type === 'paper')
  const patents = realAchievements.filter((a) => a.public.type === 'patent')
  const projects = realAchievements.filter((a) => a.public.type === 'project')
  const awards = realAchievements.filter((a) => a.public.type === 'award')

  const validYears = realAchievements
    .map((a) => a.public.statistical_year)
    .filter((y): y is number => y !== null && y > 0)
  const yearMin = validYears.length ? Math.min(...validYears) : null
  const yearMax = validYears.length ? Math.max(...validYears) : null

  const rootTopics = mockTopicCatalog.filter(
    (t) => t.system === 'topic' && t.parentId === null && t.active,
  )
  const topicCounts = new Map<string, number>()
  for (const work of realAchievements) {
    for (const tid of work.topicIds) {
      if (rootTopics.some((rt) => rt.id === tid)) {
        topicCounts.set(tid, (topicCounts.get(tid) ?? 0) + 1)
      }
    }
  }
  const totalRealCount = realAchievements.length
  const topTopics = rootTopics
    .map((topic) => {
      const count = topicCounts.get(topic.id) ?? 0
      return {
        topic_id: topic.id,
        name: topic.name,
        count,
        share: totalRealCount > 0 ? count / totalRealCount : 0,
      }
    })
    .filter((t) => t.count > 0)
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name, 'zh-CN'))
    .slice(0, 8)

  const orgCounts = new Map<string, { name: string; count: number }>()
  for (const work of realAchievements) {
    const seen = new Set<string>()
    for (const rel of work.public.organization_relations) {
      if (!rel.id || seen.has(rel.id)) continue
      seen.add(rel.id)
      const cur = orgCounts.get(rel.id)
      if (cur) cur.count += 1
      else orgCounts.set(rel.id, { name: rel.name, count: 1 })
    }
  }
  const topOrganizations = [...orgCounts.entries()]
    .map(([organization_id, val]) => ({ organization_id, name: val.name, count: val.count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name, 'zh-CN'))
    .slice(0, 8)
    .map((org, idx) => ({
      ...org,
      rank: idx + 1,
    }))

  let risingInsights = mockGetKeywordInsights({
    type: 'paper',
    data_scope: 'real',
    sort_by: 'growth',
    top_n: 8,
  })
  if (risingInsights.items.length < 4) {
    risingInsights = mockGetKeywordInsights({
      type: 'paper',
      data_scope: 'real',
      sort_by: 'total',
      top_n: 8,
    })
  }
  const risingKeywords = risingInsights.items.map((item) => ({
    keyword: item.keyword,
    display_label: item.display_label,
    total_count: item.total_count,
    latest_year: item.latest_year,
    latest_count: item.latest_count,
    yoy_growth: item.yoy_growth,
    trend_tag: item.trend_tag,
    series: item.series.map((pt) => ({ year: pt.year, count: pt.count })),
  }))

  const featuredScholars = mockScholars
    .map((scholar) => {
      const works = mockAchievementsForScholar(scholar.public.id)
        .filter((a) => a.public.data_scope === 'real')
        .sort(
          (a, b) =>
            compareYearDesc(a.public.statistical_year, b.public.statistical_year) ||
            a.public.id.localeCompare(b.public.id),
        )
      return { scholar, works }
    })
    .filter(({ works }) => works.length > 0)
    .sort((a, b) => b.works.length - a.works.length)
    .slice(0, 6)
    .map(({ scholar, works }) => {
      const rep = works[0]?.public ?? null
      return {
        id: scholar.public.id,
        name: scholar.public.name,
        aliases: [...scholar.public.aliases],
        affiliation: mockScholarAffiliation(scholar.public.id),
        claim_state: scholar.public.claim_state,
        representative_work_id: rep?.id ?? null,
        representative_work_title: rep?.title ?? null,
      }
    })

  const sortRecent = (list: MockAchievement[]) =>
    list
      .slice()
      .sort(
        (a, b) =>
          compareYearDesc(a.public.statistical_year, b.public.statistical_year) ||
          a.public.id.localeCompare(b.public.id),
      )
  const pickedRecent: MockAchievement[] = [
    ...sortRecent(papers).slice(0, 2),
    ...sortRecent(patents).slice(0, 2),
    ...sortRecent(projects).slice(0, 1),
    ...sortRecent(awards).slice(0, 1),
  ]
  const pickedSet = new Set(pickedRecent.map((w) => w.public.id))
  if (pickedRecent.length < 6) {
    for (const extra of sortRecent(realAchievements)) {
      if (pickedRecent.length >= 6) break
      if (!pickedSet.has(extra.public.id)) {
        pickedRecent.push(extra)
        pickedSet.add(extra.public.id)
      }
    }
  }
  const recentAchievements = pickedRecent.slice(0, 6).map((work) => ({
    id: work.public.id,
    type: work.public.type,
    title: work.public.title,
    statistical_year: work.public.statistical_year,
    authors_display: [...work.public.authors_display],
    organization_name: work.public.organization_relations[0]?.name ?? null,
    venue_or_meta: extractMockVenueOrMeta(work.public),
  }))

  const teamSnapshot = mockGetCollaborationTeams({ granularity: 'standard' })
  const collaborationSnapshot = {
    total_teams: teamSnapshot.total_teams,
    total_edges: teamSnapshot.total_edges,
    sample_teams: teamSnapshot.teams.slice(0, 3).map((team) => ({
      team_id: team.team_id,
      label: team.title,
      member_count: team.member_count,
      primary_org_name: team.primary_org?.name ?? null,
      primary_topic_name: team.primary_topic?.name ?? null,
    })),
  }

  return {
    totals: {
      achievements: totalRealCount,
      papers: papers.length,
      patents: patents.length,
      projects: projects.length,
      awards: awards.length,
      scholars: mockScholars.filter((s) =>
        mockAchievementsForScholar(s.public.id).some((a) => a.public.data_scope === 'real'),
      ).length,
      organizations: mockOrganizations.length,
      topics: rootTopics.length,
      teams: collaborationSnapshot.total_teams,
      team_edges: collaborationSnapshot.total_edges,
      year_min: yearMin,
      year_max: yearMax,
    },
    top_topics: topTopics,
    top_organizations: topOrganizations,
    rising_keywords: risingKeywords,
    featured_scholars: featuredScholars,
    recent_achievements: recentAchievements,
    collaboration_snapshot: collaborationSnapshot,
    generated_at: nowIso(),
  }
}

export { mockTopicOptions }
