<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { apiClient, generateIdempotencyKey, uploadImportFile, type DeclaredImportFormat } from '../../../api/client'
import { expectData, useMutation } from '../console-api'
import { showDate, useAdminPage, type Schemas } from './admin-data'

type Source = Schemas['Resp_DataSource']
type Preview = Schemas['Resp_ImportPreview']
type Task = Schemas['Resp_CollectionTask']
const sources = useAdminPage<Source>(async (cursor) => expectData(await apiClient.GET('/admin/sources', {
  params: { query: { cursor, page_size: 50 } },
})))
const { rows: sourceRows, pending: loadingSources, error: sourceError, nextCursor: sourceCursor } = sources
const fileSources = computed(() => sourceRows.value.filter((source) => source.kind === 'file' && source.status === 'enabled'))
const sourceId = ref('')
const source = computed(() => fileSources.value.find((item) => item.id === sourceId.value))
const format = ref<DeclaredImportFormat>('jsonl')
const file = ref<File | null>(null)
const dataScope = ref<'real' | 'simulated'>('real')
const batchSize = ref(100)
const now = ref(Date.now())
const uploadedFile = ref<Schemas['Resp_StoredImportFile'] | null>(null)
const preview = ref<Preview | null>(null)
const task = ref<Task | null>(null)
const { pending: previewing, error: previewError, runWrite: runPreview } = useMutation()
const { pending: creating, error: taskError, runWrite: runTask } = useMutation()
const busy = computed(() => previewing.value || creating.value)
const previewSeconds = computed(() => {
  const expiresAt = preview.value ? Date.parse(preview.value.expires_at) : 0
  return Math.max(0, Math.ceil((expiresAt - now.value) / 1000))
})
const countdown = computed(() => {
  const minutes = Math.floor(previewSeconds.value / 60)
  const seconds = String(previewSeconds.value % 60).padStart(2, '0')
  return minutes + ':' + seconds
})
let timer: number | undefined
let uploadKey: string | undefined
let pendingPreview: { signature: string; key: string } | undefined
let pendingTask: { signature: string; key: string } | undefined
onMounted(() => {
  void sources.reload(undefined)
  timer = window.setInterval(() => { now.value = Date.now() }, 1000)
})
onUnmounted(() => window.clearInterval(timer))

watch([file, format], () => {
  uploadedFile.value = null
  uploadKey = undefined
})
watch(format, () => { file.value = null })
watch([file, format, sourceId, dataScope], () => {
  preview.value = null
  task.value = null
  pendingPreview = undefined
  pendingTask = undefined
})

function selectFile(event: Event) {
  file.value = (event.target as HTMLInputElement).files?.item(0) ?? null
}

async function createPreview() {
  const selectedFile = file.value
  const selectedSource = source.value
  if (!selectedFile || !selectedSource) return
  preview.value = null
  task.value = null
  const result = await runPreview(async (key) => {
    if (selectedFile.size === 0 || selectedFile.size > 20 * 1024 * 1024) throw new Error('文件大小须大于 0，且不超过 20 MiB。')
    if (!selectedFile.name.toLowerCase().endsWith('.' + format.value)) throw new Error('文件扩展名与所选格式不一致。')
    let uploaded = uploadedFile.value
    if (!uploaded || Date.parse(uploaded.expires_at) <= Date.now()) {
      if (uploaded) uploadKey = undefined
      const response = await uploadImportFile({
        file: selectedFile,
        declaredFormat: format.value,
        idempotencyKey: uploadKey ??= generateIdempotencyKey('upload'),
      })
      uploaded = expectData(response)
      uploadedFile.value = uploaded
    }
    const signature = [uploaded.file_ref, selectedSource.id, selectedSource.mapping_version, dataScope.value].join('|')
    if (pendingPreview?.signature !== signature) pendingPreview = { signature, key }
    return expectData(await apiClient.POST('/admin/import-previews', {
      params: { header: { 'Idempotency-Key': pendingPreview.key } },
      body: {
        source_id: selectedSource.id, file_ref: uploaded.file_ref,
        mapping_version: selectedSource.mapping_version, data_scope: dataScope.value,
      },
    }))
  })
  now.value = Date.now()
  if (result) {
    preview.value = result
    pendingPreview = undefined
  }
}

