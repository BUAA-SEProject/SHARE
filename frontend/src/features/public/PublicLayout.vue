<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink, RouterView, useRoute } from 'vue-router'
import { mockEnabled } from './public-api'
import './public.css'

const route = useRoute()
const isSearchSection = computed(() =>
  ['public-home', 'work-detail', 'scholar-detail'].includes(String(route.name)),
)
const mockDemoLinks = [
  {
    label: '合并成果重定向',
    to: '/works/00000009-0000-4000-8000-000000000001?data_scope=real',
  },
  {
    label: '拆分成果重定向',
    to: '/works/00000009-0000-4000-8000-000000000002?data_scope=real',
  },
  {
    label: '合并学者重定向',
    to: '/scholars/00000009-0000-4000-8000-000000000003?data_scope=real',
  },
]
</script>

<template>
  <div class="public-layout">
    <div class="public-topbar">
      <nav class="public-nav" aria-label="公开站点">
        <RouterLink :class="{ 'public-nav-current': isSearchSection }" :to="{ name: 'public-home' }">
          公开检索
        </RouterLink>
        <RouterLink :class="{ 'public-nav-current': route.name === 'stats' }" :to="{ name: 'stats' }">
          统计仪表盘
        </RouterLink>
        <RouterLink :class="{ 'public-nav-current': route.name === 'coauthor' }" :to="{ name: 'coauthor' }">
          合作网络
        </RouterLink>
      </nav>
      <div class="public-topbar-meta">
        <span>公开数据 · 无需登录</span>
        <span v-if="mockEnabled" class="public-topbar-badge">本地 Mock</span>
      </div>
    </div>

    <main class="public-shell">
      <RouterView />
      <details v-if="mockEnabled" class="public-mock-menu">
        <summary>本地 Mock 演示入口</summary>
        <p class="public-small">
          当前页面使用本地演示数据，没有写入真实数据库。以下链接用于走查合并/拆分重定向卡片。
        </p>
        <ul>
          <li v-for="link in mockDemoLinks" :key="link.to">
            <RouterLink :to="link.to">{{ link.label }}</RouterLink>
          </li>
        </ul>
      </details>
    </main>

    <footer class="public-footer">
      <span>SHARE 学术成果分享平台 · 公开检索只展示当前已发布且公开可读的规范成果</span>
      <span>数据范围、查询快照与统计截止时间随结果展示</span>
    </footer>
  </div>
</template>
