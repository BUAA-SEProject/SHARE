<script lang="ts">
export type CoauthorLens = 'ego' | 'path' | 'landscape'
</script>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { onClickOutside } from '@vueuse/core'
import {
  Building2,
  Calendar,
  ChevronDown,
  Compass,
  GitBranch,
  Network,
  RotateCcw,
  Tag,
  Users,
  X,
} from '@lucide/vue'
import EntityPicker from '../components/EntityPicker.vue'
import { shortUuid } from '../public-format'

type PopoverKind = 'year' | 'topic' | 'org' | null

const props = defineProps<{
  lens: CoauthorLens
  yearFrom: number | null
  yearTo: number | null
  topicId: string | null
  topicLabel: string
  orgId: string | null
  orgLabel: string
}>()

const emit = defineEmits<{
  'update:lens': [lens: CoauthorLens]
  'update:years': [payload: { yearFrom: number | null; yearTo: number | null }]
  'update:topic': [payload: { id: string | null; label: string }]
  'update:org': [payload: { id: string | null; label: string }]
  resetScope: []
}>()

const controlsRef = ref<HTMLElement | null>(null)
const openPopover = ref<PopoverKind>(null)

const draftYearFrom = ref<string>('')
const draftYearTo = ref<string>('')
const yearValidationError = ref('')

const localTopicLabels = ref<Record<string, string>>({})
const localOrgLabels = ref<Record<string, string>>({})

const YEAR_PRESETS: ReadonlyArray<{
  label: string
  yearFrom: number | null
  yearTo: number | null
}> = [
  { label: '全部年份', yearFrom: null, yearTo: null },
  { label: '2025', yearFrom: 2025, yearTo: 2025 },
  { label: '近 3 年 (2023–2025)', yearFrom: 2023, yearTo: 2025 },
  { label: '近 5 年 (2021–2025)', yearFrom: 2021, yearTo: 2025 },
]

const LENS_OPTIONS: ReadonlyArray<{
  key: CoauthorLens
  label: string
  icon: typeof Users
}> = [
  { key: 'ego', label: '学者合作圈', icon: Users },
  { key: 'path', label: '关联路径', icon: GitBranch },
  { key: 'landscape', label: '领域与机构图谱', icon: Compass },
]

const yearPillLabel = computed(() => {
  if (props.yearFrom === null && props.yearTo === null) return '全部年份'
  if (props.yearFrom !== null && props.yearTo !== null) {
    return props.yearFrom === props.yearTo
      ? `${props.yearFrom}`
      : `${props.yearFrom}–${props.yearTo}`
  }
  if (props.yearFrom !== null) return `${props.yearFrom} 年起`
  return `${props.yearTo} 年及以前`
})

const hasYearFilter = computed(() => props.yearFrom !== null || props.yearTo !== null)

const resolvedTopicLabel = computed(() => {
  if (!props.topicId) return '全部学科'
  return props.topicLabel || localTopicLabels.value[props.topicId] || shortUuid(props.topicId)
})

const resolvedOrgLabel = computed(() => {
  if (!props.orgId) return '全部机构'
  return props.orgLabel || localOrgLabels.value[props.orgId] || shortUuid(props.orgId)
})

const hasActiveScope = computed(
  () => hasYearFilter.value || Boolean(props.topicId) || Boolean(props.orgId),
)

const topicIds = computed(() => (props.topicId ? [props.topicId] : []))
const orgIds = computed(() => (props.orgId ? [props.orgId] : []))

const topicInitialLabels = computed<Record<string, string>>(() => {
  const map: Record<string, string> = { ...localTopicLabels.value }
  if (props.topicId && props.topicLabel) map[props.topicId] = props.topicLabel
  return map
})

const orgInitialLabels = computed<Record<string, string>>(() => {
  const map: Record<string, string> = { ...localOrgLabels.value }
  if (props.orgId && props.orgLabel) map[props.orgId] = props.orgLabel
  return map
})

function syncYearDrafts() {
  draftYearFrom.value = props.yearFrom !== null ? String(props.yearFrom) : ''
  draftYearTo.value = props.yearTo !== null ? String(props.yearTo) : ''
  yearValidationError.value = ''
}

watch(
  () => [props.yearFrom, props.yearTo] as const,
  () => {
    if (openPopover.value !== 'year') syncYearDrafts()
  },
  { immediate: true },
)

function togglePopover(kind: Exclude<PopoverKind, null>) {
  if (openPopover.value === kind) {
    openPopover.value = null
    return
  }
  if (kind === 'year') syncYearDrafts()
  openPopover.value = kind
}

function isPresetActive(preset: { yearFrom: number | null; yearTo: number | null }): boolean {
  return props.yearFrom === preset.yearFrom && props.yearTo === preset.yearTo
}

