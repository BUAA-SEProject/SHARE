<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute } from 'vue-router'
import { Eye, RotateCcw, ScrollText, Search } from '@lucide/vue'
import CopyChip from '../../../shared/ui/CopyChip.vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'
import { apiClient } from '../../../api/client'
import { expectData } from '../console-api'
import { localDateInput, showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'

type AuditEntry = Schemas['Resp_AuditEntry']
type Interval = { start: string; end: string; actor: string; target: string; action: string }
const NIL_UUID = '00000000-0000-0000-0000-000000000000'
const route = useRoute()

const roleLabels: Record<string, string> = {
  admin: '管理员',
  researcher: '科研人员',
  system: '系统进程',
  unknown: '账号会话',
}
const targetTypeLabels: Record<string, string> = {
  session: '会话',
  account: '账号',
  achievement: '成果',
  scholar: '学者',
  organization: '机构',
  source: '数据来源',
  data_source: '数据来源',
  collection_task: '采集任务',
  review_case: '复核单',
  claim: '认领申请',
  claim_application: '认领申请',
  submission: '成果补录',
  correction: '信息更正',
  privacy_request: '隐私异议',
}
const actionLabels: Record<string, string> = {
  login: '用户登录',
  logout: '退出登录',
  register: '账号注册',
  activate: '账号激活',
  password_change: '修改密码',
  password_reset: '重置密码',
  search_projector_tick: '检索投影同步',
  stats_projector_tick: '统计投影同步',
  claim_create: '发起门户认领',
  claim_decision: '门户认领审核',
  source_register: '登记数据来源',
  save_source: '更新数据源',
  source_status_change: '调整来源状态',
  collection_task_create: '创建采集任务',
  resolve_review_case: '处理复核单',
  review_case_resolve: '处理复核单',
  entity_merge: '合并实体',
  entity_split: '拆分实体',
  set_admin_role: '变更管理员角色',
  set_account_role: '变更管理员角色',
  set_publication: '调整公开状态',
}

const form = reactive<Interval>({
  start: localDateInput(Date.now() - 7 * 86_400_000),
  end: localDateInput(Date.now() + 60_000),
  actor: '',
  target: '',
  action: '',
})
const hideSystemTicks = ref(true)
const selectedEntry = ref<AuditEntry | null>(null)

const page = useAdminPage<AuditEntry, Interval>(async (cursor, filters, signal) => {
  const start = new Date(filters.start)
  const end = new Date(filters.end)
  const duration = end.getTime() - start.getTime()
  if (!Number.isFinite(duration) || duration < 0 || duration > 366 * 86_400_000) {
    throw new Error('结束时间须晚于或等于开始时间，查询范围最多 366 天。')
  }
  return expectData(
    await apiClient.GET('/admin/audit-logs', {
      params: {
        query: {
          time_from: start.toISOString(),
          time_to: end.toISOString(),
          cursor,
          page_size: 20,
          actor_id: filters.actor || undefined,
          target_id: filters.target || undefined,
          action: filters.action || undefined,
        },
      },
      signal,
    }),
  )
})
const { rows, total, nextCursor, pending, error } = page

const visibleRows = computed(() =>
  hideSystemTicks.value
    ? rows.value.filter((item) => !item.action.endsWith('_tick'))
    : rows.value,
)

function formatRole(role: string) {
  return roleLabels[role] ?? role
}
function formatTargetType(targetType: string) {
  return targetTypeLabels[targetType] ?? targetType
}
function formatAction(action: string) {
  return actionLabels[action] ?? action
}
function isSystemActor(actorId: string, role: string) {
  return actorId === NIL_UUID || role === 'system'
}

function applyQuickAction(action: string) {
  form.action = action
  if (action === '') hideSystemTicks.value = false
  void reload()
}

function resetFilters() {
  form.actor = ''
  form.target = ''
  form.action = ''
  form.end = localDateInput(Date.now() + 60_000)
  void reload()
}

function reload() {
  const nowEnd = localDateInput(Date.now() + 60_000)
  if (form.end < nowEnd) form.end = nowEnd
  return page.reload({ ...form })
}

function displayActor(item: AuditEntry): string {
  const enriched = item as AuditEntry & { actor_display_name?: string | null; actor_username?: string | null }
  if (enriched.actor_display_name) {
    return enriched.actor_username
      ? `${enriched.actor_display_name} (@${enriched.actor_username})`
      : enriched.actor_display_name
  }
  return isSystemActor(item.actor_id, item.role) ? '系统进程' : formatRole(item.role)
}

function displayTarget(item: AuditEntry): string {
  const enriched = item as AuditEntry & { target_label?: string | null }
  if (enriched.target_label) return enriched.target_label
  return formatTargetType(item.target_type)
}

function displayAction(item: AuditEntry): string {
  const enriched = item as AuditEntry & { operation_label?: string | null }
  return enriched.operation_label || formatAction(item.action)
}

onMounted(() => {
  const qTarget = route.query.target_id
  if (typeof qTarget === 'string' && qTarget) {
    form.target = qTarget
  }
  void reload()
})
</script>

<template>
  <section class="space-y-4">
    <header class="flex items-center justify-between gap-2 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">审计日志</h1>
    </header>

    <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
      <form class="space-y-3" @submit.prevent="reload">
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
          <label class="space-y-0">
            <span class="block text-[12px] leading-4 font-medium text-ink-secondary">开始时间</span>
            <input v-model="form.start" type="datetime-local" :max="form.end" required class="field-input" />
          </label>
          <label class="space-y-0">
            <span class="block text-[12px] leading-4 font-medium text-ink-secondary">结束时间</span>
            <input v-model="form.end" type="datetime-local" :min="form.start" required class="field-input" />
          </label>
          <label class="space-y-0">
            <span class="block text-[12px] leading-4 font-medium text-ink-secondary">操作类型（选填）</span>
            <input
              v-model.trim="form.action"
              list="audit-action-suggestions"
              placeholder="例如：login / claim_decision"
              class="field-input"
            />
          </label>
          <label class="space-y-0">
            <span class="block text-[12px] leading-4 font-medium text-ink-secondary">操作人编号（可选）</span>
            <input v-model.trim="form.actor" :pattern="uuidPattern" placeholder="按操作人内部编号精确筛选" class="field-input font-mono text-[12px]" />
          </label>
          <label class="space-y-0">
            <span class="block text-[12px] leading-4 font-medium text-ink-secondary">目标编号（可选）</span>
            <input v-model.trim="form.target" :pattern="uuidPattern" placeholder="按目标记录内部编号精确筛选" class="field-input font-mono text-[12px]" />
          </label>
          <div class="flex items-end gap-2">
            <button class="btn-primary flex-1" :disabled="pending">
              <Search class="h-3.5 w-3.5" />
              <span>查询审计</span>
            </button>
            <button type="button" class="btn-secondary" :disabled="pending" @click="resetFilters">
              <RotateCcw class="h-3.5 w-3.5" />
              <span>重置</span>
            </button>
          </div>
        </div>
        <datalist id="audit-action-suggestions">
          <option v-for="(label, key) in actionLabels" :key="key" :value="key">{{ label }}</option>
        </datalist>

        <div class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline pt-2.5 text-[12.5px]">
          <div class="flex flex-wrap items-center gap-1.5">
            <span class="text-ink-muted">快捷筛选：</span>
            <button
              type="button"
              data-unstyled
              :class="['inline-flex h-7 cursor-pointer items-center rounded-full border px-2.5 text-[12px] font-medium transition-colors', form.action === '' ? 'border-brand bg-brand text-white' : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink']"
              @click="applyQuickAction('')"
            >
              全部
            </button>
            <button
              type="button"
              data-unstyled
              :class="['inline-flex h-7 cursor-pointer items-center rounded-full border px-2.5 text-[12px] font-medium transition-colors', form.action === 'login' ? 'border-brand bg-brand text-white' : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink']"
              @click="applyQuickAction('login')"
            >
              用户登录
            </button>
            <button
              type="button"
              data-unstyled
              :class="['inline-flex h-7 cursor-pointer items-center rounded-full border px-2.5 text-[12px] font-medium transition-colors', form.action === 'logout' ? 'border-brand bg-brand text-white' : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink']"
              @click="applyQuickAction('logout')"
            >
              退出登录
            </button>
            <button
              type="button"
              data-unstyled
              :class="['inline-flex h-7 cursor-pointer items-center rounded-full border px-2.5 text-[12px] font-medium transition-colors', form.action === 'resolve_review_case' ? 'border-brand bg-brand text-white' : 'border-hairline bg-canvas text-ink-secondary hover:border-border-strong hover:text-ink']"
              @click="applyQuickAction('resolve_review_case')"
            >
              复核处理
            </button>
          </div>

          <label class="inline-flex cursor-pointer items-center gap-1.5 text-[12.5px] text-ink-secondary">
            <input id="audit-hide-ticks" v-model="hideSystemTicks" name="hide_system_ticks" type="checkbox" class="accent-brand" />
            <span>隐藏系统定时任务</span>
          </label>
        </div>
      </form>

      <p v-if="error" class="console-error m-0" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="m-0 text-[12.5px] text-ink-muted">
        正在加载审计记录…
      </p>

      <EmptyState
        v-else-if="!rows.length"
        :icon="ScrollText"
        title="暂无符合条件的审计记录"
        description="可扩大时间范围或清空筛选条件后重新查询。"
      />

      <template v-else>
        <div class="flex flex-wrap items-center justify-between gap-2 text-[12px] text-ink-muted">
          <span class="tabular-nums">
            已加载 {{ rows.length }} 条，共 {{ total.toLocaleString('zh-CN') }} 条
            <span v-if="hideSystemTicks">
              （当前页已折叠 {{ rows.length - visibleRows.length }} 条投影心跳）
            </span>
          </span>
        </div>

        <div v-if="visibleRows.length" class="divide-y divide-hairline border-t border-hairline">
          <div
            v-for="item in visibleRows"
            :key="item.id"
            class="flex flex-wrap items-center justify-between gap-3 py-2.5 text-[13px]"
          >
            <div class="flex min-w-0 flex-1 flex-wrap items-center gap-2">
              <span class="font-mono text-[12px] text-ink-muted tabular-nums">
                {{ showDate(item.occurred_at) }}
              </span>
              <span
                :class="[
                  'tag',
                  isSystemActor(item.actor_id, item.role) ? 'tag-neutral' : 'tag-info',
                ]"
              >
                {{ isSystemActor(item.actor_id, item.role) ? '系统进程' : formatRole(item.role) }}
              </span>
              <span
                v-if="!isSystemActor(item.actor_id, item.role)"
                class="text-[12.5px] font-medium text-ink-secondary"
              >
                {{ displayActor(item) }}
              </span>
              <strong class="font-semibold text-ink" :title="item.action">
                {{ displayAction(item) }}
              </strong>
              <span class="tag tag-neutral">{{ formatTargetType(item.target_type) }}</span>
              <span class="truncate text-[12.5px] text-ink-secondary">
                {{ displayTarget(item) }}
              </span>
              <span
                v-if="item.before_version !== null || item.after_version !== null"
                class="font-mono text-[11.5px] text-ink-muted tabular-nums"
              >
                v{{ item.before_version ?? '—' }} → v{{ item.after_version ?? '—' }}
              </span>
            </div>

            <button
              type="button"
              class="btn-secondary btn-sm shrink-0"
              @click="selectedEntry = item"
            >
              <Eye class="h-3 w-3" />
              <span>查看详情</span>
            </button>
          </div>
        </div>

        <EmptyState
          v-else
          :icon="ScrollText"
          title="当前页均为系统投影心跳记录"
          description="可点击下方“加载更多”、切换上方“用户登录”等快捷筛选，或取消勾选以查看系统心跳。"
        >
          <template #actions>
            <button type="button" class="btn-secondary btn-sm" @click="hideSystemTicks = false">
              显示当前页心跳记录
            </button>
            <button
              type="button"
              class="btn-primary btn-sm"
              @click="applyQuickAction('login')"
            >
              只看用户登录
            </button>
          </template>
        </EmptyState>

        <div v-if="nextCursor" class="border-t border-hairline pt-3">
          <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="page.more">
            加载更多
          </button>
        </div>
      </template>
    </section>

    <!-- Forensic Detail Drawer -->
    <SlideDrawer
      :open="Boolean(selectedEntry)"
      :title="selectedEntry ? `${formatAction(selectedEntry.action)} · 审计详情` : '审计详情'"
      :subtitle="selectedEntry ? showDate(selectedEntry.occurred_at) : ''"
      width="md"
      @close="selectedEntry = null"
    >
      <div v-if="selectedEntry" class="space-y-4 text-[13px]">
        <dl class="m-0 space-y-2.5">
          <div class="flex items-center justify-between gap-2 border-b border-hairline pb-2">
            <dt class="text-ink-muted">请求编号</dt>
            <dd class="m-0">
              <CopyChip :value="selectedEntry.request_id" label="请求编号已复制" compact />
            </dd>
          </div>
          <div class="flex items-center justify-between gap-2 border-b border-hairline pb-2">
            <dt class="text-ink-muted">操作人</dt>
            <dd class="m-0 flex items-center gap-1.5">
              <span class="tag tag-info">{{ formatRole(selectedEntry.role) }}</span>
              <CopyChip :value="selectedEntry.actor_id" :display="selectedEntry.actor_id.slice(0, 12) + '…'" compact />
            </dd>
          </div>
          <div class="flex items-center justify-between gap-2 border-b border-hairline pb-2">
            <dt class="text-ink-muted">目标对象</dt>
            <dd class="m-0 flex items-center gap-1.5">
              <span class="tag tag-neutral">{{ formatTargetType(selectedEntry.target_type) }}</span>
              <CopyChip :value="selectedEntry.target_id" :display="selectedEntry.target_id.slice(0, 12) + '…'" compact />
            </dd>
          </div>
          <div class="flex items-center justify-between gap-2 border-b border-hairline pb-2">
            <dt class="text-ink-muted">版本变更</dt>
            <dd class="m-0 font-mono tabular-nums">
              {{ selectedEntry.before_version ?? '—' }} → {{ selectedEntry.after_version ?? '—' }}
            </dd>
          </div>
          <div v-if="selectedEntry.reason" class="space-y-1 border-b border-hairline pb-2">
            <dt class="text-ink-muted">变更理由</dt>
            <dd class="m-0 text-ink">{{ selectedEntry.reason }}</dd>
          </div>
        </dl>

        <div v-if="Object.keys(selectedEntry.field_diff).length" class="space-y-1.5">
          <h3 class="m-0 text-[12.5px] font-semibold text-ink-muted">字段变更快照（field_diff）</h3>
          <pre class="m-0 overflow-x-auto rounded-[var(--radius-sm)] border border-hairline bg-subtle p-3 font-mono text-[12px] text-ink">{{ JSON.stringify(selectedEntry.field_diff, null, 2) }}</pre>
        </div>
      </div>
    </SlideDrawer>
  </section>
</template>
