<script setup lang="ts">
withDefaults(
  defineProps<{
    active: boolean
    label?: string
  }>(),
  {
    label: '正在加载',
  },
)
</script>

<template>
  <div
    :class="[
      'loading-bar-track pointer-events-none overflow-hidden transition-opacity duration-150',
      active ? 'opacity-100' : 'opacity-0',
    ]"
    role="progressbar"
    :aria-label="label"
    :aria-hidden="!active"
    aria-busy="true"
  >
    <span v-if="active" class="loading-bar-segment loading-bar-segment--primary" />
    <span v-if="active" class="loading-bar-segment loading-bar-segment--secondary" />
  </div>
</template>
