<script setup lang="ts">
import type { Component } from 'vue'
import { Inbox } from '@lucide/vue'

withDefaults(
  defineProps<{
    title: string
    description?: string
    icon?: Component
  }>(),
  {
    description: '',
    icon: () => Inbox,
  },
)
</script>

<template>
  <div class="flex flex-col items-center justify-center rounded-[var(--radius-md)] border border-dashed border-border-strong bg-surface/60 px-6 py-10 text-center">
    <div class="mb-3 flex h-10 w-10 items-center justify-center rounded-full bg-subtle text-ink-muted">
      <component :is="icon" class="h-5 w-5" />
    </div>
    <p class="m-0 text-[14px] font-semibold text-ink">{{ title }}</p>
    <p v-if="description" class="mt-1 mb-0 max-w-md text-[12.5px] leading-relaxed text-ink-secondary">
      {{ description }}
    </p>
    <div v-if="$slots.actions" class="mt-4 flex flex-wrap items-center justify-center gap-2">
      <slot name="actions" />
    </div>
  </div>
</template>
