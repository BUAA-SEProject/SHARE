<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'
import {
  Activity,
  AlertTriangle,
  ArrowRight,
  Building2,
  Database,
  FileCheck2,
  MailWarning,
  Play,
  RefreshCw,
  Sparkles,
  UserCheck,
} from '@lucide/vue'
import { apiClient } from '../../../api/client'
import { expectData, useRequest } from '../console-api'
import { showDate, type Schemas } from './admin-data'
import { listAiGovernanceCases } from './admin-workspace-api'

type Overview = Schemas['Resp_AdminOverview']

const data = ref<Overview | null>(null)
const aiExceptionCount = ref<number | null>(null)
const { pending, error, run } = useRequest()

const statusLabels: Record<string, string> = {
  queued: '待执行',
  running: '运行中',
  retrying: '重试中',
  succeeded: '成功',
  failed: '失败',
  stopped: '已停止',
  enabled: '启用',
  disabled: '停用',
  blocked: '阻断',
}

function statusBadgeClass(status: string) {
  if (status === 'succeeded' || status === 'enabled') return 'console-badge--success'
  if (status === 'running' || status === 'queued' || status === 'retrying') return 'console-badge--info'
  if (status === 'failed' || status === 'blocked') return 'console-badge--danger'
  return 'console-badge--muted'
}

const totalPendingReviews = computed(() => {
  const q = data.value?.pending_queues
  if (!q) return 0
  return (q.claims ?? 0) + (q.changes ?? 0) + (q.privacy ?? 0) + (q.disputes ?? 0)
})

const exceptionReviewsCount = computed(
  () => aiExceptionCount.value ?? data.value?.pending_queues.reviews ?? 0,
)

const actionItems = computed(() => {
  const q = data.value?.pending_queues
  if (!q) return []
  return [
    { label: '待审门户认领', count: q.claims ?? 0, to: { path: '/console/admin/inbox', query: { kind: 'claim' } }, icon: UserCheck, tone: 'brand' },
    { label: '待审归属争议', count: q.disputes ?? 0, to: { path: '/console/admin/inbox', query: { kind: 'dispute' } }, icon: AlertTriangle, tone: 'warn' },
    { label: '待审补录与更正', count: q.changes ?? 0, to: { path: '/console/admin/inbox', query: { kind: 'submission' } }, icon: FileCheck2, tone: 'brand' },
    { label: '待审隐私异议', count: q.privacy ?? 0, to: { path: '/console/admin/inbox', query: { kind: 'privacy' } }, icon: AlertTriangle, tone: 'danger' },
    { label: 'AI 例外裁决', count: exceptionReviewsCount.value, to: { path: '/console/admin/ai-governance', query: { tab: 'cases' } }, icon: Sparkles, tone: 'warn' },
    { label: '邮件投递死信', count: q.dead_letters ?? 0, to: { path: '/console/admin/catalog', query: { tab: 'dead-letters' } }, icon: MailWarning, tone: 'danger' },
  ]
})

async function load() {
  const res = await run(async () => {
    const [overviewRes, casesRes] = await Promise.all([
      apiClient.GET('/admin/overview'),
      listAiGovernanceCases({ state: 'needs_human_review', limit: 1 }).catch(() => null),
    ])
    aiExceptionCount.value = typeof casesRes?.total === 'number' ? casesRes.total : null
    return expectData(overviewRes)
  })
  if (res) data.value = res
}

