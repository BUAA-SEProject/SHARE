<script setup lang="ts">
import { RouterLink, RouterView } from 'vue-router'
</script>

<template>
  <div class="share-shell">
    <header>
      <strong>SHARE 学术成果分享平台</strong>
      <nav>
        <RouterLink to="/">公开检索</RouterLink>
        <RouterLink to="/console">工作台与后台</RouterLink>
      </nav>
    </header>
    <main>
      <RouterView />
    </main>
  </div>
</template>
