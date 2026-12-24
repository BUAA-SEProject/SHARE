<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Activity, Database, FileUp } from '@lucide/vue'
import TasksView from './TasksView.vue'
import SourcesView from './SourcesView.vue'
import ImportView from './ImportView.vue'

type TabKey = 'tasks' | 'sources' | 'import'

const route = useRoute()
const router = useRouter()

const tabs: Array<{ key: TabKey; label: string; icon: typeof Activity }> = [
  { key: 'tasks', label: '采集任务', icon: Activity },
  { key: 'sources', label: '数据源配置', icon: Database },
  { key: 'import', label: '离线与 AI 导入', icon: FileUp },
]

const activeTab = computed<TabKey>(() => {
  const t = route.query.tab
  return t === 'sources' || t === 'import' ? t : 'tasks'
})

function switchTab(key: TabKey) {
  void router.replace({ path: '/console/admin/collection', query: { tab: key } })
}
</script>

<template>
  <section class="space-y-4">
    <div class="inline-flex flex-wrap rounded-[var(--radius-md)] border border-hairline bg-surface p-1">
      <button
        v-for="tab in tabs"
        :key="tab.key"
        type="button"
        :class="[
          'inline-flex cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border-0 px-3.5 py-1.5 text-[13px] font-medium transition-colors',
          activeTab === tab.key
            ? 'bg-brand text-white'
            : 'bg-transparent text-ink-secondary hover:text-ink',
        ]"
        @click="switchTab(tab.key)"
      >
        <component :is="tab.icon" class="h-3.5 w-3.5" />
        <span>{{ tab.label }}</span>
      </button>
    </div>

    <TasksView v-if="activeTab === 'tasks'" />
    <SourcesView v-else-if="activeTab === 'sources'" />
    <ImportView v-else />
  </section>
</template>
