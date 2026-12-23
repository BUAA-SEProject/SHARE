import assert from 'node:assert/strict'

const scholarId = '10000000-0000-4000-8000-000000000001'
const materialUrl = 'https://example.org/research/console-smoke'

async function fillMaterial(page) {
  await page.getByLabel('公开 HTTPS 链接', { exact: true }).fill(materialUrl)
  await page.getByLabel('材料说明', { exact: true }).fill('公开成果登记页')
}

async function status(page, text) {
  await page.getByRole('status').filter({ hasText: text }).waitFor()
}

async function fillPrivacy(page) {
  await page.getByLabel('学者 ID', { exact: true }).fill(scholarId)
  await page.getByLabel('联系邮箱', { exact: true }).fill('privacy-test@example.org')
  await page.getByLabel('异议理由', { exact: true }).fill('本人对演示门户的公开内容有异议。')
  await fillMaterial(page)
  await page.getByRole('button', { name: '提交异议', exact: true }).click()
  await status(page, '异议已提交')
  assert.match(await page.getByLabel('需要撤回的异议编号', { exact: true }).inputValue(), /^[0-9a-f-]{36}$/)
  assert.equal(await page.getByLabel('异议当前版本', { exact: true }).inputValue(), '1')
}

export async function checkBusiness(page) {
  await page.getByRole('link', { name: '业务办理', exact: true }).click()
  await page.getByRole('button', { name: '新建成果补录', exact: true }).click()
  await page.getByLabel('题名', { exact: true }).fill('工作台端到端论文补录')
  await page.getByLabel('公开来源', { exact: true }).fill(materialUrl)
  await page.getByLabel('来源说明', { exact: true }).fill('公开论文详情页')
  await fillMaterial(page)
  await page.getByRole('button', { name: '保存补录草稿', exact: true }).click()
  await status(page, '草稿已保存')
  await page.getByRole('button', { name: '提交审核', exact: true }).click()
  await status(page, '当前状态为待审核')
  await page.getByRole('button', { name: '撤回申请', exact: true }).click()
  await status(page, '已撤回')

  await page.getByRole('link', { name: '信息更正', exact: true }).click()
  await page.getByRole('button', { name: '新建信息更正', exact: true }).click()
  await page.locator('label').filter({ hasText: '对象类型' }).locator('select').selectOption('scholar')
  assert.equal(await page.locator('label').filter({ hasText: '学者 ID' }).locator('select').inputValue(), scholarId)
  await page.getByLabel('目标数据版本', { exact: true }).fill('1')
  await page.locator('select').filter({ has: page.locator('option[value="biography"]') }).selectOption('biography')
  await page.getByLabel('建议值', { exact: true }).fill('科研数据治理与开放科学。')
  await fillMaterial(page)
  await page.getByRole('button', { name: '保存更正草稿', exact: true }).click()
  await status(page, '草稿已保存')
  await page.getByRole('button', { name: '提交审核', exact: true }).click()
  await status(page, '当前状态为待审核')

  await page.getByRole('link', { name: '站内通知', exact: true }).click()
  const firstUnread = page.getByRole('listitem').filter({ has: page.getByRole('button', { name: '标为已读', exact: true }) }).first()
  await firstUnread.waitFor()
  const unreadBefore = await page.locator('.console-section-heading').getByText(/\d+ 条未读/).textContent()
  await firstUnread.getByRole('button', { name: '标为已读', exact: true }).click()
  await page.locator('.console-section-heading').getByText(`${Number.parseInt(unreadBefore, 10) - 1} 条未读`, { exact: true }).waitFor()

  await page.getByRole('link', { name: '隐私异议', exact: true }).click()
  await fillPrivacy(page)
  await page.getByRole('button', { name: '查询本人异议', exact: true }).click()
  await page.getByRole('button', { name: '查询本人异议', exact: true }).waitFor()
  await page.getByRole('button', { name: '撤回异议', exact: true }).click()
  await status(page, '异议已撤回')

  const visitor = await page.context().browser().newContext()
  try {
    const publicPage = await visitor.newPage()
    await publicPage.goto(new URL('/console/submissions?tab=privacy', page.url()).href)
    await fillPrivacy(publicPage)
    assert.equal(await publicPage.getByRole('button', { name: '查询本人异议', exact: true }).count(), 0)
    await publicPage.getByLabel('匿名提交时的一次性撤回令牌', { exact: true }).fill('share-mock-withdraw-only')
    await publicPage.getByRole('button', { name: '撤回异议', exact: true }).click()
    await status(publicPage, '异议已撤回')
  } finally {
    await visitor.close()
  }
}
