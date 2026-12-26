import type { components } from '../../api/generated/schema'

export type Schema = components['schemas']

export type SearchQuery = Schema['SearchQuery']
export type GraphQuery = Schema['GraphQuery']
export type StatisticsQuery = Schema['StatisticsQuery']

export type PublicAchievement = Schema['PublicAchievement']
export type PublicScholar = Schema['PublicScholar']
export type PublicSourceReference = Schema['PublicSourceReference']
export type AchievementSummary = Schema['Resp_AchievementSummary']
export type ScholarSummary = Schema['Resp_ScholarSummary']
export type AchievementDetailResponse = Schema['Resp_AchievementDetailOrRedirect']
export type ScholarDetailResponse = Schema['Resp_ScholarDetailOrRedirect']
export type AchievementSearchResult = Schema['Resp_AchievementSearchResult']
export type ScholarSearchResult = Schema['Resp_ScholarSearchResult']
export type AchievementPage = Schema['Resp_AchievementPage']
export type StatisticsResult = Schema['Resp_StatisticsResult']
export type StatisticsRow = Schema['StatisticsRow']
export type GraphResult = Schema['Resp_GraphResult']
export type GraphNode = GraphResult['nodes'][number]
export type GraphEdge = GraphResult['edges'][number]
export type PathResult = Schema['Resp_PathResult']
export type PathEdge = PathResult['edges'][number]
export type ScholarCollaborationGraph = Schema['Resp_ScholarCollaborationGraph']
export type DirectCollaborationPath = Schema['Resp_DirectCollaborationPath']
export type CollaborationOverview = Schema['Resp_CollaborationOverview']
export type CollaborationOverviewNode = CollaborationOverview['nodes'][number]
export type CollaborationOverviewEdge = CollaborationOverview['edges'][number]
export type CollaborationTeams = Schema['Resp_CollaborationTeams']
export type CollaborationTeamSummary = Schema['CollaborationTeamSummary']
export type CollaborationTeamEdge = Schema['CollaborationTeamEdge']
export type CollaborationTeamDetail = Schema['Resp_CollaborationTeamDetail']
export type CollaborationTeamDetailNode = Schema['CollaborationTeamDetailNode']
export type CollaborationTeamLeader = Schema['CollaborationTeamLeader']
export type CollaborationTeamBridgeRef = Schema['CollaborationTeamBridgeRef']
export type CollaborationTeamGranularity = 'coarse' | 'standard' | 'fine'
export type Topic = Schema['Resp_Topic']
export type TopicPage = Schema['Resp_TopicPage']
export type Organization = Schema['Resp_Organization']
export type OrganizationPage = Schema['Resp_OrganizationPage']
export type ErrorResponse = Schema['ErrorResponse']

export type DataScope = 'real' | 'simulated' | 'mixed'
export type StoredDataScope = 'real' | 'simulated'
export type AchievementType = 'paper' | 'patent' | 'project' | 'award'
export type SearchMode = 'achievement' | 'scholar'
export type OrganizationRole =
  | 'affiliation'
  | 'applicant'
  | 'rightsholder'
  | 'host'
  | 'implementer'
  | 'completing_organization'
export type StatisticsName = 'institution_ranking' | 'topic_distribution' | 'keyword_trend'
export type TopicSystem = 'topic' | 'moe-2022'
export type ClaimState = 'unclaimed' | 'claimed'

export type ScholarSelection = { id: string; name: string }
export type TopicOption = {
  id: string
  name: string
  system: TopicSystem
  systemVersion: string
  code: string
}
export type OrganizationOption = { id: string; name: string }

export type KeywordInsightsQuery = Schema['KeywordInsightsQuery']
export type KeywordInsightsInput = Partial<KeywordInsightsQuery>
export type KeywordInsightPoint = Schema['KeywordInsightPoint']
export type KeywordInsightItem = Schema['KeywordInsightItem']
export type KeywordInsightsYearTotal = Schema['KeywordInsightYearTotal']
export type KeywordInsightsResult = Schema['Resp_KeywordInsights']
export type KeywordTrendTag = KeywordInsightItem['trend_tag']
export type KeywordSortBy = KeywordInsightsQuery['sort_by']
export type PublicHomeOverview = Schema['Resp_PublicHomeOverview']