function selectYearPreset(preset: { yearFrom: number | null; yearTo: number | null }) {
  yearValidationError.value = ''
  emit('update:years', { yearFrom: preset.yearFrom, yearTo: preset.yearTo })
  openPopover.value = null
}

const MIN_YEAR = 1000
const MAX_YEAR = new Date().getFullYear() + 1

function parseDraftYear(raw: string): number | null | 'invalid' {
  const trimmed = raw.trim()
  if (!trimmed) return null
  const num = Number(trimmed)
  if (!Number.isInteger(num) || num < MIN_YEAR || num > MAX_YEAR) return 'invalid'
  return num
}

function applyCustomYears() {
  const parsedFrom = parseDraftYear(draftYearFrom.value)
  const parsedTo = parseDraftYear(draftYearTo.value)
  if (parsedFrom === 'invalid' || parsedTo === 'invalid') {
    yearValidationError.value = `请输入 ${MIN_YEAR}–${MAX_YEAR} 之间的有效整数年份。`
    return
  }
  if (parsedFrom !== null && parsedTo !== null && parsedFrom > parsedTo) {
    yearValidationError.value = '起始年份不能晚于结束年份。'
    return
  }
  yearValidationError.value = ''
  emit('update:years', { yearFrom: parsedFrom, yearTo: parsedTo })
  openPopover.value = null
}

function clearYears() {
  yearValidationError.value = ''
  draftYearFrom.value = ''
  draftYearTo.value = ''
  emit('update:years', { yearFrom: null, yearTo: null })
  openPopover.value = null
}

function onTopicLabelsChange(labels: Record<string, string>) {
  localTopicLabels.value = { ...localTopicLabels.value, ...labels }
  if (props.topicId && labels[props.topicId] && labels[props.topicId] !== props.topicLabel) {
    emit('update:topic', { id: props.topicId, label: labels[props.topicId] })
  }
}

function onTopicIdsChange(nextIds: string[]) {
  const nextId = nextIds[0] ?? null
  if (!nextId) {
    emit('update:topic', { id: null, label: '' })
    return
  }
  const label = localTopicLabels.value[nextId] ?? shortUuid(nextId)
  emit('update:topic', { id: nextId, label })
  openPopover.value = null
}

function clearTopic() {
  emit('update:topic', { id: null, label: '' })
  if (openPopover.value === 'topic') openPopover.value = null
}

function onOrgLabelsChange(labels: Record<string, string>) {
  localOrgLabels.value = { ...localOrgLabels.value, ...labels }
  if (props.orgId && labels[props.orgId] && labels[props.orgId] !== props.orgLabel) {
    emit('update:org', { id: props.orgId, label: labels[props.orgId] })
  }
}

function onOrgIdsChange(nextIds: string[]) {
  const nextId = nextIds[0] ?? null
  if (!nextId) {
    emit('update:org', { id: null, label: '' })
    return
  }
  const label = localOrgLabels.value[nextId] ?? shortUuid(nextId)
  emit('update:org', { id: nextId, label })
  openPopover.value = null
}

function clearOrg() {
  emit('update:org', { id: null, label: '' })
  if (openPopover.value === 'org') openPopover.value = null
}

onClickOutside(controlsRef, () => {
  openPopover.value = null
})

function onWindowKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && openPopover.value !== null) {
    event.stopPropagation()
    openPopover.value = null
  }
}

onMounted(() => {
  window.addEventListener('keydown', onWindowKeydown, true)
})

onUnmounted(() => {
  window.removeEventListener('keydown', onWindowKeydown, true)
})
</script>

