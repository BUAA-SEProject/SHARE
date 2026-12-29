import assert from 'node:assert/strict'
import test from 'node:test'

import {
  defaultOrganizationRole,
  explanationRows,
  fieldLabel,
  formatBilingualScholarName,
  formatPercent,
  rolesForAchievementType,
  sortLabels,
} from '../public-format.ts'
import {
  buildGraphQuery,
  buildSearchQuery,
  buildStatisticsQuery,
  defaultGraphForm,
  defaultSearchForm,
  defaultStatisticsForm,
  graphFormErrors,
  searchFormErrors,
  statisticsFormErrors,
} from '../public-query.ts'
import { PublicApiError } from '../public-errors.ts'
import {
  mockGetAchievement,
  mockGetCollaborationGraph,
  mockGetCollaborationTeamDetail,
  mockGetCollaborationTeamEdgeEvidence,
  mockGetCollaborationTeams,
  mockGetEdgeEvidence,
  mockGetKeywordInsights,
  mockGetPublicHomeOverview,
  mockGetScholar,
  mockGetShortestPath,
  mockGetStatistics,
  mockListTopics,
  mockSearchAchievements,
  mockSearchOrganizations,
  mockSearchScholars,
} from '../mocks/index.ts'
import { mockAchievementIds, mockRedirectIds, mockScholarIds } from '../mocks/data.ts'

function expectApiError(action, code, status) {
  assert.throws(action, (error) => {
    assert.ok(error instanceof PublicApiError)
    assert.equal(error.code, code)
    assert.equal(error.status, status)
    return true
  })
}

test('搜索表单：规范化查询并强制模式相关性', () => {
  const form = defaultSearchForm()
  Object.assign(form, {
    q: '  科研数据  ',
    types: ['award', 'paper'],
    yearFrom: 2020,
    yearTo: 2024,
    topicIds: ['topic-b', 'topic-a', 'topic-b'],
    organizationIds: ['org-b', 'org-a'],
    dataScope: 'mixed',
    sort: 'time',
    pageSize: 10,
  })
  const query = buildSearchQuery(form)
  assert.equal(query.mode, 'achievement')
  assert.equal(query.q, '科研数据')
  assert.deepEqual(query.types, ['paper', 'award'])
  assert.deepEqual(query.topic_ids, ['topic-a', 'topic-b'])
  assert.deepEqual(query.organization_ids, ['org-a', 'org-b'])
  assert.equal(query.organization_role, undefined)
  assert.equal(query.data_scope, 'mixed')
  assert.equal(query.sort, 'time')
  assert.equal(query.page_size, 10)
  assert.equal(query.cursor, undefined)

  const singleTypeQuery = buildSearchQuery({ ...form, types: ['paper'], organizationRole: 'affiliation' })
  assert.equal(singleTypeQuery.organization_role, 'affiliation')

  assert.equal(buildSearchQuery(form, '123').cursor, '123')

  const scholarQuery = buildSearchQuery({ ...form, mode: 'scholar' })
  assert.equal(scholarQuery.mode, 'scholar')
  assert.equal(scholarQuery.types, undefined)
  assert.equal(scholarQuery.organization_role, undefined)

  const errors = searchFormErrors({ ...form, types: ['award', 'paper'], organizationRole: 'affiliation' })
  assert.ok(errors.some((message) => message.includes('指定机构角色时只能选择一种成果类型')))
  assert.ok(
    searchFormErrors({ ...form, types: ['paper'], yearFrom: 2025, yearTo: 2024 }).some((message) =>
      message.includes('起始年份不能晚于结束年份'),
    ),
  )
})

test('统计与图查询：按统计口径附加角色和分类体系', () => {
  const ranking = buildStatisticsQuery(defaultStatisticsForm())
  assert.equal(ranking.statistic, 'institution_ranking')
  assert.equal(ranking.type, 'paper')
  assert.equal(ranking.institution_role, 'affiliation')
  assert.equal(ranking.system, undefined)

  const distribution = buildStatisticsQuery({
    ...defaultStatisticsForm(),
    statistic: 'topic_distribution',
    topicSystem: 'moe-2022',
  })
  assert.equal(distribution.system, 'moe-2022')
  assert.equal(distribution.system_version, 'moe-2022-v1')
  assert.equal(distribution.institution_role, undefined)
  assert.equal(statisticsFormErrors(defaultStatisticsForm()).length, 0)

  const badRole = { ...defaultStatisticsForm(), type: 'paper', institutionRole: 'rightsholder' }
  assert.ok(statisticsFormErrors(badRole).some((message) => message.includes('机构角色与成果类型不相容')))
  const graph = buildGraphQuery(defaultGraphForm(), '12')
  assert.equal(graph.data_scope, 'real')
  assert.equal(graph.data_version, '12')
  assert.equal(graphFormErrors({ ...defaultGraphForm(), yearFrom: 2023, yearTo: 2022 }).length, 1)
})

