import type {
  AchievementSummary,
  AchievementType,
  ClaimState,
  DataScope,
  OrganizationOption,
  OrganizationRole,
  PublicAchievement,
  PublicScholar,
  PublicSourceReference,
  Schema,
  ScholarSummary,
  StoredDataScope,
  TopicOption,
  TopicSystem,
} from '../public-types.ts'

type TypeDetails = Schema['AchievementTypeDetails']
type ConfirmedScholar = PublicAchievement['confirmed_scholars'][number]
type OrganizationRelation = PublicAchievement['organization_relations'][number]
type ScholarRole = ConfirmedScholar['role']
type DatePrecision = PublicAchievement['date_precision']

export type MockTopic = {
  id: string
  name: string
  system: TopicSystem
  systemVersion: string
  code: string
  parentId: string | null
  active: boolean
  version: number
}

export type MockOrganization = OrganizationOption & {
  version: number
  sourceMappings: Record<string, unknown>[]
}

export type MockScholar = {
  public: PublicScholar
  affiliationOrgIds: string[]
  affiliationLabels: string[]
  missingFields: string[]
}

export type MockAchievement = {
  public: PublicAchievement
  missingFields: string[]
  topicIds: string[]
  confirmedScholarIds: string[]
  sourceNames: string[]
}

export function mockUuid(series: number, index: number): string {
  return `${String(series).padStart(8, '0')}-0000-4000-8000-${String(index).padStart(12, '0')}`
}

export const mockOrganizations: MockOrganization[] = [
  {
    id: mockUuid(2, 1),
    name: '示例大学计算机学院',
    version: 1,
    sourceMappings: [{ system: 'mock', code: 'DEMO-ORG-01', note: '本地演示机构' }],
  },
  {
    id: mockUuid(2, 2),
    name: '星河大学数据科学研究院',
    version: 1,
    sourceMappings: [{ system: 'mock', code: 'DEMO-ORG-02', note: '本地演示机构' }],
  },
  {
    id: mockUuid(2, 3),
    name: '明德大学人工智能学院',
    version: 1,
    sourceMappings: [{ system: 'mock', code: 'DEMO-ORG-03', note: '本地演示机构' }],
  },
  {
    id: mockUuid(2, 4),
    name: '示例科学院软件研究所',
    version: 1,
    sourceMappings: [{ system: 'mock', code: 'DEMO-ORG-04', note: '本地演示机构' }],
  },
]

export const mockTopicCatalog: MockTopic[] = [
  {
    id: mockUuid(1, 1),
    name: '人工智能',
    system: 'topic',
    systemVersion: 'topic-v1',
    code: 'T01',
    parentId: null,
    active: true,
    version: 1,
  },
  {
    id: mockUuid(1, 2),
    name: '数据科学',
    system: 'topic',
    systemVersion: 'topic-v1',
    code: 'T02',
    parentId: null,
    active: true,
    version: 1,
  },
  {
    id: mockUuid(1, 3),
    name: '软件工程',
    system: 'topic',
    systemVersion: 'topic-v1',
    code: 'T03',
    parentId: null,
    active: true,
    version: 1,
  },
  {
    id: mockUuid(1, 4),
    name: '信息检索',
    system: 'topic',
    systemVersion: 'topic-v1',
    code: 'T04',
    parentId: null,
    active: true,
    version: 1,
  },
  {
    id: mockUuid(1, 5),
    name: '软件测试',
    system: 'topic',
    systemVersion: 'topic-v1',
    code: 'T05',
    parentId: null,
    active: true,
    version: 1,
  },
  {
    id: mockUuid(11, 1),
    name: '计算机科学与技术',
    system: 'moe-2022',
    systemVersion: 'moe-2022-v1',
    code: '0812',
    parentId: null,
    active: true,
    version: 1,
  },
  {
    id: mockUuid(11, 2),
    name: '软件工程',
    system: 'moe-2022',
    systemVersion: 'moe-2022-v1',
    code: '0835',
    parentId: null,
    active: true,
    version: 1,
  },
]

export const mockTopicOptions: TopicOption[] = mockTopicCatalog.map((topic) => ({
  id: topic.id,
  name: topic.name,
  system: topic.system,
  systemVersion: topic.systemVersion,
  code: topic.code,
}))

const topicById = new Map(mockTopicCatalog.map((topic) => [topic.id, topic]))
const organizationById = new Map(mockOrganizations.map((organization) => [organization.id, organization]))

const topicT = {
  ai: mockUuid(1, 1),
  data: mockUuid(1, 2),
  software: mockUuid(1, 3),
  retrieval: mockUuid(1, 4),
  testing: mockUuid(1, 5),
  cs: mockUuid(11, 1),
  se: mockUuid(11, 2),
}

const org = {
  sampleUniversity: mockUuid(2, 1),
  galaxyUniversity: mockUuid(2, 2),
  mingdeUniversity: mockUuid(2, 3),
  sampleInstitute: mockUuid(2, 4),
}

export const mockScholarIds = {
  lin: mockUuid(3, 1),
  zhou: mockUuid(3, 2),
  shen: mockUuid(3, 3),
  chen: mockUuid(3, 4),
  xu: mockUuid(3, 5),
  su: mockUuid(3, 6),
  gu: mockUuid(3, 7),
  lu: mockUuid(3, 8),
} as const

