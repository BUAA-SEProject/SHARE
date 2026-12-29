<script setup lang="ts">
import 'vue-sonner/style.css'
import { Toaster } from 'vue-sonner'
</script>

<template>
  <Toaster position="bottom-right" :toast-options="{ class: 'text-[13px]' }" />
</template>
