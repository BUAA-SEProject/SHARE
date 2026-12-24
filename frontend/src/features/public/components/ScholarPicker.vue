<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from 'vue'
import { onClickOutside, useDebounceFn } from '@vueuse/core'
import { Plus, User, X } from '@lucide/vue'
import { searchScholars } from '../public-api'
import { formatBilingualScholarName, formatScholarAffiliations } from '../public-format'
import type { DataScope, ScholarSelection, ScholarSummary } from '../public-types'

type GraphScholarNode = { id: string; name: string }
type PickerScholar = {
  id: string
  name: string
  secondaryName: string | null
  detail: string
  claimState: string
}

const props = withDefaults(
  defineProps<{
    modelValue: ScholarSelection | null
    scope: DataScope
    label: string
    placeholder?: string
    nodes?: GraphScholarNode[]
    showClaimStatus?: boolean
  }>(),
  {
    placeholder: '输入学者中文或英文姓名搜索',
    nodes: () => [],
    showClaimStatus: false,
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: ScholarSelection | null]
  select: [scholar: PickerScholar]
}>()

const inputId = useId()
const listboxId = `${inputId}-options`
const root = ref<HTMLElement | null>(null)
const input = ref<HTMLInputElement | null>(null)
const query = ref('')
const open = ref(false)
const activeIndex = ref(-1)
const loading = ref(false)
const error = ref('')
const results = ref<ScholarSummary[]>([])
const choosing = ref(false)
let requestSeq = 0

const selected = computed(() => props.modelValue)

const localOptions = computed<PickerScholar[]>(() => {
  const needle = query.value.trim().toLocaleLowerCase('zh-CN')
  return props.nodes
    .filter((node) => !needle || node.name.toLocaleLowerCase('zh-CN').includes(needle))
    .slice(0, 12)
    .map((node) => ({
      id: node.id,
      name: node.name,
      secondaryName: null,
      detail: '当前合作图节点',
      claimState: '',
    }))
})

const remoteOptions = computed<PickerScholar[]>(() =>
  results.value.map((scholar) => {
    const bilingual = formatBilingualScholarName(
      scholar.name,
      (scholar as ScholarSummary & { aliases?: string[] }).aliases,
    )
    return {
      id: scholar.id,
      name: bilingual.primary,
      secondaryName: bilingual.secondary,
      detail:
        formatScholarAffiliations(scholar.source_affiliation_and_years.slice(0, 2)) || '公开学者门户',
      claimState: scholar.claim_state,
    }
  }),
)

const options = computed<PickerScholar[]>(() => {
  const seen = new Set<string>()
  const merged: PickerScholar[] = []
  for (const option of [...localOptions.value, ...remoteOptions.value]) {
    if (seen.has(option.id)) continue
    seen.add(option.id)
    merged.push(option)
  }
  return merged
})

async function search(keyword: string) {
  const request = ++requestSeq
  loading.value = true
  error.value = ''
  try {
    const page = await searchScholars({
      mode: 'scholar',
      q: keyword.trim(),
      data_scope: props.scope,
      sort: 'relevance',
      page_size: 12,
    })
    if (request !== requestSeq) return
    results.value = page.results
  } catch (cause) {
    if (request !== requestSeq) return
    results.value = []
    error.value =
      cause instanceof Error ? `学者检索暂不可用：${cause.message}` : '学者检索暂不可用。'
  } finally {
    if (request === requestSeq) loading.value = false
  }
}

const scheduleSearch = useDebounceFn(() => {
  if (open.value) void search(query.value)
}, 260)

async function openPicker() {
  open.value = true
  activeIndex.value = -1
  await search(query.value)
}

function onInput() {
  error.value = ''
  activeIndex.value = -1
  if (!open.value) open.value = true
  scheduleSearch()
}

function onKeydown(event: KeyboardEvent) {
  if (!open.value && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
    event.preventDefault()
    void openPicker()
    return
  }
  const list = options.value
  if (!list.length) return
  if (event.key === 'ArrowDown') {
    event.preventDefault()
    activeIndex.value = (activeIndex.value + 1) % list.length
  } else if (event.key === 'ArrowUp') {
    event.preventDefault()
    activeIndex.value = activeIndex.value <= 0 ? list.length - 1 : activeIndex.value - 1
  } else if (event.key === 'Enter' && activeIndex.value >= 0 && list[activeIndex.value]) {
    event.preventDefault()
    choose(list[activeIndex.value])
  }
}

