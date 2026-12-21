import { spawn } from 'node:child_process'
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { fileURLToPath, pathToFileURL } from 'node:url'

// 测试文件位于 frontend/src/features/public/tests/，向上四级即 frontend 根目录。
export const frontendDir = fileURLToPath(new URL('../../../../', import.meta.url))

const playwrightModule = process.env.SHARE_PLAYWRIGHT_MODULE
const { chromium } = await import(
  playwrightModule ? pathToFileURL(playwrightModule).href : 'playwright'
)

export async function launchBrowser() {
  const executablePath = process.env.SHARE_BROWSER_PATH || undefined
  const channel = process.env.SHARE_BROWSER_CHANNEL || undefined
  const candidates = executablePath || channel
    ? [{ executablePath, channel }]
    : [{}, { channel: 'msedge' }, { channel: 'chrome' }]
  const failures = []
  for (const candidate of candidates) {
    try {
      return await chromium.launch(candidate)
    } catch (cause) {
      failures.push(cause instanceof Error ? cause.message.split('\n')[0] : String(cause))
    }
  }
  throw new Error(
    `未找到可用的 Chromium 浏览器。可设置 SHARE_BROWSER_CHANNEL=msedge 或 SHARE_BROWSER_PATH。尝试记录：${failures.join('；')}`,
  )
}

export async function startFrontend({ port, useMock }) {
  const origin = `http://127.0.0.1:${port}`
  // 某些 Windows 账户的 %TEMP% ACL 不允许 esbuild 删除临时文件；把临时目录放在被忽略的 node_modules 下。
  const tempDir = join(frontendDir, 'node_modules', '.e2e-temp')
  mkdirSync(tempDir, { recursive: true })
  const server = spawn(
    process.execPath,
    [
      join(frontendDir, 'node_modules', 'vite', 'bin', 'vite.js'),
      '--host',
      '127.0.0.1',
      '--port',
      String(port),
      '--strictPort',
    ],
    {
      cwd: frontendDir,
      env: {
        ...process.env,
        VITE_USE_MOCK: useMock ? 'true' : 'false',
        TEMP: tempDir,
        TMP: tempDir,
      },
      stdio: ['ignore', 'pipe', 'pipe'],
    },
  )
  let output = ''
  server.stdout.on('data', (chunk) => (output += chunk.toString()))
  server.stderr.on('data', (chunk) => (output += chunk.toString()))

  async function stop() {
    if (server.exitCode === null) {
      server.kill()
      await Promise.race([
        new Promise((resolve) => server.once('exit', resolve)),
        delay(1_000),
      ])
    }
  }

  for (let attempt = 0; attempt < 100; attempt += 1) {
    if (server.exitCode !== null) throw new Error(`Vite 提前退出：${output}`)
    const response = await fetch(origin).catch(() => null)
    if (response?.ok) return { server, origin, stop }
    await delay(250)
  }
  await stop()
  throw new Error(`Vite 未在预期时间内启动：${output}`)
}

export function attachErrorCollectors(page) {
  const errors = []
  page.on('pageerror', (error) => errors.push(`pageerror: ${error.message}`))
  page.on('console', (message) => {
    // 浏览器对缺少 /favicon.ico 的通用控制台提示单独由 HTTP 响应采集判断。
    if (message.type() === 'error' && !message.text().includes('Failed to load resource')) {
      errors.push(`console: ${message.text()}`)
    }
  })
  page.on('response', (response) => {
    if (response.status() >= 400 && !response.url().endsWith('/favicon.ico')) {
      errors.push(`http ${response.status()}: ${response.url()}`)
    }
  })
  return errors
}

export function jsonResponse(status, body, requestId) {
  return {
    status,
    contentType: 'application/json',
    headers: { 'Cache-Control': 'no-store', 'X-Request-Id': requestId },
    body: JSON.stringify(body),
  }
}

export function errorEnvelope(code, message, requestId, retryable = false) {
  return { code, message, request_id: requestId, retryable }
}
