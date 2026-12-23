<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  useId,
  watch,
} from 'vue'
import { searchScholars } from '../public-api'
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
let debounceTimer: ReturnType<typeof setTimeout> | undefined

const selected = computed(() => props.modelValue)

const localOptions = computed<PickerScholar[]>(() => {
  const needle = query.value.trim().toLocaleLowerCase('zh-CN')
  return props.nodes
    .filter((node) => !needle || node.name.toLocaleLowerCase('zh-CN').includes(needle))
    .slice(0, 12)
    .map((node) => ({
      id: node.id,
      name: node.name,
      detail: '当前合作图展示节点',
      claimState: '',
    }))
})

const remoteOptions = computed<PickerScholar[]>(() =>
  results.value.map((scholar) => ({
    id: scholar.id,
    name: scholar.name,
    detail: scholar.source_affiliation_and_years[0] ?? '公开学者门户',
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
    error.value = cause instanceof Error ? `学者检索暂不可用：${cause.message}` : '学者检索暂不可用。'
  } finally {
    if (request === requestSeq) loading.value = false
  }
}

async function openPicker() {
  open.value = true
  await search(query.value)
}

function scheduleSearch() {
  if (debounceTimer) clearTimeout(debounceTimer)
  debounceTimer = setTimeout(() => {
    if (open.value) void search(query.value)
  }, 280)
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

function onDocumentPointerDown(event: PointerEvent) {
  if (!open.value) return
  const target = event.target
  if (target instanceof Node && root.value && !root.value.contains(target)) open.value = false
}

function close() {
  open.value = false
}

function onEscape() {
  close()
  input.value?.focus()
}

watch(
  () => props.scope,
  () => {
    if (open.value) void search(query.value)
  },
)

onMounted(() => document.addEventListener('pointerdown', onDocumentPointerDown))
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onDocumentPointerDown)
  if (debounceTimer) clearTimeout(debounceTimer)
})
</script>

<template>
  <div ref="root" class="public-scholar-picker">
    <label class="public-field" :for="inputId">
      <span>{{ label }}</span>
    </label>
    <div v-if="selected && !choosing" class="public-scholar-selected">
      <div>
        <strong :title="`学者标识：${selected.id}`">{{ selected.name }}</strong>
        <small>已选公开学者</small>
      </div>
      <button type="button" class="public-button-ghost" @click="clearSelection">更换</button>
    </div>
    <div v-else class="public-scholar-shell">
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
        @focus="openPicker"
        @input="onInput"
        @keydown.esc.stop="onEscape"
      />
      <div v-if="open" :id="listboxId" class="public-scholar-dropdown" role="listbox">
        <div v-if="loading" class="public-scholar-state" role="status">正在检索公开学者…</div>
        <div v-else-if="!options.length && error" class="public-scholar-state public-scholar-state--error" role="alert">
          {{ error }}
        </div>
        <div v-else-if="!options.length" class="public-scholar-state">没有匹配的公开学者。</div>
        <template v-else>
          <button
            v-for="option in options"
            :key="option.id"
            type="button"
            class="public-scholar-option"
            role="option"
            :aria-selected="false"
            @click="choose(option)"
          >
            <span class="public-scholar-mark" aria-hidden="true">＋</span>
            <span class="public-scholar-copy">
              <strong>{{ option.name }}</strong>
              <small>{{ option.detail }}</small>
              <small v-if="option.claimState === 'claimed'">门户已认领</small>
            </span>
          </button>
        </template>
        <div v-if="error && options.length" class="public-scholar-state public-scholar-state--error" role="status">
          远程检索提示：{{ error }}
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.public-scholar-picker {
  position: relative;
  display: grid;
  gap: 0.34rem;
  min-width: 0;
}

.public-scholar-shell {
  position: relative;
}

.public-scholar-selected {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.6rem;
  min-height: 2.5rem;
  padding: 0.26rem 0.42rem 0.26rem 0.68rem;
  border: 1px solid #b8d3c5;
  border-radius: 0.46rem;
  background: #eef7f2;
}

.public-scholar-selected > div {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 0.1rem 0.45rem;
  min-width: 0;
}

.public-scholar-selected small {
  color: #557063;
  font-size: 0.77rem;
}

.public-scholar-selected .public-button-ghost {
  min-height: 2rem;
  padding: 0.3rem 0.5rem;
}

.public-scholar-dropdown {
  position: absolute;
  z-index: 30;
  top: calc(100% + 0.25rem);
  left: 0;
  right: 0;
  max-height: 19rem;
  padding: 0.3rem;
  overflow-y: auto;
  border: 1px solid #b8d1c5;
  border-radius: 0.5rem;
  background: #fff;
  box-shadow: 0 18px 38px -24px rgba(15, 51, 42, 0.55);
}

.public-scholar-option {
  display: flex;
  align-items: flex-start;
  gap: 0.5rem;
  width: 100%;
  padding: 0.5rem;
  border: 0;
  border-radius: 0.38rem;
  background: transparent;
  color: #1b3f33;
  text-align: left;
  cursor: pointer;
}

.public-scholar-option:hover {
  background: #eef6f2;
}

.public-scholar-mark {
  display: grid;
  place-items: center;
  width: 1.3rem;
  height: 1.3rem;
  border-radius: 50%;
  background: #edf4f1;
  color: #1a5b47;
}

.public-scholar-copy {
  display: grid;
  gap: 0.05rem;
  min-width: 0;
}

.public-scholar-copy strong {
  font-size: 0.88rem;
  overflow-wrap: anywhere;
}

.public-scholar-copy small,
.public-scholar-state {
  color: var(--pub-muted);
  font-size: 0.77rem;
}

.public-scholar-state {
  padding: 0.65rem 0.55rem;
}

.public-scholar-state--error {
  color: var(--pub-danger);
}
</style>
