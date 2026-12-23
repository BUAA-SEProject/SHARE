<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { ArrowUpRight } from '@lucide/vue'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import { getEdgeEvidence, PublicApiError } from '../public-api'
import { isViewRebuildingError, userFacingError } from '../public-errors'
import {
  achievementTypeLabels,
  dataScopeLabels,
  formatNumber,
  formatShortVersion,
  formatSourceName,
  formatYear,
} from '../public-format'
import type { AchievementType, DataScope, PublicAchievement } from '../public-types'

const props = defineProps<{
  open: boolean
  sourceId: string | null
  targetId: string | null
  sourceName: string | null
  targetName: string | null
  dataVersion: string | null
}>()

const emit = defineEmits<{ close: []; rebuilding: [error: PublicApiError] }>()

const items = ref<PublicAchievement[]>([])
const total = ref(0)
const nextCursor = ref<string | null>(null)
const loading = ref(false)
const loadingMore = ref(false)
const error = ref<PublicApiError | null>(null)
const dataScope = ref<DataScope>('real')
const removedInLoadedPages = ref(0)
let requestSequence = 0

const drawerTitle = computed(
  () => `${props.sourceName || '学者'} ↔ ${props.targetName || '学者'}`,
)
const drawerDescription = computed(
  () =>
    `逐边合著论文证据 · 数据版本 ${formatShortVersion(props.dataVersion)} · ${scopeLabel(dataScope.value)}`,
)

function typeLabel(type: string): string {
  return achievementTypeLabels[type as AchievementType] ?? type
}

function scopeLabel(scope: string): string {
  return dataScopeLabels[scope as DataScope] ?? scope
}

function close() {
  emit('close')
}

async function loadPage(reset: boolean) {
  if (!props.sourceId || !props.targetId || !props.dataVersion) {
    error.value = new PublicApiError('缺少合作边或数据版本，无法读取证据。', {
      code: 'INVALID_INPUT',
      status: 422,
    })
    return
  }
  if (!reset && !nextCursor.value) return
  const sequence = ++requestSequence
  if (reset) {
    loading.value = true
    items.value = []
    total.value = 0
    nextCursor.value = null
    removedInLoadedPages.value = 0
  } else {
    loadingMore.value = true
  }
  error.value = null
  try {
    const page = await getEdgeEvidence(
      props.sourceId,
      props.targetId,
      props.dataVersion,
      20,
      reset ? null : nextCursor.value,
    )
    if (sequence !== requestSequence) return
    items.value = reset ? page.items : [...items.value, ...page.items]
    total.value = page.total
    nextCursor.value = page.next_cursor
    dataScope.value = page.data_scope as DataScope
    removedInLoadedPages.value += page.removed_in_page
  } catch (cause) {
    if (sequence !== requestSequence) return
    error.value =
      cause instanceof PublicApiError ? cause : new PublicApiError(userFacingError(cause))
    if (isViewRebuildingError(error.value)) emit('rebuilding', error.value)
  } finally {
    if (sequence === requestSequence) {
      loading.value = false
      loadingMore.value = false
    }
  }
}

watch(
  () => [props.open, props.sourceId, props.targetId, props.dataVersion] as const,
  ([open]) => {
    if (!open) {
      requestSequence += 1
      return
    }
    void loadPage(true)
  },
  { immediate: true },
)
</script>

<template>
  <SlideDrawer
    :open="open"
    :title="drawerTitle"
    :description="drawerDescription"
    width-class="max-w-[560px]"
    @close="close"
  >
    <div class="space-y-4">
      <p
        v-if="removedInLoadedPages > 0"
        class="m-0 rounded-[var(--radius-sm)] border border-sem-warn/25 bg-sem-warn-bg px-3 py-2 text-[12.5px] text-sem-warn"
        role="status"
      >
        部分已下架的合作论文已隐藏：已加载页累计隐藏 {{ removedInLoadedPages }} 项。
      </p>

      <div v-if="loading" class="space-y-3" role="status">
        <div v-for="n in 3" :key="n" class="h-20 animate-pulse rounded bg-subtle" />
      </div>

      <div
        v-else-if="error"
        class="rounded-[var(--radius-sm)] border border-sem-danger/25 bg-sem-danger-bg p-4 text-[13px] text-sem-danger"
        role="alert"
      >
        <p class="m-0">{{ userFacingError(error) }}</p>
        <button type="button" class="btn-secondary btn-sm mt-3" @click="loadPage(true)">
          重新加载
        </button>
      </div>

      <template v-else>
        <p class="m-0 text-[12.5px] text-ink-secondary tabular-nums">
          共 <strong class="font-semibold text-ink">{{ formatNumber(total) }}</strong> 篇去重合著论文 · 仅展示当前公开可读成果
        </p>

        <div v-if="items.length" class="divide-y divide-hairline border-t border-hairline">
          <article v-for="item in items" :key="item.id" class="py-3.5">
            <div class="mb-1 flex flex-wrap items-center gap-1.5 text-[11.5px]">
              <span class="tag tag-brand">{{ typeLabel(item.type) }}</span>
              <span
                :class="[
                  'tag',
                  item.data_scope === 'real' ? 'tag-success' : 'tag-warn',
                ]"
              >
                {{ scopeLabel(item.data_scope) }}
              </span>
              <span class="font-mono text-ink-muted tabular-nums">
                {{ formatYear(item.statistical_year) }}
              </span>
            </div>

            <h3 class="m-0 text-[14.5px] font-semibold leading-snug text-ink">
              <RouterLink
                :to="{
                  name: 'work-detail',
                  params: { id: item.id },
                  query: { data_scope: dataScope },
                }"
                class="inline-flex items-start gap-1 text-ink no-underline hover:text-brand hover:underline"
                @click="close"
              >
                <span>{{ item.title }}</span>
                <ArrowUpRight class="mt-0.5 h-3.5 w-3.5 shrink-0 text-ink-muted" />
              </RouterLink>
            </h3>

            <p class="mt-1 mb-0 text-[12.5px] text-ink-secondary">
              {{ item.authors_display.length ? item.authors_display.join('、') : '未提供作者署名' }}
            </p>

            <div class="mt-2 flex flex-wrap gap-1.5">
              <span
                v-for="source in item.source_refs"
                :key="source.public_url"
                class="rounded bg-subtle px-2 py-0.5 text-[11px] text-ink-secondary"
                :title="source.source_name"
              >
                {{ formatSourceName(source.source_name, source.public_url) }}
              </span>
              <span
                v-if="item.type_details.type === 'paper' && item.type_details.doi"
                class="rounded bg-brand-soft/60 px-2 py-0.5 font-mono text-[11px] text-brand-ink"
              >
                DOI: {{ item.type_details.doi }}
              </span>
            </div>
          </article>
        </div>

        <EmptyState
          v-else-if="!nextCursor"
          title="该合作边当前没有可公开的论文证据"
          description="可能已被下架，或当前数据快照中该边不再成立。"
        />

        <div
          v-if="items.length || nextCursor"
          class="flex items-center justify-between gap-2 border-t border-hairline pt-3"
        >
          <span class="text-[12px] text-ink-muted tabular-nums">
            已加载 {{ items.length }} / {{ formatNumber(total) }} 篇
          </span>
          <button
            v-if="nextCursor"
            type="button"
            class="btn-secondary btn-sm"
            :disabled="loadingMore"
            @click="loadPage(false)"
          >
            {{ loadingMore ? '正在加载…' : '加载更多证据' }}
          </button>
        </div>
      </template>
    </div>
  </SlideDrawer>
</template>
