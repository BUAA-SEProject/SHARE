import assert from 'node:assert/strict'

const sourceName = '浏览器测试文件来源'
const claimId = '40000000-0000-4000-8000-000000000001'
const primaryScholarId = '10000000-0000-4000-8000-000000000001'
const secondaryScholarId = '10000000-0000-4000-8000-000000000002'
const privacyId = '30010000-0000-4000-8000-000000000003'
const adminSection = (page) => page.getByRole('navigation', { name: '管理后台', exact: true })
const adminLink = (page, name) => adminSection(page).getByRole('link', { name, exact: true })
const button = (scope, name) => scope.getByRole('button', { name, exact: true })

async function expectMutationError(page, expectText, expected, click) {
  const { path, pathParams } = expected
  // The browser Mock answers inside the API client. Observe the result of the
  // actual UI call without replacing its response or reading session headers.
  const observer = await page.evaluateHandle(async ({ path, pathParams }) => {
    const { apiClient } = await import('/src/api/client.ts')
    const post = apiClient.POST
    const observation = {
      result: null,
      restore() { apiClient.POST = post },
    }
    apiClient.POST = async (requestPath, options) => {
      const result = await post(requestPath, options)
      if (requestPath === path && Object.entries(pathParams).every(([key, value]) => options?.params?.path?.[key] === value)) {
        observation.result = {
          status: result.response.status,
          requestId: result.response.headers.get('X-Request-Id'),
          error: result.error,
          version: options?.body?.expected_version,
        }
      }
      return result
    }
    return observation
  }, { path, pathParams })

  try {
    await click()
    await page.waitForFunction((observation) => observation.result !== null, observer)
    const { status, requestId, error, version } = await observer.evaluate((observation) => observation.result)
    assert.equal(status, expected.status)
    assert.equal(version, expected.version)
    assert.equal(error?.code, expected.code)
    assert.equal(error?.message, expected.message)
    assert.match(requestId, /^[0-9a-f-]{36}$/)
    assert.equal(error.request_id, requestId)
    await expectText(page.getByRole('alert'), `${expected.message}（请求编号 ${requestId}）`)
  } finally {
    await observer.evaluate((observation) => observation.restore())
    await observer.dispose()
  }
}

async function checkSourceVersionConflict(page, expectText, sourceRow) {
  await button(sourceRow, '调整状态').click()
  const { id, version } = await page.evaluate(async (name) => {
    const { apiClient, generateIdempotencyKey } = await import('/src/api/client.ts')
    const list = await apiClient.GET('/admin/sources')
    const source = list.data?.items.find((item) => item.name === name)
    if (!source) throw new Error('Mock source fixture not found')
    const updated = await apiClient.POST('/admin/sources/{source_id}/status', {
      params: { path: { source_id: source.id }, header: { 'Idempotency-Key': generateIdempotencyKey() } },
      body: { expected_version: source.version, source_status: 'blocked', reason: '并发来源准入复核' },
    })
    if (updated.data?.version !== source.version + 1) throw new Error('Mock source fixture version did not advance')
    return { id: source.id, version: source.version }
  }, sourceName)
  await page.getByLabel('操作理由').fill('启用本地演示来源')
  await expectMutationError(page, expectText, {
    path: '/admin/sources/{source_id}/status', pathParams: { source_id: id },
    status: 409, version, code: 'VERSION_CONFLICT', message: '版本已更新，请刷新后重试。',
  }, () => button(page, '保存状态').click())
  await button(page, '刷新').click()
  await expectText(sourceRow, '阻断')
  await button(sourceRow, '调整状态').click()
  console.log('PASS FE-CON-03 Mock HTTP 409 optimistic version conflict shows message and request_id')
}