<template>
  <header
    class="relative z-30 flex min-h-[48px] flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b border-hairline bg-surface px-3.5 py-1.5 lg:h-12 lg:flex-nowrap lg:px-5 lg:py-0"
  >
    <!-- Left: Identity + 3-Lens Segmented Switch -->
    <div class="flex min-w-0 flex-wrap items-center gap-3">
      <div class="flex shrink-0 items-center gap-2">
        <Network class="h-[18px] w-[18px] text-brand" aria-hidden="true" />
        <h1 class="m-0 text-[15px] font-semibold tracking-tight text-ink">合作网络</h1>
      </div>

      <span class="hidden h-4 w-px bg-hairline sm:inline-block" aria-hidden="true" />

      <div
        class="inline-flex items-center rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
        role="tablist"
        aria-label="合作网络观察尺度"
      >
        <button
          v-for="item in LENS_OPTIONS"
          :key="item.key"
          type="button"
          role="tab"
          :aria-selected="lens === item.key"
          :class="[
            'inline-flex h-[28px] cursor-pointer items-center gap-1.5 rounded-[4px] px-2.5 text-[12.5px] font-medium whitespace-nowrap transition-colors',
            lens === item.key
              ? 'bg-surface text-brand shadow-xs'
              : 'text-ink-secondary hover:text-ink',
          ]"
          @click="emit('update:lens', item.key)"
        >
          <component :is="item.icon" class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span>{{ item.label }}</span>
        </button>
      </div>
    </div>

    <!-- Right: Single Source of Truth Scope Controls -->
    <div ref="controlsRef" class="flex flex-wrap items-center gap-1.5 lg:flex-nowrap">
      <!-- Time Window Pill + Popover -->
      <div class="relative">
        <button
          type="button"
          :aria-expanded="openPopover === 'year'"
          aria-haspopup="dialog"
          :class="[
            'inline-flex h-[30px] cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border px-2.5 text-[12.5px] font-medium whitespace-nowrap tabular-nums transition-colors',
            hasYearFilter || openPopover === 'year'
              ? 'border-brand/35 bg-brand-soft text-brand-ink'
              : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
          ]"
          @click="togglePopover('year')"
        >
          <Calendar class="h-3.5 w-3.5 shrink-0 text-brand" aria-hidden="true" />
          <span>{{ yearPillLabel }}</span>
          <ChevronDown
            :class="[
              'h-3 w-3 shrink-0 opacity-70 transition-transform',
              openPopover === 'year' ? 'rotate-180' : '',
            ]"
            aria-hidden="true"
          />
        </button>

        <div
          v-if="openPopover === 'year'"
          class="absolute right-0 top-[calc(100%+6px)] z-50 w-[292px] rounded-[var(--radius-md)] border border-hairline bg-surface p-3.5 shadow-[var(--shadow-float)]"
          role="dialog"
          aria-label="筛选时间窗口"
        >
          <div class="text-[11.5px] font-semibold text-ink-muted">快捷时间窗</div>
          <div class="mt-2 grid grid-cols-2 gap-1.5">
            <button
              v-for="preset in YEAR_PRESETS"
              :key="preset.label"
              type="button"
              :class="[
                'cursor-pointer rounded-[var(--radius-sm)] border px-2.5 py-1.5 text-left text-[12px] font-medium tabular-nums transition-colors',
                isPresetActive(preset)
                  ? 'border-brand/40 bg-brand-soft text-brand-ink'
                  : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
              ]"
              @click="selectYearPreset(preset)"
            >
              {{ preset.label }}
            </button>
          </div>

          <div class="mt-3 border-t border-hairline pt-3">
            <div class="text-[11.5px] font-semibold text-ink-muted">自定义年份范围</div>
            <div class="mt-2 grid grid-cols-2 gap-2">
              <label class="block space-y-1 text-[11.5px] text-ink-secondary" for="coauthor-year-from">
                <span>起始年份</span>
                <input
                  id="coauthor-year-from"
                  v-model="draftYearFrom"
                  name="year_from"
                  type="number"
                  min="1000"
                  :max="MAX_YEAR"
                  placeholder="不限"
                  class="field-input h-8 min-h-8 text-[12.5px] tabular-nums"
                  @keydown.enter.prevent="applyCustomYears"
                />
              </label>
              <label class="block space-y-1 text-[11.5px] text-ink-secondary" for="coauthor-year-to">
                <span>结束年份</span>
                <input
                  id="coauthor-year-to"
                  v-model="draftYearTo"
                  name="year_to"
                  type="number"
                  min="1000"
                  :max="MAX_YEAR"
                  placeholder="不限"
                  class="field-input h-8 min-h-8 text-[12.5px] tabular-nums"
                  @keydown.enter.prevent="applyCustomYears"
                />
              </label>
            </div>
            <p v-if="yearValidationError" class="mt-1.5 mb-0 text-[11.5px] text-sem-danger" role="alert">
              {{ yearValidationError }}
            </p>
            <div class="mt-3 flex items-center justify-end gap-1.5">
              <button type="button" class="btn-ghost btn-sm" @click="clearYears">
                清除
              </button>
              <button type="button" class="btn-primary btn-sm" @click="applyCustomYears">
                应用
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Topic Pill + Popover -->
      <div class="relative">
        <div
          :class="[
            'inline-flex h-[30px] items-center rounded-[var(--radius-sm)] border transition-colors',
            topicId || openPopover === 'topic'
              ? 'border-brand/35 bg-brand-soft text-brand-ink'
              : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
          ]"
        >
          <button
            type="button"
            :aria-expanded="openPopover === 'topic'"
            aria-haspopup="dialog"
            class="inline-flex h-full cursor-pointer items-center gap-1.5 border-0 bg-transparent px-2.5 text-[12.5px] font-medium text-inherit"
            @click="togglePopover('topic')"
          >
            <Tag class="h-3.5 w-3.5 shrink-0 text-brand" aria-hidden="true" />
            <span class="max-w-[132px] truncate" :title="resolvedTopicLabel">
              {{ resolvedTopicLabel }}
            </span>
            <ChevronDown
              v-if="!topicId"
              :class="[
                'h-3 w-3 shrink-0 opacity-70 transition-transform',
                openPopover === 'topic' ? 'rotate-180' : '',
              ]"
              aria-hidden="true"
            />
          </button>
          <button
            v-if="topicId"
            type="button"
            aria-label="清除学科筛选"
            class="mr-1 inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded text-brand-ink/75 hover:bg-surface/80 hover:text-brand-ink"
            @click.stop="clearTopic"
          >
            <X class="h-3 w-3" />
          </button>
        </div>

        <div
          v-if="openPopover === 'topic'"
          class="absolute right-0 top-[calc(100%+6px)] z-50 w-[308px] rounded-[var(--radius-md)] border border-hairline bg-surface p-3.5 shadow-[var(--shadow-float)]"
          role="dialog"
          aria-label="限定学科领域"
        >
          <EntityPicker
            :model-value="topicIds"
            kind="topics"
            :max="1"
            label="限定学科领域"
            placeholder="输入中英文学科名搜索…"
            :initial-labels="topicInitialLabels"
            @update:model-value="onTopicIdsChange"
            @labels-change="onTopicLabelsChange"
          />
          <div class="mt-2.5 flex items-center justify-between text-[11px] text-ink-muted">
            <span>全局同步至三个视角</span>
            <button
              v-if="topicId"
              type="button"
              class="cursor-pointer border-0 bg-transparent p-0 text-[11.5px] font-medium text-brand hover:underline"
              @click="clearTopic"
            >
              清空学科
            </button>
          </div>
        </div>
      </div>

      <!-- Organization Pill + Popover -->
      <div class="relative">
        <div
          :class="[
            'inline-flex h-[30px] items-center rounded-[var(--radius-sm)] border transition-colors',
            orgId || openPopover === 'org'
              ? 'border-brand/35 bg-brand-soft text-brand-ink'
              : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink',
          ]"
        >
          <button
            type="button"
            :aria-expanded="openPopover === 'org'"
            aria-haspopup="dialog"
            class="inline-flex h-full cursor-pointer items-center gap-1.5 border-0 bg-transparent px-2.5 text-[12.5px] font-medium text-inherit"
            @click="togglePopover('org')"
          >
            <Building2 class="h-3.5 w-3.5 shrink-0 text-brand" aria-hidden="true" />
            <span class="max-w-[152px] truncate" :title="resolvedOrgLabel">
              {{ resolvedOrgLabel }}
            </span>
            <ChevronDown
              v-if="!orgId"
              :class="[
                'h-3 w-3 shrink-0 opacity-70 transition-transform',
                openPopover === 'org' ? 'rotate-180' : '',
              ]"
              aria-hidden="true"
            />
          </button>
          <button
            v-if="orgId"
            type="button"
            aria-label="清除机构筛选"
            class="mr-1 inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded text-brand-ink/75 hover:bg-surface/80 hover:text-brand-ink"
            @click.stop="clearOrg"
          >
            <X class="h-3 w-3" />
          </button>
        </div>

        <div
          v-if="openPopover === 'org'"
          class="absolute right-0 top-[calc(100%+6px)] z-50 w-[320px] rounded-[var(--radius-md)] border border-hairline bg-surface p-3.5 shadow-[var(--shadow-float)]"
          role="dialog"
          aria-label="限定署名机构"
        >
          <EntityPicker
            :model-value="orgIds"
            kind="organizations"
            :max="1"
            label="限定署名机构"
            placeholder="输入高校或科研机构名称…"
            :initial-labels="orgInitialLabels"
            @update:model-value="onOrgIdsChange"
            @labels-change="onOrgLabelsChange"
          />
          <div class="mt-2.5 flex items-center justify-between text-[11px] text-ink-muted">
            <span>全局同步至三个视角</span>
            <button
              v-if="orgId"
              type="button"
              class="cursor-pointer border-0 bg-transparent p-0 text-[11.5px] font-medium text-brand hover:underline"
              @click="clearOrg"
            >
              清空机构
            </button>
          </div>
        </div>
      </div>

      <!-- Unified Reset Button -->
      <button
        v-if="hasActiveScope"
        type="button"
        title="清空全部筛选条件"
        class="btn-ghost h-[30px] px-2 text-[12px] text-ink-secondary hover:text-brand"
        @click="emit('resetScope')"
      >
        <RotateCcw class="h-3.5 w-3.5" aria-hidden="true" />
        <span>重置</span>
      </button>
    </div>
  </header>
</template>