onMounted(load)
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">运行总览</h1>
      <div class="console-actions">
        <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="load">
          <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': pending }" />
          <span>刷新</span>
        </button>
        <RouterLink class="btn-primary btn-sm" :to="{ path: '/console/admin/collection', query: { tab: 'tasks', create: '1' } }">
          <Play class="h-3.5 w-3.5" />
          <span>新建采集任务</span>
        </RouterLink>
      </div>
    </header>

    <p v-if="error" class="console-error" role="alert">{{ error }}</p>
    <p v-else-if="pending && !data" class="console-muted" role="status">正在加载运行总览…</p>

    <template v-if="data">
      <!-- Top KPI Strip -->
      <div class="grid grid-cols-1 gap-3.5 sm:grid-cols-2 xl:grid-cols-4">
        <RouterLink
          to="/"
          class="console-card group flex flex-col justify-between gap-2 no-underline transition-colors hover:border-brand/40"
        >
          <div class="flex items-center justify-between text-[12px] font-medium text-ink-muted">
            <span>公开学术成果</span>
            <ArrowRight class="h-3.5 w-3.5 opacity-0 transition-opacity group-hover:opacity-100 text-brand" />
          </div>
          <div class="text-[26px] font-bold leading-none text-ink tabular-nums">
            {{ data.catalog.total_achievements.toLocaleString('zh-CN') }}
          </div>
          <div class="flex flex-wrap gap-x-2.5 gap-y-1 text-[11.5px] text-ink-secondary tabular-nums">
            <span>论文 {{ data.catalog.papers.toLocaleString('zh-CN') }}</span>
            <span>专利 {{ data.catalog.patents.toLocaleString('zh-CN') }}</span>
            <span>项目 {{ data.catalog.projects.toLocaleString('zh-CN') }}</span>
            <span>获奖 {{ data.catalog.awards.toLocaleString('zh-CN') }}</span>
          </div>
        </RouterLink>

        <RouterLink
          :to="{ path: '/console/admin/catalog', query: { tab: 'organizations' } }"
          class="console-card group flex flex-col justify-between gap-2 no-underline transition-colors hover:border-brand/40"
        >
          <div class="flex items-center justify-between text-[12px] font-medium text-ink-muted">
            <span>学者与标准机构</span>
            <Building2 class="h-3.5 w-3.5 text-ink-muted group-hover:text-brand" />
          </div>
          <div class="text-[26px] font-bold leading-none text-ink tabular-nums">
            {{ data.catalog.total_scholars.toLocaleString('zh-CN') }}
          </div>
          <div class="text-[11.5px] text-ink-secondary tabular-nums">
            已关联标准机构 <strong class="text-ink">{{ data.catalog.total_organizations.toLocaleString('zh-CN') }}</strong> 家
          </div>
        </RouterLink>

        <RouterLink
          :to="{ path: '/console/admin/inbox' }"
          class="console-card group flex flex-col justify-between gap-2 no-underline transition-colors hover:border-brand/40"
        >
          <div class="flex items-center justify-between text-[12px] font-medium text-ink-muted">
            <span>待人工审核</span>
            <UserCheck class="h-3.5 w-3.5 text-ink-muted group-hover:text-brand" />
          </div>
          <div
            class="text-[26px] font-bold leading-none tabular-nums"
            :class="totalPendingReviews > 0 ? 'text-brand' : 'text-ink'"
          >
            {{ totalPendingReviews.toLocaleString('zh-CN') }}
          </div>
          <div class="text-[11.5px] text-ink-secondary tabular-nums">
            例外裁决 {{ exceptionReviewsCount.toLocaleString('zh-CN') }} · 死信 {{ data.pending_queues.dead_letters }}
          </div>
        </RouterLink>

        <RouterLink
          :to="{ path: '/console/admin/collection', query: { tab: 'tasks' } }"
          class="console-card group flex flex-col justify-between gap-2 no-underline transition-colors hover:border-brand/40"
        >
          <div class="flex items-center justify-between text-[12px] font-medium text-ink-muted">
            <span>采集与异步投影</span>
            <Activity class="h-3.5 w-3.5 text-ink-muted group-hover:text-brand" />
          </div>
          <div class="flex items-baseline gap-2">
            <span class="text-[26px] font-bold leading-none text-ink tabular-nums">
              {{ data.pipeline.active_tasks }}
            </span>
            <span class="text-[12px] text-ink-secondary">运行中任务</span>
          </div>
          <div class="flex flex-wrap gap-x-2.5 gap-y-1 text-[11.5px] text-ink-secondary tabular-nums">
            <span>已启来源 {{ data.pipeline.enabled_sources }}/{{ data.pipeline.total_sources }}</span>
            <span>待索引 {{ data.pipeline.pending_search_events }}</span>
            <span v-if="data.pipeline.failed_tasks_24h > 0" class="text-sem-danger font-medium">
              24h 失败 {{ data.pipeline.failed_tasks_24h }}
            </span>
          </div>
        </RouterLink>
      </div>

      <!-- Quick Workspace Entry Bar -->
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <RouterLink
          :to="{ path: '/console/admin/collection', query: { tab: 'tasks', create: '1' } }"
          class="flex items-center gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3 no-underline transition-colors hover:border-brand/40 hover:bg-brand-soft/20"
        >
          <span class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-brand-soft text-brand">
            <Play class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <div class="text-[13px] font-semibold text-ink">采集与离线导入</div>
            <div class="truncate text-[11.5px] text-ink-muted">全球高校在线采集与文件导入</div>
          </div>
        </RouterLink>

        <RouterLink
          :to="{ path: '/console/admin/inbox' }"
          class="flex items-center gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3 no-underline transition-colors hover:border-brand/40 hover:bg-brand-soft/20"
        >
          <span class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-brand-soft text-brand">
            <UserCheck class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <div class="text-[13px] font-semibold text-ink">统一审批收件箱</div>
            <div class="truncate text-[11.5px] text-ink-muted">认领、补录、更正、隐私与争议</div>
          </div>
        </RouterLink>

        <RouterLink
          :to="{ path: '/console/admin/ai-governance' }"
          class="flex items-center gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3 no-underline transition-colors hover:border-brand/40 hover:bg-brand-soft/20"
        >
          <span class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-brand-soft text-brand">
            <Sparkles class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <div class="text-[13px] font-semibold text-ink">AI 自动治理</div>
            <div class="truncate text-[11.5px] text-ink-muted">一键全自动归属消歧与疑难拍板</div>
          </div>
        </RouterLink>

        <RouterLink
          :to="{ path: '/console/admin/users' }"
          class="flex items-center gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3 no-underline transition-colors hover:border-brand/40 hover:bg-brand-soft/20"
        >
          <span class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-brand-soft text-brand">
            <Building2 class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <div class="text-[13px] font-semibold text-ink">用户与机构管理</div>
            <div class="truncate text-[11.5px] text-ink-muted">账号权限、机构字典与运维日志</div>
          </div>
        </RouterLink>
      </div>

      <!-- Main 2-Column Operations Body -->
      <div class="grid grid-cols-1 gap-4 xl:grid-cols-12">
        <!-- Left: Pending Action Queues -->
        <section class="console-card console-stack xl:col-span-5">
          <div class="console-section-heading">
            <h2>待处理工作队列</h2>
            <span class="console-badge console-badge--muted">共 {{ actionItems.length }} 项队列</span>
          </div>
          <div class="divide-y divide-hairline">
            <RouterLink
              v-for="item in actionItems"
              :key="item.label"
              :to="item.to"
              class="flex items-center justify-between gap-3 py-2.5 no-underline transition-colors hover:text-brand"
            >
              <span class="flex items-center gap-2.5 text-[13px] font-medium text-ink">
                <component :is="item.icon" class="h-4 w-4 text-ink-muted" />
                <span>{{ item.label }}</span>
              </span>
              <span class="flex items-center gap-2">
                <span
                  class="console-badge tabular-nums"
                  :class="item.count > 0 ? (item.tone === 'danger' ? 'console-badge--danger' : item.tone === 'warn' ? 'console-badge--warning' : 'console-badge--info') : 'console-badge--muted'"
                >
                  {{ item.count.toLocaleString('zh-CN') }}
                </span>
                <ArrowRight class="h-3.5 w-3.5 text-ink-muted" />
              </span>
            </RouterLink>
          </div>
        </section>

        <!-- Right: Recent Tasks + Data Sources -->
        <div class="console-stack xl:col-span-7">
          <section class="console-card console-stack">
            <div class="console-section-heading">
              <h2>最近采集任务</h2>
              <RouterLink class="text-[12.5px] font-medium" :to="{ path: '/console/admin/collection', query: { tab: 'tasks' } }">
                查看全部 →
              </RouterLink>
            </div>
            <div v-if="data.recent_tasks?.length" class="console-table-wrap">
              <table class="console-table">
                <thead>
                  <tr>
                    <th>数据源</th>
                    <th>状态</th>
                    <th>已处理 / 新增</th>
                    <th>创建时间</th>
                    <th>操作</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="task in data.recent_tasks" :key="task.id">
                    <td><strong>{{ task.source_name }}</strong></td>
                    <td>
                      <span class="console-badge" :class="statusBadgeClass(task.status)">
                        {{ statusLabels[task.status] ?? task.status }}
                      </span>
                    </td>
                    <td class="tabular-nums">
                      {{ task.processed_count.toLocaleString('zh-CN') }} /
                      <span class="text-brand">{{ task.new_count.toLocaleString('zh-CN') }}</span>
                    </td>
                    <td>{{ showDate(task.created_at) }}</td>
                    <td>
                      <RouterLink
                        class="btn-secondary btn-sm"
                        :to="{ path: '/console/admin/collection', query: { tab: 'tasks', task_id: task.id } }"
                      >
                        监控
                      </RouterLink>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div v-else class="console-empty">
              <strong>暂无采集任务记录</strong>
              <p class="console-muted">点击右上角“新建采集任务”即可从开放数据源拉取真实学术成果。</p>
            </div>
          </section>

          <section class="console-card console-stack">
            <div class="console-section-heading">
              <h2>数据源运行状态</h2>
              <RouterLink class="text-[12.5px] font-medium" :to="{ path: '/console/admin/collection', query: { tab: 'sources' } }">
                管理来源 →
              </RouterLink>
            </div>
            <div v-if="data.sources?.length" class="divide-y divide-hairline">
              <div
                v-for="src in data.sources"
                :key="src.id"
                class="flex flex-wrap items-center justify-between gap-2 py-2.5"
              >
                <div class="flex items-center gap-2 min-w-0">
                  <Database class="h-3.5 w-3.5 shrink-0 text-ink-muted" />
                  <strong class="truncate text-[13px] text-ink">{{ src.name }}</strong>
                  <span class="console-badge" :class="statusBadgeClass(src.status)">
                    {{ statusLabels[src.status] ?? src.status }}
                  </span>
                </div>
                <div class="flex items-center gap-2 text-[12px] text-ink-muted">
                  <span>最近成功：{{ showDate(src.last_success_at) }}</span>
                  <RouterLink
                    v-if="src.status === 'enabled' && src.kind === 'api'"
                    class="btn-secondary btn-sm"
                    :to="{ path: '/console/admin/collection', query: { tab: 'tasks', source_id: src.id, create: '1' } }"
                  >
                    采集
                  </RouterLink>
                  <RouterLink
                    v-else-if="src.status === 'enabled' && src.kind === 'file'"
                    class="btn-secondary btn-sm"
                    :to="{ path: '/console/admin/collection', query: { tab: 'import', source_id: src.id } }"
                  >
                    导入
                  </RouterLink>
                </div>
              </div>
            </div>
            <div v-else class="console-empty">
              <strong>尚未登记数据源</strong>
              <p class="console-muted">前往数据源管理页面快速登记 OpenAlex、The Lens 或离线文件来源。</p>
            </div>
          </section>
        </div>
      </div>
    </template>
  </section>
</template>
