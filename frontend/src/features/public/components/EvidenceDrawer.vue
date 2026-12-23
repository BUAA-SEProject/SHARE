<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, useId, watch } from 'vue'
import { RouterLink } from 'vue-router'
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

const titleId = useId()
const closeButton = ref<HTMLButtonElement | null>(null)
const items = ref<PublicAchievement[]>([])
const total = ref(0)
const nextCursor = ref<string | null>(null)
const loading = ref(false)
const loadingMore = ref(false)
const error = ref<PublicApiError | null>(null)
const dataScope = ref<DataScope>('real')
const removedInLoadedPages = ref(0)
let requestSequence = 0
let previousBodyOverflow = ''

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

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && props.open) {
    event.preventDefault()
    close()
  }
}

watch(
  () => [props.open, props.sourceId, props.targetId, props.dataVersion] as const,
  ([open]) => {
    if (!open) {
      requestSequence += 1
      return
    }
    nextTick(() => closeButton.value?.focus())
    void loadPage(true)
  },
  { immediate: true },
)

watch(
  () => props.open,
  (open) => {
    if (open) {
      previousBodyOverflow = document.body.style.overflow
      document.body.style.overflow = 'hidden'
      document.addEventListener('keydown', onKeydown)
    } else {
      document.removeEventListener('keydown', onKeydown)
      document.body.style.overflow = previousBodyOverflow
    }
  },
  { immediate: true },
)

onBeforeUnmount(() => {
  requestSequence += 1
  document.removeEventListener('keydown', onKeydown)
  document.body.style.overflow = previousBodyOverflow
})
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="public-drawer-root">
      <div class="public-drawer-backdrop" @click.self="close" />
      <aside
        class="public-drawer"
        role="dialog"
        aria-modal="true"
        :aria-labelledby="titleId"
      >
        <header class="public-drawer-header">
          <div>
            <p class="public-drawer-kicker">逐边论文证据</p>
            <h2 :id="titleId">
              {{ sourceName || '学者' }} <span aria-hidden="true">↔</span>
              {{ targetName || '学者' }}
            </h2>
            <p class="public-drawer-meta" :title="dataVersion ? `完整数据版本：v${dataVersion}` : undefined">
              数据版本 {{ formatShortVersion(dataVersion) }} · 当前范围 {{ scopeLabel(dataScope) }}
            </p>
          </div>
          <button
            ref="closeButton"
            type="button"
            class="public-drawer-close"
            aria-label="关闭合作证据抽屉"
            @click="close"
          >
            关闭
          </button>
        </header>

        <div class="public-drawer-body">
          <p
            v-if="removedInLoadedPages > 0"
            class="public-alert public-alert--warning"
            role="status"
          >
            部分已下架的合作论文已隐藏：已加载页累计隐藏 {{ removedInLoadedPages }} 项。
          </p>

          <div v-if="loading" class="public-loading" role="status">正在读取该合作边的论文证据…</div>

          <div v-else-if="error" class="public-error" role="alert">
            <p>{{ userFacingError(error) }}</p>
            <div class="public-drawer-actions">
              <button type="button" class="public-button-secondary" @click="loadPage(true)">
                重新加载
              </button>
            </div>
          </div>

          <template v-else>
            <p class="public-drawer-summary">
              共 <strong>{{ formatNumber(total) }}</strong> 篇去重论文 · 仅返回当前公开可读的成果
            </p>

            <div v-if="items.length" class="public-drawer-list">
              <article v-for="item in items" :key="item.id" class="public-drawer-item">
                <div class="public-drawer-item-top">
                  <span class="public-badge">{{ typeLabel(item.type) }}</span>
                  <span class="public-badge" :class="`public-badge--${item.data_scope}`">
                    {{ scopeLabel(item.data_scope) }}
                  </span>
                  <span class="public-small">{{ formatYear(item.statistical_year) }}</span>
                </div>
                <h3>
                  <RouterLink
                    :to="{ name: 'work-detail', params: { id: item.id }, query: { data_scope: dataScope } }"
                    @click="close"
                  >
                    {{ item.title }}
                  </RouterLink>
                </h3>
                <p class="public-small">
                  {{ item.authors_display.length ? item.authors_display.join('、') : '未提供作者署名' }}
                </p>
                <div class="public-tags">
                  <span
                    v-for="source in item.source_refs"
                    :key="source.public_url"
                    class="public-tag"
                    :title="source.source_name"
                  >
                    {{ formatSourceName(source.source_name, source.public_url) }}
                  </span>
                  <span v-if="item.type_details.type === 'paper' && item.type_details.doi" class="public-tag public-tag--keyword">
                    DOI: {{ item.type_details.doi }}
                  </span>
                </div>
              </article>
            </div>

            <div v-else-if="!nextCursor" class="public-empty">
              <strong>该合作边当前没有可公开的论文证据</strong>
              <p>可能已被下架，或当前数据快照中该边不再成立。</p>
            </div>

            <div v-if="items.length || nextCursor" class="public-drawer-actions">
              <button
                v-if="nextCursor"
                type="button"
                class="public-button-secondary"
                :disabled="loadingMore"
                @click="loadPage(false)"
              >
                {{ loadingMore ? '正在加载…' : '加载更多证据' }}
              </button>
              <span class="public-small">已加载 {{ items.length }} / {{ formatNumber(total) }} 篇</span>
            </div>
          </template>
        </div>
      </aside>
    </div>
  </Teleport>
</template>

