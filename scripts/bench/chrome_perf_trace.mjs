#!/usr/bin/env node
/**
 * Real headless Chrome CDP performance trace & Web Vitals collector.
 * Uses Node's built-in fetch + WebSocket (zero external dependencies).
 *
 * Captures per-route:
 *   - FCP (First Contentful Paint)
 *   - LCP (Largest Contentful Paint)
 *   - TBT (Total Blocking Time, sum of long-task duration > 50ms) & Max Long Task
 *   - Total JS transfer bytes & request count, API request timings
 *   - Console errors / page exceptions
 *
 * Usage:
 *   node scripts/bench/chrome_perf_trace.mjs [BASE_URL]
 */
import { spawn } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const BASE_URL = (process.argv[2] || 'https://share.ubaa.top').replace(/\/$/, '')
const CHROME_BIN =
  process.env.CHROME_BIN || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const DEBUG_PORT = Number(process.env.CHROME_DEBUG_PORT || 19222)
const COOKIE_NAME = process.env.CHROME_COOKIE_NAME || ''
const COOKIE_VALUE = process.env.CHROME_COOKIE_VALUE || ''
const CUSTOM_ROUTES = process.env.CHROME_ROUTES
  ? process.env.CHROME_ROUTES.split(',').map((s) => s.trim()).filter(Boolean)
  : null

async function discoverScholarId() {
  const res = await fetch(`${BASE_URL}/api/v1/search/scholars`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      search_query: { mode: 'scholar', q: '', page_size: 1, data_scope: 'real' },
    }),
  })
  if (!res.ok) throw new Error(`discoverScholarId failed: HTTP ${res.status}`)
  const data = await res.json()
  const first = data?.results?.[0]
  return first?.id || first?.public_id || first?.scholar_id || null
}

async function waitForChrome(port, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/version`)
      if (res.ok) return await res.json()
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 150))
  }
  throw new Error('Timed out waiting for headless Chrome DevTools endpoint')
}

class CdpClient {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl)
    this.nextId = 1
    this.pending = new Map()
    this.listeners = new Map()
  }

  async connect() {
    await new Promise((resolve, reject) => {
      this.ws.addEventListener('open', resolve, { once: true })
      this.ws.addEventListener('error', reject, { once: true })
    })
    this.ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(String(ev.data))
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id)
        this.pending.delete(msg.id)
        if (msg.error) reject(new Error(`${msg.error.code}: ${msg.error.message}`))
        else resolve(msg.result)
      } else if (msg.method) {
        const set = this.listeners.get(msg.method)
        if (set) {
          for (const fn of set) fn(msg.params)
        }
      }
    })
  }

  on(method, fn) {
    if (!this.listeners.has(method)) this.listeners.set(method, new Set())
    this.listeners.get(method).add(fn)
  }

  send(method, params = {}) {
    const id = this.nextId++
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject })
      this.ws.send(JSON.stringify({ id, method, params }))
    })
  }

  close() {
    try {
      this.ws.close()
    } catch {
      // ignore
    }
  }
}

async function measureRoute(port, path, settleMs = 4500) {
  const targetResp = await fetch(
    `http://127.0.0.1:${port}/json/new?${encodeURIComponent('about:blank')}`,
    { method: 'PUT' },
  )
  const target = await targetResp.json()
  const cdp = new CdpClient(target.webSocketDebuggerUrl)
  await cdp.connect()

  const requests = new Map()
  const consoleErrors = []
  const pageExceptions = []

  cdp.on('Network.requestWillBeSent', (p) => {
    requests.set(p.requestId, {
      url: p.request.url,
      method: p.request.method,
      type: p.type,
      startTs: p.timestamp,
      status: 0,
      encodedBytes: 0,
      endTs: p.timestamp,
    })
  })
  cdp.on('Network.responseReceived', (p) => {
    const rec = requests.get(p.requestId)
    if (rec) {
      rec.status = p.response.status
      rec.mimeType = p.response.mimeType
    }
  })
  cdp.on('Network.loadingFinished', (p) => {
    const rec = requests.get(p.requestId)
    if (rec) {
      rec.encodedBytes = p.encodedDataLength || 0
      rec.endTs = p.timestamp
    }
  })
  cdp.on('Runtime.exceptionThrown', (p) => {
    pageExceptions.push(p.exceptionDetails?.exception?.description || p.exceptionDetails?.text || 'exception')
  })
  cdp.on('Log.entryAdded', (p) => {
    if (p.entry?.level === 'error') {
      consoleErrors.push(p.entry.text)
    }
  })

  await cdp.send('Page.enable')
  await cdp.send('Network.enable')
  await cdp.send('Runtime.enable')
  await cdp.send('Log.enable')
  await cdp.send('Network.setCacheDisabled', { cacheDisabled: true })
  if (COOKIE_NAME && COOKIE_VALUE) {
    const parsed = new URL(BASE_URL)
    await cdp.send('Network.setCookie', {
      name: COOKIE_NAME,
      value: COOKIE_VALUE,
      domain: parsed.hostname,
      path: '/',
      httpOnly: true,
      secure: parsed.protocol === 'https:',
    })
    await cdp.send('Network.setExtraHTTPHeaders', {
      headers: { Cookie: `${COOKIE_NAME}=${COOKIE_VALUE}` },
    })
  }

  // Inject PerformanceObservers for LCP and Long Tasks BEFORE navigation
  await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
    source: `
      window.__SHARE_PERF__ = { lcpMs: null, longTasks: [] };
      try {
        new PerformanceObserver((list) => {
          const entries = list.getEntries();
          if (entries.length) {
            window.__SHARE_PERF__.lcpMs = entries[entries.length - 1].startTime;
          }
        }).observe({ type: 'largest-contentful-paint', buffered: true });
      } catch (e) {}
      try {
        new PerformanceObserver((list) => {
          for (const e of list.getEntries()) {
            window.__SHARE_PERF__.longTasks.push({ start: e.startTime, duration: e.duration });
          }
        }).observe({ type: 'longtask', buffered: true });
      } catch (e) {}
    `,
  })

  const url = `${BASE_URL}${path}`
  const loadDone = new Promise((resolve) => {
    cdp.on('Page.loadEventFired', resolve)
  })
  await cdp.send('Page.navigate', { url })
  await Promise.race([loadDone, new Promise((r) => setTimeout(r, 15000))])
  await new Promise((r) => setTimeout(r, settleMs))

  const evalRes = await cdp.send('Runtime.evaluate', {
    returnByValue: true,
    expression: `(() => {
      const nav = performance.getEntriesByType('navigation')[0];
      const fcpEntry = performance.getEntriesByName('first-contentful-paint')[0];
      const perf = window.__SHARE_PERF__ || { lcpMs: null, longTasks: [] };
      const tbtMs = perf.longTasks.reduce((acc, t) => acc + Math.max(0, t.duration - 50), 0);
      const maxLongTaskMs = perf.longTasks.reduce((m, t) => Math.max(m, t.duration), 0);
      return {
        finalUrl: location.href,
        ttfbMs: nav ? Math.round(nav.responseStart - nav.requestStart) : null,
        domContentLoadedMs: nav ? Math.round(nav.domContentLoadedEventEnd) : null,
        loadMs: nav ? Math.round(nav.loadEventEnd) : null,
        fcpMs: fcpEntry ? Math.round(fcpEntry.startTime) : null,
        lcpMs: perf.lcpMs !== null ? Math.round(perf.lcpMs) : null,
        longTaskCount: perf.longTasks.length,
        tbtMs: Math.round(tbtMs),
        maxLongTaskMs: Math.round(maxLongTaskMs),
      };
    })()`,
  })

  const metrics = evalRes?.result?.value || {}
  let jsTransferBytes = 0
  let jsCount = 0
  const apiCalls = []
  for (const r of requests.values()) {
    if (r.type === 'Script' || (r.url && r.url.endsWith('.js'))) {
      jsTransferBytes += r.encodedBytes
      jsCount += 1
    }
    if (r.url && r.url.includes('/api/v1/')) {
      apiCalls.push({
        method: r.method,
        path: r.url.replace(BASE_URL, ''),
        status: r.status,
        ms: Math.round((r.endTs - r.startTs) * 1000),
        bytes: r.encodedBytes,
      })
    }
  }

  cdp.close()
  await fetch(`http://127.0.0.1:${port}/json/close/${target.id}`, { method: 'PUT' }).catch(() => {})

  return {
    route: path,
    ...metrics,
    jsCount,
    jsTransferKb: Number((jsTransferBytes / 1024).toFixed(1)),
    apiCalls,
    consoleErrors,
    pageExceptions,
  }
}

