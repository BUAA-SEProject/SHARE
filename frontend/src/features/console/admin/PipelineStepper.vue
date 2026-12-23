<script setup lang="ts">
import { RouterLink } from 'vue-router'
import { Activity, ChevronRight, Database, FileUp, MailWarning } from '@lucide/vue'

defineProps<{
  active: 'sources' | 'import' | 'tasks' | 'dead-letters'
}>()

const steps = [
  { key: 'sources', step: '01', label: '来源配置', desc: '登记与启停', to: '/console/admin/sources', icon: Database },
  { key: 'import', step: '02', label: '文件导入', desc: '预检与入队', to: '/console/admin/import', icon: FileUp },
  { key: 'tasks', step: '03', label: '采集与发布', desc: '进度与控制', to: '/console/admin/tasks', icon: Activity },
  { key: 'dead-letters', step: '04', label: '投递死信', desc: '失败重发', to: '/console/admin/dead-letters', icon: MailWarning },
] as const
</script>

<template>
  <div
    class="flex flex-wrap items-center gap-1.5 rounded-[var(--radius-md)] border border-hairline bg-surface p-2"
    aria-label="数据流水线阶段"
  >
    <template v-for="(item, idx) in steps" :key="item.key">
      <RouterLink
        :to="item.to"
        :class="[
          'flex min-w-[130px] flex-1 items-center gap-2 rounded-[var(--radius-sm)] px-2.5 py-1.5 no-underline transition-colors',
          active === item.key
            ? 'bg-brand-soft text-brand-ink'
            : 'text-ink-secondary hover:bg-subtle hover:text-ink',
        ]"
      >
        <span
          :class="[
            'inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full font-mono text-[11px] font-semibold',
            active === item.key ? 'bg-brand text-white' : 'bg-subtle text-ink-muted',
          ]"
        >
          {{ item.step }}
        </span>
        <span class="min-w-0">
          <span class="flex items-center gap-1 text-[12.5px] font-semibold leading-tight">
            <component :is="item.icon" class="h-3.5 w-3.5 shrink-0" />
            <span class="truncate">{{ item.label }}</span>
          </span>
          <span class="block truncate text-[11px] text-ink-muted">{{ item.desc }}</span>
        </span>
      </RouterLink>
      <ChevronRight
        v-if="idx < steps.length - 1"
        class="hidden h-3.5 w-3.5 shrink-0 text-border-strong sm:block"
        aria-hidden="true"
      />
    </template>
  </div>
</template>