test('格式化与枚举映射保持稳定', () => {
  assert.equal(fieldLabel('statistical_year'), '统计年份')
  assert.equal(formatPercent(null), '无数据')
  assert.equal(formatPercent(0.875), '87.5%')
  assert.equal(defaultOrganizationRole('project'), 'host')
  assert.deepEqual(rolesForAchievementType('patent'), ['rightsholder', 'applicant'])
  assert.equal(sortLabels.time, '年份优先')
  assert.deepEqual(
    explanationRows({ rule: '先精确匹配', fields: ['题名', '摘要'] }).map((row) => row.label),
    ['规则', '字段'],
  )
  assert.equal(explanationRows(null).length, 0)
})

test('成果检索：默认真实范围、组合筛选、精确 DOI 与游标短页提示', () => {
  const empty = mockSearchAchievements(buildSearchQuery(defaultSearchForm()))
  assert.equal(empty.total, 12)
  assert.equal(empty.real_count, 12)
  assert.equal(empty.simulated_count, 0)
  assert.equal(empty.results.length, 12)
  assert.equal(empty.visibility_adjusted, false)
  assert.match(empty.sort_explanation.rule, /统计年份降序/)

  const mixedQuery = buildSearchQuery({ ...defaultSearchForm(), dataScope: 'mixed', pageSize: 50 })
  const mixed = mockSearchAchievements(mixedQuery)
  assert.equal(mixed.total, 17)
  assert.equal(mixed.real_count, 12)
  assert.equal(mixed.simulated_count, 5)
  assert.equal(mixed.results.length, 17)

  const doi = mockSearchAchievements(
    buildSearchQuery({ ...defaultSearchForm(), q: '10.5555/share.demo.2024.001' }),
  )
  assert.equal(doi.total, 1)
  assert.equal(doi.results[0].id, mockAchievementIds.paperRanking)
  assert.match(doi.sort_explanation.rule, /精确 DOI/)

  const filtered = mockSearchAchievements(
    buildSearchQuery({
      ...defaultSearchForm(),
      types: ['paper'],
      yearFrom: 2023,
      yearTo: 2024,
      topicIds: ['00000001-0000-4000-8000-000000000004'],
    }),
  )
  assert.equal(filtered.total, 1)
  assert.equal(filtered.results[0].id, mockAchievementIds.paperRanking)

  const page1Query = buildSearchQuery({ ...defaultSearchForm(), pageSize: 10 })
  const page1 = mockSearchAchievements(page1Query)
  assert.equal(page1.results.length, 10)
  assert.equal(page1.next_cursor, '10')
  const page2 = mockSearchAchievements({ ...page1Query, cursor: page1.next_cursor ?? undefined })
  assert.equal(page2.total, 12)
  assert.equal(page2.results.length, 1)
  assert.equal(page2.visibility_adjusted, true)
  assert.equal(page2.removed_in_page, 1)
  assert.equal(page2.next_cursor, null)

  expectApiError(
    () => mockSearchAchievements({ ...page1Query, cursor: 'broken' }),
    'BAD_CURSOR',
    400,
  )
  expectApiError(
    () => mockSearchAchievements({ ...page1Query, mode: 'scholar' }),
    'MODE_MISMATCH',
    422,
  )
  expectApiError(
    () =>
      mockSearchAchievements({
        ...page1Query,
        types: ['paper', 'patent'],
        organization_role: 'affiliation',
      }),
    'INVALID_INPUT',
    422,
  )
})

test('学者检索：模式隔离与门户链接', () => {
  const base = { ...defaultSearchForm(), mode: 'scholar' }
  const all = mockSearchScholars(buildSearchQuery(base))
  assert.equal(all.total, 8)
  assert.equal(all.results.length, 8)
  assert.equal(all.data_scope, 'real')
  assert.ok(all.results.every((item) => item.portal_url.startsWith('/scholars/')))

  const single = mockSearchScholars(buildSearchQuery({ ...base, q: '林知远' }))
  assert.equal(single.total, 1)
  assert.equal(single.results[0].id, mockScholarIds.lin)
  assert.equal(single.results[0].portal_url, `/scholars/${mockScholarIds.lin}`)

  const mixed = mockSearchScholars(buildSearchQuery({ ...base, dataScope: 'mixed' }))
  assert.equal(mixed.total, 8)
  assert.equal(mixed.real_count + mixed.simulated_count, 8)
  expectApiError(
    () => mockSearchScholars(buildSearchQuery(defaultSearchForm())),
    'MODE_MISMATCH',
    422,
  )
})

