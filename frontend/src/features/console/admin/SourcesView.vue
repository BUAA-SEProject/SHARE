<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation } from '../console-api'
import { showDate, splitEntries, useAdminPage, type Schemas } from './admin-data'

type Source = Schemas['Resp_DataSource']
type SourceSpec = Schemas['SourceSpec']
type SourceStatus = 'enabled' | 'disabled' | 'blocked'

const kinds = { api: 'API', html: '网页', file: '离线文件', manual_public: '人工公开来源' } satisfies Record<SourceSpec['kind'], string>
const workTypes = { paper: '论文', patent: '专利', project: '项目', award: '获奖' } satisfies Record<SourceSpec['allowed_types'][number], string>
const statuses: Record<SourceStatus, string> = { enabled: '启用', disabled: '停用', blocked: '阻断' }
const form = reactive({
  name: '', kind: 'file' as SourceSpec['kind'], types: [] as SourceSpec['allowed_types'],
  entrypoints: '', hosts: '', useBasis: '', credentialRef: '', mapping: '', cron: '',
  perMinute: 60, perDay: 1000, timeout: 30, reason: '',
})
const selected = ref<Source | null>(null)
const status = ref<SourceStatus>('enabled')
const statusReason = ref('')
const feedback = ref('')
const page = useAdminPage<Source>(async (cursor) => expectData(await apiClient.GET('/admin/sources', {
  params: { query: { page_size: 20, cursor } },
})))
const { rows, nextCursor, pending, error } = page
const { pending: writing, error: writeError, runWrite } = useMutation()

onMounted(() => page.reload(undefined))

async function register() {
  feedback.value = ''
  const result = await runWrite(async (key) => {
    if (!form.types.length) throw new Error('请选择至少一种允许采集的成果类型。')
    const entrypoints = splitEntries(form.entrypoints)
    if (entrypoints.some((entry) => {
      try {
        const url = new URL(entry)
        return url.protocol !== 'https:' || Boolean(url.username || url.password)
      } catch {
        return true
      }
    })) throw new Error('入口必须是 HTTPS 地址，且不得包含认证信息。')
    const spec: SourceSpec = {
      name: form.name.trim(),
      kind: form.kind,
      allowed_types: form.types,
      entrypoints,
      allowed_hosts: splitEntries(form.hosts),
      use_basis: form.useBasis.trim(),
      credential_ref: form.credentialRef.trim() || null,
      mapping_version: form.mapping.trim(),
      schedule: form.cron.trim() ? { cron: form.cron.trim(), timezone: 'Asia/Shanghai' } : null,
      budget: { requests_per_minute: form.perMinute, daily_requests: form.perDay, timeout_seconds: form.timeout },
    }
    return expectData(await apiClient.POST('/admin/sources', {
      params: { header: { 'Idempotency-Key': key } },
      body: { source_spec: spec, expected_version: 0, reason: form.reason.trim() },
    }))
  })
  if (result) {
    feedback.value = '已登记 ' + result.name + '。来源的启停状态可在下方管理。'
    form.name = ''
    form.credentialRef = ''
    form.reason = ''
    await page.reload(undefined)
  }
}

function selectSource(source: Source) {
  selected.value = source
  status.value = source.status === 'enabled' ? 'disabled' : 'enabled'
  statusReason.value = ''
  feedback.value = ''
}

