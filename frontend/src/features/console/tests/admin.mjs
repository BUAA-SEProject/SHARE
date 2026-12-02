import assert from 'node:assert/strict'

const sourceName = '浏览器测试文件来源'
const claimId = '40000000-0000-4000-8000-000000000001'
const primaryScholarId = '10000000-0000-4000-8000-000000000001'
const secondaryScholarId = '10000000-0000-4000-8000-000000000002'
const privacyId = '30010000-0000-4000-8000-000000000003'
const adminSection = (page) => page.getByRole('navigation', { name: '管理后台', exact: true })
const adminLink = (page, name) => adminSection(page).getByRole('link', { name, exact: true })
const button = (scope, name) => scope.getByRole('button', { name, exact: true })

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
  await button(sourceRow, '调整状态').click()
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