test('详情：四类字段、合并拆分歧与数据范围兼容', () => {
  const paper = mockGetAchievement(mockAchievementIds.paperRanking, 'real')
  assert.equal(paper.kind, 'detail')
  assert.equal(paper.achievement?.type_details.type, 'paper')
  assert.equal(paper.achievement?.confirmed_scholars[0].name, '林知远')

  const patent = mockGetAchievement(mockAchievementIds.patentEntity, 'real')
  assert.equal(patent.achievement?.type_details.type, 'patent')
  const project = mockGetAchievement(mockAchievementIds.projectTrustedRetrieval, 'real')
  assert.equal(project.achievement?.type_details.type, 'project')
  const award = mockGetAchievement(mockAchievementIds.awardProgress, 'real')
  assert.equal(award.achievement?.type_details.type, 'award')

  const merged = mockGetAchievement(mockRedirectIds.mergedWork, 'real')
  assert.equal(merged.kind, 'merged')
  assert.equal(merged.achievement, null)
  assert.deepEqual(merged.replacement_ids, [mockAchievementIds.paperRanking])
  const split = mockGetAchievement(mockRedirectIds.splitWork, 'real')
  assert.equal(split.kind, 'split')
  assert.deepEqual(split.replacement_ids, [
    mockAchievementIds.paperCoauthor,
    mockAchievementIds.paperRanking,
  ])

  expectApiError(
    () => mockGetAchievement(mockAchievementIds.paperSimRecommend, 'real'),
    'HIDDEN_OR_MISSING',
    404,
  )
  assert.equal(mockGetAchievement(mockAchievementIds.paperSimRecommend, 'mixed').kind, 'detail')
  assert.equal(mockGetScholar(mockScholarIds.lin, 'real').kind, 'detail')
  assert.equal(mockGetScholar(mockRedirectIds.mergedScholar, 'real').kind, 'merged')
  expectApiError(
    () => mockGetAchievement('00000009-0000-4000-8000-000000000099', 'real'),
    'HIDDEN_OR_MISSING',
    404,
  )
})

test('统计：机构名次、领域分布、热词覆盖率与 422 角色校验', () => {
  const ranking = mockGetStatistics(buildStatisticsQuery(defaultStatisticsForm()))
  assert.equal(ranking.statistic, 'institution_ranking')
  assert.equal(ranking.total_achievements, 6)
  assert.equal(ranking.rows.length, 4)
  const first = ranking.rows.find((row) => row.kind === 'institution_ranking')
  assert.equal(first?.name, '星河大学数据科学研究院')
  assert.equal(first?.count, 3)
  assert.equal(first?.rank, 1)
  assert.deepEqual(ranking.rows.map((row) => row.rank), [1, 2, 2, 4])
  assert.equal(ranking.unknown_year_count, 1)
  assert.equal(ranking.unknown_organization_count, 1)

  const distribution = mockGetStatistics(
    buildStatisticsQuery({ ...defaultStatisticsForm(), statistic: 'topic_distribution' }),
  )
  assert.equal(distribution.statistic, 'topic_distribution')
  assert.equal(distribution.total_achievements, 6)
  assert.ok(distribution.rows.some((row) => row.kind === 'topic_distribution' && row.name === '人工智能'))
  assert.ok(distribution.rows.some((row) => row.kind === 'topic_distribution' && row.name === '未分类') === false)

  const trend = mockGetStatistics(
    buildStatisticsQuery({
      ...defaultStatisticsForm(),
      statistic: 'keyword_trend',
      dataScope: 'simulated',
    }),
  )
  assert.equal(trend.total_achievements, 2)
  assert.equal(trend.keyword_coverage, 1)
  assert.deepEqual([...new Set(trend.rows.map((row) => row.year))].sort(), [2022, 2024])
  const repeated = trend.rows.filter((row) => row.kind === 'keyword_trend' && row.keyword === '模拟数据')
  assert.equal(repeated.length, 2)

  expectApiError(
    () =>
      mockGetStatistics(
        buildStatisticsQuery({
          ...defaultStatisticsForm(),
          institutionRole: 'applicant',
        }),
      ),
    'INVALID_INPUT',
    422,
  )
})

