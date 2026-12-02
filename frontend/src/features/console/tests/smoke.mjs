import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { checkAdmin } from './admin.mjs'
import { checkBusiness } from './business.mjs'
import { checkClaims } from './claims.mjs'

// Run from any directory with Playwright available. SHARE_BROWSER_CHANNEL=msedge
// or SHARE_BROWSER_PATH can select an existing Chromium installation.
const playwrightPath = process.env.SHARE_PLAYWRIGHT_MODULE
const { chromium } = await import(playwrightPath ? pathToFileURL(playwrightPath).href : 'playwright')
const frontend = fileURLToPath(new URL('../../../../', import.meta.url))
const port = process.env.SHARE_SMOKE_PORT ?? '4173'
const origin = `http://127.0.0.1:${port}`
const devServer = spawn(process.execPath, [
  join(frontend, 'node_modules', 'vite', 'bin', 'vite.js'), '--host', '127.0.0.1', '--port', port, '--strictPort',
], { cwd: frontend, env: { ...process.env, VITE_USE_MOCK: 'true' }, stdio: ['ignore', 'pipe', 'pipe'] })
let serverOutput = ''
devServer.stdout.on('data', (chunk) => { serverOutput += chunk.toString() })
devServer.stderr.on('data', (chunk) => { serverOutput += chunk.toString() })

async function waitForServer() {
  for (let attempt = 0; attempt < 80; attempt += 1) {
    if (devServer.exitCode !== null) throw new Error(serverOutput)
    const response = await fetch(origin).catch(() => null)
    if (response?.ok) return
    await delay(250)
  }
  throw new Error(`Vite failed to start. ${serverOutput}`)
}

async function expectText(locator, expected) {
  await locator.filter({ hasText: expected }).waitFor({ state: 'visible' })
}

async function login(page, username) {
  await page.getByRole('heading', { name: '登录工作台', exact: true }).waitFor()
  await page.getByLabel('用户名', { exact: true }).fill(username)
  await page.getByLabel('密码', { exact: true }).fill('local fixture password')
  await page.getByRole('button', { name: '登录工作台' }).click()
}

async function checkAuth(page) {
  await page.goto('/console/admin/sources')
  await page.waitForURL(/\/console\/login\?next=/)
  await expectText(page.getByRole('heading', { level: 2 }), '登录工作台')
  await login(page, 'researcher')
  await expectText(page.getByRole('alert'), '此功能需要管理员权限')
  await page.getByRole('link', { name: '修改密码' }).waitFor()
  await page.reload()
  await page.getByRole('link', { name: '修改密码' }).waitFor()
  assert.equal(await page.evaluate(() => localStorage.length), 0)

  await page.getByRole('link', { name: '修改密码' }).click()
  await page.getByLabel('当前密码').fill('local fixture password')
  await page.getByLabel('新密码', { exact: true }).fill('新 mock password fixture')
  await page.getByLabel('确认新密码').fill('新 mock password fixture')
  await page.getByRole('button', { name: '修改密码' }).click()
  await expectText(page.getByRole('status'), '密码已更新，请重新登录')

  await page.getByRole('link', { name: '注册', exact: true }).click()
  await page.getByRole('heading', { name: '注册科研账号', exact: true }).waitFor()
  await page.getByLabel('用户名').fill('fixture_researcher')
  await page.getByLabel('显示名').fill('演示实名')
  await page.getByLabel('邮箱').fill('fixture@example.org')
  await page.getByLabel('新密码', { exact: true }).fill('local registration fixture')
  await page.getByLabel('确认新密码').fill('local registration fixture')
  await page.getByRole('button', { name: '注册科研账号' }).click()
  await expectText(page.getByRole('status'), '注册申请已提交')
  await page.goto('/console/activate?token=mock-activation')
  await page.waitForURL('**/console/activate')
  await page.getByRole('button', { name: '激活账号' }).click()
  await expectText(page.getByRole('status'), '账号已激活')
  await page.goto('/console/reset-password')
  await page.getByLabel('邮箱').fill('fixture@example.org')
  await page.getByRole('button', { name: '发送重置邮件' }).click()
  await expectText(page.getByRole('status'), '若账号可恢复')
  await page.goto('/console/reset-password?token=mock-reset')
  await page.waitForURL('**/console/reset-password')
  await page.getByLabel('新密码', { exact: true }).fill('local reset password fixture')
  await page.getByLabel('确认新密码').fill('local reset password fixture')
  await page.getByRole('button', { name: '重置密码' }).click()
  await expectText(page.getByRole('status'), '密码已更新，请重新登录')
  await login(page, 'researcher')
  await expectText(page.getByRole('heading', { level: 1 }), '演示科研人员的工作台')
}

let browser
try {
  await waitForServer()
  browser = await chromium.launch({
    channel: process.env.SHARE_BROWSER_CHANNEL || undefined,
    executablePath: process.env.SHARE_BROWSER_PATH || undefined,
  })
  const context = await browser.newContext({ baseURL: origin })
  const page = await context.newPage()
  page.setDefaultTimeout(8_000)
  const runtimeErrors = []
  page.on('pageerror', (error) => runtimeErrors.push(error.message))
  await checkAuth(page)
  console.log('PASS FE-CON-01 Mock account forms, Cookie session restoration and CSRF')
  await checkClaims(page, expectText)
  console.log('PASS FE-CON-02 Mock claims and portal editing')
  await checkBusiness(page, expectText)
  console.log('PASS Mock changes, notifications and privacy')
  await page.getByRole('button', { name: '退出', exact: true }).click()
  await login(page, 'admin')
  await expectText(page.getByRole('heading', { level: 1 }), '演示管理员的工作台')
  await checkAdmin(page, expectText)
  console.log('PASS FE-CON-03 Mock admin workflows')
  assert.deepEqual(runtimeErrors, [])
  await context.close()
} finally {
  await browser?.close()
  devServer.kill()
}