async function createTask() {
  const current = preview.value
  const stored = uploadedFile.value
  if (!current || !stored || task.value) return
  const result = await runTask(async (key) => {
    if (Date.parse(current.expires_at) <= Date.now()) throw new Error('预览已过期，请重新生成预览。')
    const signature = current.preview_id + ':' + batchSize.value
    if (pendingTask?.signature !== signature) pendingTask = { signature, key }
    return expectData(await apiClient.POST('/admin/collection-tasks', {
      params: { header: { 'Idempotency-Key': pendingTask.key } },
      body: {
        source_id: current.source_id,
        scope: { file_ref: stored.file_ref },
        batch_size: batchSize.value,
        data_scope: dataScope.value,
        preview_id: current.preview_id,
        mapping_version: current.mapping_version,
      },
    }))
  })
  if (result) {
    task.value = result
    pendingTask = undefined
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <h1>离线导入</h1>
      <p>上传 UTF-8 JSONL 或文本型 PDF，确认最多 20 条预览记录后创建采集任务。</p>
    </header>
    <form class="console-card console-form" @submit.prevent="createPreview">
      <h2>上传与预览</h2>
      <p v-if="sourceError" class="console-error" role="alert">{{ sourceError }}</p>
      <div class="console-grid">
        <label>已启用的文件来源
          <select v-model="sourceId" required :disabled="busy || loadingSources">
            <option value="" disabled>选择来源</option>
            <option v-for="item in fileSources" :key="item.id" :value="item.id">{{ item.name }} · {{ item.mapping_version }}</option>
          </select>
        </label>
        <label>文件格式
          <select v-model="format" :disabled="busy"><option value="jsonl">JSONL</option><option value="pdf">文本型 PDF</option></select>
        </label>
        <label>导入文件（≤ 20 MiB）
          <input :key="format" type="file" :accept="format === 'jsonl' ? '.jsonl' : '.pdf,application/pdf'" :disabled="busy" required @change="selectFile">
        </label>
        <label>数据范围
          <select v-model="dataScope" :disabled="busy"><option value="real">真实数据</option><option value="simulated">模拟数据</option></select>
        </label>
      </div>
      <div class="console-actions">
        <button :disabled="busy || !file || !source">生成预览</button>
        <button v-if="sourceCursor" type="button" class="console-secondary" :disabled="busy || loadingSources" @click="sources.more">加载更多来源</button>
        <RouterLink v-if="!loadingSources && !fileSources.length" :to="{ name: 'console-admin-sources' }">登记或启用文件来源</RouterLink>
      </div>
      <p v-if="previewing" role="status">正在上传或生成预览…</p>
      <p v-else-if="previewError" class="console-error" role="alert">{{ previewError }}</p>
    </form>

    <form v-if="preview" class="console-card console-form" @submit.prevent="createTask">
      <h2>核对导入预览</h2>
      <p>
        {{ source?.name }} · {{ preview.format.toUpperCase() }} · 映射 {{ preview.mapping_version }} ·
        预计 {{ preview.estimated_records ?? '未知' }} 条，错误行 {{ preview.invalid_rows }} 条
      </p>
      <p v-if="!task && previewSeconds" class="console-notice">预览 30 分钟内有效，剩余 {{ countdown }}（{{ showDate(preview.expires_at) }} 到期）。</p>
      <p v-else-if="!task" class="console-error" role="status">预览已过期，请重新生成。</p>
      <div v-if="preview.sample_rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>位置</th><th>映射标题</th><th>判定</th><th>问题</th></tr></thead>
          <tbody>
            <tr v-for="row in preview.sample_rows" :key="row.locator">
              <td>{{ row.locator }}</td><td>{{ row.mapped_fields?.title ?? '—' }}</td>
              <td>{{ { ready: '可导入', quarantine: '待隔离', out_of_scope: '超出范围' }[row.disposition] }}</td>
              <td><ul v-if="row.issues.length"><li v-for="(issue, index) in row.issues" :key="index">{{ issue.code }} · {{ issue.message }}</li></ul><span v-else>—</span></td>
            </tr>
          </tbody>
        </table>
      </div>
      <label v-if="!task">处理批次大小<input v-model.number="batchSize" type="number" min="1" max="1000" required :disabled="busy"></label>
      <div class="console-actions">
        <button v-if="!task" :disabled="busy || !previewSeconds">确认并创建任务</button>
        <RouterLink v-else :to="{ name: 'console-admin-tasks', query: { task_id: task.id } }">查看已创建任务</RouterLink>
      </div>
      <p v-if="taskError && !task" class="console-error" role="alert">{{ taskError }}</p>
      <p v-if="task" class="console-notice" role="status">采集任务已创建，预览已使用。</p>
    </form>
  </section>
</template>
