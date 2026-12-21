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

  assert.deepEqual({ searchCalls, statsCalls, graphCalls }, { searchCalls: 3, statsCalls: 2, graphCalls: 2 })
  const expectedApiErrors = /^http (?:410|503): .*\/(?:search\/achievements|statistics\/query|collaboration\/graph)$/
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