async function updateStatus() {
  const source = selected.value
  if (!source) return
  feedback.value = ''
  const result = await runWrite(async (key) => expectData(await apiClient.POST('/admin/sources/{source_id}/status', {
    params: { path: { source_id: source.id }, header: { 'Idempotency-Key': key } },
    body: { expected_version: source.version, source_status: status.value, reason: statusReason.value.trim() },
  })))
  if (result) {
    selected.value = null
    feedback.value = result.name + '的状态已更新。'
    await page.reload(undefined)
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <h1>数据来源</h1>
      <p>登记来源的取得方式、公开使用依据与采集预算。</p>
    </header>
    <form class="console-card console-form" @submit.prevent="register">
      <h2>登记来源</h2>
      <div class="console-grid">
        <label>名称<input v-model.trim="form.name" required maxlength="200"></label>
        <label>取得方式<select v-model="form.kind"><option v-for="(label, value) in kinds" :key="value" :value="value">{{ label }}</option></select></label>
        <label>映射版本<input v-model.trim="form.mapping" required maxlength="64"></label>
        <label>部署配置引用（选填）<input v-model.trim="form.credentialRef" maxlength="200" autocomplete="off"></label>
      </div>
      <fieldset>
        <legend>允许采集的成果类型</legend>
        <div class="console-actions">
          <label v-for="(label, value) in workTypes" :key="value"><input v-model="form.types" type="checkbox" :value="value"> {{ label }}</label>
        </div>
      </fieldset>
      <div class="console-grid">
        <label>HTTPS 入口（每行一个）<textarea v-model="form.entrypoints" rows="2"></textarea></label>
        <label>允许的域名（每行一个）<textarea v-model="form.hosts" rows="2"></textarea></label>
        <label>公开使用依据<textarea v-model.trim="form.useBasis" required maxlength="2000" rows="2"></textarea></label>
        <label>登记理由<textarea v-model.trim="form.reason" required maxlength="1000" rows="2"></textarea></label>
        <label>调度表达式（选填，Asia/Shanghai）<input v-model.trim="form.cron" maxlength="100"></label>
        <label>每分钟请求数<input v-model.number="form.perMinute" type="number" required min="1"></label>
        <label>每日请求数<input v-model.number="form.perDay" type="number" required min="1"></label>
        <label>超时秒数<input v-model.number="form.timeout" type="number" required min="1" max="120"></label>
      </div>
      <div class="console-actions"><button :disabled="writing">登记来源</button></div>
    </form>
    <div v-if="writeError" class="console-error" role="alert">{{ writeError }}</div>
    <p v-if="feedback" class="console-notice" role="status">{{ feedback }}</p>
    <section class="console-card console-stack">
      <div class="console-actions">
        <h2>已登记来源</h2>
        <button class="console-secondary" :disabled="pending" @click="page.reload(undefined)">刷新</button>
      </div>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status">正在加载来源…</p>
      <p v-else-if="!rows.length" class="console-muted">暂无数据来源。</p>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>名称</th><th>类型</th><th>状态</th><th>映射版本</th><th>最近成功</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="source in rows" :key="source.id">
              <td>{{ source.name }}</td><td>{{ kinds[source.kind as SourceSpec['kind']] ?? source.kind }}</td>
              <td><span class="console-badge">{{ statuses[source.status as SourceStatus] ?? source.status }}</span></td>
              <td>{{ source.mapping_version }}</td><td>{{ showDate(source.last_success_at) }}</td>
              <td><button class="console-secondary" :disabled="writing" @click="selectSource(source)">调整状态</button></td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-if="nextCursor"><button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button></div>
    </section>
    <form v-if="selected" class="console-card console-form" @submit.prevent="updateStatus">
      <h2>调整来源状态 · {{ selected.name }}</h2>
      <label>目标状态<select v-model="status"><option v-for="(label, value) in statuses" :key="value" :value="value">{{ label }}</option></select></label>
      <label>操作理由<textarea v-model.trim="statusReason" required maxlength="1000"></textarea></label>
      <p v-if="status !== 'enabled'" class="console-muted">停用或阻断来源时，服务端会请求停止关联任务，并保留已提交批次。</p>
      <div class="console-actions">
        <button :disabled="writing || status === selected.status">保存状态</button>
        <button type="button" class="console-secondary" :disabled="writing" @click="selected = null">取消</button>
      </div>
    </form>
  </section>
</template>
