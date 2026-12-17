import assert from 'node:assert/strict'

const newClaimScholar = '10000000-0000-4000-8000-000000000002'
const boundScholar = '10000000-0000-4000-8000-000000000004'
const orderedTitles = ['科研成果检索与可视化分析', '学术知识图谱的构建与应用']

async function observeOwnershipRequests(page) {
  return page.evaluateHandle(async (scholarId) => {
    const { apiClient } = await import('/src/api/client.ts')
    const post = apiClient.POST
    const observed = {
      claim: null,
      dispute: null,
      restore() { apiClient.POST = post },
    }
    apiClient.POST = async (path, options) => {
      const result = await post(path, options)
      if (options?.body?.scholar_id === scholarId) {
        if (path === '/claims') observed.claim = { status: result.response.status, error: result.error }
        if (path === '/ownership-disputes') observed.dispute = { status: result.response.status, data: result.data }
      }
      return result
    }
    return observed
  }, boundScholar)
}

async function checkOwnershipDispute(page, expectText) {
  const navigation = page.getByRole('navigation', { name: '工作台', exact: true })
  const button = (name) => page.getByRole('button', { name, exact: true })
  const label = (name) => page.getByLabel(name, { exact: true })
  const materialUrl = 'https://example.org/research/ownership-dispute'
  const explanation = '公开机构名录记载了申请人的科研署名。'
  const reason = '现有绑定与公开机构名录记录的门户归属不一致。'

  await navigation.getByRole('link', { name: '门户认领', exact: true }).click()
  await page.getByRole('link', { name: '发起新认领', exact: true }).click()
  await label('按姓名查找公开学者门户').fill('周明哲')
  await button('查找门户').click()
  await button('选择此门户').click()
  assert.equal(await label('学者门户 ID').inputValue(), boundScholar)
  await label('身份验证方式').selectOption('orcid')
  await label('公开链接').fill(materialUrl)
  await label('关系说明').fill(explanation)
  await label('多门户认领原因').fill('该门户包含本人使用另一署名发表的科研记录。')
  // Browser Mock returns through the client middleware, so listen on the typed
  // calls while leaving their handlers, requests and responses intact.
  const observed = await observeOwnershipRequests(page)
  try {
    await button('提交认领申请').click()
    await expectText(page.getByRole('alert'), /该门户已有有效绑定。.*请求编号 [0-9a-f-]{36}/)
    const claim = await observed.evaluate((state) => state.claim)
    assert.equal(claim?.status, 409)
    assert.equal(claim.error.code, 'PORTAL_ALREADY_CLAIMED')
    assert.match(claim.error.request_id, /^[0-9a-f-]{36}$/)
    await expectText(page.getByRole('alert'), claim.error.request_id)
    await page.getByRole('link', { name: '发起绑定争议', exact: true }).or(button('发起绑定争议')).click()

    const dispute = page.getByRole('form', { name: '发起门户绑定争议', exact: true })
    await expectText(dispute.locator('..'), boundScholar)
    await dispute.getByLabel('公开链接', { exact: true }).fill('http://example.org/research/ownership-dispute')
    await dispute.getByLabel('关系说明', { exact: true }).fill(explanation)
    await dispute.getByLabel('争议理由', { exact: true }).fill(reason)
    await dispute.getByRole('button', { name: '提交绑定争议', exact: true }).click()
    await expectText(dispute.getByRole('alert'), /HTTPS/)
    assert.equal(await observed.evaluate((state) => state.dispute), null)
    await dispute.getByLabel('公开链接', { exact: true }).fill(materialUrl)
    await dispute.getByRole('button', { name: '提交绑定争议', exact: true }).click()
    await expectText(page.getByRole('status'), '绑定争议已提交')
    await page.getByText('待处理', { exact: true }).waitFor()

    const created = await observed.evaluate((state) => state.dispute)
    assert.equal(created?.status, 201)
    assert.match(created.data.id, /^[0-9a-f-]{36}$/)
    await page.getByText(created.data.id, { exact: true }).waitFor()
    assert.equal(created.data.status, 'open')
    assert.equal(created.data.scholar_id, boundScholar)
    assert.equal(created.data.expected_binding_version, 2)
    assert.equal(created.data.reason, reason)
    assert.equal(created.data.materials.length, 1)
    assert.equal(created.data.materials[0].url, materialUrl)
    assert.equal(created.data.materials[0].explanation, explanation)
  } finally {
    await observed.evaluate((state) => state.restore())
    await observed.dispose()
  }

  const claimState = await page.evaluate(async (scholarId) => {
    const { apiClient } = await import('/src/api/client.ts')
    const scholar = await apiClient.GET('/scholars/{scholar_id}', { params: { path: { scholar_id: scholarId } } })
    return scholar.data?.scholar?.claim_state
  }, boundScholar)
  assert.equal(claimState, 'claimed')
  console.log('PASS FE-CON-02 Mock bound portal conflict leads to ownership dispute submission')
}

