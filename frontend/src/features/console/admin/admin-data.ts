import { onBeforeUnmount, ref, shallowRef } from 'vue'
import { useRequest } from '../console-api'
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

type ResultPage<Item> = { items: Item[]; next_cursor: string | null; total: number }

export function useAdminPage<Item, Filters = undefined>(
  fetchPage: (
    cursor: string | undefined,
    filters: Filters,
    signal: AbortSignal,
  ) => Promise<ResultPage<Item>>,
) {
  const { pending, error, run } = useRequest()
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
    pending.value = false
    const result = await run(async () => {
      try {
        return await fetchPage(cursor, nextFilters, nextController.signal)
      } catch (cause) {
        if (nextController.signal.aborted) {
          return undefined as unknown as ResultPage<Item>
        }
        throw cause
      }
    })
    if (!result || seq !== reqSeq || nextController.signal.aborted) return
    filters = nextFilters
    rows.value = cursor ? [...rows.value, ...result.items] : result.items
    nextCursor.value = result.next_cursor
    if (!cursor) total.value = result.total
  }

  onBeforeUnmount(() => {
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