function createScholar(input: {
  id: string
  name: string
  aliases: string[]
  biography: string
  topicIds: string[]
  claimState: ClaimState
  affiliationOrgIds: string[]
  affiliationLabels: string[]
  missingFields?: string[]
  publicUpdatedAt: string
}): MockScholar {
  return {
    public: {
      id: input.id,
      name: input.name,
      aliases: input.aliases,
      biography: input.biography,
      topic_ids: input.topicIds,
      claim_state: input.claimState,
      public_updated_at: input.publicUpdatedAt,
    },
    affiliationOrgIds: input.affiliationOrgIds,
    affiliationLabels: input.affiliationLabels,
    missingFields: input.missingFields ?? [],
  }
}

export const mockScholars: MockScholar[] = [
  createScholar({
    id: mockScholarIds.lin,
    name: '林知远',
    aliases: ['Zhiyuan Lin'],
    biography: '示例大学计算机学院副教授，研究信息检索、可解释排序与科研数据利用。',
    topicIds: [topicT.ai, topicT.retrieval, topicT.cs],
    claimState: 'claimed',
    affiliationOrgIds: [org.sampleUniversity],
    affiliationLabels: ['示例大学计算机学院（2020—至今）'],
    publicUpdatedAt: '2026-11-28T09:30:00.000Z',
  }),
  createScholar({
    id: mockScholarIds.zhou,
    name: '周予安',
    aliases: ['Yu-an Zhou'],
    biography: '星河大学数据科学研究院研究员，关注学术合作网络、图数据分析与可复现研究。',
    topicIds: [topicT.data, topicT.ai, topicT.cs],
    claimState: 'unclaimed',
    affiliationOrgIds: [org.galaxyUniversity],
    affiliationLabels: ['星河大学数据科学研究院（2019—至今）'],
    publicUpdatedAt: '2026-11-27T10:10:00.000Z',
  }),
  createScholar({
    id: mockScholarIds.shen,
    name: '沈清和',
    aliases: ['Qinghe Shen'],
    biography: '明德大学人工智能学院副教授，研究知识图谱、学术文本理解与实体关系抽取。',
    topicIds: [topicT.ai, topicT.retrieval, topicT.cs],
    claimState: 'claimed',
    affiliationOrgIds: [org.mingdeUniversity],
    affiliationLabels: ['明德大学人工智能学院（2020—至今）'],
    publicUpdatedAt: '2026-11-26T15:40:00.000Z',
  }),
  createScholar({
    id: mockScholarIds.chen,
    name: '陈思齐',
    aliases: ['Siqi Chen'],
    biography: '示例大学计算机学院讲师，研究方向为软件测试、缺陷定位与实证软件工程。',
    topicIds: [topicT.software, topicT.testing, topicT.se],
    claimState: 'unclaimed',
    affiliationOrgIds: [org.sampleUniversity],
    affiliationLabels: ['示例大学计算机学院（2021—至今）'],
    publicUpdatedAt: '2026-11-25T11:20:00.000Z',
  }),
  createScholar({
    id: mockScholarIds.xu,
    name: '许明远',
    aliases: ['Mingyuan Xu'],
    biography: '明德大学人工智能学院研究员，研究大语言模型、科研评价与可信机器学习。',
    topicIds: [topicT.ai, topicT.data, topicT.cs],
    claimState: 'unclaimed',
    affiliationOrgIds: [org.mingdeUniversity],
    affiliationLabels: ['明德大学人工智能学院（2018—至今）'],
    publicUpdatedAt: '2026-11-24T13:00:00.000Z',
  }),
  createScholar({
    id: mockScholarIds.su,
    name: '苏晚晴',
    aliases: ['Wanqing Su'],
    biography: '星河大学数据科学研究院副教授，关注开放科学、元数据治理与科研软件可持续性。',
    topicIds: [topicT.data, topicT.software, topicT.se],
    claimState: 'claimed',
    affiliationOrgIds: [org.galaxyUniversity],
    affiliationLabels: ['星河大学数据科学研究院（2017—至今）'],
    publicUpdatedAt: '2026-11-22T08:45:00.000Z',
  }),
  createScholar({
    id: mockScholarIds.gu,
    name: '顾言川',
    aliases: ['Yanchuan Gu'],
    biography: '明德大学人工智能学院副教授，研究图神经网络、推荐系统与知识图谱推理。',
    topicIds: [topicT.ai, topicT.data, topicT.cs],
    claimState: 'unclaimed',
    affiliationOrgIds: [org.mingdeUniversity],
    affiliationLabels: ['明德大学人工智能学院（2021—至今）'],
    publicUpdatedAt: '2026-11-21T16:15:00.000Z',
  }),
  createScholar({
    id: mockScholarIds.lu,
    name: '陆嘉木',
    aliases: ['Jiamu Lu'],
    biography: '示例科学院软件研究所副研究员，研究软件工程数据、缺陷分析与实证方法。',
    topicIds: [topicT.software, topicT.testing, topicT.se],
    claimState: 'claimed',
    affiliationOrgIds: [org.sampleInstitute],
    affiliationLabels: ['示例科学院软件研究所（2019—至今）'],
    publicUpdatedAt: '2026-11-20T09:05:00.000Z',
  }),
]

export const mockScholarById = new Map(mockScholars.map((scholar) => [scholar.public.id, scholar]))

export function mockScholarName(id: string): string {
  return mockScholarById.get(id)?.public.name ?? '未知学者'
}

/** 提取主机构显示名（去掉尾部年份括号），供新版协作图谱 Mock 使用。 */
export function mockScholarAffiliation(id: string): string | null {
  const label = mockScholarById.get(id)?.affiliationLabels[0]
  if (!label) return null
  const cleaned = label.replace(/（[^）]*）\s*$/, '').trim()
  return cleaned || null
}