async function main() {
  const routes = CUSTOM_ROUTES || [
    '/stats',
    '/coauthor',
    ...(await discoverScholarId().then((id) => (id ? [`/scholars/${id}`] : []))),
    '/console/admin/ai-governance',
  ]

  const profileDir = mkdtempSync(join(tmpdir(), 'share-chrome-perf-'))
  const chrome = spawn(
    CHROME_BIN,
    [
      '--headless=new',
      '--disable-gpu',
      '--no-sandbox',
      `--remote-debugging-port=${DEBUG_PORT}`,
      `--user-data-dir=${profileDir}`,
      '--window-size=1440,900',
    ],
    { stdio: 'ignore' },
  )

  try {
    await waitForChrome(DEBUG_PORT)
    const report = []
    for (const route of routes) {
      const m = await measureRoute(DEBUG_PORT, route, route === '/coauthor' ? 5500 : 4000)
      report.push(m)
      console.log(
        `[PERF] ${m.route.padEnd(46)} FCP=${String(m.fcpMs).padStart(4)}ms LCP=${String(m.lcpMs).padStart(4)}ms TBT=${String(m.tbtMs).padStart(4)}ms MaxLT=${String(m.maxLongTaskMs).padStart(4)}ms JS=${String(m.jsTransferKb).padStart(6)}KB (${m.jsCount} files) errs=${m.pageExceptions.length}/${m.consoleErrors.length}`,
      )
      for (const a of m.apiCalls) {
        console.log(
          `       API ${a.method.padEnd(4)} ${a.status} ${String(a.ms).padStart(4)}ms ${String((a.bytes / 1024).toFixed(1)).padStart(7)}KB ${a.path}`,
        )
      }
      if (m.pageExceptions.length) {
        console.log(`       EXCEPTIONS: ${JSON.stringify(m.pageExceptions)}`)
      }
    }
    console.log('\n=== JSON_SUMMARY ===')
    console.log(JSON.stringify(report, null, 2))
  } finally {
    chrome.kill('SIGTERM')
    await new Promise((r) => setTimeout(r, 300))
    rmSync(profileDir, { recursive: true, force: true })
  }
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