<style scoped>
.public-drawer-root {
  --pub-bg: #f3f7f4;
  --pub-panel: #ffffff;
  --pub-text: #172f29;
  --pub-muted: #556b63;
  --pub-accent: #176650;
  --pub-accent-strong: #0d4939;
  --pub-line: #d5e2dc;
  --pub-warm-soft: #fbf1df;
  --pub-danger: #8b2e28;
  --pub-danger-soft: #fff0ee;
  position: fixed;
  inset: 0;
  z-index: 1200;
  isolation: isolate;
  color: var(--pub-text);
  font-family: "Segoe UI", "Microsoft YaHei", system-ui, sans-serif;
  line-height: 1.58;
}

.public-drawer-root *,
.public-drawer-root *::before,
.public-drawer-root *::after {
  box-sizing: border-box;
}

.public-drawer-root a {
  color: var(--pub-accent);
  text-underline-offset: 0.18em;
}

.public-drawer-backdrop {
  position: fixed;
  inset: 0;
  background: rgba(13, 32, 26, 0.56);
}

.public-drawer {
  position: fixed;
  top: 0;
  right: 0;
  bottom: 0;
  z-index: 1;
  display: flex;
  flex-direction: column;
  width: min(36rem, 100vw);
  background-color: #ffffff;
  opacity: 1;
  box-shadow: -18px 0 50px -24px rgba(10, 35, 27, 0.65);
  animation: public-drawer-enter 0.2s ease-out;
}

.public-drawer-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  padding: 1.15rem 1.15rem 0.95rem;
  border-bottom: 1px solid var(--pub-line);
  background: #f5faf7;
}

.public-drawer-header h2 {
  margin: 0.18rem 0 0;
  font-size: 1.15rem;
  line-height: 1.4;
}

.public-drawer-kicker {
  margin: 0;
  color: #a16a20;
  font-size: 0.76rem;
  font-weight: 700;
  letter-spacing: 0.1em;
}

.public-drawer-meta,
.public-drawer-summary,
.public-small {
  margin: 0.3rem 0 0;
  color: var(--pub-muted);
  font-size: 0.82rem;
}

.public-drawer-close {
  flex: 0 0 auto;
  min-height: 2.1rem;
  padding: 0.35rem 0.65rem;
  border: 1px solid #acc6ba;
  border-radius: 0.4rem;
  background: #fff;
  color: var(--pub-accent-strong);
  font: inherit;
  font-weight: 650;
  cursor: pointer;
}

.public-drawer-close:hover {
  background: #edf6f1;
}

.public-drawer-body {
  flex: 1 1 auto;
  display: grid;
  align-content: start;
  gap: 0.9rem;
  padding: 1rem 1.15rem 1.4rem;
  overflow-y: auto;
}

.public-drawer-body h3 {
  margin: 0;
  font-size: 0.98rem;
  line-height: 1.45;
}

.public-drawer-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.55rem;
}

.public-drawer-list {
  display: grid;
  gap: 0.65rem;
}

.public-drawer-item {
  display: grid;
  gap: 0.4rem;
  padding: 0.8rem;
  border: 1px solid var(--pub-line);
  border-radius: 0.6rem;
  background: #fbfdfc;
}

.public-drawer-item-top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
}

.public-drawer-root .public-badge {
  display: inline-flex;
  align-items: center;
  width: fit-content;
  padding: 0.1rem 0.5rem;
  border: 1px solid #c1d9cf;
  border-radius: 999px;
  background: #eaf4ef;
  color: #27594a;
  font-size: 0.76rem;
  font-weight: 650;
}

.public-drawer-root .public-badge--simulated {
  border-color: #e2cda9;
  background: #fbf2e3;
  color: #7c541e;
}

.public-drawer-root .public-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
}

.public-drawer-root .public-tag {
  display: inline-flex;
  padding: 0.08rem 0.45rem;
  border-radius: 0.3rem;
  background: #f1f6f3;
  color: #4e685e;
  font-size: 0.75rem;
}

.public-drawer-root .public-tag--keyword {
  background: #edf5f9;
  color: #345f73;
}

.public-drawer-root .public-error {
  display: grid;
  gap: 0.4rem;
  padding: 0.78rem 0.9rem;
  border: 1px solid #e4bdb8;
  border-radius: 0.55rem;
  background: var(--pub-danger-soft);
  color: var(--pub-danger);
  overflow-wrap: anywhere;
}

.public-drawer-root .public-alert {
  display: grid;
  padding: 0.7rem 0.8rem;
  border: 1px solid #e2cba4;
  border-radius: 0.5rem;
  background: var(--pub-warm-soft);
  color: #6f4a18;
  font-size: 0.86rem;
}

.public-drawer-root .public-loading,
.public-drawer-root .public-empty {
  display: grid;
  place-items: center;
  gap: 0.3rem;
  min-height: 9rem;
  padding: 1.1rem;
  border: 1px dashed #bfd2c8;
  border-radius: 0.6rem;
  background: #f8fbf9;
  color: var(--pub-muted);
  text-align: center;
}

.public-drawer-root .public-button-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 2.2rem;
  padding: 0.45rem 0.8rem;
  border: 1px solid #aac7ba;
  border-radius: 0.42rem;
  background: #fff;
  color: var(--pub-accent-strong);
  font: inherit;
  font-weight: 650;
  text-decoration: none;
  cursor: pointer;
}

.public-drawer-root .public-button-secondary:disabled {
  cursor: default;
  opacity: 0.55;
}

@keyframes public-drawer-enter {
  from {
    transform: translateX(1.25rem);
    opacity: 0;
  }
  to {
    transform: translateX(0);
    opacity: 1;
  }
}

@media (prefers-reduced-motion: reduce) {
  .public-drawer {
    animation: none;
  }
}
</style>
