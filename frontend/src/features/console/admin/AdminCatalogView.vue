<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Building2, GitMerge, MailWarning, ScrollText } from '@lucide/vue'
import OrganizationsView from './OrganizationsView.vue'
import GovernanceView from './GovernanceView.vue'
import AuditView from './AuditView.vue'
import DeadLettersView from './DeadLettersView.vue'

type TabKey = 'organizations' | 'governance' | 'audit' | 'dead-letters'

const route = useRoute()
const router = useRouter()

const tabs: Array<{ key: TabKey; label: string; icon: typeof Building2 }> = [
  { key: 'organizations', label: '机构字典', icon: Building2 },
  { key: 'governance', label: '实体治理', icon: GitMerge },
  { key: 'audit', label: '审计日志', icon: ScrollText },
  { key: 'dead-letters', label: '邮件死信', icon: MailWarning },
]

const activeTab = computed<TabKey>(() => {
  const t = route.query.tab
  if (t === 'governance' || t === 'audit' || t === 'dead-letters') return t
  return 'organizations'
})

function switchTab(key: TabKey) {
  void router.replace({ path: '/console/admin/catalog', query: { tab: key } })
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

    <OrganizationsView v-if="activeTab === 'organizations'" />
    <GovernanceView v-else-if="activeTab === 'governance'" />
    <AuditView v-else-if="activeTab === 'audit'" />
    <DeadLettersView v-else />
  </section>
</template>
