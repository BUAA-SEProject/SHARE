<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink, RouterView, useRoute } from 'vue-router'
import { mockEnabled } from './public-api'
import './public.css'

const route = useRoute()
const isCanvasPage = computed(() => route.name === 'coauthor')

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
  <div class="public-layout flex min-h-[calc(100dvh-52px)] flex-col">
    <div :class="isCanvasPage ? 'flex-1' : 'mx-auto w-full max-w-[1440px] flex-1 px-4 py-5 lg:px-6'">
      <RouterView />

      <details
        v-if="mockEnabled && !isCanvasPage"
        class="mt-8 rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-2.5 text-[12.5px] text-ink-secondary"
      >
        <summary class="cursor-pointer font-medium text-ink">本地 Mock 演示入口</summary>
        <p class="mt-2 mb-1.5 text-ink-muted">
          当前页面使用本地演示数据，没有写入真实数据库。以下链接用于走查合并/拆分重定向卡片。
        </p>
        <ul class="m-0 flex flex-wrap gap-3 pl-4">
          <li v-for="link in mockDemoLinks" :key="link.to">
            <RouterLink :to="link.to" class="text-brand underline-offset-2 hover:underline">
              {{ link.label }}
            </RouterLink>
          </li>
        </ul>
      </details>
    </div>

    <footer
      v-if="!isCanvasPage"
      class="border-t border-hairline bg-surface/60 px-4 py-3 text-[12px] text-ink-muted lg:px-6"
    >
      <div class="mx-auto flex max-w-[1440px] flex-wrap items-center justify-between gap-2">
        <span>SHARE 学术成果分享平台 · 公开检索仅展示当前已发布且公开可读的规范成果</span>
        <span class="flex items-center gap-2">
          <span v-if="mockEnabled" class="tag tag-warn">本地 Mock</span>
          <span>数据口径、查询快照与统计截止时间随结果展示</span>
        </span>
      </div>
    </footer>
  </div>
</template>