async function checkPrivacySelfReview(page, expectText) {
  const caseReason = '管理员本人发起的异议，用于验证审核回避。'
  const selfRequest = await page.evaluate(async ({ scholarId, reason }) => {
    const { apiClient, generateIdempotencyKey } = await import('/src/api/client.ts')
    const result = await apiClient.POST('/privacy-requests', {
      params: { header: { 'Idempotency-Key': generateIdempotencyKey() } },
      body: {
        scholar_id: scholarId, privacy_request_type: 'other', contact_email: 'self-review@example.org',
        control_channel: 'manual', reason,
        materials: [{ kind: 'institution_page', url: 'https://example.org/researchers', explanation: '公开机构名录' }],
      },
    })
    if (result.response.status !== 201 || !result.data) throw new Error('Could not create self-review fixture')
    return { id: result.data.id, version: result.data.version }
  }, { scholarId: primaryScholarId, reason: caseReason })
  await page.getByLabel('异议单号').fill(selfRequest.id)
  await button(page, '查看异议').click()
  await expectText(page.getByText(/^理由 · /), caseReason)
  await page.getByLabel('审核理由').fill('提交审核结果以验证服务器回避规则。')
  await expectMutationError(page, expectText, {
    path: '/admin/privacy-requests/{privacy_request_id}/decision', pathParams: { privacy_request_id: selfRequest.id },
    status: 403, version: selfRequest.version, code: 'FORBIDDEN', message: '此异议需要另一名管理员处理。',
  }, () => button(page, '保存隐私异议决定').click())
  console.log('PASS FE-CON-03 Mock HTTP 403 privacy self-review refusal shows message and request_id')
}

async function checkGovernance(page, expectText) {
  await adminLink(page, '数据治理').click()
  const merge = page.locator('form').filter({ has: page.getByRole('heading', { name: '对象合并', exact: true }) })
  await merge.getByLabel('保留对象 ID').fill(primaryScholarId)
  await merge.getByLabel('被吸收对象 1 ID').fill(secondaryScholarId)
  await merge.getByLabel('合并理由').fill('两条档案对应同一个已确认的公开学者身份。')
  await merge.getByRole('checkbox').check()
  await button(merge, '提交合并').click()
  await expectText(merge.getByRole('status'), /合并已保存.*新版本 2/)

  const split = page.locator('form').filter({ has: page.getByRole('heading', { name: '对象拆分', exact: true }) })
  await split.getByLabel('对象类型').selectOption('scholar')
  await split.getByLabel('原对象 ID').fill(primaryScholarId)
  await split.getByLabel('当前版本').fill('2')
  const first = split.getByRole('group', { name: '分组 1', exact: true })
  const second = split.getByRole('group', { name: '分组 2', exact: true })
  const evidence = [{ kind: 'public_url', url: 'https://example.org/researchers', explanation: '公开学者名录' }]
  await first.getByLabel('来源人员映射 ID').fill('70000000-0000-4000-8000-000000000031')
  await second.getByLabel('来源人员映射 ID').fill('70000000-0000-4000-8000-000000000032')
  const scholarSpec = (name) => JSON.stringify({
    name, aliases: [], biography: '', topic_ids: [], source_author_key: null, orcid: null, evidence,
  })
  await first.getByLabel('分组对象规范').fill(scholarSpec('模拟学者甲'))
  await second.getByLabel('分组对象规范').fill(scholarSpec('模拟学者乙'))
  await split.getByLabel('拆分理由').fill('已按各自对应的公开材料重新分组。')
  await split.getByRole('checkbox').check()
  await button(split, '提交拆分').click()
  await expectText(split.getByRole('status'), /拆分已保存.*结果对象/)
}

async function checkChangeReviews(page, expectText) {
  await adminLink(page, '补录、更正与隐私').click()
  const submission = page.getByRole('row').filter({ hasText: '开放科研数据复用研究' })
  await button(submission, '查看').click()
  await page.getByLabel('审核决定').selectOption('approve')
  await page.getByLabel('理由', { exact: true }).fill('已核对补录成果及公开来源。')
  await button(page, '保存审核决定').click()
  await expectText(page.getByRole('status'), '审核决定已保存')

  await page.getByLabel('申请类型').selectOption('correction')
  await button(page, '查询申请').click()
  const correction = page.getByRole('row').filter({ hasText: primaryScholarId }).first()
  await button(correction, '查看').click()
  await expectText(page.getByRole('heading', { name: '更正详情', exact: true }), '更正详情')
  await expectText(page.getByText(/^目标 .* 版本/), /版本 1/)
  await page.getByLabel('理由', { exact: true }).fill('请核实简介引用的来源版本。')
  await button(page, '保存审核决定').click()
  await expectText(page.getByRole('status'), '审核决定已保存')

  await page.getByLabel('异议单号').fill(privacyId)
  await button(page, '查看异议').click()
  const privacyReview = page.locator('form').filter({ has: button(page, '保存隐私异议决定') })
  await privacyReview.getByLabel('审核决定').selectOption('approve')
  await privacyReview.getByLabel('字段').selectOption('biography')
  await privacyReview.getByLabel('当前值').fill('""')
  await privacyReview.getByLabel('建议值').fill('"已按公开机构网页更正简介。"')
  await privacyReview.getByLabel('证据链接').fill('https://example.org/researchers')
  await privacyReview.getByLabel('证据说明').fill('以公开机构页面上的简介为依据。')
  await privacyReview.getByLabel('审核理由').fill('已核对发起人的公开身份和更正依据。')
  await button(privacyReview, '保存隐私异议决定').click()
  await expectText(page.getByRole('status').filter({ hasText: '异议处理' }), '异议处理决定已保存')
  await checkPrivacySelfReview(page, expectText)
}

