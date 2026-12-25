import { onBeforeUnmount, ref, shallowRef } from 'vue'
import { ConsoleApiError } from '../console-http'
import { useConsoleSession } from '../session'
import type { components } from '../../../api/generated/schema'

export type Schemas = components['schemas']

export const uuidPattern = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
const uuidRegExp = new RegExp(`^${uuidPattern}$`)

export function splitEntries(value: string): string[] {
  return value.split(/[,，\n]+/).map((entry) => entry.trim()).filter(Boolean)
}

export function parseIds(value: string): string[] {
  const ids = splitEntries(value)
  if (ids.some((id) => !uuidRegExp.test(id))) throw new Error('请输入小写 UUID，多个 ID 用逗号或换行分隔。')
  if (new Set(ids).size !== ids.length) throw new Error('同一 ID 只能出现一次。')
  return ids
}

export function showDate(value?: string | null): string {
  if (!value) return '—'
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString('zh-CN', { hour12: false })
}

export function localDateInput(value: number): string {
  const date = new Date(value)
  return new Date(value - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16)
}

function pageErrorMessage(cause: unknown): string {
  if (cause instanceof ConsoleApiError && cause.requestId) {
    return `${cause.message}（请求编号 ${cause.requestId}）`
  }
  if (cause instanceof TypeError) return '无法完成请求，请检查网络连接后重试。'
  return cause instanceof Error ? cause.message : '请求未完成，请稍后重试。'
}

type ResultPage<Item> = { items: Item[]; next_cursor: string | null; total: number }

export function useAdminPage<Item, Filters = undefined>(
  fetchPage: (
    cursor: string | undefined,
    filters: Filters,
    signal: AbortSignal,
  ) => Promise<ResultPage<Item>>,
) {
  const sessionState = useConsoleSession()
  const pending = shallowRef(false)
  const error = ref('')
  const rows = shallowRef<Item[]>([])
  const nextCursor = ref<string | null>(null)
  const total = ref(0)
  let filters: Filters
  let controller: AbortController | null = null
  let reqSeq = 0

  async function load(nextFilters: Filters, cursor?: string) {
    controller?.abort()
    const nextController = new AbortController()
    controller = nextController
    const seq = ++reqSeq
    const sessionId = sessionState.session?.session_id
    pending.value = true
    error.value = ''
    try {
      const result = await fetchPage(cursor, nextFilters, nextController.signal)
      if (seq !== reqSeq || nextController.signal.aborted) return
      filters = nextFilters
      rows.value = cursor ? [...rows.value, ...result.items] : result.items
      nextCursor.value = result.next_cursor
      if (!cursor) total.value = result.total
    } catch (cause) {
      if (seq !== reqSeq || nextController.signal.aborted) return
      error.value = pageErrorMessage(cause)
      if (sessionId && cause instanceof ConsoleApiError && cause.status === 401) {
        await sessionState.recheckSession(sessionId)
      }
    } finally {
      // 仅由最新请求收回 pending，避免被取消的旧请求提前关闭加载态。
      if (seq === reqSeq) {
        pending.value = false
      }
    }
  }

  onBeforeUnmount(() => {
    reqSeq += 1
    controller?.abort()
  })

  function reload(newFilters: Filters) {
    return load(newFilters)
  }

  function more() {
    if (nextCursor.value) return load(filters, nextCursor.value)
  }

  return { rows, total, nextCursor, pending, error, reload, more }
}