test('合作网络：完整图、机构/年份诱导子图、确定性最短路径与边证据', () => {
  const base = buildGraphQuery(defaultGraphForm())
  const graph = mockGetCollaborationGraph(base)
  assert.equal(graph.total_nodes, 8)
  assert.equal(graph.total_edges, 8)
  assert.equal(graph.nodes.length, 8)
  assert.equal(graph.data_scope, 'real')

  const filteredQuery = buildGraphQuery({ ...defaultGraphForm(), yearFrom: 2024, yearTo: 2025 })
  const filtered = mockGetCollaborationGraph(filteredQuery)
  assert.equal(filtered.total_nodes, 4)
  assert.equal(filtered.total_edges, 2)

  mockGetCollaborationGraph(base)
  const path = mockGetShortestPath(mockScholarIds.lin, mockScholarIds.chen, {
    ...base,
    data_version: '12',
  })
  assert.equal(path.found, true)
  assert.equal(path.hops, 3)
  assert.equal(path.ordered_scholar_ids.length, 4)
  assert.equal(path.ordered_scholar_ids[0], mockScholarIds.lin)
  assert.equal(path.ordered_scholar_ids.at(-1), mockScholarIds.chen)
  assert.equal(path.edges.length, 3)
  assert.ok(path.display_graph)
  assert.equal(path.display_graph.nodes[0].id, mockScholarIds.lin)

  const same = mockGetShortestPath(mockScholarIds.lin, mockScholarIds.lin, base)
  assert.equal(same.found, true)
  assert.equal(same.hops, 0)
  assert.deepEqual(same.ordered_scholar_ids, [mockScholarIds.lin])

  mockGetCollaborationGraph(filteredQuery)
  const disconnected = mockGetShortestPath(mockScholarIds.lin, mockScholarIds.shen, filteredQuery)
  assert.equal(disconnected.found, false)
  assert.deepEqual(disconnected.edges, [])
  assert.equal(disconnected.hops, null)

  mockGetCollaborationGraph(base)
  expectApiError(
    () =>
      mockGetShortestPath(mockScholarIds.lin, '00000003-0000-4000-8000-000000000099', base),
    'ENDPOINT_OUTSIDE_SCOPE',
    422,
  )

  mockGetCollaborationGraph(base)
  const evidence = mockGetEdgeEvidence(mockScholarIds.lin, mockScholarIds.zhou, '12')
  assert.equal(evidence.total, 1)
  assert.equal(evidence.items.length, 1)
  assert.equal(evidence.items[0].id, mockAchievementIds.paperRanking)
  assert.equal(evidence.data_scope, 'real')
  assert.equal(evidence.visibility_adjusted, false)
  const empty = mockGetEdgeEvidence(mockScholarIds.lin, mockScholarIds.lu, '12')
  assert.equal(empty.total, 0)
})

test('公开字典：分类体系版本与机构搜索', () => {
  const topics = mockListTopics('topic', 'topic-v1')
  assert.equal(topics.total, 5)
  assert.equal(topics.items[0].system, 'topic')
  assert.equal(topics.next_cursor, null)
  const moe = mockListTopics('moe-2022', 'moe-2022-v1')
  assert.equal(moe.total, 2)
  expectApiError(() => mockListTopics('topic', 'bad-version'), 'UNKNOWN_SYSTEM', 422)

  const organizations = mockSearchOrganizations('示例', 20)
  assert.equal(organizations.total, 2)
  assert.ok(organizations.items.every((item) => item.name.includes('示例')))
  assert.equal(mockSearchOrganizations('', 20).total, 4)
})