export async function checkAdmin(page, expectText) {
  await page.getByRole('link', { name: '管理后台', exact: true }).click()
  const sources = page.getByRole('table')
  await expectText(sources, '演示归档文件')
  await page.getByLabel('名称', { exact: true }).fill(sourceName)
  await page.getByLabel('映射版本', { exact: true }).fill('v1')
  await page.getByRole('checkbox', { name: '论文', exact: true }).check()
  await page.getByLabel('公开使用依据').fill('公开发布的论文元数据')
  await page.getByLabel('登记理由').fill('验证离线导入流程')
  await button(page, '登记来源').click()
  const sourceRow = page.getByRole('row').filter({ hasText: sourceName })
  await expectText(sourceRow, '停用')
  await checkSourceVersionConflict(page, expectText, sourceRow)
  await page.getByLabel('操作理由').fill('已完成来源准入核对')
  await button(page, '保存状态').click()
  await expectText(sourceRow, '启用')

  await adminLink(page, '文件导入').click()
  await page.getByLabel('已启用的文件来源').selectOption({ label: sourceName + ' · v1' })
  await page.getByLabel('文件格式').selectOption('pdf')
  await page.getByLabel('导入文件（≤ 20 MiB）').setInputFiles({
    name: 'invalid.pdf', mimeType: 'application/pdf', buffer: Buffer.from('This file is not a PDF'),
  })
  await button(page, '生成预览').click()
  await expectText(page.getByRole('alert'), /文件无法识别为 PDF.*请求编号 [0-9a-f-]{36}/)
  await page.getByLabel('文件格式').selectOption('jsonl')
  await page.getByLabel('导入文件（≤ 20 MiB）').setInputFiles({
    name: 'console-import.jsonl',
    mimeType: 'application/x-ndjson',
    buffer: Buffer.from(JSON.stringify({
      kind: 'paper',
      source: 'mock',
      source_record_id: 'console-browser-1',
      source_url: 'https://example.org/paper/console-browser-1',
      title: 'Console browser test record',
      source_fields: {},
      data_scope: 'simulated',
    }) + '\n'),
  })
  await page.getByLabel('数据范围').selectOption('simulated')
  await button(page, '生成预览').click()
  await expectText(page.getByText(/预览 30 分钟内有效/), /剩余 [0-9]+:[0-9]{2}/)
  await expectText(page.getByRole('row').filter({ hasText: '第 1 行' }), '可导入')
  await button(page, '确认并创建任务').click()
  await expectText(page.getByRole('status'), '采集任务已创建')
  await page.getByRole('link', { name: '查看已创建任务', exact: true }).click()
  await expectText(page.getByText(/已处理 0 · 新增 0/), '隔离 0')
  const taskId = await page.getByLabel('任务 ID', { exact: true }).inputValue()
  assert.match(taskId, /^[0-9a-f-]{36}$/)
  await page.getByLabel('停止理由').fill('暂停演示任务以核查采集范围')
  await button(page, '停止任务').click()
  await expectText(page.getByRole('status'), '已请求停止任务')
  await button(page, '恢复任务').click()
  await expectText(page.getByRole('status'), '已创建恢复任务')
  await expectText(page.getByText(/原任务/), taskId)
  assert.notEqual(await page.getByLabel('任务 ID', { exact: true }).inputValue(), taskId)

  await checkTaskSelection(page, expectText)
  await checkTaskRetries(page, expectText)

  await adminLink(page, '认领审核').click()
  await page.getByRole('heading', { name: '门户认领审核', exact: true }).waitFor()
  await button(page.getByRole('row').filter({ hasText: claimId }), '查看').click()
  await expectText(page.getByRole('heading', { name: '申请详情', exact: true }), '申请详情')
  await expectText(page.getByText(/申请版本 .* 材料版本/), /申请版本 [0-9]+/)
  await expectText(page.getByText(/^多门户说明/), '独立维护的历史署名')
  await page.getByLabel('理由', { exact: true }).fill('请补充两个公开身份之间的关系。')
  await button(page, '提交审核决定').click()
  await expectText(page.getByRole('status'), '审核决定已保存')
  await expectText(page.getByRole('row').filter({ hasText: claimId }), '待补充')
  await checkManualReview(page, expectText)

  await adminLink(page, '复核队列').click()
  await page.getByRole('heading', { name: '复核队列', exact: true }).waitFor()
  await button(page, '查看').first().click()
  await expectText(page.getByText(/案件版本 .* 来源记录版本/), /来源记录版本 [0-9]+/)
  await page.getByLabel('公开证据 HTTPS 链接').fill('https://example.org/paper/source-review')
  await page.getByLabel('证据说明').fill('已对照公开来源和现有学者标识')
  await page.getByLabel('处理理由').fill('来源信息不足以改变现有学者身份')
  await button(page, '保存复核决定').click()
  await expectText(page.getByRole('status'), '复核决定已保存')

  await checkChangeReviews(page, expectText)
  await checkGovernance(page, expectText)

  await adminLink(page, '审计日志').click()
  await expectText(page.getByText(/^已加载/), /已加载 20 条/)
  await button(page, '加载更多').click()
  await expectText(page.getByText(/^已加载/), /已加载 24 条/)
  await page.getByText('查看详情', { exact: true }).first().click()
  await expectText(page.getByRole('row').filter({ hasText: /请求编号/ }).first(), /请求编号 [0-9a-f-]{36}/)

  await adminLink(page, '投递死信').click()
  await expectText(page.getByRole('table'), 'SMTP_UNAVAILABLE')
  await button(page, '准备重发').click()
  await page.getByLabel('重发理由').fill('邮件服务已恢复')
  await button(page, '确认重发').click()
  await expectText(page.getByRole('status'), /已创建新投递尝试 [0-9a-f-]{36}/)
}

