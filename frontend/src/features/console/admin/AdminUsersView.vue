<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'
import {
  Ban,
  CheckCircle2,
  ExternalLink,
  RefreshCw,
  Search,
  Shield,
  ShieldOff,
  Users,
} from '@lucide/vue'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'
import { useConsoleSession } from '../session'
import { showDate } from './admin-data'
import {
  listAdminAccounts,
  setAdminAccountRole,
  setAdminAccountStatus,
  type AdminAccountRow,
} from './admin-workspace-api'

const session = useConsoleSession()
const query = ref('')
const roleFilter = ref<'' | 'admin' | 'user'>('')
const statusFilter = ref<'' | 'active' | 'pending' | 'disabled'>('')

const accounts = ref<AdminAccountRow[]>([])
const total = ref(0)
const nextCursor = ref<string | null>(null)
const loading = ref(false)
const loadError = ref('')
const notice = ref('')

type ActionDialog =
  | { kind: 'role'; account: AdminAccountRow; targetRole: 'admin' | 'user' }
  | { kind: 'status'; account: AdminAccountRow; targetStatus: 'active' | 'disabled' }

const actionDialog = ref<ActionDialog | null>(null)
const actionReason = ref('')
const actionPending = ref(false)
const actionError = ref('')

const currentAccountId = computed(() => session.session?.account.id ?? '')

function statusLabel(s: string): string {
  if (s === 'active') return '正常'
  if (s === 'pending') return '待激活'
  if (s === 'disabled') return '已禁用'
  return s
}

function statusBadge(s: string): string {
  if (s === 'active') return 'tag tag-success'
  if (s === 'pending') return 'tag tag-warn'
  return 'tag tag-danger'
}

function isAdminRole(role: string): boolean {
  return role === 'admin'
}

async function load(append = false) {
  loading.value = true
  loadError.value = ''
  try {
    const page = await listAdminAccounts({
      q: query.value,
      role: roleFilter.value || undefined,
      status: statusFilter.value || undefined,
      cursor: append ? (nextCursor.value ?? undefined) : undefined,
      page_size: 20,
    })
    accounts.value = append ? [...accounts.value, ...page.items] : page.items
    total.value = page.total
    nextCursor.value = page.next_cursor
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '加载用户列表失败。'
  } finally {
    loading.value = false
  }
}

function openRoleAction(account: AdminAccountRow, targetRole: 'admin' | 'user') {
  actionDialog.value = { kind: 'role', account, targetRole }
  actionReason.value = targetRole === 'admin' ? '授予平台管理与审核权限' : '收回平台管理员权限'
  actionError.value = ''
}

function openStatusAction(account: AdminAccountRow, targetStatus: 'active' | 'disabled') {
  actionDialog.value = { kind: 'status', account, targetStatus }
  actionReason.value = targetStatus === 'disabled' ? '存在异常操作，暂停该账号登录' : '核查无误，恢复账号正常使用'
  actionError.value = ''
}

async function confirmAction() {
  const dlg = actionDialog.value
  if (!dlg || !actionReason.value.trim()) return
  actionPending.value = true
  actionError.value = ''
  notice.value = ''
  try {
    if (dlg.kind === 'role') {
      const updated = await setAdminAccountRole(dlg.account.id, {
        role: dlg.targetRole,
        expected_version: dlg.account.version,
        reason: actionReason.value.trim(),
      })
      notice.value = `已将「${updated.display_name}」角色变更为${isAdminRole(updated.role) ? '管理员' : '科研人员'}，其旧会话已自动失效。`
    } else {
      const updated = await setAdminAccountStatus(dlg.account.id, {
        account_status: dlg.targetStatus,
        expected_version: dlg.account.version,
        reason: actionReason.value.trim(),
      })
      notice.value = `账号「${updated.display_name}」已${updated.status === 'active' ? '恢复正常' : '禁用'}。`
    }
    actionDialog.value = null
    await load(false)
  } catch (err) {
    actionError.value = err instanceof Error ? err.message : '操作未能完成，请重试。'
  } finally {
    actionPending.value = false
  }
}

