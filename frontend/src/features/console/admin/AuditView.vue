<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { apiClient } from '../../../api/client'
import { expectData } from '../console-api'
import { localDateInput, showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'

type Interval = { start: string; end: string; actor: string; target: string; action: string }
const NIL_UUID = '00000000-0000-0000-0000-000000000000'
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
  source_status_change: '调整来源状态',
  collection_task_create: '创建采集任务',
  review_case_resolve: '处理复核单',
  entity_merge: '合并实体',
  entity_split: '拆分实体',
}

const form = reactive<Interval>({
  start: localDateInput(Date.now() - 7 * 86_400_000), end: localDateInput(Date.now() + 60_000),
  actor: '', target: '', action: '',
})
const hideSystemTicks = ref(false)
const copiedReq = ref('')

const page = useAdminPage<Schemas['Resp_AuditEntry'], Interval>(async (cursor, filters) => {
  const start = new Date(filters.start)
  const end = new Date(filters.end)
  const duration = end.getTime() - start.getTime()
  if (!Number.isFinite(duration) || duration < 0 || duration > 366 * 86_400_000) {
    throw new Error('结束时间须晚于或等于开始时间，查询范围最多 366 天。')
  }
  return expectData(await apiClient.GET('/admin/audit-logs', {
    params: {
      query: {
        time_from: start.toISOString(), time_to: end.toISOString(), cursor, page_size: 20,
        actor_id: filters.actor || undefined, target_id: filters.target || undefined, action: filters.action || undefined,
      },
    },
  }))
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

async function copyRequestId(requestId: string) {
  try {
    await navigator.clipboard.writeText(requestId)
    copiedReq.value = requestId
    window.setTimeout(() => { if (copiedReq.value === requestId) copiedReq.value = '' }, 1600)
  } catch {
    // 忽略剪贴板权限拒绝
  }
}

function applyQuickAction(action: string) {
  form.action = action
  void reload()
}

function reload() {
  return page.reload({ ...form })
}

onMounted(reload)
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <div class="console-heading-copy">
        <h1>审计日志</h1>
        <p>按时间、操作人、目标和操作类型追溯变更记录；单次查询最多连续 366 天。</p>
      </div>
    </header>
    <section class="console-card console-stack">
      <form class="console-form" @submit.prevent="reload">
        <div class="console-grid console-grid--3">
          <label>开始时间<input v-model="form.start" type="datetime-local" :max="form.end" required></label>
          <label>结束时间<input v-model="form.end" type="datetime-local" :min="form.start" required></label>
          <label>操作类型（选填）
            <input v-model.trim="form.action" list="audit-action-suggestions" placeholder="例如：login / claim_decision">
            <datalist id="audit-action-suggestions">
              <option v-for="(label, key) in actionLabels" :key="key" :value="key">{{ label }}</option>
            </datalist>
          </label>
          <label>操作人 ID（选填）<input v-model.trim="form.actor" :pattern="uuidPattern" placeholder="输入操作人 UUID"></label>
          <label>目标 ID（选填）<input v-model.trim="form.target" :pattern="uuidPattern" placeholder="输入目标对象 UUID"></label>
          <div class="console-actions" style="align-self: end">
            <button :disabled="pending">查询审计</button>
            <button type="button" class="console-secondary" :disabled="pending" @click="form.actor = ''; form.target = ''; form.action = ''; reload()">重置</button>
          </div>
        </div>
        <div class="console-section-heading" style="align-items: center; padding-top: 0.25rem; border-top: 1px solid #e4ece8">
          <div class="console-actions">
            <span class="console-muted">快捷筛选：</span>
            <button type="button" class="console-pill-link" :class="{ 'is-active-pill': form.action === '' }" @click="applyQuickAction('')">全部</button>
            <button type="button" class="console-pill-link" :class="{ 'is-active-pill': form.action === 'login' }" @click="applyQuickAction('login')">用户登录</button>
            <button type="button" class="console-pill-link" :class="{ 'is-active-pill': form.action === 'logout' }" @click="applyQuickAction('logout')">退出登录</button>
            <button type="button" class="console-pill-link" :class="{ 'is-active-pill': form.action === 'review_case_resolve' }" @click="applyQuickAction('review_case_resolve')">复核处理</button>
          </div>
          <label>
            <input v-model="hideSystemTicks" type="checkbox"> 隐藏当前页系统投影心跳（<code>*_tick</code>）
          </label>
        </div>
      </form>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载审计记录…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>暂无符合条件的审计记录</strong>
        <p class="console-muted">可扩大时间范围或清空筛选条件后重新查询。</p>
      </div>
      <p v-else class="console-muted">
        已加载 {{ rows.length }} 条，共 {{ total.toLocaleString('zh-CN') }} 条
        <span v-if="hideSystemTicks">（当前页隐藏了 {{ rows.length - visibleRows.length }} 条投影心跳）</span>。
      </p>
      <div v-if="visibleRows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>时间</th><th>操作人</th><th>目标对象</th><th>操作</th><th>变更详情</th></tr></thead>
          <tbody><tr v-for="item in visibleRows" :key="item.id">
            <td style="white-space: nowrap">{{ showDate(item.occurred_at) }}</td>
            <td>
              <template v-if="isSystemActor(item.actor_id, item.role)">
                <span class="console-badge console-badge--muted">系统进程</span>
              </template>
              <template v-else>
                <span class="console-mono" :title="item.actor_id">{{ item.actor_id.slice(0, 8) }}…</span>
                <span class="console-badge console-badge--info" style="margin-left: 0.35rem">{{ formatRole(item.role) }}</span>
              </template>
            </td>
            <td>
              <span class="console-badge console-badge--muted">{{ formatTargetType(item.target_type) }}</span>
              <span class="console-mono console-muted" style="margin-left: 0.35rem" :title="item.target_id">{{ item.target_id.slice(0, 8) }}…</span>
            </td>
            <td :title="item.action">
              <strong>{{ formatAction(item.action) }}</strong>
            </td>
            <td><details>
              <summary>查看详情</summary>
              <div class="audit-detail-box">
                <p v-if="item.reason">理由 · {{ item.reason }}</p>
                <p>版本 {{ item.before_version ?? '—' }} → {{ item.after_version ?? '—' }}</p>
                <p class="audit-req-row">
                  <span>请求编号 <span class="console-mono">{{ item.request_id }}</span></span>
                  <button type="button" class="console-pill-link" @click="copyRequestId(item.request_id)">
                    {{ copiedReq === item.request_id ? '已复制' : '复制' }}
                  </button>
                </p>
                <pre v-if="Object.keys(item.field_diff).length">{{ JSON.stringify(item.field_diff, null, 2) }}</pre>
              </div>
            </details></td>
          </tr></tbody>
        </table>
      </div>
      <div v-else-if="rows.length && hideSystemTicks" class="console-empty">
        <strong>当前页均为系统投影心跳记录</strong>
        <p class="console-muted">可点击下方“加载更多”或使用上方快捷筛选直接按操作类型查询人工记录。</p>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
    </section>
  </section>
</template>

<style scoped>
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.audit-detail-box {
  display: grid;
  gap: 0.3rem;
  margin-top: 0.45rem;
  padding: 0.55rem 0.7rem;
  border-radius: 0.45rem;
  background: #f6faf8;
  border: 1px solid #dce7e2;
  font-size: 0.84rem;
}
.audit-req-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.45rem;
}
</style>