async function checkTaskSelection(page, expectText) {
  const input = page.getByLabel('任务 ID', { exact: true })
  const previous = await input.inputValue()
  await page.getByText('创建 API 或网页采集任务', { exact: true }).click()
  await page.getByLabel('已启用来源').selectOption({ label: '演示公开数据源 · v1' })
  await page.getByLabel('停止理由').fill('只适用于上一条任务')

  // Hold a real Mock response until the next task has been created.
  const read = await page.evaluateHandle(async (id) => {
    const { apiClient } = await import('/src/api/client.ts')
    const get = apiClient.GET
    let release
    const paused = new Promise((resolve) => { release = resolve })
    const control = { started: false, release, restore() { apiClient.GET = get } }
    apiClient.GET = async (path, options) => {
      const result = await get(path, options)
      if (options?.params?.path?.task_id === id) {
        control.started = true
        await paused
      }
      return result
    }
    return control
  }, previous)
  try {
    await button(page, '读取最新详情').click()
    await page.waitForFunction((control) => control.started, read)
    await button(page, '创建采集任务').click()
    await expectText(page.getByRole('status'), '已创建采集任务')
  } finally {
    await read.evaluate((control) => {
      control.restore()
      control.release()
    })
    await read.dispose()
  }
  const created = await input.inputValue()
  assert.notEqual(created, previous)
  await expectText(page.locator('p').filter({ hasText: '版本' }), created)
  assert.equal(await page.getByLabel('停止理由').inputValue(), '')
  await page.getByLabel('停止理由').fill('仅停止本次创建的任务')
  await button(page, '停止任务').click()
  await expectText(page.getByRole('status'), '已请求停止任务')
  const states = await page.evaluate(async (ids) => {
    const { apiClient } = await import('/src/api/client.ts')
    return Promise.all(ids.map(async (task_id) => {
      const { data } = await apiClient.GET('/admin/collection-tasks/{task_id}', { params: { path: { task_id } } })
      return [data.status, data.version]
    }))
  }, [previous, created])
  assert.deepEqual(states, [['queued', 1], ['stopped', 2]])
  await button(page, '恢复任务').waitFor()
  await input.fill(previous)
  assert.equal(await button(page, '恢复任务').count(), 0)
  assert.equal(await button(page, '停止任务').count(), 0)
  console.log('PASS FE-CON-03 late task detail cannot replace or stop the wrong task')
}

