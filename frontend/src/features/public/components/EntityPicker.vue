<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue'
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
  }>(),
  {
    hint: '',
    placeholder: '输入关键词搜索',
    max: 20,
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
let debounceTimer: ReturnType<typeof setTimeout> | undefined

const selectedIds = computed(() => new Set(props.modelValue))
const selectedChips = computed(() =>
  props.modelValue.map((id) => ({
    id,
    label: knownLabels.value[id] ?? shortUuid(id),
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
    error.value = cause instanceof Error ? `机构检索暂不可用：${cause.message}` : '机构检索暂不可用。'
  } finally {
    if (request === organizationRequest) loading.value = false
  }
}

async function openPicker() {
  open.value = true
  if (props.kind === 'topics') {
    await loadTopics()
  } else {
    await loadOrganizations(query.value)
  }
}

function scheduleOrganizations() {
  if (debounceTimer) clearTimeout(debounceTimer)
  debounceTimer = setTimeout(() => {
    if (open.value && props.kind === 'organizations') void loadOrganizations(query.value)
  }, 280)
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

function close() {
  open.value = false
}

function onDocumentPointerDown(event: PointerEvent) {
  if (!open.value) return
  const target = event.target
  if (target instanceof Node && root.value && !root.value.contains(target)) close()
}

function onEscape() {
  close()
  const input = document.getElementById(inputId)
  if (input instanceof HTMLInputElement) input.focus()
}

watch(
  () => props.kind,
  () => {
    query.value = ''
    error.value = ''
    organizationOptions.value = []
    open.value = false
  },
)

onMounted(() => document.addEventListener('pointerdown', onDocumentPointerDown))
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onDocumentPointerDown)
  if (debounceTimer) clearTimeout(debounceTimer)
})
</script>

<template>
  <div ref="root" class="public-picker">
    <label class="public-field" :for="inputId">
      <span>{{ label }}</span>
      <span v-if="hint" class="public-label-note">{{ hint }}</span>
    </label>
    <div class="public-picker-shell">
      <div class="public-picker-chips">
        <span v-for="chip in selectedChips" :key="chip.id" class="public-picker-chip">
          <span>{{ chip.label }}</span>
          <button
            type="button"
            :aria-label="`移除 ${chip.label}`"
            @click="remove(chip.id)"
          >
            ×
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
          :placeholder="selectedChips.length ? '继续搜索' : placeholder"
          autocomplete="off"
          @focus="openPicker"
          @input="handleInput"
          @keydown.esc.stop="onEscape"
        />
      </div>
      <div v-if="open" :id="listboxId" class="public-picker-dropdown" role="listbox" multiple>
        <div v-if="loading" class="public-picker-state" role="status">正在加载选项…</div>
        <div v-else-if="error" class="public-picker-state public-picker-state--error" role="alert">
          {{ error }}
        </div>
        <div v-else-if="!visibleOptions.length" class="public-picker-state">没有匹配的选项。</div>
        <template v-else>
          <button
            v-for="option in visibleOptions"
            :key="option.id"
            type="button"
            class="public-picker-option"
            role="option"
            :aria-selected="selectedIds.has(option.id)"
            :disabled="!selectedIds.has(option.id) && modelValue.length >= max"
            @click="toggle(option)"
          >
            <span class="public-picker-option-mark" aria-hidden="true">
              {{ selectedIds.has(option.id) ? '✓' : '+' }}
            </span>
            <span class="public-picker-option-copy">
              <strong>{{ option.label }}</strong>
              <small>{{ option.meta }}</small>
            </span>
          </button>
        </template>
      </div>
    </div>
    <p v-if="modelValue.length" class="public-picker-count">
      已选择 {{ modelValue.length }} / {{ max }} 项
    </p>
  </div>
</template>

<style scoped>
.public-picker {
  position: relative;
  display: grid;
  gap: 0.34rem;
  min-width: 0;
}

.public-picker-shell {
  position: relative;
}

.public-picker-chips {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
  min-height: 2.65rem;
  padding: 0.36rem;
  border: 1px solid #aac0b6;
  border-radius: 0.46rem;
  background: #fff;
}

.public-picker-chips:focus-within {
  border-color: var(--pub-accent);
  outline: 2px solid rgba(23, 102, 80, 0.18);
  outline-offset: 1px;
}

.public-picker-chips input {
  flex: 1 1 8rem;
  width: auto !important;
  min-width: 4rem;
  border: 0 !important;
  padding: 0.28rem 0.3rem !important;
  outline: 0 !important;
  font-weight: 400;
}

.public-picker-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.12rem;
  max-width: 100%;
  padding: 0.18rem 0.18rem 0.18rem 0.52rem;
  border: 1px solid #b8d3c5;
  border-radius: 999px;
  background: #e8f3ed;
  color: #1c5341;
  font-size: 0.8rem;
  font-weight: 600;
}

.public-picker-chip span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.public-picker-chip button {
  display: grid;
  place-items: center;
  width: 1.3rem;
  height: 1.3rem;
  border: 0;
  border-radius: 50%;
  background: transparent;
  color: #3a6657;
  cursor: pointer;
}

.public-picker-chip button:hover {
  background: rgba(255, 255, 255, 0.75);
}

.public-picker-dropdown {
  position: absolute;
  z-index: 30;
  top: calc(100% + 0.25rem);
  left: 0;
  right: 0;
  max-height: 17rem;
  padding: 0.3rem;
  overflow-y: auto;
  border: 1px solid #b8d1c5;
  border-radius: 0.5rem;
  background: #fff;
  box-shadow: 0 18px 38px -24px rgba(15, 51, 42, 0.55);
}

.public-picker-option {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  width: 100%;
  padding: 0.48rem 0.5rem;
  border: 0;
  border-radius: 0.38rem;
  background: transparent;
  color: #1b3f33;
  text-align: left;
  cursor: pointer;
}

.public-picker-option:hover:not(:disabled) {
  background: #eef6f2;
}

.public-picker-option[aria-selected='true'] {
  background: #e3f1ea;
}

.public-picker-option:disabled {
  cursor: default;
  opacity: 0.5;
}

.public-picker-option-mark {
  display: grid;
  place-items: center;
  width: 1.25rem;
  height: 1.25rem;
  border-radius: 50%;
  background: #edf4f1;
  color: #1a5b47;
  font-weight: 700;
}

.public-picker-option-copy {
  display: grid;
  gap: 0.05rem;
  min-width: 0;
}

.public-picker-option-copy strong {
  font-size: 0.88rem;
  overflow-wrap: anywhere;
}

.public-picker-option-copy small,
.public-picker-count {
  color: var(--pub-muted);
  font-size: 0.76rem;
}

.public-picker-state {
  padding: 0.65rem 0.55rem;
  color: var(--pub-muted);
  font-size: 0.84rem;
}

.public-picker-state--error {
  color: var(--pub-danger);
}

.public-picker-count {
  margin: 0;
}
</style>