function scholarRef(id: string, role: ScholarRole): ConfirmedScholar {
  const scholar = mockScholarById.get(id)
  if (!scholar) throw new Error(`mock scholar ${id} is missing`)
  return { id, name: scholar.public.name, role }
}

function organizationRef(role: OrganizationRole, id: string): OrganizationRelation {
  const organization = organizationById.get(id)
  if (!organization) throw new Error(`mock organization ${id} is missing`)
  return { role, id, name: organization.name }
}

function classificationList(topicIds: string[]) {
  return [...new Set(topicIds)]
    .map((id) => topicById.get(id))
    .filter((topic): topic is MockTopic => Boolean(topic))
    .map((topic) => ({
      system: topic.system,
      version: topic.systemVersion,
      code: topic.code,
      name: topic.name,
    }))
}

function sourceReference(
  sourceName: string,
  slug: string,
  capturedAt = '2026-11-20T08:00:00.000Z',
): PublicSourceReference {
  return {
    public_url: `https://example.org/share/sources/${slug}`,
    source_name: sourceName,
    captured_at: capturedAt,
  }
}

function realSources(slug: string): PublicSourceReference[] {
  return [
    sourceReference('示例学术索引', `${slug}/index`),
    sourceReference('公开机构档案（演示）', `${slug}/organization`, '2026-11-18T08:00:00.000Z'),
  ]
}

function simulatedSources(slug: string): PublicSourceReference[] {
  return [
    sourceReference('本地模拟数据生成器', `${slug}/simulated`),
  ]
}

function createAchievement(input: {
  id: string
  title: string
  statisticalYear: number | null
  datePrecision: DatePrecision
  dataScope: StoredDataScope
  typeDetails: TypeDetails
  identifiers: Record<string, string>
  authorsDisplay: string[]
  confirmedScholars: ConfirmedScholar[]
  organizationRelations: OrganizationRelation[]
  topicIds: string[]
  keywords: string[]
  sourceRefs: PublicSourceReference[]
  updatedAt?: string
  missingFields?: string[]
}): MockAchievement {
  const topicIds = [...new Set(input.topicIds)]
  const publicAchievement: PublicAchievement = {
    id: input.id,
    type: input.typeDetails.type,
    title: input.title,
    statistical_year: input.statisticalYear,
    date_precision: input.datePrecision,
    data_scope: input.dataScope,
    type_details: input.typeDetails,
    identifiers: input.identifiers,
    authors_display: input.authorsDisplay,
    confirmed_scholars: input.confirmedScholars,
    organization_relations: input.organizationRelations,
    classifications: classificationList(topicIds),
    keywords: input.keywords,
    source_refs: input.sourceRefs,
    updated_at: input.updatedAt ?? '2026-11-30T08:00:00.000Z',
  }
  return {
    public: publicAchievement,
    missingFields: input.missingFields ?? [],
    topicIds,
    confirmedScholarIds: [...new Set(input.confirmedScholars.map((scholar) => scholar.id))],
    sourceNames: [...new Set(input.sourceRefs.map((source) => source.source_name))],
  }
}

export const mockAchievementIds = {
  paperRanking: mockUuid(4, 1),
  paperCoauthor: mockUuid(4, 2),
  paperDisambiguation: mockUuid(4, 3),
  paperLlm: mockUuid(4, 4),
  paperOpenScience: mockUuid(4, 5),
  paperSimRecommend: mockUuid(4, 6),
  paperSimEvaluation: mockUuid(4, 7),
  paperTesting: mockUuid(4, 8),
  patentEntity: mockUuid(4, 9),
  patentRanking: mockUuid(4, 10),
  patentSimGeneration: mockUuid(4, 11),
  projectTrustedRetrieval: mockUuid(4, 12),
  projectCoauthorPlatform: mockUuid(4, 13),
  projectSimScale: mockUuid(4, 14),
  awardProgress: mockUuid(4, 15),
  awardYoungScientist: mockUuid(4, 16),
  awardTeaching: mockUuid(4, 17),
} as const

export const mockRedirectIds = {
  mergedWork: mockUuid(9, 1),
  splitWork: mockUuid(9, 2),
  mergedScholar: mockUuid(9, 3),
} as const

