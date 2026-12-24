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
  rules: '排序规则',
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
  primary_identifier: '主标识',
  orcid: 'ORCID',
  openalex: 'OpenAlex 标识',
  patent_number: '专利号',
  grant_number: '项目批准号',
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

export function statisticalRolesForAchievementType(type: AchievementType): OrganizationRole[] {
  switch (type) {
    case 'paper':
      return ['affiliation']
    case 'patent':
      return ['rightsholder', 'applicant']
    case 'project':
      return ['host']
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

const explanationTokenLabels: Record<string, string> = {
  relevance: '相关性优先',
  time: '年份优先',
  exact_doi_tier_3: 'DOI 精确匹配优先置顶',
  exact_title_tier_2: '题名精确匹配次级置顶',
  exact_orcid_tier_3: 'ORCID 精确匹配优先置顶',
  exact_name_tier_2: '学者姓名精确匹配置顶',
  'weighted_bm25_title^5_keywords^3_author_names^2_venue^1':
    '按题名（5×）、关键词（3×）、作者（2×）、发表载体（1×）加权相关性排序',
  year_desc: '统计年份由近到远',
  public_id_asc: '规范标识升序稳定去重',
  real: '真实数据',
  simulated: '模拟数据',
  mixed: '混合数据',
  achievement: '成果检索',
  scholar: '学者检索',
  paper: '论文',
  patent: '专利',
  project: '项目',
  award: '获奖',
}

export function formatExplanationValue(value: unknown, mode?: 'achievement' | 'scholar'): string {
  if (typeof value === 'string') {
    if (mode === 'scholar') {
      if (value === 'exact_doi_tier_3') return 'ORCID / 规范标识精确匹配优先置顶'
      if (value === 'exact_title_tier_2') return '学者姓名与别名精确匹配次级置顶'
      if (value === 'weighted_bm25_title^5_keywords^3_author_names^2_venue^1') {
        return '按姓名、别名、机构与代表成果相关性综合排序'
      }
    }
    return explanationTokenLabels[value] ?? value
  }
  if (Array.isArray(value)) {
    return value.length
      ? value.map((item) => formatExplanationValue(item, mode)).join(' → ')
      : '无'
  }
  return formatValue(value)
}

export function formatSourceName(raw: string, url?: string | null): string {
  if (raw === 'openalex' || raw === 'openalex_works') return 'OpenAlex 学术论文库'
  if (raw === 'openalex_awards') return 'OpenAlex 科研项目库'
  if (raw === 'lens_patents') return 'The Lens 专利数据库'
  if (raw === 'haidian_public_files') return '官方公开文件导入源'
  if (raw === 'most_award') return '国家科学技术奖公报'
  if (raw === 'cie_award') return '中国电子学会科技奖公报'
  if (url) {
    try {
      const host = new URL(url).hostname.toLowerCase()
      if (host.includes('lens.org')) return 'The Lens 专利数据库'
      if (host.includes('openalex.org')) return 'OpenAlex 公开索引'
      if (host.includes('nsfc.gov.cn') || host.includes('kd.nsfc')) return '国家自然科学基金（NSFC）'
      if (host.includes('nsf.gov')) return '美国国家科学基金会（NSF）'
      if (host.includes('cnipa.gov.cn') || host.includes('patents.google.com')) return '公开专利文献库'
      if (host.includes('most.gov.cn') || host.includes('nosta.gov.cn')) return '国家科学技术奖公报'
      if (host.includes('cie.org.cn')) return '中国电子学会科技奖公报'
    } catch {
      // 忽略非法 URL
    }
  }
  if (/^real-seed-/i.test(raw)) return '官方公开名录'
  return raw
}

export function formatShortVersion(version: string | number | null | undefined): string {
  if (version === null || version === undefined || version === '') return '—'
  const text = String(version).replace(/^v/i, '')
  return text.length > 10 ? `v${text.slice(0, 8)}…` : `v${text}`
}

export function formatGroupedOrganizations(
  roles: Record<string, unknown>[],
  maxPerRole = 5,
  omitSingleAffiliationLabel = false,
): string {
  const byRole = new Map<string, string[]>()
  for (const role of roles) {
    const roleKey = typeof role.role === 'string' ? role.role : ''
    const roleLabel = roleKey
      ? (organizationRoleLabels[roleKey as OrganizationRole] ?? fieldLabel(roleKey))
      : '机构'
    const idVal =
      typeof role.id === 'string' && role.id
        ? role.id
        : typeof role.organization_id === 'string' && role.organization_id
          ? role.organization_id
          : ''
    const name =
      typeof role.name === 'string' && role.name.trim()
        ? role.name.trim()
        : idVal
          ? shortUuid(idVal)
          : '待核验机构'
    const list = byRole.get(roleLabel) ?? []
    if (!list.includes(name)) {
      list.push(name)
      byRole.set(roleLabel, list)
    }
  }
  const entries = [...byRole.entries()]
  return entries
    .map(([roleLabel, names]) => {
      const joined =
        names.length > maxPerRole
          ? `${names.slice(0, maxPerRole).join('、')} 等 ${names.length} 家`
          : names.join('、')
      if (omitSingleAffiliationLabel && entries.length === 1 && roleLabel === '署名机构') {
        return joined
      }
      return `${roleLabel}：${joined}`
    })
    .join(' ｜ ')
}

export interface ParsedAffiliation {
  name: string
  yearsSummary: string | null
}

export function parseScholarAffiliations(entries: string[]): ParsedAffiliation[] {
  if (!entries.length) return []
  const byOrg = new Map<string, Set<string>>()
  const order: string[] = []
  for (const raw of entries) {
    const trimmed = raw.trim()
    if (!trimmed) continue
    const match = trimmed.match(/^(.+?)\s*[/／]\s*(\d{4})$/)
    const org = match ? match[1].trim() : trimmed
    const year = match ? match[2] : null
    if (!byOrg.has(org)) {
      byOrg.set(org, new Set<string>())
      order.push(org)
    }
    if (year) byOrg.get(org)!.add(year)
  }
  return order.map((name) => {
    const sorted = [...(byOrg.get(name) ?? [])].sort()
    const yearsSummary = !sorted.length
      ? null
      : sorted.length <= 2
        ? sorted.join('、')
        : `${sorted[0]}–${sorted[sorted.length - 1]}`
    return { name, yearsSummary }
  })
}

export function formatScholarAffiliations(
  entries: string[],
  options?: { includeYears?: boolean },
): string {
  const parsed = parseScholarAffiliations(entries)
  if (!parsed.length) return ''
  const includeYears = options?.includeYears ?? false
  return parsed
    .map((item) =>
      includeYears && item.yearsSummary ? `${item.name}（${item.yearsSummary}）` : item.name,
    )
    .join('；')
}

export type ExplanationRow = { key: string; label: string; text: string }

export function explanationRows(
  value: Record<string, unknown> | null | undefined,
  mode?: 'achievement' | 'scholar',
): ExplanationRow[] {
  if (!value) return []
  return Object.entries(value).map(([key, item]) => ({
    key,
    label: fieldLabel(key),
    text: formatExplanationValue(item, mode),
  }))
}

export function missingFieldLabels(fields: string[] | null | undefined): string[] {
  return (fields ?? []).map((field) => fieldLabel(field))
}

export function formatMonthDay(value: string | null | undefined): string {
  return formatDate(value)
}

const CJK_RE = /[\u4e00-\u9fff\u3400-\u4dbf]/
const LATIN_RE = /[A-Za-z]/

export interface BilingualScholarName {
  primary: string
  secondary: string | null
  remainingAliases: string[]
}

export function formatBilingualScholarName(
  name: string,
  aliases?: string[] | null,
): BilingualScholarName {
  const cleanName = name.trim()
  const list = (aliases ?? []).map((a) => a.trim()).filter((a) => a && a.toLowerCase() !== cleanName.toLowerCase())
  if (!list.length) {
    return { primary: cleanName, secondary: null, remainingAliases: [] }
  }
  const hasCjk = CJK_RE.test(cleanName)
  if (!hasCjk) {
    const cjkAlias = list.find((a) => CJK_RE.test(a))
    if (cjkAlias) {
      return {
        primary: cjkAlias,
        secondary: cleanName,
        remainingAliases: list.filter((a) => a !== cjkAlias),
      }
    }
  } else {
    const latinAlias = list.find((a) => LATIN_RE.test(a) && !CJK_RE.test(a))
    if (latinAlias) {
      return {
        primary: cleanName,
        secondary: latinAlias,
        remainingAliases: list.filter((a) => a !== latinAlias),
      }
    }
  }
  return { primary: cleanName, secondary: null, remainingAliases: list }
}
