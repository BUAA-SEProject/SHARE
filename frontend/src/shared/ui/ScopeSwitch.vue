<script setup lang="ts">
import type { DataScope } from '../../features/public/public-types'

const props = defineProps<{
  modelValue: DataScope
}>()

const emit = defineEmits<{
  'update:modelValue': [value: DataScope]
}>()

const options: { value: DataScope; label: string; title: string }[] = [
  { value: 'real', label: '真实', title: '仅展示真实公开归档与采集数据' },
  { value: 'mixed', label: '混合', title: '同时包含真实数据与基准模拟数据' },
  { value: 'simulated', label: '模拟', title: '仅展示压测/演示用基准模拟数据' },
]

function select(value: DataScope) {
  if (props.modelValue !== value) {
    emit('update:modelValue', value)
  }
}
</script>

<template>
  <div
    class="inline-flex items-center rounded-[var(--radius-sm)] border border-hairline bg-subtle p-0.5"
    role="group"
    aria-label="全局数据口径"
  >
    <button
      v-for="opt in options"
      :key="opt.value"
      type="button"
      :title="opt.title"
      :aria-pressed="modelValue === opt.value"
      :class="[
        'cursor-pointer rounded-[4px] px-2.5 py-1 text-[12px] font-medium transition-colors',
        modelValue === opt.value
          ? opt.value === 'real'
            ? 'bg-surface text-brand shadow-xs'
            : 'bg-surface text-sem-warn shadow-xs'
          : 'text-ink-muted hover:text-ink',
      ]"
      @click="select(opt.value)"
    >
      {{ opt.label }}
    </button>
  </div>
</template>