export const mockAchievements: MockAchievement[] = [
  createAchievement({
    id: mockAchievementIds.paperRanking,
    title: '面向科研数据的可解释检索排序方法',
    statisticalYear: 2024,
    datePrecision: 'day',
    dataScope: 'real',
    typeDetails: {
      type: 'paper',
      paper_kind: 'conference-paper',
      doi: '10.5555/share.demo.2024.001',
      venue: '示例学术会议 2024',
      published_on: '2024-05-18',
      abstract:
        '本文研究面向科研数据的检索排序方法，结合精确标识优先与字段加权相关性，同时给出可解释的排序依据。本条目为本地 Mock 演示数据。',
      open_access_url: 'https://example.org/share/oa/2024-001',
    },
    identifiers: { doi: '10.5555/share.demo.2024.001', demo_id: 'DEMO-P-2024-001' },
    authorsDisplay: ['林知远', '周予安', '叶清和'],
    confirmedScholars: [
      scholarRef(mockScholarIds.lin, 'author'),
      scholarRef(mockScholarIds.zhou, 'author'),
    ],
    organizationRelations: [organizationRef('affiliation', org.sampleUniversity)],
    topicIds: [topicT.retrieval, topicT.ai, topicT.cs],
    keywords: ['信息检索', '排序学习', '可解释性', '科研数据'],
    sourceRefs: realSources('demo-p-2024-001'),
  }),
  createAchievement({
    id: mockAchievementIds.paperCoauthor,
    title: '学术合作网络中的最短路径与证据追踪',
    statisticalYear: 2023,
    datePrecision: 'month',
    dataScope: 'real',
    typeDetails: {
      type: 'paper',
      paper_kind: 'conference-paper',
      doi: '10.5555/share.demo.2023.014',
      venue: '示例数据科学论坛 2023',
      published_on: '2023-08-12',
      abstract:
        '本文讨论学术合作网络上的无权最短路径查询、同长路径确定性选择与逐边论文证据组织方式，并说明可见性变化时的处理边界。本条目为本地 Mock 演示数据。',
      open_access_url: null,
    },
    identifiers: { doi: '10.5555/share.demo.2023.014', demo_id: 'DEMO-P-2023-014' },
    authorsDisplay: ['周予安', '沈清和', '顾言川'],
    confirmedScholars: [
      scholarRef(mockScholarIds.zhou, 'author'),
      scholarRef(mockScholarIds.shen, 'author'),
      scholarRef(mockScholarIds.gu, 'author'),
    ],
    organizationRelations: [
      organizationRef('affiliation', org.galaxyUniversity),
      organizationRef('affiliation', org.mingdeUniversity),
    ],
    topicIds: [topicT.data, topicT.ai, topicT.cs],
    keywords: ['合作网络', '最短路径', '证据追踪', '图数据', '信息检索', '知识图谱'],
    sourceRefs: realSources('demo-p-2023-014'),
    missingFields: ['open_access_url'],
  }),
  createAchievement({
    id: mockAchievementIds.paperDisambiguation,
    title: '面向异构学术资源的实体消歧方法',
    statisticalYear: 2022,
    datePrecision: 'year',
    dataScope: 'real',
    typeDetails: {
      type: 'paper',
      paper_kind: 'article',
      doi: '10.5555/share.demo.2022.008',
      venue: '示例情报学刊（演示）',
      published_on: '2022-03-01',
      abstract:
        '本文提出一种面向异构学术资源的实体消歧方法，利用来源内稳定标识与已确认外部标识构造证据链。本条目为本地 Mock 演示数据。',
      open_access_url: 'https://example.org/share/oa/2022-008',
    },
    identifiers: { doi: '10.5555/share.demo.2022.008', demo_id: 'DEMO-P-2022-008' },
    authorsDisplay: ['林知远', '苏晚晴'],
    confirmedScholars: [
      scholarRef(mockScholarIds.lin, 'author'),
      scholarRef(mockScholarIds.su, 'author'),
    ],
    organizationRelations: [
      organizationRef('affiliation', org.sampleUniversity),
      organizationRef('affiliation', org.galaxyUniversity),
    ],
    topicIds: [topicT.data, topicT.ai, topicT.cs],
    keywords: ['实体消歧', '异构数据', '知识图谱', '科研数据'],
    sourceRefs: realSources('demo-p-2022-008'),
  }),
  createAchievement({
    id: mockAchievementIds.paperLlm,
    title: '大语言模型辅助的学术成果分类',
    statisticalYear: 2025,
    datePrecision: 'day',
    dataScope: 'real',
    typeDetails: {
      type: 'paper',
      paper_kind: 'article',
      doi: '10.5555/share.demo.2025.003',
      venue: '示例人工智能学报（演示）',
      published_on: '2025-01-20',
      abstract: null,
      open_access_url: 'https://example.org/share/oa/2025-003',
    },
    identifiers: { doi: '10.5555/share.demo.2025.003', demo_id: 'DEMO-P-2025-003' },
    authorsDisplay: ['沈清和', '许明远'],
    confirmedScholars: [
      scholarRef(mockScholarIds.shen, 'author'),
      scholarRef(mockScholarIds.xu, 'author'),
    ],
    organizationRelations: [organizationRef('affiliation', org.mingdeUniversity)],
    topicIds: [topicT.ai, topicT.cs],
    keywords: ['大语言模型', '文本分类', '学术成果', '知识图谱'],
    sourceRefs: realSources('demo-p-2025-003'),
    missingFields: ['abstract'],
  }),
  createAchievement({
    id: mockAchievementIds.paperOpenScience,
    title: '开放科学环境下的学术成果溯源：一项探索性研究',
    statisticalYear: null,
    datePrecision: 'unknown',
    dataScope: 'real',
    typeDetails: {
      type: 'paper',
      paper_kind: 'preprint',
      doi: '10.5555/share.demo.preprint.07',
      venue: '预印本平台（演示）',
      published_on: null,
      abstract:
        '本文探索开放科学环境下学术成果溯源所需的最小元数据集合，并讨论日期与标识缺失时的展示边界。本条目为本地 Mock 演示数据。',
      open_access_url: 'https://example.org/share/oa/preprint-07',
    },
    identifiers: { doi: '10.5555/share.demo.preprint.07', demo_id: 'DEMO-P-PREPRINT-07' },
    authorsDisplay: ['苏晚晴', '陆嘉木'],
    confirmedScholars: [
      scholarRef(mockScholarIds.su, 'author'),
      scholarRef(mockScholarIds.lu, 'author'),
    ],
    organizationRelations: [
      organizationRef('affiliation', org.galaxyUniversity),
      organizationRef('affiliation', org.sampleInstitute),
    ],
    topicIds: [topicT.data, topicT.software, topicT.se],
    keywords: ['开放科学', '成果溯源', '元数据'],
    sourceRefs: realSources('demo-p-preprint-07'),
    missingFields: ['statistical_year', 'published_on'],
  }),
  createAchievement({
    id: mockAchievementIds.paperSimRecommend,
    title: '基于知识图谱的跨机构合作推荐（模拟）',
    statisticalYear: 2024,
    datePrecision: 'month',
    dataScope: 'simulated',
    typeDetails: {
      type: 'paper',
      paper_kind: 'conference-paper',
      doi: '10.5555/share.sim.2024.021',
      venue: '模拟数据会议 2024',
      published_on: '2024-09-15',
      abstract:
        '本文使用模拟合作网络演示基于知识图谱的跨机构合作推荐方法。本条目由本地模拟数据生成器产生，仅用于界面联调。',
      open_access_url: 'https://example.org/share/oa/sim-2024-021',
    },
    identifiers: { doi: '10.5555/share.sim.2024.021', demo_id: 'DEMO-P-SIM-2024-021' },
    authorsDisplay: ['顾言川', '陈思齐'],
    confirmedScholars: [
      scholarRef(mockScholarIds.gu, 'author'),
      scholarRef(mockScholarIds.chen, 'author'),
    ],
    organizationRelations: [
      organizationRef('affiliation', org.mingdeUniversity),
      organizationRef('affiliation', org.sampleUniversity),
    ],
    topicIds: [topicT.ai, topicT.data, topicT.cs],
    keywords: ['推荐系统', '知识图谱', '合作网络', '模拟数据'],
    sourceRefs: simulatedSources('demo-p-sim-2024-021'),
  }),
  createAchievement({
    id: mockAchievementIds.paperSimEvaluation,
    title: '面向科研评价的指标模型（模拟）',
    statisticalYear: 2022,
    datePrecision: 'year',
    dataScope: 'simulated',
    typeDetails: {
      type: 'paper',
      paper_kind: 'article',
      doi: '10.5555/share.sim.2022.010',
      venue: '模拟评价研究（演示）',
      published_on: '2022-06-01',
      abstract:
        '本文构造模拟科研评价指标，用于验证多维度统计与缺失量展示。本条目由本地模拟数据生成器产生。',
      open_access_url: 'https://example.org/share/oa/sim-2022-010',
    },
    identifiers: { doi: '10.5555/share.sim.2022.010', demo_id: 'DEMO-P-SIM-2022-010' },
    authorsDisplay: ['许明远', '周予安'],
    confirmedScholars: [
      scholarRef(mockScholarIds.xu, 'author'),
      scholarRef(mockScholarIds.zhou, 'author'),
    ],
    organizationRelations: [
      organizationRef('affiliation', org.mingdeUniversity),
      organizationRef('affiliation', org.galaxyUniversity),
    ],
    topicIds: [topicT.data, topicT.cs],
    keywords: ['科研评价', '指标模型', '模拟数据', '知识图谱', '推荐系统'],
    sourceRefs: simulatedSources('demo-p-sim-2022-010'),
  }),
  createAchievement({
    id: mockAchievementIds.paperTesting,
    title: '科研软件缺陷定位的数据集研究',
    statisticalYear: 2020,
    datePrecision: 'month',
    dataScope: 'real',
    typeDetails: {
      type: 'paper',
      paper_kind: 'article',
      doi: '10.5555/share.demo.2020.022',
      venue: '示例软件工程会议 2020',
      published_on: '2020-11-05',
      abstract:
        '本文整理科研软件缺陷定位数据集，并报告来源中机构字段缺失时的处理方式。本条目为本地 Mock 演示数据。',
      open_access_url: 'https://example.org/share/oa/2020-022',
    },
    identifiers: { doi: '10.5555/share.demo.2020.022', demo_id: 'DEMO-P-2020-022' },
    authorsDisplay: ['陈思齐', '陆嘉木'],
    confirmedScholars: [
      scholarRef(mockScholarIds.chen, 'author'),
      scholarRef(mockScholarIds.lu, 'author'),
    ],
    organizationRelations: [],
    topicIds: [topicT.software, topicT.testing, topicT.se],
    keywords: ['缺陷定位', '软件测试', '数据集', '科研数据'],
    sourceRefs: realSources('demo-p-2020-022'),
    missingFields: ['organization_relations'],
  }),
  createAchievement({
    id: mockAchievementIds.patentEntity,
    title: '一种基于图神经网络的学术实体匹配方法',
    statisticalYear: 2024,
    datePrecision: 'day',
    dataScope: 'real',
    typeDetails: {
      type: 'patent',
      office: 'CN',
      application_number: 'CN202410000001.2',
      publication_numbers: ['CN118000001A', 'CN118000001B'],
      patent_kind: 'invention',
      applied_on: '2024-01-10',
      granted_on: '2024-11-12',
      grant_evidence_url: 'https://example.org/share/patents/2024-001/grant',
      legal_status: '授权',
      applied_on_precision: 'day',
      granted_on_precision: 'day',
      publication_versions: [
        {
          publication_number: 'CN118000001A',
          office: 'CN',
          kind_code: 'A',
          published_on: '2024-05-17',
          published_on_precision: 'day',
          source_record_id: mockUuid(6, 1),
          is_grant: false,
        },
      ],
    },
    identifiers: {
      application_number: 'CN202410000001.2',
      publication_number: 'CN118000001B',
    },
    authorsDisplay: ['顾言川', '沈清和'],
    confirmedScholars: [
      scholarRef(mockScholarIds.gu, 'inventor'),
      scholarRef(mockScholarIds.shen, 'inventor'),
    ],
    organizationRelations: [
      organizationRef('rightsholder', org.mingdeUniversity),
      organizationRef('applicant', org.mingdeUniversity),
    ],
    topicIds: [topicT.ai, topicT.data, topicT.cs],
    keywords: ['图神经网络', '实体匹配', '学术实体'],
    sourceRefs: realSources('demo-patent-2024-001'),
  }),
  createAchievement({
    id: mockAchievementIds.patentRanking,
    title: '一种科研数据检索结果的去重排序装置',
    statisticalYear: 2022,
    datePrecision: 'day',
    dataScope: 'real',
    typeDetails: {
      type: 'patent',
      office: 'CN',
      application_number: 'CN202210000002.3',
      publication_numbers: ['CN114000002A'],
      patent_kind: 'utility_model',
      applied_on: '2022-01-06',
      granted_on: '2022-12-20',
      grant_evidence_url: 'https://example.org/share/patents/2022-002/grant',
      legal_status: '授权',
      applied_on_precision: 'day',
      granted_on_precision: 'day',
    },
    identifiers: {
      application_number: 'CN202210000002.3',
      publication_number: 'CN114000002A',
    },
    authorsDisplay: ['林知远', '周予安'],
    confirmedScholars: [
      scholarRef(mockScholarIds.lin, 'inventor'),
      scholarRef(mockScholarIds.zhou, 'inventor'),
    ],
    organizationRelations: [
      organizationRef('rightsholder', org.sampleUniversity),
      organizationRef('applicant', org.sampleUniversity),
    ],
    topicIds: [topicT.retrieval, topicT.software, topicT.cs],
    keywords: ['检索排序', '去重', '科研数据'],
    sourceRefs: realSources('demo-patent-2022-002'),
  }),
  createAchievement({
    id: mockAchievementIds.patentSimGeneration,
    title: '一种模拟科研数据生成方法（模拟）',
    statisticalYear: 2023,
    datePrecision: 'month',
    dataScope: 'simulated',
    typeDetails: {
      type: 'patent',
      office: 'CN',
      application_number: 'CN202310000003.4',
      publication_numbers: ['CN116000003A'],
      patent_kind: 'invention',
      applied_on: '2023-03-15',
      granted_on: '2023-10-10',
      grant_evidence_url: 'https://example.org/share/patents/sim-2023-003/grant',
      legal_status: '授权',
      applied_on_precision: 'month',
      granted_on_precision: 'month',
    },
    identifiers: {
      application_number: 'CN202310000003.4',
      publication_number: 'CN116000003A',
    },
    authorsDisplay: ['陈思齐'],
    confirmedScholars: [scholarRef(mockScholarIds.chen, 'inventor')],
    organizationRelations: [
      organizationRef('rightsholder', org.sampleInstitute),
      organizationRef('applicant', org.sampleInstitute),
    ],
    topicIds: [topicT.data, topicT.software, topicT.se],
    keywords: ['模拟数据', '数据生成', '科研数据'],
    sourceRefs: simulatedSources('demo-patent-sim-2023-003'),
  }),
  createAchievement({
    id: mockAchievementIds.projectTrustedRetrieval,
    title: '面向开放学术数据的可信检索关键技术研究',
    statisticalYear: 2023,
    datePrecision: 'day',
    dataScope: 'real',
    typeDetails: {
      type: 'project',
      funder: '示例国家科研基金',
      approval_number: 'DEMO-2023-001',
      program: '示例重点研发计划',
      start_on: '2023-01-01',
      end_on: '2025-12-31',
      status: 'completed',
      amount: 680000,
      currency: 'CNY',
      start_on_precision: 'day',
      end_on_precision: 'day',
      funding_events: [
        {
          year: 2023,
          amount: 680000,
          currency: 'CNY',
          funder: '示例国家科研基金',
          source_record_id: mockUuid(6, 2),
          evidence: [
            {
              kind: 'public_url',
              url: 'https://example.org/share/funding/2023-001',
              explanation: '项目立项公开通告（演示链接）。',
            },
          ],
        },
      ],
    },
    identifiers: { approval_number: 'DEMO-2023-001', demo_id: 'DEMO-PRJ-2023-001' },
    authorsDisplay: ['林知远', '周予安'],
    confirmedScholars: [
      scholarRef(mockScholarIds.lin, 'principal_investigator'),
      scholarRef(mockScholarIds.zhou, 'participant'),
    ],
    organizationRelations: [
      organizationRef('host', org.sampleUniversity),
      organizationRef('implementer', org.mingdeUniversity),
    ],
    topicIds: [topicT.retrieval, topicT.ai, topicT.cs],
    keywords: ['科研数据', '可信检索', '开放学术数据'],
    sourceRefs: realSources('demo-project-2023-001'),
  }),
  createAchievement({
    id: mockAchievementIds.projectCoauthorPlatform,
    title: '科研合作网络分析平台',
    statisticalYear: 2021,
    datePrecision: 'month',
    dataScope: 'real',
    typeDetails: {
      type: 'project',
      funder: '示例高校科研专项',
      approval_number: 'DEMO-2021-018',
      program: null,
      start_on: '2021-06-01',
      end_on: '2023-05-31',
      status: 'completed',
      amount: 320000,
      currency: 'CNY',
      start_on_precision: 'month',
      end_on_precision: 'month',
    },
    identifiers: { approval_number: 'DEMO-2021-018', demo_id: 'DEMO-PRJ-2021-018' },
    authorsDisplay: ['周予安', '沈清和'],
    confirmedScholars: [
      scholarRef(mockScholarIds.zhou, 'principal_investigator'),
      scholarRef(mockScholarIds.shen, 'participant'),
    ],
    organizationRelations: [
      organizationRef('host', org.galaxyUniversity),
      organizationRef('implementer', org.mingdeUniversity),
    ],
    topicIds: [topicT.data, topicT.ai, topicT.cs],
    keywords: ['合作网络', '分析平台', '图数据'],
    sourceRefs: realSources('demo-project-2021-018'),
  }),
  createAchievement({
    id: mockAchievementIds.projectSimScale,
    title: '百万级模拟学术数据生成与评测项目（模拟）',
    statisticalYear: 2024,
    datePrecision: 'year',
    dataScope: 'simulated',
    typeDetails: {
      type: 'project',
      funder: '示例模拟环境',
      approval_number: 'SIM-2024-003',
      program: '模拟数据集计划',
      start_on: '2024-01-01',
      end_on: '2026-12-31',
      status: 'ongoing',
      amount: 1500000,
      currency: 'CNY',
      start_on_precision: 'year',
      end_on_precision: 'year',
    },
    identifiers: { approval_number: 'SIM-2024-003', demo_id: 'DEMO-PRJ-SIM-2024-003' },
    authorsDisplay: ['许明远', '陈思齐'],
    confirmedScholars: [
      scholarRef(mockScholarIds.xu, 'principal_investigator'),
      scholarRef(mockScholarIds.chen, 'participant'),
    ],
    organizationRelations: [
      organizationRef('host', org.sampleInstitute),
      organizationRef('implementer', org.mingdeUniversity),
    ],
    topicIds: [topicT.data, topicT.ai, topicT.cs],
    keywords: ['模拟数据', '数据生成', '容量评测'],
    sourceRefs: simulatedSources('demo-project-sim-2024-003'),
  }),
  createAchievement({
    id: mockAchievementIds.awardProgress,
    title: '2024年度示例科技进步奖',
    statisticalYear: 2024,
    datePrecision: 'day',
    dataScope: 'real',
    typeDetails: {
      type: 'award',
      award_system: '示例科学技术奖励',
      award_year: 2024,
      category: '自然科学类',
      grade: '一等奖',
      official_entry_id: 'DEMO-A-2024-014',
      announcement_url: 'https://example.org/share/awards/2024-014',
      issuer: '示例奖励委员会',
      announcement_date: '2024-12-15',
      announcement_date_precision: 'day',
      release_status: 'official',
      identifier_type: 'official',
      local_sequence: null,
    },
    identifiers: { official_entry_id: 'DEMO-A-2024-014' },
    authorsDisplay: ['林知远', '周予安'],
    confirmedScholars: [
      scholarRef(mockScholarIds.lin, 'recipient'),
      scholarRef(mockScholarIds.zhou, 'recipient'),
    ],
    organizationRelations: [organizationRef('completing_organization', org.sampleUniversity)],
    topicIds: [topicT.ai, topicT.retrieval, topicT.cs],
    keywords: ['科技进步', '信息检索', '科研数据'],
    sourceRefs: realSources('demo-award-2024-014'),
  }),
  createAchievement({
    id: mockAchievementIds.awardYoungScientist,
    title: '2022年度示例青年科学家奖',
    statisticalYear: 2022,
    datePrecision: 'year',
    dataScope: 'real',
    typeDetails: {
      type: 'award',
      award_system: '示例科学技术奖励',
      award_year: 2022,
      category: '青年科技奖',
      grade: null,
      official_entry_id: 'DEMO-A-2022-006',
      announcement_url: 'https://example.org/share/awards/2022-006',
      issuer: '示例奖励委员会',
      announcement_date: '2022-10-01',
      announcement_date_precision: 'year',
      release_status: 'official',
      identifier_type: 'official',
      local_sequence: null,
    },
    identifiers: { official_entry_id: 'DEMO-A-2022-006' },
    authorsDisplay: ['沈清和'],
    confirmedScholars: [scholarRef(mockScholarIds.shen, 'recipient')],
    organizationRelations: [organizationRef('completing_organization', org.mingdeUniversity)],
    topicIds: [topicT.ai, topicT.cs],
    keywords: ['青年科学家', '知识图谱', '学术文本'],
    sourceRefs: realSources('demo-award-2022-006'),
  }),
  createAchievement({
    id: mockAchievementIds.awardTeaching,
    title: '2025年度演示教学成果奖（模拟）',
    statisticalYear: 2025,
    datePrecision: 'day',
    dataScope: 'simulated',
    typeDetails: {
      type: 'award',
      award_system: '示例教学奖励（模拟）',
      award_year: 2025,
      category: '教学成果类',
      grade: '二等奖',
      official_entry_id: 'DEMO-A-SIM-2025-002',
      announcement_url: 'https://example.org/share/awards/sim-2025-002',
      issuer: '示例模拟评审组',
      announcement_date: '2025-09-10',
      announcement_date_precision: 'day',
      release_status: 'official',
      identifier_type: 'local',
      local_sequence: 'SIM-002',
    },
    identifiers: { official_entry_id: 'DEMO-A-SIM-2025-002' },
    authorsDisplay: ['苏晚晴', '陆嘉木'],
    confirmedScholars: [
      scholarRef(mockScholarIds.su, 'recipient'),
      scholarRef(mockScholarIds.lu, 'recipient'),
    ],
    organizationRelations: [organizationRef('completing_organization', org.galaxyUniversity)],
    topicIds: [topicT.data, topicT.software, topicT.se],
    keywords: ['教学成果', '科研软件', '模拟数据'],
    sourceRefs: simulatedSources('demo-award-sim-2025-002'),
  }),
]

