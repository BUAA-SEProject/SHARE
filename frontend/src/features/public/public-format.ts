import type {
  AchievementType,
  ClaimState,
  DataScope,
  OrganizationRole,
  StatisticsName,
  StoredDataScope,
  TopicSystem,
} from './public-types'

export type SortMode = 'relevance' | 'time'

export const dataScopeLabels: Record<DataScope, string> = {
  real: '真实数据',
  simulated: '模拟数据',
  mixed: '混合数据',
}

export const storedScopeLabels: Record<StoredDataScope, string> = {
  real: '真实数据',
  simulated: '模拟数据',
}

export const achievementTypeLabels: Record<AchievementType, string> = {
  paper: '论文',
  patent: '专利',
  project: '项目',
  award: '获奖',
}

export const achievementTypeOrder: AchievementType[] = ['paper', 'patent', 'project', 'award']

export const claimStateLabels: Record<ClaimState, string> = {
  unclaimed: '待认领',
  claimed: '已认领',
}

export const datePrecisionLabels: Record<string, string> = {
  day: '精确到日',
  month: '精确到月',
  year: '精确到年',
  unknown: '日期精度未知',
}

export const organizationRoleLabels: Record<OrganizationRole, string> = {
  affiliation: '署名机构',
  applicant: '申请人',
  rightsholder: '权利人',
  host: '依托单位',
  implementer: '实施单位',
  completing_organization: '完成单位',
}

export const scholarRoleLabels: Record<string, string> = {
  author: '作者',
  inventor: '发明人',
  individual_applicant: '个人申请人',
  individual_rightsholder: '个人权利人',
  principal_investigator: '项目负责人',
  participant: '参与人',
  recipient: '获奖人',
}

export const paperKindLabels: Record<string, string> = {
  article: '期刊论文',
  'conference-paper': '会议论文',
  preprint: '预印本',
}

export const patentKindLabels: Record<string, string> = {
  invention: '发明专利',
  utility_model: '实用新型',
  design: '外观设计',
  unknown: '类型未知',
}

export const projectStatusLabels: Record<string, string> = {
  planned: '计划中',
  ongoing: '进行中',
  completed: '已结题',
  terminated: '已终止',
  unknown: '状态未知',
}

export const awardReleaseStatusLabels: Record<string, string> = {
  nominated: '已提名',
  accepted: '已受理',
  publicized: '已公示',
  official: '已正式发布',
  unknown: '状态未知',
}

export const awardIdentifierTypeLabels: Record<string, string> = {
  official: '官方编号',
  local: '本地编号',
  unknown: '编号类型未知',
}

export const statisticLabels: Record<StatisticsName, string> = {
  institution_ranking: '机构排名',
  topic_distribution: '领域分布',
  keyword_trend: '热词趋势',
}

export const topicSystemLabels: Record<TopicSystem, string> = {
  topic: '平台主题',
  'moe-2022': '教育部学科（2022）',
}

export const topicSystemVersions: Record<TopicSystem, string> = {
  topic: 'topic-v1',
  'moe-2022': 'moe-2022-v1',
}

export const sortLabels: Record<SortMode, string> = {
  relevance: '相关性优先',
  time: '年份优先',
}

const fieldLabels: Record<string, string> = {
  title: '标题',
  name: '姓名',
  q: '关键词',
  mode: '检索模式',
  types: '成果类型',
  year_from: '起始年份',
  year_to: '结束年份',
  data_scope: '数据范围',
  sort: '排序',
  page_size: '每页条数',
  topic_ids: '领域',
  organization_ids: '机构',
  organization_role: '机构角色',
  vector: '向量',
  fields: '字段',
  weights: '权重',
  level: '层级',
  levels: '层级规则',
  rule: '规则',
  reason: '原因',
  explanation: '说明',
  formula: '公式',
  tie_breaker: '同分规则',
  tiebreak: '同分规则',
  exact_match: '精确匹配',
  exact_title: '题名精确置顶',
  exact_doi: 'DOI 精确置顶',
  ranking: '排序规则',
  note: '备注',
  statistical_year: '统计年份',
  date_precision: '日期精度',
  organization_relations: '机构关系',
  generated_at: '生成时间',
  cutoff_at: '统计截止',
  data_version: '数据版本',
  snapshot_id: '快照',
  expires_at: '快照有效期',
  score: '得分',
  bm25: 'BM25',
  r_formula: 'R 公式',
  mode_name: '模式',
  paper_kind: '论文类别',
  doi: 'DOI',
  venue: '发表载体',
  published_on: '发表日期',
  abstract: '摘要',
  open_access_url: '开放获取链接',
  office: '专利局',
  application_number: '申请号',
  publication_numbers: '公开号',
  patent_kind: '专利类型',
  applied_on: '申请日',
  granted_on: '授权日',
  grant_evidence_url: '授权依据链接',
  legal_status: '法律状态',
  applied_on_precision: '申请日精度',
  granted_on_precision: '授权日精度',
  publication_versions: '公开版本',
  funder: '资助机构',
  approval_number: '批准号',
  program: '项目计划',
  start_on: '开始日期',
  end_on: '结束日期',
  status: '状态',
  amount: '经费',
  currency: '币种',
  start_on_precision: '开始日期精度',
  end_on_precision: '结束日期精度',
  funding_events: '经费事件',
  award_system: '奖励体系',
  award_year: '获奖年度',
  category: '奖励类别',
  grade: '等级',
  official_entry_id: '官方条目编号',
  announcement_url: '公告链接',
  issuer: '授奖单位',
  announcement_date: '公告日期',
  announcement_date_precision: '公告日期精度',
  release_status: '发布状态',
  identifier_type: '编号类型',
  local_sequence: '本地序号',
  type: '类型',
  raw: '原始信息',
}

