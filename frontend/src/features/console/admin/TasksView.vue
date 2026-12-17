<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'
import { parseJsonObject } from './admin-editors'

type Task = Schemas['Resp_CollectionTask']
type Source = Schemas['Resp_DataSource']
type TaskStatus = '待执行' | '运行中' | '重试' | '成功' | '失败' | '已停止'
const states: TaskStatus[] = ['待执行', '运行中', '重试', '成功', '失败', '已停止']
const statusLabels: Record<string, TaskStatus> = {
  queued: '待执行', running: '运行中', retrying: '重试', succeeded: '成功', failed: '失败', stopped: '已停止',
}
function taskLabel(status: string) {
  return statusLabels[status] ?? status
}
const filterStatus = ref<TaskStatus | ''>('')
const filterSource = ref('')
const taskId = ref('')
const route = useRoute()
const task = ref<Task | null>(null)
const canStop = computed(() => task.value && ['待执行', '运行中', '重试'].includes(taskLabel(task.value.status)))
const canResume = computed(() => task.value && ['失败', '已停止'].includes(taskLabel(task.value.status)))
const stopReason = ref('')
const notice = ref('')
const form = reactive({ sourceId: '', dataScope: 'real' as 'real' | 'simulated', batchSize: 100, scope: '{}' })
const page = useAdminPage<Task, { task_status?: TaskStatus; source_id?: string }>(async (cursor, filters) => expectData(await apiClient.GET('/admin/collection-tasks', {
  params: { query: { ...filters, page_size: 20, cursor } },
})))
const sources = useAdminPage<Source>(async (cursor) => expectData(await apiClient.GET('/admin/sources', {
  params: { query: { cursor, page_size: 50 } },
})))
const { rows, nextCursor, pending, error } = page
const { rows: sourceRows, nextCursor: sourceCursor, pending: loadingSources, error: sourceError } = sources
const networkSources = computed(() => sourceRows.value.filter((source) => source.status === 'enabled' && (source.kind === 'api' || source.kind === 'html')))
const detail = ref(useRequest())
const { pending: writing, error: writeError, runWrite } = useMutation()
const { pending: creating, error: createError, runWrite: runCreate } = useMutation()
const changingTask = computed(() => writing.value || creating.value)
let pendingCreation: { body: string; key: string; expiresAt: number } | undefined

function reload() {
  return page.reload({ task_status: filterStatus.value || undefined, source_id: filterSource.value || undefined })
}

function resetSelection() {
  // Detach the previous read, including its loading state and any late error.
  detail.value = useRequest()
  task.value = null
  stopReason.value = ''
  notice.value = ''
  writeError.value = ''
}

function showTask(result: Task, message: string) {
  resetSelection()
  taskId.value = result.id
  task.value = result
  notice.value = message
}

async function openTask(id: string) {
  if (changingTask.value || detail.value.pending) return
  if (task.value?.id !== id) resetSelection()
  taskId.value = id
  const read = detail.value
  const result = await read.run(async () => expectData(await apiClient.GET('/admin/collection-tasks/{task_id}', {
    params: { path: { task_id: id } },
  })))
  if (read === detail.value && result?.id === id && taskId.value === id) task.value = result
}

async function createTask() {
  const source = networkSources.value.find((item) => item.id === form.sourceId)
  if (!source || changingTask.value) return
  const result = await runCreate(async (key) => {
    const scope = parseJsonObject(form.scope, '采集范围')
    const body = {
      source_id: source.id, scope, batch_size: form.batchSize, data_scope: form.dataScope, mapping_version: source.mapping_version,
    }
    const signature = JSON.stringify(body)
    if (pendingCreation?.body !== signature || pendingCreation.expiresAt <= Date.now()) {
      pendingCreation = { body: signature, key, expiresAt: Date.now() + 24 * 60 * 60 * 1000 }
    }
    // Keep the key if the response is lost or the original operation is still running.
    const response = await apiClient.POST('/admin/collection-tasks', {
      params: { header: { 'Idempotency-Key': pendingCreation.key } }, body,
    })
    if (!response.error?.retryable) pendingCreation = undefined
    return expectData(response)
  })
  if (result) {
    showTask(result, '已创建采集任务。')
    await reload()
  }
}

async function control(action: 'stop' | 'resume') {
  const current = task.value
  if (!current || current.id !== taskId.value || changingTask.value || detail.value.pending) return
  if (action === 'stop' ? !canStop.value : !canResume.value) return
  notice.value = ''
  const result = await runWrite(async (key) => {
    const params = { path: { task_id: current.id }, header: { 'Idempotency-Key': key } }
    if (action === 'stop') {
      return expectData(await apiClient.POST('/admin/collection-tasks/{task_id}/stop', {
        params, body: { expected_version: current.version, reason: stopReason.value.trim() },
      }))
    }
    return expectData(await apiClient.POST('/admin/collection-tasks/{task_id}/resume', {
      params, body: { expected_version: current.version },
    }))
  })
  if (result) {
    showTask(result, action === 'stop' ? '已请求停止任务。' : '已创建恢复任务。')
    await reload()
  }
}