export const mockAchievementById = new Map(
  mockAchievements.map((achievement) => [achievement.public.id, achievement]),
)

export function mockAchievementsForScholar(scholarId: string): MockAchievement[] {
  return mockAchievements.filter((achievement) =>
    achievement.confirmedScholarIds.includes(scholarId),
  )
}

export function mockScopeMatches(
  scope: StoredDataScope,
  requested: DataScope | undefined,
): boolean {
  const effective = requested ?? 'real'
  return effective === 'mixed' || successfulScope(scope, effective)
}

function successfulScope(scope: StoredDataScope, requested: Exclude<DataScope, 'mixed'>): boolean {
  return scope === requested
}

export function mockAchievementSummary(achievement: MockAchievement): AchievementSummary {
  const item = achievement.public
  return {
    id: item.id,
    type: item.type,
    title: item.title,
    statistical_year: item.statistical_year,
    authors_display: item.authors_display,
    confirmed_scholar_ids: item.confirmed_scholars.map((scholar) => scholar.id),
    organization_roles: item.organization_relations.map((relation) => ({ ...relation })),
    source_names: [...achievement.sourceNames],
    data_scope: item.data_scope,
    missing_fields: [...achievement.missingFields],
  }
}

function representativeAchievements(scholarId: string, queryScope: DataScope | undefined) {
  return mockAchievementsForScholar(scholarId)
    .filter((achievement) => mockScopeMatches(achievement.public.data_scope, queryScope))
    .sort((left, right) => {
      const leftYear = left.public.statistical_year ?? -1
      const rightYear = right.public.statistical_year ?? -1
      return rightYear - leftYear || left.public.id.localeCompare(right.public.id)
    })
    .slice(0, 2)
    .map((achievement) => ({
      id: achievement.public.id,
      title: achievement.public.title,
      type: achievement.public.type,
      statistical_year: achievement.public.statistical_year,
      data_scope: achievement.public.data_scope,
    }))
}