test('团队聚合超图：三档粒度、成员检索、Level 1 下钻与跨团证据分页', () => {
  const standard = mockGetCollaborationTeams({ granularity: 'standard', max_teams: 2000 })
  assert.equal(standard.granularity, 'standard')
  assert.equal(standard.source, 'atlas')
  assert.equal(standard.total_teams, 3)
  assert.equal(standard.teams.length, 3)
  assert.ok(standard.edges.length >= 2)
  assert.equal(standard.size_histogram.length, 4)

  const coarse = mockGetCollaborationTeams({ granularity: 'coarse' })
  assert.equal(coarse.granularity, 'coarse')
  assert.equal(coarse.source, 'realtime')
  assert.equal(coarse.total_teams, 2)
  assert.notEqual(coarse.data_version, standard.data_version)

  const fine = mockGetCollaborationTeams({ granularity: 'fine' })
  assert.equal(fine.granularity, 'fine')
  assert.equal(fine.total_teams, 4)
  assert.notEqual(fine.data_version, standard.data_version)
  assert.notEqual(fine.data_version, coarse.data_version)

  // Snapshot isolation across granularities: querying standard detail AFTER fine still resolves standard snapshot
  const standardLeadTeam = standard.teams[0]
  const standardDetailAfterFine = mockGetCollaborationTeamDetail(standardLeadTeam.team_id, {
    data_version: standard.data_version,
    limit: 120,
  })
  assert.equal(standardDetailAfterFine.team.member_count, standardLeadTeam.member_count)
  assert.equal(standardDetailAfterFine.nodes.length, standardLeadTeam.member_count)

  // Over-long q (> 100 chars) rejected with 400 INVALID_REQUEST
  expectApiError(
    () => mockGetCollaborationTeams({ q: 'a'.repeat(101) }),
    'INVALID_REQUEST',
    400,
  )

  // Member search (q matches non-leader member 苏晚晴)
  const searched = mockGetCollaborationTeams({ granularity: 'standard', q: '苏晚晴' })
  assert.equal(searched.data_version, standard.data_version)
  assert.ok(Array.isArray(searched.matched_team_ids))
  assert.equal(searched.matched_team_ids.length, 1)

  const firstTeamId = searched.teams[0].team_id
  const detail = mockGetCollaborationTeamDetail(firstTeamId, {
    data_version: searched.data_version,
    limit: 120,
  })
  assert.equal(detail.team.team_id, firstTeamId)
  assert.ok(detail.nodes.length >= 2)
  assert.ok(detail.nodes.some((n) => n.is_leader))
  assert.ok(detail.nodes.some((n) => n.bridge_teams.length > 0))

  // Cross-team edge evidence
  const edge = searched.edges[0]
  assert.ok(edge)
  const teamEvidence = mockGetCollaborationTeamEdgeEvidence(
    edge.source_team_id,
    edge.target_team_id,
    { data_version: searched.data_version, page_size: 20 },
  )
  assert.equal(teamEvidence.total, edge.weight)
  assert.equal(teamEvidence.items.length, edge.weight)

  // Stale data_version triggers 410 CURSOR_EXPIRED
  expectApiError(
    () => mockGetCollaborationTeamDetail(firstTeamId, { data_version: 99999 }),
    'CURSOR_EXPIRED',
    410,
  )
  expectApiError(
    () =>
      mockGetCollaborationTeamEdgeEvidence(edge.source_team_id, edge.target_team_id, {
        data_version: 99999,
      }),
    'CURSOR_EXPIRED',
    410,
  )
})

test('门户首页概览与热词洞察：完整年份序列零断线、四类混排与 422 校验', () => {
  const overview = mockGetPublicHomeOverview()
  assert.equal(overview.totals.achievements, 12)
  assert.equal(overview.totals.papers, 6)
  assert.equal(overview.totals.patents, 2)
  assert.equal(overview.totals.projects, 2)
  assert.equal(overview.totals.awards, 2)
  assert.ok(overview.top_topics.length > 0)
  assert.ok(overview.top_organizations.length > 0)
  assert.equal(overview.top_organizations[0].rank, 1)
  assert.ok(overview.rising_keywords.length > 0)
  assert.ok(overview.featured_scholars.length > 0)
  assert.equal(overview.recent_achievements.length, 6)
  const recentTypes = new Set(overview.recent_achievements.map((item) => item.type))
  assert.deepEqual([...recentTypes].sort(), ['award', 'paper', 'patent', 'project'])
  assert.ok(overview.collaboration_snapshot.total_teams > 0)

  for (const sortBy of ['total', 'growth', 'latest']) {
    const insights = mockGetKeywordInsights({
      type: 'paper',
      data_scope: 'real',
      sort_by: sortBy,
      top_n: 10,
    })
    assert.ok(insights.years.length >= 2)
    assert.ok(insights.items.length > 0)
    // Stopwords like "学术成果" / "模拟数据" must be filtered out
    assert.ok(insights.items.every((it) => it.keyword !== '学术成果' && it.keyword !== '模拟数据'))
    // Every item.series must strictly match insights.years in ascending order (zero broken lines)
    for (const item of insights.items) {
      assert.deepEqual(
        item.series.map((pt) => pt.year),
        insights.years,
      )
      assert.ok(['surging', 'rising', 'steady', 'cooling', 'emerging'].includes(item.trend_tag))
    }
  }

  expectApiError(
    () => mockGetKeywordInsights({ year_from: 2025, year_to: 2022 }),
    'INVALID_INPUT',
    422,
  )
  expectApiError(() => mockGetKeywordInsights({ top_n: 0 }), 'INVALID_INPUT', 422)
  expectApiError(() => mockGetKeywordInsights({ top_n: 51 }), 'INVALID_INPUT', 422)
  expectApiError(
    () => mockGetKeywordInsights({ topic_ids: ['not-a-uuid'] }),
    'INVALID_INPUT',
    422,
  )
})

