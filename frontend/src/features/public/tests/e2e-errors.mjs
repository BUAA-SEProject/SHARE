import assert from 'node:assert/strict'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import {
  attachErrorCollectors,
  errorEnvelope,
  frontendDir,
  jsonResponse,
  launchBrowser,
  startFrontend,
} from './support.mjs'

// 真实 API 模式下的错误契约走查：由 Playwright 拦截 /api/v1 请求并返回约定的错误信封，
// 页面仍走真实 apiClient 路径。数据由本地 Mock 生成器提供，不访问真实数据库或外部服务。
const mocks = await import(
  pathToFileURL(join(frontendDir, 'src', 'features', 'public', 'mocks', 'index.ts')).href
)
const port = Number(process.env.SHARE_PUBLIC_E2E_ERROR_PORT ?? 4181)
const front = await startFrontend({ port, useMock: false })
const browser = await launchBrowser()
let context
let errors = []
try {
  context = await browser.newContext({
    baseURL: front.origin,
    viewport: { width: 1440, height: 1000 },
  })
  const page = await context.newPage()
  page.setDefaultTimeout(12_000)
  errors = attachErrorCollectors(page)

  // ---- 410 CURSOR_EXPIRED：游标翻页失败后提供重新检索入口 ----
  let searchCalls = 0
  await context.route('**/api/v1/search/achievements', async (route) => {
    searchCalls += 1
    const payload = JSON.parse(route.request().postData() || '{}')
    const query = payload.search_query
    if (searchCalls === 1) {
      await route.fulfill(
        jsonResponse(200, mocks.mockSearchAchievements({ ...query, page_size: 10 }), `search-${searchCalls}`),
      )
    } else if (searchCalls === 2) {
      await route.fulfill(
        jsonResponse(
          410,
          errorEnvelope('CURSOR_EXPIRED', '查询快照已过期。', `search-${searchCalls}`),
          `search-${searchCalls}`,
        ),
      )
    } else {
      await route.fulfill(jsonResponse(200, mocks.mockSearchAchievements(query), `search-${searchCalls}`))
    }
  })

  // ---- 503 VIEW_REBUILDING：统计视图先失败，重试后成功 ----
  let statsCalls = 0
  await context.route('**/api/v1/statistics/query', async (route) => {
    statsCalls += 1
    if (statsCalls === 1) {
      await route.fulfill(
        jsonResponse(
          503,
          errorEnvelope('VIEW_REBUILDING', '统计视图正在重建。', `stats-${statsCalls}`, true),
          `stats-${statsCalls}`,
        ),
      )
      return
    }
    const query = JSON.parse(route.request().postData() || '{}').statistics_query
    await route.fulfill(jsonResponse(200, mocks.mockGetStatistics(query), `stats-${statsCalls}`))
  })

  // ---- 503 VIEW_REBUILDING：合作网络先失败，重试后成功 ----
  let graphCalls = 0
  await context.route('**/api/v1/collaboration/graph', async (route) => {
    graphCalls += 1
    if (graphCalls === 1) {
      await route.fulfill(
        jsonResponse(
          503,
          errorEnvelope('VIEW_REBUILDING', '合作网络正在重建。', `graph-${graphCalls}`, true),
          `graph-${graphCalls}`,
        ),
      )
      return
    }
    const query = JSON.parse(route.request().postData() || '{}').graph_query
    await route.fulfill(jsonResponse(200, mocks.mockGetCollaborationGraph(query), `graph-${graphCalls}`))
  })

  // ---- 合作网络选人、最短路径与证据请求：路径成功，首次证据失败后重试成功 ----
  await context.route('**/api/v1/search/scholars', async (route) => {
    const query = JSON.parse(route.request().postData() || '{}').search_query
    await route.fulfill(jsonResponse(200, mocks.mockSearchScholars(query), `scholar-search-${Date.now()}`))
  })

  let pathCalls = 0
  await context.route('**/api/v1/collaboration/shortest-path', async (route) => {
    pathCalls += 1
    const body = JSON.parse(route.request().postData() || '{}')
    const result = mocks.mockGetShortestPath(
      body.source_scholar_id,
      body.target_scholar_id,
      body.graph_query,
    )
    await route.fulfill(jsonResponse(200, result, `path-${pathCalls}`))
  })

  let evidenceCalls = 0
  await context.route('**/api/v1/collaboration/edges/*/*/evidence*', async (route) => {
    evidenceCalls += 1
    if (evidenceCalls === 1) {
      await route.fulfill(
        jsonResponse(
          422,
          errorEnvelope(
            'EVIDENCE_UNAVAILABLE',
            '证据查询暂时失败。',
            `evidence-${evidenceCalls}`,
          ),
          `evidence-${evidenceCalls}`,
        ),
      )
      return
    }
    const url = new URL(route.request().url())
    const segments = url.pathname.split('/')
    const edgeIndex = segments.indexOf('edges')
    const result = mocks.mockGetEdgeEvidence(
      segments[edgeIndex + 1],
      segments[edgeIndex + 2],
      url.searchParams.get('data_version') ?? '',
      Number(url.searchParams.get('page_size') ?? '20'),
      url.searchParams.get('cursor'),
    )
    await route.fulfill(jsonResponse(200, result, `evidence-${evidenceCalls}`))
  })

  await page.goto('/')
  await page.getByRole('heading', { name: '成果结果', exact: true }).waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 10)
  await page.getByRole('button', { name: '下一页', exact: true }).click()
  await page.getByRole('heading', { name: '检索未完成', exact: true }).waitFor()
  await page.getByText('查询快照已过期', { exact: false }).waitFor()
  await page.getByText('查询快照已失效或参数已变化', { exact: false }).waitFor()
  await page.getByRole('button', { name: '重新检索', exact: true }).click()
  await page.getByRole('heading', { name: '成果结果', exact: true }).waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 12)
  console.log('PASS 410 CURSOR_EXPIRED guidance + restart recovery')

  await page.goto('/stats')
  await page.getByRole('heading', { name: '统计视图正在重建', exact: true }).waitFor()
  assert.equal(await page.locator('.public-chart canvas').count(), 0)
  await page.getByRole('button', { name: '重试当前查询', exact: true }).click()
  await page.locator('.public-stat-card').first().waitFor()
  assert.equal(await page.locator('.public-chart canvas').count(), 1)
  assert.ok((await page.locator('.public-stat-card').first().innerText()).includes('6'))
  console.log('PASS 503 VIEW_REBUILDING stats notice + retry recovery')

  await page.goto('/coauthor')
  await page.getByRole('heading', { name: '合作网络视图正在重建', exact: true }).waitFor()
  assert.equal(await page.locator('.public-chart canvas').count(), 0)
  await page.getByRole('button', { name: '重试当前查询', exact: true }).click()
  await page.getByRole('heading', { name: '合作网络图', exact: true }).waitFor()
  assert.equal(await page.locator('.public-chart canvas').count(), 1)
  console.log('PASS 503 VIEW_REBUILDING graph notice + retry recovery')

  await page.getByLabel('起点学者').fill('林知远')
  await page.getByRole('option', { name: /林知远/ }).first().waitFor()
  await page.getByRole('option', { name: /林知远/ }).first().click()
  await page.getByLabel('终点学者').fill('陈思齐')
  await page.getByRole('option', { name: /陈思齐/ }).first().waitFor()
  await page.getByRole('option', { name: /陈思齐/ }).first().click()
  await page.getByRole('button', { name: '查找最短路径', exact: true }).click()
  await page.getByText('已找到最短路径', { exact: false }).waitFor()
  await page.getByRole('button', { name: '查看证据', exact: true }).first().click()
  const dialog = page.getByRole('dialog')
  await dialog.waitFor()
  await dialog.getByText('证据查询暂时失败。', { exact: false }).waitFor()
  await dialog.getByRole('button', { name: '重新加载', exact: true }).waitFor()
  assert.equal(
    await dialog.getByText('该合作边当前没有可公开的论文证据', { exact: false }).count(),
    0,
  )
  assert.equal(await dialog.getByText('共 0 篇去重论文', { exact: false }).count(), 0)
  await dialog.getByRole('button', { name: '重新加载', exact: true }).click()
  await dialog.getByRole('link', { name: '面向异构学术资源的实体消歧方法', exact: true }).waitFor()
  assert.equal(await dialog.getByText('证据查询暂时失败。', { exact: false }).count(), 0)
  await page.keyboard.press('Escape')
  await dialog.waitFor({ state: 'detached' })
  console.log('PASS evidence request error state + retry recovery')

  assert.deepEqual(
    { searchCalls, statsCalls, graphCalls, pathCalls, evidenceCalls },
    { searchCalls: 3, statsCalls: 2, graphCalls: 2, pathCalls: 1, evidenceCalls: 2 },
  )
  const expectedApiErrors = /^http (?:410|422|503): .*\/(?:search\/achievements|statistics\/query|collaboration\/graph|collaboration\/edges\/[^/]+\/[^/]+\/evidence)(?:\?.*)?$/
  const unexpectedErrors = errors.filter((entry) => !expectedApiErrors.test(entry))
  assert.deepEqual(unexpectedErrors, [])
  console.log('PASS all real-API error-handling public browser checks')
} catch (cause) {
  console.error('E2E error test failed:', cause)
  console.error('Collected page errors:', errors)
  process.exitCode = 1
} finally {
  await context?.close()
  await browser.close()
  await front.stop()
}
