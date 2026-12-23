<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import { onClickOutside, useDebounceFn } from '@vueuse/core'
import { Check, Plus, X } from '@lucide/vue'
import { loadTopicCatalog, searchOrganizations } from '../public-api'
import { shortUuid, topicSystemLabels } from '../public-format'
import type { TopicOption } from '../public-types'

type PickerKind = 'topics' | 'organizations'
type PickerOption = { id: string; label: string; meta: string }

const props = withDefaults(
  defineProps<{
    modelValue: string[]
    kind: PickerKind
    label: string
    hint?: string
    placeholder?: string
    max?: number
    initialLabels?: Record<string, string>
  }>(),
  {
    hint: '',
    placeholder: '输入关键词搜索',
    max: 20,
    initialLabels: () => ({}),
  },
)

const emit = defineEmits<{ 'update:modelValue': [value: string[]] }>()

const inputId = useId()
const listboxId = `${inputId}-options`
const root = ref<HTMLElement | null>(null)
const query = ref('')
const open = ref(false)
const loading = ref(false)
const error = ref('')
const organizationOptions = ref<PickerOption[]>([])
const topicOptions = ref<TopicOption[]>([])
const knownLabels = ref<Record<string, string>>({})
let topicsLoaded = false
let organizationRequest = 0

const selectedIds = computed(() => new Set(props.modelValue))
const selectedChips = computed(() =>
  props.modelValue.map((id) => ({
    id,
    label: knownLabels.value[id] ?? props.initialLabels[id] ?? shortUuid(id),
  })),
)

const topicPickerOptions = computed<PickerOption[]>(() =>
  topicOptions.value.map((topic) => ({
    id: topic.id,
    label: topic.name,
    meta: `${topicSystemLabels[topic.system]} · ${topic.code}`,
  })),
)

const visibleOptions = computed(() => {
  if (props.kind === 'organizations') return organizationOptions.value
  const needle = query.value.trim().toLocaleLowerCase('zh-CN')
  if (!needle) return topicPickerOptions.value
  return topicPickerOptions.value.filter(
    (option) =>
      option.label.toLocaleLowerCase('zh-CN').includes(needle) ||
      option.meta.toLocaleLowerCase('zh-CN').includes(needle),
  )
})

function remember(options: PickerOption[]) {
  if (!options.length) return
  const next = { ...knownLabels.value }
  for (const option of options) next[option.id] = option.label
  knownLabels.value = next
}

async function loadTopics() {
  if (topicsLoaded) return
  loading.value = true
  error.value = ''
  try {
    topicOptions.value = await loadTopicCatalog()
    topicsLoaded = true
    remember(topicPickerOptions.value)
  } catch (cause) {
    error.value =
      cause instanceof Error ? `领域字典暂不可用：${cause.message}` : '领域字典暂不可用。'
  } finally {
    loading.value = false
  }
}

async function loadOrganizations(keyword: string) {
  const request = ++organizationRequest
  loading.value = true
  error.value = ''
  try {
    const page = await searchOrganizations(keyword, 20)
    if (request !== organizationRequest) return
    organizationOptions.value = page.items.map((organization) => ({
      id: organization.id,
      label: organization.name,
      meta: '已确认机构字典',
    }))
    remember(organizationOptions.value)
  } catch (cause) {
    if (request !== organizationRequest) return
    error.value =
      cause instanceof Error ? `机构检索暂不可用：${cause.message}` : '机构检索暂不可用。'
  } finally {
    if (request === organizationRequest) loading.value = false
  }
}

const scheduleOrganizations = useDebounceFn(() => {
  if (open.value && props.kind === 'organizations') {
    void loadOrganizations(query.value)
  }
}, 260)

async function openPicker() {
  open.value = true
  if (props.kind === 'topics') {
    await loadTopics()
  } else {
    await loadOrganizations(query.value)
  }
}

function handleInput() {
  error.value = ''
  if (props.kind === 'organizations') scheduleOrganizations()
}

function toggle(option: PickerOption) {
  if (selectedIds.value.has(option.id)) {
    emit(
      'update:modelValue',
      props.modelValue.filter((id) => id !== option.id),
    )
    return
  }
  if (props.modelValue.length >= props.max) {
    error.value = `最多选择 ${props.max} 项。`
    return
  }
  knownLabels.value = { ...knownLabels.value, [option.id]: option.label }
  emit('update:modelValue', [...props.modelValue, option.id])
  query.value = ''
}

