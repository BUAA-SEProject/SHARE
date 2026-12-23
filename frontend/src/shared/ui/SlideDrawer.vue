<script setup lang="ts">
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from 'reka-ui'
import { X } from '@lucide/vue'

withDefaults(
  defineProps<{
    open: boolean
    title: string
    description?: string
    widthClass?: string
  }>(),
  {
    description: '',
    widthClass: 'max-w-[540px]',
  },
)

const emit = defineEmits<{
  'update:open': [value: boolean]
  close: []
}>()

function handleOpenChange(value: boolean) {
  emit('update:open', value)
  if (!value) emit('close')
}
</script>

<template>
  <DialogRoot :open="open" @update:open="handleOpenChange">
    <DialogPortal>
      <DialogOverlay
        class="share-drawer-overlay fixed inset-0 z-50 bg-[#111816]/30 backdrop-blur-[1px]"
      />
      <DialogContent
        :class="[
          'share-drawer-content fixed inset-y-0 right-0 z-50 flex w-full flex-col border-l border-hairline bg-surface shadow-[var(--shadow-float)] focus:outline-none',
          widthClass,
        ]"
      >
        <div class="flex items-start justify-between gap-4 border-b border-hairline px-5 py-4">
          <div class="min-w-0">
            <DialogTitle class="m-0 text-[16px] font-semibold leading-snug text-ink">
              {{ title }}
            </DialogTitle>
            <DialogDescription
              v-if="description"
              class="mt-1 mb-0 text-[12.5px] leading-relaxed text-ink-secondary"
            >
              {{ description }}
            </DialogDescription>
          </div>
          <DialogClose
            type="button"
            aria-label="关闭抽屉"
            class="btn-ghost h-8 w-8 shrink-0 p-0 text-ink-muted hover:text-ink"
          >
            <X class="h-4 w-4" />
          </DialogClose>
        </div>

        <div class="flex-1 overflow-y-auto px-5 py-4">
          <slot />
        </div>

        <div
          v-if="$slots.footer"
          class="flex items-center justify-end gap-2 border-t border-hairline bg-canvas/70 px-5 py-3"
        >
          <slot name="footer" />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