function choose(option: PickerScholar) {
  emit('update:modelValue', { id: option.id, name: option.name })
  emit('select', option)
  open.value = false
  query.value = ''
  choosing.value = false
}

function clearSelection() {
  emit('update:modelValue', null)
  choosing.value = true
  nextTick(() => input.value?.focus())
}

function onEscape() {
  open.value = false
  input.value?.focus()
}

onClickOutside(root, () => {
  open.value = false
})

watch(
  () => props.scope,
  () => {
    if (open.value) void search(query.value)
  },
)
</script>

<template>
  <div ref="root" class="relative grid min-w-0 gap-1">
    <label class="text-[12px] font-medium text-ink-secondary" :for="inputId">
      {{ label }}
    </label>

    <div
      v-if="selected && !choosing"
      class="flex h-[34px] items-center justify-between gap-2 rounded-[var(--radius-sm)] border border-brand/35 bg-brand-soft/75 px-2.5"
    >
      <div class="flex min-w-0 items-center gap-1.5">
        <User class="h-3.5 w-3.5 shrink-0 text-brand" />
        <strong class="truncate text-[13px] font-medium text-brand-ink" :title="selected.id">
          {{ selected.name }}
        </strong>
      </div>
      <button
        type="button"
        class="inline-flex h-6 cursor-pointer items-center gap-0.5 rounded px-1.5 text-[11.5px] font-medium text-brand-ink/80 transition-colors hover:bg-surface/80 hover:text-brand-ink"
        @click="clearSelection"
      >
        <X class="h-3 w-3" />
        <span>更换</span>
      </button>
    </div>

    <div v-else class="relative">
      <input
        :id="inputId"
        ref="input"
        v-model="query"
        type="search"
        role="combobox"
        aria-autocomplete="list"
        :aria-controls="listboxId"
        :aria-expanded="open"
        :placeholder="placeholder"
        autocomplete="off"
        class="field-input"
        @focus="openPicker"
        @input="onInput"
        @keydown="onKeydown"
        @keydown.esc.stop="onEscape"
      />

      <div
        v-if="open"
        :id="listboxId"
        class="absolute top-[calc(100%+4px)] right-0 left-0 z-50 max-h-64 overflow-y-auto rounded-[var(--radius-md)] border border-border-strong bg-surface p-1 shadow-[var(--shadow-float)]"
        role="listbox"
      >
        <div v-if="loading" class="px-2.5 py-2 text-[12px] text-ink-muted" role="status">
          正在检索公开学者…
        </div>
        <div
          v-else-if="!options.length && error"
          class="px-2.5 py-2 text-[12px] text-sem-danger"
          role="alert"
        >
          {{ error }}
        </div>
        <div v-else-if="!options.length" class="px-2.5 py-2 text-[12px] text-ink-muted">
          没有匹配的公开学者。
        </div>
        <template v-else>
          <button
            v-for="(option, idx) in options"
            :key="option.id"
            type="button"
            role="option"
            :aria-selected="idx === activeIndex"
            :class="[
              'flex w-full cursor-pointer items-start gap-2 rounded-[var(--radius-xs)] px-2 py-1.5 text-left transition-colors',
              idx === activeIndex ? 'bg-subtle' : 'hover:bg-subtle',
            ]"
            @mousedown.prevent
            @click="choose(option)"
          >
            <span
              class="mt-0.5 inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full bg-subtle text-brand"
              aria-hidden="true"
            >
              <Plus class="h-2.5 w-2.5" />
            </span>
            <span class="min-w-0 flex-1">
              <span class="flex items-center gap-1.5">
                <span class="truncate text-[12.5px] font-medium text-ink">{{ option.name }}</span>
                <span v-if="option.secondaryName" class="truncate text-[11.5px] text-ink-muted">
                  {{ option.secondaryName }}
                </span>
                <span
                  v-if="showClaimStatus && option.claimState"
                  :class="[
                    'ml-auto shrink-0 rounded px-1.5 py-0 text-[10.5px] font-medium',
                    option.claimState === 'claimed'
                      ? 'bg-brand-soft text-brand-ink'
                      : 'bg-subtle text-ink-muted',
                  ]"
                >
                  {{ option.claimState === 'claimed' ? '已认证' : '待认领' }}
                </span>
              </span>
              <span class="block truncate text-[11px] text-ink-muted">{{ option.detail }}</span>
            </span>
          </button>
        </template>
      </div>
    </div>
  </div>
</template>