function remove(id: string) {
  emit(
    'update:modelValue',
    props.modelValue.filter((item) => item !== id),
  )
}

function onEscape() {
  open.value = false
  const input = document.getElementById(inputId)
  if (input instanceof HTMLInputElement) input.focus()
}

onClickOutside(root, () => {
  open.value = false
})

watch(
  () => props.kind,
  () => {
    query.value = ''
    error.value = ''
    organizationOptions.value = []
    open.value = false
  },
)
</script>

<template>
  <div ref="root" class="relative grid min-w-0 gap-1.5">
    <div class="flex items-center justify-between gap-2">
      <label class="text-[12.5px] font-medium text-ink" :for="inputId">
        {{ label }}
      </label>
      <span v-if="modelValue.length" class="font-mono text-[11px] text-ink-muted tabular-nums">
        {{ modelValue.length }}/{{ max }}
      </span>
    </div>

    <div class="relative">
      <div
        class="flex min-h-[34px] flex-wrap items-center gap-1 rounded-[var(--radius-sm)] border border-border-strong bg-surface px-2 py-1 transition-colors focus-within:border-brand focus-within:ring-2 focus-within:ring-brand/15"
      >
        <span
          v-for="chip in selectedChips"
          :key="chip.id"
          class="inline-flex max-w-full items-center gap-1 rounded bg-brand-soft px-1.5 py-0.5 text-[11.5px] font-medium text-brand-ink"
        >
          <span class="truncate">{{ chip.label }}</span>
          <button
            type="button"
            class="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-brand-ink/70 hover:bg-surface/70 hover:text-brand-ink"
            :aria-label="`移除 ${chip.label}`"
            @click="remove(chip.id)"
          >
            <X class="h-3 w-3" />
          </button>
        </span>

        <input
          :id="inputId"
          v-model="query"
          type="search"
          role="combobox"
          aria-autocomplete="list"
          :aria-controls="listboxId"
          :aria-expanded="open"
          :placeholder="selectedChips.length ? '继续搜索…' : placeholder"
          autocomplete="off"
          class="min-w-[96px] flex-1 border-0 bg-transparent px-1 py-0.5 text-[12.5px] leading-normal text-ink placeholder:text-ink-muted focus:outline-none"
          @focus="openPicker"
          @input="handleInput"
          @keydown.esc.stop="onEscape"
        />
      </div>

      <div
        v-if="open"
        :id="listboxId"
        class="absolute top-[calc(100%+4px)] right-0 left-0 z-30 max-h-64 overflow-y-auto rounded-[var(--radius-md)] border border-border-strong bg-surface p-1 shadow-[var(--shadow-float)]"
        role="listbox"
        multiple
      >
        <div v-if="loading" class="px-2.5 py-2 text-[12px] text-ink-muted" role="status">
          正在加载选项…
        </div>
        <div v-else-if="error" class="px-2.5 py-2 text-[12px] text-sem-danger" role="alert">
          {{ error }}
        </div>
        <div v-else-if="!visibleOptions.length" class="px-2.5 py-2 text-[12px] text-ink-muted">
          没有匹配的选项。
        </div>
        <template v-else>
          <button
            v-for="option in visibleOptions"
            :key="option.id"
            type="button"
            role="option"
            :aria-selected="selectedIds.has(option.id)"
            :disabled="!selectedIds.has(option.id) && modelValue.length >= max"
            :class="[
              'flex w-full cursor-pointer items-center gap-2 rounded-[var(--radius-xs)] px-2 py-1.5 text-left transition-colors disabled:cursor-default disabled:opacity-45',
              selectedIds.has(option.id)
                ? 'bg-brand-soft text-brand-ink'
                : 'text-ink hover:bg-subtle',
            ]"
            @click="toggle(option)"
          >
            <span
              :class="[
                'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full',
                selectedIds.has(option.id)
                  ? 'bg-brand text-white'
                  : 'bg-subtle text-ink-muted',
              ]"
              aria-hidden="true"
            >
              <Check v-if="selectedIds.has(option.id)" class="h-2.5 w-2.5" />
              <Plus v-else class="h-2.5 w-2.5" />
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[12.5px] font-medium">{{ option.label }}</span>
              <span class="block truncate text-[11px] text-ink-muted">{{ option.meta }}</span>
            </span>
          </button>
        </template>
      </div>
    </div>

    <span v-if="hint" class="text-[11.5px] leading-snug text-ink-muted">{{ hint }}</span>
  </div>
</template>