export function fieldLabel(key: string): string {
  return fieldLabels[key] ?? key.replaceAll('_', ' ')
}

export function formatValue(value: unknown): string {
  if (value === null || value === undefined || value === '') return '未提供'
  if (typeof value === 'string') return value
  if (typeof value === 'number') return formatNumber(value)
  if (typeof value === 'boolean') return value ? '是' : '否'
  if (Array.isArray(value)) return value.length ? value.map(formatValue).join('、') : '无'
  if (typeof value === 'object') {
    try {
      return JSON.stringify(value)
    } catch {
      return String(value)
    }
  }
  return String(value)
}

export function formatNumber(value: number): string {
  return Number.isFinite(value) ? new Intl.NumberFormat('zh-CN').format(value) : '—'
}

export function formatPercent(fraction: number | null | undefined): string {
  if (fraction === null || fraction === undefined || !Number.isFinite(fraction)) return '无数据'
  return `${(fraction * 100).toFixed(1)}%`
}

export function formatAmount(amount: number | null | undefined, currency: string | null | undefined): string {
  if (amount === null || amount === undefined) return '未提供'
  if (currency) {
    try {
      return new Intl.NumberFormat('zh-CN', { style: 'currency', currency }).format(amount)
    } catch {
      // 非法/未定义的币种按原始数值展示，避免让整个详情页因格式器报错。
    }
  }
  return `${formatNumber(amount)}${currency ? ` ${currency}` : ''}`
}

export function formatDate(value: string | null | undefined): string {
  if (!value) return '未提供'
  if (!value.includes('T')) return value
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  return new Intl.DateTimeFormat('zh-CN', { year: 'numeric', month: '2-digit', day: '2-digit' }).format(date)
}

export function formatDateTime(value: string | null | undefined): string {
  if (!value) return '—'
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  return new Intl.DateTimeFormat('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  }).format(date)
}

export function formatYear(value: number | null | undefined): string {
  return value === null || value === undefined ? '年份未知' : `${value} 年`
}

export function shortUuid(id: string): string {
  return id.length > 12 ? `${id.slice(0, 8)}…` : id
}

export function isValidUuid(value: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value.trim())
}

export function rolesForAchievementType(type: AchievementType): OrganizationRole[] {
  switch (type) {
    case 'paper':
      return ['affiliation']
    case 'patent':
      return ['rightsholder', 'applicant']
    case 'project':
      return ['host', 'implementer']
    case 'award':
      return ['completing_organization']
  }
}

export function defaultOrganizationRole(type: AchievementType): OrganizationRole {
  switch (type) {
    case 'paper':
      return 'affiliation'
    case 'patent':
      return 'rightsholder'
    case 'project':
      return 'host'
    case 'award':
      return 'completing_organization'
  }
}

export type ExplanationRow = { key: string; label: string; text: string }

export function explanationRows(value: Record<string, unknown> | null | undefined): ExplanationRow[] {
  if (!value) return []
  return Object.entries(value).map(([key, item]) => ({
    key,
    label: fieldLabel(key),
    text: formatValue(item),
  }))
}

export function missingFieldLabels(fields: string[] | null | undefined): string[] {
  return (fields ?? []).map((field) => fieldLabel(field))
}

export function formatMonthDay(value: string | null | undefined): string {
  return formatDate(value)
}
