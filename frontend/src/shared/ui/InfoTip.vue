<script setup lang="ts">
import {
  TooltipArrow,
  TooltipContent,
  TooltipPortal,
  TooltipRoot,
  TooltipTrigger,
} from 'reka-ui'
import { Info } from '@lucide/vue'

withDefaults(
  defineProps<{
    text: string
    label?: string
    side?: 'top' | 'right' | 'bottom' | 'left'
  }>(),
  {
    label: '查看说明',
    side: 'top',
  },
)
</script>

<template>
  <TooltipRoot>
    <TooltipTrigger as-child>
      <button
        type="button"
        data-unstyled
        :aria-label="label"
        class="inline-flex h-5 w-5 shrink-0 cursor-help items-center justify-center rounded-full border-0 bg-transparent p-0 text-ink-muted transition-colors hover:bg-subtle hover:text-ink focus-visible:outline-2 focus-visible:outline-brand"
      >
        <slot>
          <Info class="h-3.5 w-3.5" />
        </slot>
      </button>
    </TooltipTrigger>
    <TooltipPortal>
      <TooltipContent
        :side="side"
        :side-offset="6"
        class="z-50 max-w-[280px] rounded-[var(--radius-sm)] border border-hairline bg-ink px-2.5 py-1.5 text-[12px] leading-relaxed text-white shadow-[var(--shadow-float)] select-none"
      >
        {{ text }}
        <TooltipArrow class="fill-ink" />
      </TooltipContent>
    </TooltipPortal>
  </TooltipRoot>
</template>
