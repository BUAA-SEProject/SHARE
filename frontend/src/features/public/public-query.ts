import type {
  AchievementType,
  DataScope,
  GraphQuery,
  OrganizationRole,
  SearchMode,
  SearchQuery,
  StatisticsName,
  StatisticsQuery,
  TopicSystem,
} from './public-types'
import {
  achievementTypeOrder,
  defaultOrganizationRole,
  rolesForAchievementType,
  topicSystemVersions,
} from './public-format.ts'
import type { SortMode } from './public-format.ts'

export type SearchFormState = {
  mode: SearchMode
  q: string
  types: AchievementType[]
  yearFrom: number | null
  yearTo: number | null
  topicIds: string[]
  organizationIds: string[]
  organizationRole: OrganizationRole | ''
  dataScope: DataScope
  sort: SortMode
  pageSize: number
}

export type GraphFormState = {
  yearFrom: number | null
  yearTo: number | null
  topicIds: string[]
  organizationIds: string[]
  dataScope: DataScope
}

export type StatisticsFormState = {
  statistic: StatisticsName
  dataScope: DataScope
  type: AchievementType
  yearFrom: number | null
  yearTo: number | null
  topicIds: string[]
  organizationIds: string[]
  topN: number
  institutionRole: OrganizationRole
  topicSystem: TopicSystem
}

export function defaultSearchForm(): SearchFormState {
  return {
    mode: 'achievement',
    q: '',
    types: [],
    yearFrom: null,
    yearTo: null,
    topicIds: [],
    organizationIds: [],
    organizationRole: '',
    dataScope: 'real',
    sort: 'relevance',
    pageSize: 20,
  }
}

export function cloneSearchForm(form: SearchFormState): SearchFormState {
  return {
    ...form,
    types: [...form.types],
    topicIds: [...form.topicIds],
    organizationIds: [...form.organizationIds],
  }
}

export function defaultGraphForm(): GraphFormState {
  return {
    yearFrom: null,
    yearTo: null,
    topicIds: [],
    organizationIds: [],
    dataScope: 'real',
  }
}

export function defaultStatisticsForm(): StatisticsFormState {
  return {
    statistic: 'institution_ranking',
    dataScope: 'real',
    type: 'paper',
    yearFrom: null,
    yearTo: null,
    topicIds: [],
    organizationIds: [],
    topN: 20,
    institutionRole: defaultOrganizationRole('paper'),
    topicSystem: 'topic',
  }
}

export function normalizeIds(ids: string[]): string[] {
  return [...new Set(ids.map((id) => id.trim()).filter(Boolean))].sort()
}

export function parseYearInput(value: string): number | null {
  const trimmed = value.trim()
  if (!trimmed) return null
  if (!/^\d{4}$/.test(trimmed)) return Number.NaN
  return Number(trimmed)
}

function yearError(yearFrom: number | null, yearTo: number | null): string | null {
  if (yearFrom !== null && (!Number.isInteger(yearFrom) || yearFrom < 1000 || yearFrom > 9999)) {
    return '起始年份须为 1000—9999 的整数。'
  }
  if (yearTo !== null && (!Number.isInteger(yearTo) || yearTo < 1000 || yearTo > 9999)) {
    return '结束年份须为 1000—9999 的整数。'
  }
  if (yearFrom !== null && yearTo !== null && yearFrom > yearTo) {
    return '起始年份不能晚于结束年份。'
  }
  return null
}

export function searchFormErrors(form: SearchFormState): string[] {
  const errors: string[] = []
  if (form.q.length > 200) errors.push('关键词不能超过 200 个字符。')
  const y = yearError(form.yearFrom, form.yearTo)
  if (y) errors.push(y)
  if (!Number.isInteger(form.pageSize) || form.pageSize < 1 || form.pageSize > 50) {
    errors.push('每页条数须为 1—50。')
  }
  if (form.types.length > 4) errors.push('成果类型最多选择 4 项。')
  if (form.topicIds.length > 20) errors.push('领域筛选最多 20 项。')
  if (form.organizationIds.length > 20) errors.push('机构筛选最多 20 项。')
  if (form.mode === 'achievement' && form.organizationRole) {
    if (form.types.length !== 1) {
      errors.push('指定机构角色时只能选择一种成果类型。')
    } else if (!rolesForAchievementType(form.types[0]).includes(form.organizationRole)) {
      errors.push('所选机构角色与成果类型不相容。')
    }
  }
  return errors
}

