<script setup lang="ts">
import { onMounted, onUnmounted, watch } from 'vue'
import { X } from '@lucide/vue'

const props = withDefaults(
  defineProps<{
    open: boolean
    title: string
    subtitle?: string
    width?: 'md' | 'lg' | 'xl'
  }>(),
  {
    subtitle: '',
    width: 'lg',
  },
)

const emit = defineEmits<{
  close: []
  'update:open': [value: boolean]
}>()

function closeDrawer() {
  emit('close')
  emit('update:open', false)
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && props.open) {
    closeDrawer()
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (typeof document !== 'undefined') {
      document.body.style.overflow = isOpen ? 'hidden' : ''
    }
  },
)

onMounted(() => window.addEventListener('keydown', onKeydown))
onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
  if (typeof document !== 'undefined') {
    document.body.style.overflow = ''
  }
})

const widthClass = {
  md: 'max-w-[460px]',
  lg: 'max-w-[600px]',
  xl: 'max-w-[780px]',
}
</script>

<template>
  <Teleport to="body">
    <Transition name="share-drawer">
      <div
        v-if="open"
        class="fixed inset-0 z-50 flex justify-end bg-ink/35 backdrop-blur-[1px]"
        role="dialog"
        aria-modal="true"
        :aria-label="title"
        @click.self="closeDrawer"
      >
        <div
          class="flex h-full w-full flex-col border-l border-hairline bg-surface shadow-2xl"
          :class="widthClass[width]"
        >
          <header class="flex shrink-0 items-start justify-between gap-3 border-b border-hairline px-5 py-4">
            <div class="min-w-0">
              <h2 class="m-0 text-[16px] font-semibold tracking-tight text-ink">{{ title }}</h2>
              <p v-if="subtitle" class="mt-0.5 mb-0 text-[12.5px] text-ink-muted">{{ subtitle }}</p>
            </div>
            <button
              type="button"
              class="btn-ghost btn-sm h-8 w-8 shrink-0 p-0"
              aria-label="关闭抽屉"
              @click="closeDrawer"
            >
              <X class="h-4 w-4" />
            </button>
          </header>

          <div class="min-h-0 flex-1 overflow-y-auto px-5 py-4">
            <slot />
          </div>

          <footer
            v-if="$slots.footer"
            class="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-hairline bg-canvas/70 px-5 py-3"
          >
            <slot name="footer" />
          </footer>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.share-drawer-enter-active,
.share-drawer-leave-active {
  transition: opacity 0.18s ease;
}
.share-drawer-enter-from,
.share-drawer-leave-to {
  opacity: 0;
}
</style>
