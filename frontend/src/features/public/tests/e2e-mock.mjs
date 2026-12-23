import assert from 'node:assert/strict'
import { setTimeout as delay } from 'node:timers/promises'
import {
  attachErrorCollectors,
  launchBrowser,
  startFrontend,
} from './support.mjs'

// Mock 模式的公开站端到端走查（FE-PUB-01~03）。
// Playwright 由测试环境提供：SHARE_PLAYWRIGHT_MODULE 可指向 node_modules/playwright/index.mjs。
const port = Number(process.env.SHARE_PUBLIC_E2E_PORT ?? 4180)
const front = await startFrontend({ port, useMock: true })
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

  // ---- FE-PUB-01: 公开检索、分面筛选、PIT 翻页与下架短页提示 ----
  await page.goto('/')
  await page.getByRole('heading', { name: '成果结果', exact: true }).waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 12)
  assert.equal(await page.locator('.public-meta-strip .public-badge--real').count() > 0, true)
  assert.equal(await page.locator('main').count(), 1)

  await page.locator('#public-page-size').selectOption('10')
  await page.getByRole('button', { name: '开始检索', exact: true }).click()
  await page.getByText('共 12 条 · 第 1 页 · 每页 10 条', { exact: false }).waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 10)
  await page.getByRole('button', { name: '下一页', exact: true }).click()
  await page.getByText('部分已下架条目已隐藏', { exact: false }).first().waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 1)
  await page.getByText('总数按查询时刻计算', { exact: false }).waitFor()
  assert.equal(await page.getByRole('button', { name: '上一页', exact: true }).count(), 0)
  assert.equal(await page.getByRole('button', { name: '下一页', exact: true }).isDisabled(), true)
  await page.getByText('游标只支持在同一查询快照内向后翻页', { exact: false }).waitFor()
  console.log('PASS FE-PUB-01 PIT paging + visibility_adjusted short page')

  await page.locator('#public-search-q').fill('10.5555/share.demo.2024.001')
  await page.getByRole('button', { name: '开始检索', exact: true }).click()
  await page.getByRole('heading', { name: '面向科研数据的可解释检索排序方法', exact: true }).waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 1)
  console.log('PASS FE-PUB-01 exact DOI search')

  await page.getByRole('button', { name: '清除条件', exact: true }).click()
  await page.getByRole('heading', { name: '成果结果', exact: true }).waitFor()
  await page.getByRole('checkbox', { name: '论文', exact: true }).check()
  await page.locator('#public-year-from').fill('2023')
  await page.locator('#public-year-to').fill('2024')
  await page.getByLabel('领域（可选）', { exact: false }).fill('信息检索')
  await page.getByRole('option', { name: /信息检索/ }).first().waitFor()
  await page.getByRole('option', { name: /信息检索/ }).first().click()
  await page.getByRole('button', { name: '开始检索', exact: true }).click()
  await page.getByText('共 1 条', { exact: false }).first().waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 1)
  assert.equal(
    await page.getByRole('heading', { name: '面向科研数据的可解释检索排序方法', exact: true }).count(),
    1,
  )
  console.log('PASS FE-PUB-01 combined type + year + topic filters')

  await page.getByRole('button', { name: '清除条件', exact: true }).click()
  await page.getByRole('heading', { name: '成果结果', exact: true }).waitFor()
  await page.locator('#public-search-q').fill('实体消歧')
  await page.getByLabel('成果机构（可选）', { exact: false }).fill('示例大学')
  await page.getByRole('option', { name: /示例大学计算机学院/ }).first().waitFor()
  await page.getByRole('option', { name: /示例大学计算机学院/ }).first().click()
  await page.getByRole('button', { name: '开始检索', exact: true }).click()
  await page.getByText('共 1 条', { exact: false }).first().waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 1)
  console.log('PASS FE-PUB-01 organization facet')

  await page.getByRole('button', { name: '清除条件', exact: true }).click()
  await page.getByRole('heading', { name: '成果结果', exact: true }).waitFor()
  assert.equal(await page.locator('.public-sort-box').first().getAttribute('open'), '')

  // ---- FE-PUB-02: 四类详情、合并/拆分与学者门户 ----
  for (const [id, kind] of [
    ['00000004-0000-4000-8000-000000000009', '专利'],
    ['00000004-0000-4000-8000-000000000012', '项目'],
    ['00000004-0000-4000-8000-000000000015', '获奖'],
  ]) {
    await page.goto(`/works/${id}?data_scope=real`)
    await page.getByRole('heading', { name: `${kind}专属信息`, exact: true }).waitFor()
    await page.getByRole('heading', { name: '来源溯源', exact: true }).waitFor()
  }
  console.log('PASS FE-PUB-02 typed detail fields for patent/project/award')

  await page.goto('/works/00000009-0000-4000-8000-000000000001?data_scope=real')
  await page.getByRole('heading', { name: '该成果已发生合并更正', exact: true }).waitFor()
  assert.equal(await page.getByRole('link', { name: /查看规范成果/ }).count(), 1)
  await page.goto('/works/00000009-0000-4000-8000-000000000002?data_scope=real')
  await page.getByRole('heading', { name: '该成果已发生拆分更正', exact: true }).waitFor()
  assert.equal(await page.getByRole('link', { name: /查看规范成果/ }).count(), 2)
  await page.goto('/scholars/00000009-0000-4000-8000-000000000003?data_scope=real')
  await page.getByRole('heading', { name: '该学者门户已合并更正', exact: true }).waitFor()
  await page.goto('/works/00000004-0000-4000-8000-000000009999?data_scope=real')
  await page.getByRole('heading', { name: '该成果已下架或不存在', exact: true }).waitFor()
  console.log('PASS FE-PUB-02 merged/split/merged-scholar redirect cards and 404')

  await page.getByRole('link', { name: '返回公开检索', exact: true }).click()
  await page.getByRole('heading', { name: '成果结果', exact: true }).waitFor()
  await page.getByRole('button', { name: '学者检索', exact: true }).click()
  await page.getByRole('heading', { name: '学者结果', exact: true }).waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 8)
  await page.getByRole('link', { name: '林知远', exact: true }).first().click()
  await page.getByRole('heading', { name: '林知远', exact: true }).waitFor()
  const claimLink = page.getByRole('link', { name: '认领此门户', exact: true })
  const claimHref = await claimLink.getAttribute('href')
  assert.ok(claimHref?.startsWith('/console/claims/new?scholar_id='))
  assert.ok(claimHref.includes('00000003-0000-4000-8000-000000000001'))
  await page.getByRole('button', { name: '专利', exact: true }).click()
  await page.getByRole('heading', { name: '一种科研数据检索结果的去重排序装置', exact: true }).waitFor()
  assert.equal(await page.locator('article.public-result-card').count(), 1)
  console.log('PASS FE-PUB-02 scholar search -> portal claim link + public achievement filter')

  // ---- FE-PUB-03: 统计仪表盘 ----
  await page.goto('/stats')
  await page.locator('.public-stat-card').first().waitFor()
  assert.equal(await page.locator('.public-chart canvas').count(), 1)
  await page.getByRole('button', { name: '领域分布', exact: true }).click()
  await page.getByRole('heading', { name: '领域分布', exact: true }).waitFor()
  assert.equal(await page.locator('.public-chart canvas').count(), 1)
  await page.getByRole('button', { name: '热词趋势', exact: true }).click()
  await page.getByRole('heading', { name: '热词趋势', exact: true }).waitFor()
  assert.equal(await page.locator('.public-chart canvas').count(), 1)
  await page.locator('#stats-scope').selectOption('simulated')
  await page.getByRole('button', { name: '更新图表', exact: true }).click()
  await page.locator('.public-meta-strip .public-badge--simulated').waitFor()
  await page.waitForFunction(() => {
    const cards = [...document.querySelectorAll('.public-stat-card')].map((node) => node.textContent || '')
    return cards.some((text) => text.includes('统计成果总数') && text.includes('2'))
  })
  assert.equal(
    await page.locator('.public-stat-card').filter({ hasText: '关键词覆盖率' }).innerText(),
    '关键词覆盖率\n100.0%',
  )
  console.log('PASS FE-PUB-03 ECharts institution/topic/keyword views + simulated counts')

  // ---- FE-PUB-03: 合作网络、最短路径、ECharts 边点击与证据抽屉 ----
  await page.goto('/coauthor')
  await page.getByRole('heading', { name: '合作网络图', exact: true }).waitFor()
  await delay(2200)
  await page.locator('.public-chart').scrollIntoViewIfNeeded()
  await delay(250)
  const edgePoint = await page.evaluate(async () => {
    const element = document.querySelector('.public-chart')
    const resource = performance
      .getEntriesByType('resource')
      .map((entry) => entry.name)
      .find((name) => name.includes('/node_modules/.vite/deps/echarts.js'))
    const echarts = await import(resource)
    const chart = echarts.getInstanceByDom(element)
    const line = chart.getZr().storage.getDisplayList().find((item) => item.type === 'ec-line')
    const { x1, y1, x2, y2, cpx1, cpy1 } = line.shape
    const t = 0.5
    const mt = 1 - t
    const localX = mt * mt * x1 + 2 * mt * t * cpx1 + t * t * x2
    const localY = mt * mt * y1 + 2 * mt * t * cpy1 + t * t * y2
    const rect = element.getBoundingClientRect()
    return { x: rect.left + localX, y: rect.top + localY }
  })
  await page.mouse.click(edgePoint.x, edgePoint.y)
  const edgeDialog = page.getByRole('dialog')
  await edgeDialog.waitFor()
  await edgeDialog.getByRole('heading', { level: 2 }).waitFor()
  assert.match(await edgeDialog.locator('h2').first().innerText(), /↔/)
  await edgeDialog.getByText('篇去重论文', { exact: false }).waitFor()
  await page.keyboard.press('Escape')
  await edgeDialog.waitFor({ state: 'detached' })
  console.log('PASS FE-PUB-03 clicking a rendered ECharts collaboration edge opens evidence')

  await page.getByLabel('起点学者').fill('林知远')
  await page.getByRole('option', { name: /林知远/ }).first().click()
  await page.getByLabel('终点学者').fill('陈思齐')
  await page.getByRole('option', { name: /陈思齐/ }).first().click()
  await page.getByRole('button', { name: '查找最短路径', exact: true }).click()
  await page.getByText('已找到最短路径', { exact: false }).waitFor()
  assert.equal(await page.locator('.public-path-step').count(), 3)
  assert.match(await page.locator('.public-success').innerText(), /最少 3 跳/)
  await page.getByRole('button', { name: '查看证据', exact: true }).first().click()
  const pathDialog = page.getByRole('dialog')
  await pathDialog.waitFor()
  assert.match(await pathDialog.locator('h2').first().innerText(), /林知远 ↔ 苏晚晴/)
  await pathDialog.getByText('共 1 篇去重论文', { exact: false }).waitFor()
  await pathDialog.getByRole('button', { name: '关闭合作证据抽屉', exact: true }).click()
  await pathDialog.waitFor({ state: 'detached' })
  console.log('PASS FE-PUB-03 shortest path highlight + per-hop evidence drawer')

  await page.locator('#coauthor-year-from').fill('2024')
  await page.locator('#coauthor-year-to').fill('2025')
  await page.getByText('网络筛选已修改', { exact: false }).waitFor()
  assert.equal(await page.getByRole('button', { name: '查找最短路径', exact: true }).isDisabled(), true)
  await page.getByRole('button', { name: '更新合作图', exact: true }).click()
  await page.getByText('完整图 4 个节点 / 2 条边', { exact: false }).waitFor()
  await page.locator('.public-scholar-picker').nth(1).getByRole('button', { name: '更换', exact: true }).click()
  await page.getByLabel('终点学者').fill('沈清和')
  await page.getByRole('option', { name: /沈清和/ }).first().click()
  await page.getByRole('button', { name: '查找最短路径', exact: true }).click()
  await page.getByText('没有合作路径', { exact: false }).waitFor()
  assert.equal(await page.locator('.public-path-step').count(), 0)
  console.log('PASS FE-PUB-03 filtered induced graph + found=false state')

  assert.deepEqual(errors, [])
  console.log('PASS all mock-mode public browser checks')
} catch (cause) {
  console.error('E2E mock test failed:', cause)
  console.error('Collected page errors:', errors)
  process.exitCode = 1
} finally {
  await context?.close()
  await browser.close()
  await front.stop()
}