export function mockScholarSummary(scholar: MockScholar, scope: DataScope): ScholarSummary {
  return {
    id: scholar.public.id,
    name: scholar.public.name,
    aliases: [...scholar.public.aliases],
    source_affiliation_and_years: [...scholar.affiliationLabels],
    representative_achievements: representativeAchievements(scholar.public.id, scope),
    claim_state: scholar.public.claim_state,
    portal_url: `/scholars/${scholar.public.id}`,
    missing_fields: [...scholar.missingFields],
  }
}

export function mockScholarScopeBucket(scholar: MockScholar, scope: DataScope): StoredDataScope {
  const achievements = mockAchievementsForScholar(scholar.public.id).filter((achievement) =>
    mockScopeMatches(achievement.public.data_scope, scope),
  )
  return achievements.some((achievement) => achievement.public.data_scope === 'real')
    ? 'real'
    : 'simulated'
}

export function mockKeywordCoverage(keywordLists: string[][]): number | null {
  if (keywordLists.length === 0) return null
  return keywordLists.filter((keywords) => keywords.length > 0).length / keywordLists.length
}

export function mockTopicNames(topicIds: string[]): string[] {
  return topicIds
    .map((id) => topicById.get(id))
    .filter((topic): topic is MockTopic => Boolean(topic))
    .map((topic) => topic.name)
}