export async function checkClaims(page, expectText) {
  const navigation = page.getByRole('navigation', { name: '工作台', exact: true })
  const button = (name) => page.getByRole('button', { name, exact: true })
  const label = (name) => page.getByLabel(name, { exact: true })
  const status = (claimStatus) => page.getByRole('list', { name: '申请状态' })
    .getByRole('listitem').filter({ hasText: claimStatus })

  await navigation.getByRole('link', { name: '门户认领', exact: true }).click()
  await page.getByRole('link', { name: '发起新认领', exact: true }).click()
  await label('按姓名查找公开学者门户').fill('林知远')
  await button('查找门户').click()
  await button('选择此门户').click()
  assert.equal(await label('学者门户 ID').inputValue(), newClaimScholar)
  await label('身份验证方式').selectOption('orcid')
  await label('公开链接').fill('http://example.org/research')
  await label('关系说明').fill('此项公开成果列出了本人的署名。')
  await label('多门户认领原因').fill('本人不同的历史署名分别对应两个门户。')
  await button('提交认领申请').click()
  await expectText(page.getByRole('alert'), /HTTPS/)
  await label('公开链接').fill('https://example.org/research')
  await button('提交认领申请').click()
  await page.waitForURL(/\/console\/claims\/[0-9a-f-]{36}$/)
  assert.equal(await status('已提交').getAttribute('aria-current'), 'step')
  assert.equal(await page.getByRole('list', { name: '申请状态' }).getByRole('listitem').count(), 7)

  await button('前往 ORCID 授权').click()
  await page.waitForURL(/\/console\/claims\/[0-9a-f-]{36}\?orcid=completed$/)
  await expectText(page.getByRole('status').filter({ hasText: '已返回 ORCID' }), /已返回 ORCID/)
  assert.equal(await status('待审核').getAttribute('aria-current'), 'step')

  await button('补充材料').click()
  const evidence = page.getByRole('heading', { name: '补充认领材料', exact: true }).locator('..')
  await evidence.getByLabel('身份验证方式', { exact: true }).selectOption('email')
  await evidence.getByLabel('机构邮箱', { exact: true }).fill('claims-example@example.edu')
  await evidence.getByLabel('关系说明', { exact: true }).fill('公开成果登记页补充了我的机构归属。')
  await button('保存材料').click()
  await expectText(page.getByRole('status').filter({ hasText: '材料已保存' }), /材料已保存/)
  await expectText(page.locator('.claim-info'), /申请 3 · 材料 2/)
  assert.equal(await status('验证中').getAttribute('aria-current'), 'step')
  await button('发送验证码').click()
  await expectText(page.getByRole('status').filter({ hasText: '验证码已发送' }), /验证码已发送/)
  await label('邮箱验证码').fill('123456')
  await button('验证邮箱').click()
  await expectText(page.getByRole('status').filter({ hasText: '邮箱验证结果已更新' }), /邮箱验证结果已更新/)
  assert.equal(await status('待审核').getAttribute('aria-current'), 'step')
  await button('撤回申请').click()
  await button('确认撤回').click()
  await page.locator('.claim-states [aria-current="step"]').filter({ hasText: '已撤回' }).waitFor()

  await navigation.getByRole('link', { name: '我的门户', exact: true }).click()
  await label('公开简介').fill('研究方向为知识图谱、科研数据治理与开放科学。')
  await label('学术信息服务').check()
  await label('添加关联成果').selectOption({ label: orderedTitles[0] })
  await button('添加到排序').click()
  await button('上移 科研成果检索与可视化分析').click()
  await button('保存门户').click()
  await expectText(page.getByRole('status').filter({ hasText: '门户显示内容已保存' }), /门户显示内容已保存/)
  await navigation.getByRole('link', { name: '概览', exact: true }).click()
  await navigation.getByRole('link', { name: '我的门户', exact: true }).click()
  await label('公开简介').waitFor()
  await page.locator('.ordered-works').getByText(orderedTitles[0], { exact: true }).waitFor()
  assert.equal(await label('公开简介').inputValue(), '研究方向为知识图谱、科研数据治理与开放科学。')
  assert.equal(await label('学术信息服务').isChecked(), true)
  assert.deepEqual(await page.locator('.ordered-works li > span').allTextContents(), orderedTitles)
  await checkOwnershipDispute(page, expectText)
  // Leave a first-time manual application for the admin flow in the same tab.
  const manual = await page.evaluate(async (scholar_id) => {
    const { apiClient, generateIdempotencyKey } = await import('/src/api/client.ts')
    const { data } = await apiClient.POST('/claims', {
      params: { header: { 'Idempotency-Key': generateIdempotencyKey() } },
      body: {
        scholar_id, control_channel: 'manual', multi_portal_reason: '本人在不同机构的历史署名。',
        materials: [{ kind: 'institution_page', url: 'https://example.edu/scholars/manual', explanation: '机构公开名录。' }],
      },
    })
    return [data.id, data.claim_status, data.manual_verification_requested_at, data.manual_verification_requested_by]
  }, newClaimScholar)
  const [id, ...initial] = manual
  assert.deepEqual(initial, ['submitted', null, null])
  await navigation.getByRole('link', { name: '门户认领', exact: true }).click()
  await page.getByRole('link', { name: '发起新认领', exact: true }).click()
  await label('学者门户 ID').fill(newClaimScholar)
  await label('身份验证方式').selectOption('manual')
  await label('公开链接').fill('https://example.edu/scholars/manual')
  await label('关系说明').fill('机构公开名录。')
  await label('多门户认领原因').fill('本人在不同机构的历史署名。')
  await button('提交认领申请').click()
  await expectText(page.getByRole('alert'), /未决申请.*请求编号/)
  assert.equal(await button('发起绑定争议').count(), 0)
  await page.getByRole('link', { name: '查看已有申请' }).click()
  await page.waitForURL('/console/claims/' + id)
  await expectText(page.locator('.claim-info'), newClaimScholar)
  console.log('PASS FE-CON-02 duplicate claim opens the existing application by public ID')
}
