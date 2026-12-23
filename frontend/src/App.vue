<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink, RouterView, useRoute } from 'vue-router'

const route = useRoute()
const inConsole = computed(() => route.path.startsWith('/console'))
</script>

<template>
  <div class="share-shell">
    <header class="share-global-header">
      <RouterLink to="/" class="share-brand">
        <span class="share-brand-mark" aria-hidden="true">S</span>
        <strong>SHARE 学术成果分享平台</strong>
      </RouterLink>
      <nav aria-label="站点切换">
        <RouterLink to="/" :class="{ 'is-active': !inConsole }">公开站</RouterLink>
        <RouterLink to="/console" :class="{ 'is-active': inConsole }">工作台与后台</RouterLink>
      </nav>
    </header>
    <main>
      <RouterView />
    </main>
  </div>
</template>