test('学者双语姓名格式化：混排双语、空格倒序与既有行为', () => {
  // 混排双语主名（OpenAlex <given> <hanGiven> <family> <hanFamily>）
  assert.deepEqual(formatBilingualScholarName('Mingpu 明普 Qin 秦', []), {
    primary: '秦明普',
    secondary: 'Mingpu Qin',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('Xiao-Feng 晓锋 Wang 王', ['Xiao-Feng Wang', 'X. Wang']), {
    primary: '王晓锋',
    secondary: 'Xiao-Feng Wang',
    remainingAliases: ['X. Wang'],
  })
  assert.deepEqual(formatBilingualScholarName('Kaiyue 凯玥 WU 吴'), {
    primary: '吴凯玥',
    secondary: 'Kaiyue WU',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('X. C. 小聪 Ai 艾'), {
    primary: '艾小聪',
    secondary: 'X. C. Ai',
    remainingAliases: [],
  })

  // 英文主名 + 混排双语别名（别名不留在 remainingAliases 中）
  assert.deepEqual(formatBilingualScholarName('Pei Wang', ['Pei 培 Wang 王']), {
    primary: '王培',
    secondary: 'Pei Wang',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('Pei Wang', ['Pei 培 Wang 王', '王培', 'P. Wang']), {
    primary: '王培',
    secondary: 'Pei Wang',
    remainingAliases: ['P. Wang'],
  })

  // 括号双语格式
  assert.deepEqual(formatBilingualScholarName('张三 (Zhang San)'), {
    primary: '张三',
    secondary: 'Zhang San',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('Zhang San (张三)'), {
    primary: '张三',
    secondary: 'Zhang San',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('Zhang San（张三）'), {
    primary: '张三',
    secondary: 'Zhang San',
    remainingAliases: [],
  })

  // 混排双语但姓在前 / 复姓 / 双常见姓由纯中文别名消歧
  assert.deepEqual(formatBilingualScholarName('Zhang 张 San 三'), {
    primary: '张三',
    secondary: 'Zhang San',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('Wang 王 Lei 雷', ['王雷']), {
    primary: '王雷',
    secondary: 'Wang Lei',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('Xiu 修 Ouyang 欧阳'), {
    primary: '欧阳修',
    secondary: 'Xiu Ouyang',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('Ouyang 欧阳 Xiu 修'), {
    primary: '欧阳修',
    secondary: 'Ouyang Xiu',
    remainingAliases: [],
  })

  // 纯汉字空格分隔（倒序修正 vs 正常顺序保持）
  assert.deepEqual(formatBilingualScholarName('大博 关'), {
    primary: '关大博',
    secondary: null,
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('旭辉 王', ['Xuhui Wang']), {
    primary: '王旭辉',
    secondary: 'Xuhui Wang',
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('丽 王'), {
    primary: '王丽',
    secondary: null,
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('研 张'), {
    primary: '张研',
    secondary: null,
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('谭 火彬'), {
    primary: '谭火彬',
    secondary: null,
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('张 伟'), {
    primary: '张伟',
    secondary: null,
    remainingAliases: [],
  })

  // 既有正常输入行为保持不变
  assert.deepEqual(formatBilingualScholarName('张伟', ['Wei Zhang', 'W. Zhang']), {
    primary: '张伟',
    secondary: 'Wei Zhang',
    remainingAliases: ['W. Zhang'],
  })
  assert.deepEqual(formatBilingualScholarName('Dingsheng Wang', []), {
    primary: 'Dingsheng Wang',
    secondary: null,
    remainingAliases: [],
  })
  assert.deepEqual(formatBilingualScholarName('王培', ['Pei 培 Wang 王']), {
    primary: '王培',
    secondary: 'Pei Wang',
    remainingAliases: [],
  })
})
