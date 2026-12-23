<script setup lang="ts">
import { useClipboard } from '@vueuse/core'
import { Check, Copy } from '@lucide/vue'
import { toast } from 'vue-sonner'

const props = withDefaults(
  defineProps<{
    value: string
    display?: string
    label?: string
    compact?: boolean
  }>(),
  {
    display: '',
    label: '已复制到剪贴板',
    compact: false,
  },
)

const { copy, copied } = useClipboard({ copiedDuring: 1800 })

async function handleCopy() {
  if (!props.value) return
  try {
    await copy(props.value)
    toast.success(props.label)
  } catch {
    toast.error('当前环境不支持自动复制，请手动选择文本。')
  }
}
</script>

<template>
  <span
    :class="[
      'inline-flex max-w-full items-center gap-1.5 rounded-[var(--radius-xs)] border border-hairline bg-subtle font-mono text-ink-secondary',
      compact ? 'px-1.5 py-0.5 text-[11.5px]' : 'px-2 py-0.5 text-[12px]',
    ]"
    :title="value"
  >
    <span class="truncate select-all">{{ display || value }}</span>
    <button
      type="button"
      data-unstyled
      class="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded border-0 bg-transparent p-0 text-ink-muted transition-colors hover:bg-surface hover:text-brand"
      :aria-label="`复制 ${value}`"
      @click.stop="handleCopy"
    >
      <Check v-if="copied" class="h-3.5 w-3.5 text-sem-success" />
      <Copy v-else class="h-3.5 w-3.5" />
    </button>
  </span>
</template>