async function checkTaskRetries(page, expectText) {
  const create = button(page, '创建采集任务')
  const attempts = await page.evaluateHandle(async () => {
    const { apiClient } = await import('/src/api/client.ts')
    const post = apiClient.POST
    const keys = []
    apiClient.POST = async (path, params) => {
      if (path !== '/admin/collection-tasks') return post(path, params)
      keys.push(params.params.header['Idempotency-Key'])
      if (keys.length === 1) throw new TypeError('offline')
      if ([2, 4].includes(keys.length)) {
        const error = { code: 'OPERATION_IN_PROGRESS', message: '任务创建中', request_id: 'retry-' + keys.length, retryable: true }
        return { error, response: Response.json(error, { status: 409 }) }
      }
      return post(path, params)
    }
    return { keys, restore() { apiClient.POST = post } }
  })
  try {
    await create.click()
    await expectText(page.getByRole('alert'), '检查网络连接')
    await create.click()
    await expectText(page.getByRole('alert'), 'retry-2')
    await page.getByLabel('来源专用采集范围').fill('{ }')
    await create.click()
    await expectText(page.getByRole('status'), '已创建采集任务')
    await create.click()
    await expectText(page.getByRole('alert'), 'retry-4')
    await page.getByLabel('批次大小').fill('50')
    await create.click()
    await page.getByRole('alert').waitFor({ state: 'detached' })
    await create.waitFor()
    const result = await attempts.evaluate(({ keys }) => ({
      count: keys.length, valid: keys.every(key => /^[!-~]{16,128}$/.test(key)),
      sameRetry: keys[0] === keys[1] && keys[1] === keys[2],
      distinct: new Set(keys).size,
    }))
    assert.deepEqual(result, { count: 5, valid: true, sameRetry: true, distinct: 3 })
  } finally {
    await attempts.evaluate((state) => state.restore())
    await attempts.dispose()
  }
  console.log('PASS FE-CON-03 same key on network and 409 retries, new key after success or edits')
}

export async function checkProofExpiry(browser, origin, login, expectText) {
  // A Playwright clock affects the whole browser context, including the audit date filters.
  const review = await browser.newPage({ baseURL: origin })
  try {
    review.setDefaultTimeout(8_000)
    await review.clock.install()
    await review.goto('/console/admin/claims')
    await login(review, 'admin')
    await button(review.getByRole('row').filter({ hasText: claimId }), '查看').click()
    const decision = review.getByRole('combobox', { name: '决定' })
    await decision.selectOption('approve')
    await review.getByLabel('理由', { exact: true }).fill('已复核该申请。')
    assert.equal(await button(review, '提交审核决定').isEnabled(), true)
    await review.clock.fastForward(8 * 24 * 60 * 60 * 1000)
    await expectText(review.locator('p'), /待补充 .* 已过期/)
    await expectText(review.getByRole('row').filter({ hasText: claimId }), '待补充')
    assert.equal(await button(review, '提交审核决定').count(), 0)
  } finally {
    await review.close()
  }
  console.log('PASS FE-CON-03 expiry refreshes the selected claim and list, removes approval')
}

async function checkManualReview(page, expectText) {
  const row = page.getByRole('row').filter({ hasText: secondaryScholarId }).filter({ hasText: '已提交' })
  await button(row, '查看').click()
  await page.getByRole('heading', { name: '登记人工核验' }).waitFor()
  await page.getByLabel('公开来源 HTTPS 链接').fill('https://example.edu/scholars/manual')
  await page.getByLabel('核验说明').fill('通过机构公开渠道确认申请人与署名一致。')
  await button(page, '保存核验记录').click()
  await expectText(page.getByRole('status'), '核验记录已保存')
  await expectText(page.getByText(/申请版本 .* 材料版本/), '申请版本 2 · 材料版本 1')
  await expectText(page.locator('p'), '待审核 · 人工核验 · 人工验证通过')
  assert.equal(await button(page, '保存核验记录').count(), 0)
  await page.getByRole('combobox', { name: '决定' }).selectOption('request_supplement')
  await page.getByLabel('理由', { exact: true }).fill('请补充申请人与署名的关联说明。')
  await button(page, '提交审核决定').click()
  await expectText(page.getByRole('status'), '审核决定已保存')
  await expectText(page.locator('p'), '待补充 · 人工核验')
  await button(page, '保存核验记录').waitFor()
  console.log('PASS FE-CON-03 initial manual verification, separate review and supplement')
}