export function buildSearchQuery(form: SearchFormState, cursor?: string | null): SearchQuery {
  const types = achievementTypeOrder.filter((type) => form.types.includes(type))
  const query: SearchQuery = {
    mode: form.mode,
    q: form.q.trim(),
    data_scope: form.dataScope,
    sort: form.sort,
    page_size: form.pageSize,
  }
  if (form.yearFrom !== null) query.year_from = form.yearFrom
  if (form.yearTo !== null) query.year_to = form.yearTo
  const topicIds = normalizeIds(form.topicIds)
  if (topicIds.length) query.topic_ids = topicIds
  const organizationIds = normalizeIds(form.organizationIds)
  if (organizationIds.length) query.organization_ids = organizationIds
  if (form.mode === 'achievement') {
    if (types.length) query.types = types
    if (types.length === 1 && form.organizationRole) query.organization_role = form.organizationRole
  }
  if (cursor) query.cursor = cursor
  return query
}

export function graphFormErrors(form: GraphFormState): string[] {
  const errors: string[] = []
  const y = yearError(form.yearFrom, form.yearTo)
  if (y) errors.push(y)
  if (form.topicIds.length > 20) errors.push('领域筛选最多 20 项。')
  if (form.organizationIds.length > 20) errors.push('机构筛选最多 20 项。')
  return errors
}

export function buildGraphQuery(form: GraphFormState, dataVersion?: string | null): GraphQuery {
  const query: GraphQuery = { data_scope: form.dataScope }
  if (form.yearFrom !== null) query.year_from = form.yearFrom
  if (form.yearTo !== null) query.year_to = form.yearTo
  const topicIds = normalizeIds(form.topicIds)
  if (topicIds.length) query.topic_ids = topicIds
  const organizationIds = normalizeIds(form.organizationIds)
  if (organizationIds.length) query.organization_ids = organizationIds
  if (dataVersion) query.data_version = dataVersion
  return query
}

export function statisticsFormErrors(form: StatisticsFormState): string[] {
  const errors: string[] = []
  const y = yearError(form.yearFrom, form.yearTo)
  if (y) errors.push(y)
  if (!Number.isInteger(form.topN) || form.topN < 1 || form.topN > 50) {
    errors.push('返回条数须为 1—50。')
  }
  if (form.topicIds.length > 20) errors.push('领域筛选最多 20 项。')
  if (form.organizationIds.length > 20) errors.push('机构筛选最多 20 项。')
  if (!rolesForAchievementType(form.type).includes(form.institutionRole)) {
    errors.push('机构角色与成果类型不相容。')
  }
  return errors
}

export function buildStatisticsQuery(form: StatisticsFormState): StatisticsQuery {
  const query: StatisticsQuery = {
    type: form.type,
    statistic: form.statistic,
    data_scope: form.dataScope,
    top_n: form.topN,
  }
  if (form.yearFrom !== null) query.year_from = form.yearFrom
  if (form.yearTo !== null) query.year_to = form.yearTo
  const topicIds = normalizeIds(form.topicIds)
  if (topicIds.length) query.topic_ids = topicIds
  const organizationIds = normalizeIds(form.organizationIds)
  if (organizationIds.length) query.organization_ids = organizationIds
  if (form.statistic === 'institution_ranking') {
    query.institution_role = form.institutionRole
  }
  if (form.statistic === 'topic_distribution') {
    query.system = form.topicSystem
    query.system_version = topicSystemVersions[form.topicSystem]
  }
  return query
}
