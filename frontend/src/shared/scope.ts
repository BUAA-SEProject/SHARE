import { ref } from 'vue'
import { defineStore } from 'pinia'
import type { DataScope } from '../features/public/public-types'

export function parseDataScope(value: unknown): DataScope | null {
  if (value === 'real' || value === 'mixed' || value === 'simulated') {
    return value
  }
  return null
}

/**
 * 全局数据口径上下文（严格内存态 + URL query 同步，不触碰 localStorage）。
 */
export const useScopeStore = defineStore('share-data-scope', () => {
  const dataScope = ref<DataScope>('real')

  function setScope(_next: DataScope) {
    dataScope.value = 'real'
  }

  function syncFromQuery(_raw: unknown) {
    dataScope.value = 'real'
  }

  return {
    dataScope,
    setScope,
    syncFromQuery,
  }
})