onMounted(() => void load(false))
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <Users class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">用户管理</h1>
        <span class="tag tag-neutral tabular-nums">共 {{ total.toLocaleString('zh-CN') }} 位</span>
      </div>
      <button type="button" class="btn-secondary btn-sm" :disabled="loading" @click="load(false)">
        <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': loading }" />
        <span>刷新</span>
      </button>
    </header>

    <p v-if="notice" class="console-notice m-0" role="status">{{ notice }}</p>

    <section class="console-card console-stack">
      <form class="console-filter-bar" @submit.prevent="load(false)">
        <label class="console-filter-grow">
          搜索用户名或姓名
          <input
            v-model.trim="query"
            class="field-input"
            placeholder="输入用户名或显示名…"
          />
        </label>
        <label>
          角色
          <select v-model="roleFilter" class="field-select" @change="load(false)">
            <option value="">全部角色</option>
            <option value="admin">管理员</option>
            <option value="user">科研人员</option>
          </select>
        </label>
        <label>
          状态
          <select v-model="statusFilter" class="field-select" @change="load(false)">
            <option value="">全部状态</option>
            <option value="active">正常</option>
            <option value="pending">待激活</option>
            <option value="disabled">已禁用</option>
          </select>
        </label>
        <div class="console-actions">
          <button type="submit" class="btn-primary btn-sm" :disabled="loading">
            <Search class="h-3.5 w-3.5" />
            <span>查询</span>
          </button>
        </div>
      </form>

      <p v-if="loadError" class="console-error m-0" role="alert">{{ loadError }}</p>
      <p v-else-if="loading && !accounts.length" class="console-muted m-0" role="status">正在加载用户列表…</p>
      <div v-else-if="!accounts.length" class="console-empty">
        <strong>未找到匹配账号</strong>
        <p class="console-muted">可尝试清空关键词或调整角色、状态筛选。</p>
      </div>

      <div v-if="accounts.length" class="console-table-wrap">
        <table class="console-table">
          <thead>
            <tr>
              <th>用户</th>
              <th>联系邮箱</th>
              <th>角色 / 状态</th>
              <th>已绑定学者门户</th>
              <th>注册时间</th>
              <th>管理操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="acc in accounts" :key="acc.id">
              <td>
                <div class="flex items-center gap-1.5">
                  <strong class="text-ink">{{ acc.display_name }}</strong>
                  <span v-if="acc.id === currentAccountId" class="tag tag-brand text-[10.5px]">当前账号</span>
                </div>
                <div class="text-[12px] text-ink-muted">@{{ acc.username }}</div>
              </td>
              <td class="text-[12.5px] text-ink-secondary">{{ acc.email }}</td>
              <td>
                <div class="flex flex-wrap items-center gap-1.5">
                  <span :class="isAdminRole(acc.role) ? 'tag tag-brand' : 'tag tag-neutral'">
                    {{ isAdminRole(acc.role) ? '管理员' : '科研人员' }}
                  </span>
                  <span :class="statusBadge(acc.status)">{{ statusLabel(acc.status) }}</span>
                </div>
              </td>
              <td>
                <div v-if="acc.active_bindings?.length" class="flex flex-wrap gap-1.5">
                  <RouterLink
                    v-for="b in acc.active_bindings"
                    :key="b.scholar_id"
                    :to="`/scholars/${b.scholar_id}`"
                    class="inline-flex items-center gap-1 rounded border border-hairline bg-canvas px-2 py-0.5 text-[12px] font-medium text-brand no-underline hover:border-brand/40 hover:underline"
                  >
                    <span>{{ b.scholar_name }}</span>
                    <ExternalLink class="h-3 w-3" />
                  </RouterLink>
                </div>
                <span v-else class="text-[12px] text-ink-muted">未绑定门户</span>
              </td>
              <td class="text-[12.5px] text-ink-muted tabular-nums">{{ showDate(acc.created_at) }}</td>
              <td>
                <div class="flex flex-wrap items-center gap-1.5">
                  <button
                    v-if="!isAdminRole(acc.role)"
                    type="button"
                    class="btn-secondary btn-sm"
                    :disabled="acc.status !== 'active' || acc.id === currentAccountId"
                    :title="acc.status !== 'active' ? '仅已激活账号可授予管理员权限' : undefined"
                    @click="openRoleAction(acc, 'admin')"
                  >
                    <Shield class="h-3 w-3" />
                    <span>设为管理员</span>
                  </button>
                  <button
                    v-else
                    type="button"
                    class="btn-secondary btn-sm"
                    :disabled="acc.id === currentAccountId"
                    :title="acc.id === currentAccountId ? '不可撤销自己的管理员权限' : undefined"
                    @click="openRoleAction(acc, 'user')"
                  >
                    <ShieldOff class="h-3 w-3" />
                    <span>收回管理员</span>
                  </button>

                  <button
                    v-if="acc.status === 'active'"
                    type="button"
                    class="btn-danger-outline btn-sm"
                    :disabled="acc.id === currentAccountId"
                    :title="acc.id === currentAccountId ? '不可禁用当前登录账号' : undefined"
                    @click="openStatusAction(acc, 'disabled')"
                  >
                    <Ban class="h-3 w-3" />
                    <span>禁用</span>
                  </button>
                  <button
                    v-else-if="acc.status === 'disabled'"
                    type="button"
                    class="btn-secondary btn-sm"
                    @click="openStatusAction(acc, 'active')"
                  >
                    <CheckCircle2 class="h-3 w-3 text-sem-success" />
                    <span>恢复</span>
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-if="nextCursor" class="pt-1">
        <button type="button" class="btn-secondary btn-sm" :disabled="loading" @click="load(true)">
          {{ loading ? '加载中…' : '加载更多账号' }}
        </button>
      </div>
    </section>

    <SlideDrawer
      :open="Boolean(actionDialog)"
      :title="
        actionDialog?.kind === 'role'
          ? actionDialog.targetRole === 'admin'
            ? '授予管理员权限'
            : '收回管理员权限'
          : actionDialog?.targetStatus === 'disabled'
            ? '禁用用户账号'
            : '恢复用户账号'
      "
      :subtitle="actionDialog ? `${actionDialog.account.display_name} (@${actionDialog.account.username})` : ''"
      width="md"
      @close="actionDialog = null"
    >
      <form v-if="actionDialog" id="admin-user-action-form" class="console-form" @submit.prevent="confirmAction">
        <p class="m-0 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3 text-[13px] text-ink-secondary">
          <template v-if="actionDialog.kind === 'role' && actionDialog.targetRole === 'admin'">
            授予管理员权限后，该账号将可进入管理后台审批申请、管理采集与用户，其现有登录会话会立即失效并要求重新登录。
          </template>
          <template v-else-if="actionDialog.kind === 'role'">
            收回管理员权限后，该账号降级为普通科研人员，现有会话立即失效。系统会自动拦截对最后一位有效管理员的降权操作。
          </template>
          <template v-else-if="actionDialog.targetStatus === 'disabled'">
            禁用后该账号将无法登录并吊销全部现有会话；已绑定的学者门户与公开数据会保留，恢复后可继续使用。
          </template>
          <template v-else>
            恢复后该账号可重新登录使用平台服务。
          </template>
        </p>

        <label>
          操作理由（写入审计日志）
          <textarea
            v-model.trim="actionReason"
            class="field-textarea"
            rows="3"
            maxlength="1000"
            required
          />
        </label>

        <p v-if="actionError" class="console-error m-0" role="alert">{{ actionError }}</p>
      </form>

      <template #footer>
        <button type="button" class="btn-secondary" :disabled="actionPending" @click="actionDialog = null">
          取消
        </button>
        <button
          type="submit"
          form="admin-user-action-form"
          :class="actionDialog?.kind === 'status' && actionDialog.targetStatus === 'disabled' ? 'btn-danger' : 'btn-primary'"
          :disabled="actionPending || !actionReason.trim()"
        >
          {{ actionPending ? '处理中…' : '确认执行' }}
        </button>
      </template>
    </SlideDrawer>
  </section>
</template>