export function mockOrganizationName(id: string): string {
  return organizationById.get(id)?.name ?? id
}

export const mockDatasetKinds: AchievementType[] = ['paper', 'patent', 'project', 'award']

export const mockNoiseKeywords = new Set([
  'china',
  'chinese',
  'study',
  'research',
  'analysis',
  'model',
  'models',
  'method',
  'methods',
  'system',
  'systems',
  'application',
  'applications',
  'data',
  '中国',
  '我国',
  '研究',
  '方法',
  '装置',
  '系统',
  '设备',
  '技术',
  '应用',
  '分析',
  '设计',
  '平台',
  '模拟数据',
  '学术成果',
  '科技进步',
  '青年科学家',
  '教学成果',
])

export const mockKeywordSynonyms: Record<string, string> = {
  llm: 'large language models',
  llms: 'large language models',
  'large language model': 'large language models',
  gnn: 'graph neural networks',
  gnns: 'graph neural networks',
  'graph neural network': 'graph neural networks',
  大模型: '大语言模型',
  锂电池: '锂离子电池',
}

export const mockKeywordAcronyms: Record<string, string> = {
  llm: 'LLM',
  llms: 'LLMs',
  ai: 'AI',
  iot: 'IoT',
  gnn: 'GNN',
  cnn: 'CNN',
  nlp: 'NLP',
  uav: 'UAV',
  uavs: 'UAVs',
  '5g': '5G',
  '6g': '6G',
  'covid-19': 'COVID-19',
  vlm: 'VLM',
  vlms: 'VLMs',
  mllm: 'MLLM',
  fpga: 'FPGA',
  gpu: 'GPU',
}

export const mockEnglishMinorWords = new Set([
  'of',
  'in',
  'for',
  'and',
  'on',
  'to',
  'with',
  'by',
  'at',
  'from',
  'as',
  'the',
  'a',
  'an',
])
