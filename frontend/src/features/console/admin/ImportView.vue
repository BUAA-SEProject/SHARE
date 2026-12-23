<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { apiClient, generateIdempotencyKey, uploadImportFile, type DeclaredImportFormat } from '../../../api/client'
import { expectData, useMutation } from '../console-api'
import { showDate, useAdminPage, type Schemas } from './admin-data'
import PipelineStepper from './PipelineStepper.vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'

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

function downloadJsonlTemplate() {
  const sample = JSON.stringify({
    source_record_key: 'demo-paper-001',
    type: 'paper',
    title: 'Example Open Research Paper Title',
    statistical_year: 2025,
    date_precision: 'year',
    source_url: 'https://openalex.org/W0000000001',
    authors_raw: ['Zhang Mingyuan', 'Li Zihan'],
    organizations_raw: ['Beihang University'],
    keywords: ['open science', 'knowledge graph'],
    type_details: {
      type: 'paper',
      paper_kind: 'article',
      doi: '10.1000/share.example.2025.001',
      venue: 'Journal of Software',
    },
  })
  const blob = new Blob([`${sample}\n`], { type: 'application/x-ndjson;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = 'share-import-template.jsonl'
  a.click()
  URL.revokeObjectURL(url)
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
    <PipelineStepper active="import" />
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-1.5">
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">离线导入</h1>
        <InfoTip text="上传 UTF-8 JSONL 或文本型 PDF，确认最多 20 条预览记录后创建采集任务。" />
      </div>
      <div class="console-actions">
        <button type="button" class="btn-secondary" @click="downloadJsonlTemplate">下载 JSONL 示例模板</button>
        <RouterLink class="btn-secondary" :to="{ name: 'console-admin-tasks' }">查看采集任务</RouterLink>
      </div>
    </header>
    <form class="console-card console-form" @submit.prevent="createPreview">
      <h2 class="m-0 text-[15px] font-semibold text-ink">上传与预览</h2>
      <p v-if="sourceError" class="console-error" role="alert">{{ sourceError }}</p>
      <div class="console-grid console-grid--3">
        <label>已启用的文件来源
          <select v-model="sourceId" class="field-select" required :disabled="busy || loadingSources">
            <option value="" disabled>选择来源</option>
            <option v-for="item in fileSources" :key="item.id" :value="item.id">{{ item.name }} · {{ item.mapping_version }}</option>
          </select>
        </label>
        <label>文件格式
          <select v-model="format" class="field-select" :disabled="busy"><option value="jsonl">JSONL</option><option value="pdf">文本型 PDF</option></select>
        </label>
        <label>数据范围
          <select v-model="dataScope" class="field-select" :disabled="busy"><option value="real">真实数据</option><option value="simulated">模拟数据</option></select>
        </label>
      </div>
      <label class="import-dropzone">
        <span>导入文件（≤ 20 MiB，{{ format === 'jsonl' ? '.jsonl UTF-8 文本' : '.pdf 文本型文档' }}）</span>
        <input :key="format" type="file" :accept="format === 'jsonl' ? '.jsonl' : '.pdf,application/pdf'" :disabled="busy" required @change="selectFile">
        <small v-if="file" class="console-muted">已选择：{{ file.name }}（{{ (file.size / 1024).toFixed(1) }} KiB）</small>
      </label>
      <div class="console-actions">
        <button :disabled="busy || !file || !source">生成预览</button>
        <button v-if="sourceCursor" type="button" class="console-secondary" :disabled="busy || loadingSources" @click="sources.more">加载更多来源</button>
        <RouterLink v-if="!loadingSources && !fileSources.length" class="console-secondary" :to="{ name: 'console-admin-sources' }">登记或启用文件来源</RouterLink>
      </div>
      <p v-if="previewing" role="status" class="console-muted">正在上传或生成预览…</p>
      <p v-else-if="previewError" class="console-error" role="alert">{{ previewError }}</p>
      <details>
        <summary>查看 JSONL 导入字段规范</summary>
        <p class="console-muted" style="margin-top: 0.45rem">
          每行一条合法 JSON 对象，须包含 <code>source_record_key</code>、<code>type</code>（<code>paper</code>/<code>patent</code>/<code>project</code>/<code>award</code>）、<code>title</code>、<code>source_url</code>（HTTPS）及对应的 <code>type_details</code>。可点击右上角按钮直接下载标准示例文件。
        </p>
      </details>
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
              <td><span class="console-badge" :class="row.disposition === 'ready' ? 'console-badge--success' : 'console-badge--warning'">{{ { ready: '可导入', quarantine: '待隔离', out_of_scope: '超出范围' }[row.disposition] }}</span></td>
              <td><ul v-if="row.issues.length"><li v-for="(issue, index) in row.issues" :key="index">{{ issue.code }} · {{ issue.message }}</li></ul><span v-else>—</span></td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-if="!task" class="console-filter-bar">
        <label>处理批次大小<input v-model.number="batchSize" type="number" min="1" max="1000" required :disabled="busy"></label>
        <div class="console-actions">
          <button :disabled="busy || !previewSeconds">确认并创建任务</button>
        </div>
      </div>
      <div v-else class="console-actions">
        <RouterLink class="console-primary" :to="{ name: 'console-admin-tasks', query: { task_id: task.id } }">查看已创建任务</RouterLink>
      </div>
      <p v-if="taskError && !task" class="console-error" role="alert">{{ taskError }}</p>
      <p v-if="task" class="console-notice" role="status">采集任务已创建，预览已使用。</p>
    </form>
  </section>
</template>

<style scoped>
.import-dropzone {
  padding: 14px 16px;
  border: 1px dashed #cbd3ce;
  border-radius: 8px;
  background: #f7f8f7;
}
.import-dropzone input[type="file"] {
  margin-top: 6px;
  padding: 5px 8px;
  background: #ffffff;
  border: 1px solid #cbd3ce;
  border-radius: 6px;
  color: var(--console-muted);
}
.import-dropzone input[type="file"]::file-selector-button {
  margin-right: 10px;
  height: 28px;
  padding: 0 10px;
  border: 1px solid #cbd3ce;
  border-radius: 6px;
  background: #ffffff;
  color: #111816;
  font: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
}
.import-dropzone input[type="file"]::file-selector-button:hover {
  background: #f1f3f2;
  border-color: #aeb8b3;
}
</style>