let timer: number | undefined
onMounted(() => {
  void reload()
  void sources.reload(undefined)
  const initial = route.query.task_id
  if (typeof initial === 'string' && new RegExp('^' + uuidPattern + '$').test(initial)) void openTask(initial)
  timer = window.setInterval(() => {
    if (task.value && canStop.value && !document.hidden) void openTask(task.value.id)
  }, 5000)
})
onUnmounted(() => window.clearInterval(timer))
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <h1>采集任务</h1>
      <p>按来源与状态查看任务、处理计数和发布进度。</p>
    </header>
    <details class="console-card">
      <summary>创建 API 或网页采集任务</summary>
      <form class="console-form" @submit.prevent="createTask">
        <p v-if="sourceError" class="console-error" role="alert">{{ sourceError }}</p>
        <div class="console-grid">
          <label>已启用来源
            <select v-model="form.sourceId" required :disabled="loadingSources || creating">
              <option value="" disabled>选择来源</option>
              <option v-for="source in networkSources" :key="source.id" :value="source.id">{{ source.name }} · {{ source.mapping_version }}</option>
            </select>
          </label>
          <label>数据范围<select v-model="form.dataScope"><option value="real">真实数据</option><option value="simulated">模拟数据</option></select></label>
          <label>批次大小<input v-model.number="form.batchSize" type="number" min="1" max="1000" required></label>
        </div>
        <label>来源专用采集范围（JSON 对象）<textarea v-model="form.scope" required rows="3" spellcheck="false"></textarea></label>
        <div class="console-actions">
          <button :disabled="changingTask || !form.sourceId">创建采集任务</button>
          <button v-if="sourceCursor" type="button" class="console-secondary" :disabled="loadingSources" @click="sources.more">加载更多来源</button>
          <RouterLink :to="{ name: 'console-admin-import' }">创建文件导入任务</RouterLink>
        </div>
        <p v-if="createError" class="console-error" role="alert">{{ createError }}</p>
      </form>
    </details>
    <section class="console-card console-stack">
      <form class="console-form" @submit.prevent="reload">
        <div class="console-grid">
          <label>来源 ID（选填）<input v-model.trim="filterSource" :pattern="uuidPattern"></label>
          <label>任务状态<select v-model="filterStatus"><option value="">全部状态</option><option v-for="state in states" :key="state">{{ state }}</option></select></label>
        </div>
        <div class="console-actions"><button :disabled="pending">查询任务</button></div>
      </form>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status">正在加载任务…</p>
      <p v-else-if="!rows.length" class="console-muted">暂无符合条件的任务。</p>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>任务 ID</th><th>状态</th><th>已处理</th><th>来源 ID</th><th>创建时间</th></tr></thead>
          <tbody><tr v-for="item in rows" :key="item.id">
            <td><button class="console-secondary" :disabled="detail.pending || changingTask" @click="openTask(item.id)">{{ item.id }}</button></td>
            <td><span class="console-badge">{{ taskLabel(item.status) }}</span></td>
            <td>{{ item.processed_count }}</td><td>{{ item.source_id }}</td><td>{{ showDate(item.created_at) }}</td>
          </tr></tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
    </section>
    <section class="console-card console-stack">
      <form class="console-form" @submit.prevent="openTask(taskId)">
        <h2>任务详情</h2>
        <label>任务 ID<input v-model.trim="taskId" required :pattern="uuidPattern" :disabled="changingTask" @input="resetSelection"></label>
        <div class="console-actions"><button class="console-secondary" :disabled="detail.pending || changingTask">读取最新详情</button></div>
      </form>
      <p v-if="detail.error" class="console-error" role="alert">{{ detail.error }}</p>
      <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
      <template v-if="task">
        <p><strong>{{ taskLabel(task.status) }}</strong> · {{ task.id }} · 版本 {{ task.version }}</p>
        <p>已处理 {{ task.processed_count }} · 新增 {{ task.new_count }} · 更新 {{ task.updated_count }} · 重复 {{ task.duplicate_count }} · 隔离 {{ task.quarantined_count }}</p>
        <p v-if="task.parent_id">原任务 {{ task.parent_id }}</p>
        <dl v-if="Object.keys(task.publication_progress).length">
          <template v-for="(value, field) in task.publication_progress" :key="field"><dt>{{ field }}</dt><dd>{{ value }}</dd></template>
        </dl>
        <p v-if="task.error" class="console-error" role="alert">{{ task.error.message ?? task.error.code ?? '任务失败，请查看审计日志。' }}</p>
        <form v-if="canStop" class="console-form" @submit.prevent="control('stop')">
          <label>停止理由<textarea v-model.trim="stopReason" required maxlength="1000"></textarea></label>
          <div class="console-actions"><button :disabled="changingTask || detail.pending">停止任务</button></div>
        </form>
        <div v-else-if="canResume" class="console-actions"><button :disabled="changingTask || detail.pending" @click="control('resume')">恢复任务</button></div>
      </template>
    </section>
  </section>
</template>
