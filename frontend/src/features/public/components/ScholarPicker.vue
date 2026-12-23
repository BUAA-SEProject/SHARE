<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from 'vue'
import { onClickOutside, useDebounceFn } from '@vueuse/core'
import { Plus, User, X } from '@lucide/vue'
import { searchScholars } from '../public-api'
import { formatScholarAffiliations } from '../public-format'
import type { DataScope, ScholarSelection, ScholarSummary } from '../public-types'

type GraphScholarNode = { id: string; name: string }
type PickerScholar = {
  id: string
  name: string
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
  }>(),
  {
    placeholder: '输入学者姓名或别名搜索',
    nodes: () => [],
  },
)

const emit = defineEmits<{ 'update:modelValue': [value: ScholarSelection | null] }>()

const inputId = useId()
const listboxId = `${inputId}-options`
const root = ref<HTMLElement | null>(null)
const input = ref<HTMLInputElement | null>(null)
const query = ref('')
const open = ref(false)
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
      detail: '当前合作图节点',
      claimState: '',
    }))
})

const remoteOptions = computed<PickerScholar[]>(() =>
  results.value.map((scholar) => ({
    id: scholar.id,
    name: scholar.name,
    detail:
      formatScholarAffiliations(scholar.source_affiliation_and_years.slice(0, 1)) || '公开学者门户',
    claimState: scholar.claim_state,
  })),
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
  await search(query.value)
}

function onInput() {
  error.value = ''
  scheduleSearch()
}

function choose(option: PickerScholar) {
  emit('update:modelValue', { id: option.id, name: option.name })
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
        @keydown.esc.stop="onEscape"
      />

      <div
        v-if="open"
        :id="listboxId"
        class="absolute top-[calc(100%+4px)] right-0 left-0 z-30 max-h-64 overflow-y-auto rounded-[var(--radius-md)] border border-border-strong bg-surface p-1 shadow-[var(--shadow-float)]"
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
            v-for="option in options"
            :key="option.id"
            type="button"
            role="option"
            :aria-selected="false"
            class="flex w-full cursor-pointer items-start gap-2 rounded-[var(--radius-xs)] px-2 py-1.5 text-left transition-colors hover:bg-subtle"
            @click="choose(option)"
          >
            <span
              class="mt-0.5 inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full bg-subtle text-brand"
              aria-hidden="true"
            >
              <Plus class="h-2.5 w-2.5" />
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[12.5px] font-medium text-ink">
                {{ option.name }}
              </span>
              <span class="block truncate text-[11px] text-ink-muted">{{ option.detail }}</span>
            </span>
          </button>
        </template>
      </div>
    </div>
  </div>
</template>
