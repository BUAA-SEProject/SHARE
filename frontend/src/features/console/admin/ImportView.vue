<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { ArrowRight, CheckCircle2, Download, FileUp, Sparkles, Upload } from '@lucide/vue'
import { apiClient, generateIdempotencyKey, uploadImportFile, type DeclaredImportFormat } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { useAdminPage, uuidPattern, type Schemas } from './admin-data'
import { extractAwardsWithAi, type AiExtractAwardsResponse } from './admin-ai'
import InfoTip from '../../../shared/ui/InfoTip.vue'

type Source = Schemas['Resp_DataSource']
type Preview = Schemas['Resp_ImportPreview']
type Task = Schemas['Resp_CollectionTask']

const route = useRoute()
const activeTab = ref<'file' | 'ai'>('file')

const sources = useAdminPage<Source>(async (cursor) =>
  expectData(
    await apiClient.GET('/admin/sources', {
      params: { query: { cursor, page_size: 50 } },
    }),
  ),
)
const { rows: sourceRows, pending: loadingSources, error: sourceError } = sources
const extraFileSource = ref<Source | null>(null)
const fileSources = computed(() => {
  const list = sourceRows.value.filter((source) => source.kind === 'file' && source.status === 'enabled')
  if (extraFileSource.value && extraFileSource.value.kind === 'file' && !list.some((s) => s.id === extraFileSource.value?.id)) {
    return [extraFileSource.value, ...list]
  }
  return list
})
const sourceId = ref('')
const source = computed(() => fileSources.value.find((item) => item.id === sourceId.value))
const format = ref<DeclaredImportFormat>('jsonl')
const file = ref<File | null>(null)
const batchSize = ref(100)
const now = ref(Date.now())
const uploadedFile = ref<Schemas['Resp_StoredImportFile'] | null>(null)
const preview = ref<Preview | null>(null)
const task = ref<Task | null>(null)

const { pending: previewing, error: previewError, runWrite: runPreview } = useMutation()
const { pending: creating, error: taskError, runWrite: runTask } = useMutation()
const { pending: extracting, error: extractError, run: runExtract } = useRequest()
const busy = computed(() => previewing.value || creating.value)

// AI Award Extraction Workspace (generic defaults, no hardcoded regional data)
const aiForm = reactive({
  awardSystem: '',
  awardYear: null as number | null,
  announcementUrl: '',
  rawText: '',
})
const aiResult = ref<AiExtractAwardsResponse | null>(null)
const aiImporting = ref(false)
const aiImportError = ref('')

const SAMPLE_AWARD_ANNOUNCEMENT = `2025年度科技奖励正式授奖名单（示例）
1. 编号：2025-Z-1-003｜面向空天地一体化网络的高可靠智能计算理论与方法｜自然科学奖｜一等奖｜主要完成人：王自强、李明哲、陈思远｜主要完成单位：北京航空航天大学、清华大学
2. 编号：2025-J-1-012｜复杂装备精密制造数字孪生关键技术及工业应用｜科学技术进步奖｜一等奖｜主要完成人：张大义、赵宇航、孙赫｜主要完成单位：北京航空航天大学、北京理工大学
3. 编号：2025-F-2-008｜超低时延光通信芯片与智能光交换系统｜技术发明奖｜二等奖｜主要完成人：周明轩、刘晓峰｜主要完成单位：北京邮电大学、北京大学`

function fillSampleAnnouncement() {
  aiForm.awardSystem = '北京市科学技术奖'
  aiForm.awardYear = 2025
  aiForm.announcementUrl = 'https://kw.beijing.gov.cn/art/2025/11/18/art_736_710001.html'
  aiForm.rawText = SAMPLE_AWARD_ANNOUNCEMENT
}

async function runAiExtraction() {
  aiResult.value = null
  aiImportError.value = ''
  const res = await runExtract(() =>
    extractAwardsWithAi({
      raw_text: aiForm.rawText.trim(),
      announcement_url: aiForm.announcementUrl.trim(),
      award_system: aiForm.awardSystem.trim() || undefined,
      award_year: aiForm.awardYear && Number.isInteger(aiForm.awardYear) ? aiForm.awardYear : undefined,
      source_code: 'haidian_public_files',
    }),
  )
  if (res) aiResult.value = res
}

// Single-click AI -> Upload -> Preview -> Create Task flow (no duplicate preview tables)
async function commitAiExtractedRecords() {
  const res = aiResult.value
  const selectedSource = source.value
  if (!res || !res.jsonl.trim() || !selectedSource) {
    aiImportError.value = '请先选择已启用的离线文件数据源，并确保存在通过校验的记录。'
    return
  }
  aiImporting.value = true
  aiImportError.value = ''
  task.value = null
  try {
    const generated = new File(
      [`${res.jsonl.trim()}\n`],
      `ai-awards-${aiForm.awardYear || 'extracted'}.jsonl`,
      { type: 'application/x-ndjson' },
    )
    const uploadResp = await uploadImportFile({
      file: generated,
      declaredFormat: 'jsonl',
      idempotencyKey: generateIdempotencyKey('ai-upload'),
    })
    const uploaded = expectData(uploadResp)
    const prevResp = expectData(
      await apiClient.POST('/admin/import-previews', {
        params: { header: { 'Idempotency-Key': generateIdempotencyKey('ai-prev') } },
        body: {
          source_id: selectedSource.id,
          file_ref: uploaded.file_ref,
          mapping_version: selectedSource.mapping_version,
          data_scope: 'real',
        },
      }),
    )
    const createdTask = expectData(
      await apiClient.POST('/admin/collection-tasks', {
        params: { header: { 'Idempotency-Key': generateIdempotencyKey('ai-task') } },
        body: {
          source_id: prevResp.source_id,
          scope: { file_ref: uploaded.file_ref },
          batch_size: batchSize.value,
          data_scope: 'real',
          preview_id: prevResp.preview_id,
          mapping_version: prevResp.mapping_version,
        },
      }),
    )
    task.value = createdTask
  } catch (err) {
    aiImportError.value = err instanceof Error ? err.message : '一键入库失败，请检查文件来源状态后重试。'
  } finally {
    aiImporting.value = false
  }
}

const previewSeconds = computed(() => {
  const expiresAt = preview.value ? Date.parse(preview.value.expires_at) : 0
  return Math.max(0, Math.ceil((expiresAt - now.value) / 1000))
})
const countdown = computed(() => {
  const minutes = Math.floor(previewSeconds.value / 60)
  const seconds = String(previewSeconds.value % 60).padStart(2, '0')
  return `${minutes}:${seconds}`
})
let timer: number | undefined
let uploadKey: string | undefined
let pendingPreview: { signature: string; key: string } | undefined
let pendingTask: { signature: string; key: string } | undefined

onMounted(async () => {
  await sources.reload(undefined)
  const initialSource = typeof route.query.source_id === 'string' ? route.query.source_id : ''
  if (initialSource && new RegExp(`^${uuidPattern}$`).test(initialSource)) {
    if (!fileSources.value.some((s) => s.id === initialSource)) {
      const exact = await apiClient.GET('/admin/sources/{source_id}', {
        params: { path: { source_id: initialSource } },
      })
      if (exact.data) extraFileSource.value = exact.data
    }
    sourceId.value = initialSource
  } else if (!sourceId.value && fileSources.value.length) {
    sourceId.value = fileSources.value[0].id
  }
  timer = window.setInterval(() => {
    now.value = Date.now()
  }, 1000)
})
onUnmounted(() => window.clearInterval(timer))

watch([file, format], () => {
  uploadedFile.value = null
  uploadKey = undefined
})
watch(format, () => {
  file.value = null
})
watch([file, format, sourceId], () => {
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
    kind: 'award',
    source: 'haidian_public_files',
    source_record_id: '2025:科学技术进步奖:2025-J-1-001',
    source_url: 'https://www.most.gov.cn/cxfw/kjjlcx/kjjl2025/example.html',
    title: '示例国家级科学技术进步奖项目名称',
    data_scope: 'real',
    source_fields: {
      award_system: '国家科学技术奖',
      award_year: 2025,
      award_category: '国家科学技术进步奖',
      grade: '一等奖',
      official_entry_id: '2025-J-1-001',
      issuer: '中华人民共和国国务院',
      announcement_url: 'https://www.most.gov.cn/cxfw/kjjlcx/kjjl2025/example.html',
      release_status: 'official',
      recipients: ['张明远', '李子涵'],
      completing_organizations: ['北京航空航天大学', '清华大学'],
    },
  })
  const blob = new Blob([`${sample}\n`], { type: 'application/x-ndjson;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = 'share-award-template.jsonl'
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
    if (selectedFile.size === 0 || selectedFile.size > 20 * 1024 * 1024) {
      throw new Error('文件大小须大于 0，且不超过 20 MiB。')
    }
    if (!selectedFile.name.toLowerCase().endsWith('.' + format.value)) {
      throw new Error('文件扩展名与所选格式不一致。')
    }
    let uploaded = uploadedFile.value
    if (!uploaded || Date.parse(uploaded.expires_at) <= Date.now()) {
      if (uploaded) uploadKey = undefined
      const response = await uploadImportFile({
        file: selectedFile,
        declaredFormat: format.value,
        idempotencyKey: (uploadKey ??= generateIdempotencyKey('upload')),
      })
      uploaded = expectData(response)
      uploadedFile.value = uploaded
    }
    const signature = [uploaded.file_ref, selectedSource.id, selectedSource.mapping_version, 'real'].join('|')
    if (pendingPreview?.signature !== signature) pendingPreview = { signature, key }
    return expectData(
      await apiClient.POST('/admin/import-previews', {
        params: { header: { 'Idempotency-Key': pendingPreview.key } },
        body: {
          source_id: selectedSource.id,
          file_ref: uploaded.file_ref,
          mapping_version: selectedSource.mapping_version,
          data_scope: 'real',
        },
      }),
    )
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
    const signature = `${current.preview_id}:${batchSize.value}`
    if (pendingTask?.signature !== signature) pendingTask = { signature, key }
    return expectData(
      await apiClient.POST('/admin/collection-tasks', {
        params: { header: { 'Idempotency-Key': pendingTask.key } },
        body: {
          source_id: current.source_id,
          scope: { file_ref: stored.file_ref },
          batch_size: batchSize.value,
          data_scope: 'real',
          preview_id: current.preview_id,
          mapping_version: current.mapping_version,
        },
      }),
    )
  })
  if (result) {
    task.value = result
    pendingTask = undefined
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <FileUp class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">离线导入与 AI 解析</h1>
        <InfoTip text="支持直接上传标准 JSONL / PDF 文件批量导入，或粘贴官方获奖公告原文由 AI 提取并校验后一键入库。" />
      </div>
      <div class="console-actions">
        <button type="button" class="btn-secondary" @click="downloadJsonlTemplate">
          <Download class="h-3.5 w-3.5" />
          <span>下载 JSONL 模板</span>
        </button>
        <RouterLink class="btn-secondary" :to="{ name: 'console-admin-tasks' }">查看采集任务</RouterLink>
      </div>
    </header>

    <!-- Clean Mode Switcher + Shared Target Source -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="inline-flex rounded-[var(--radius-md)] border border-hairline bg-surface p-1">
        <button
          type="button"
          :class="[
            'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors',
            activeTab === 'file' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink',
          ]"
          @click="activeTab = 'file'"
        >
          <Upload class="h-3.5 w-3.5" />
          <span>文件批量导入</span>
        </button>
        <button
          type="button"
          :class="[
            'inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors',
            activeTab === 'ai' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink',
          ]"
          @click="activeTab = 'ai'"
        >
          <Sparkles class="h-3.5 w-3.5" />
          <span>AI 公告智能提取</span>
        </button>
      </div>

      <label class="flex items-center gap-2 text-[12.5px] text-ink-secondary">
        <span class="shrink-0">目标文件来源</span>
        <select v-model="sourceId" class="field-select min-w-[210px]" :disabled="busy || aiImporting || loadingSources">
          <option value="" disabled>选择已启用的文件来源</option>
          <option v-for="item in fileSources" :key="item.id" :value="item.id">{{ item.name }}</option>
        </select>
      </label>
    </div>

    <p v-if="sourceError" class="console-error" role="alert">{{ sourceError }}</p>

    <!-- Created Task Success Banner -->
    <div v-if="task" class="console-notice flex flex-wrap items-center justify-between gap-3" role="status">
      <span>入库任务已创建，后台正在执行清洗与发布同步。</span>
      <RouterLink class="btn-primary btn-sm" :to="{ name: 'console-admin-tasks', query: { task_id: task.id } }">
        <span>查看实时监控</span>
        <ArrowRight class="h-3.5 w-3.5" />
      </RouterLink>
    </div>

    <!-- Tab 1: File Upload Wizard -->
    <template v-if="activeTab === 'file'">
      <form class="console-card console-form" @submit.prevent="createPreview">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="m-0 text-[15px] font-semibold text-ink">第一步：选择文件并执行系统预检</h2>
          <label class="flex items-center gap-2 text-[12.5px] text-ink-secondary">
            <span>文件格式</span>
            <select v-model="format" class="field-select" :disabled="busy">
              <option value="jsonl">JSONL（结构化数据）</option>
              <option value="pdf">文本型 PDF（官方公报）</option>
            </select>
          </label>
        </div>

        <label class="import-dropzone">
          <span>选择导入文件（≤ 20 MiB，{{ format === 'jsonl' ? '.jsonl UTF-8 文本' : '.pdf 文本型文档' }}）</span>
          <input :key="format" type="file" :accept="format === 'jsonl' ? '.jsonl' : '.pdf,application/pdf'" :disabled="busy" @change="selectFile" />
          <small v-if="file" class="console-muted">已选择：{{ file.name }}（{{ (file.size / 1024).toFixed(1) }} KiB）</small>
        </label>

        <div class="console-actions">
          <button class="btn-primary" :disabled="busy || !file || !source">
            {{ previewing ? '正在上传并预检…' : '上传并预检' }}
          </button>
          <RouterLink v-if="!loadingSources && !fileSources.length" class="btn-secondary" :to="{ name: 'console-admin-sources' }">
            前往登记文件来源
          </RouterLink>
        </div>
        <p v-if="previewError" class="console-error" role="alert">{{ previewError }}</p>
      </form>

      <form v-if="preview" class="console-card console-form" @submit.prevent="createTask">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="m-0 text-[15px] font-semibold text-ink">第二步：核对预检结果并确认入库</h2>
          <span v-if="!task && previewSeconds" class="console-badge console-badge--info tabular-nums">
            预览剩余有效 {{ countdown }}
          </span>
          <span v-else-if="!task" class="console-badge console-badge--danger">预览已过期</span>
        </div>
        <p class="m-0 text-[13px] text-ink-secondary">
          来源 <strong class="text-ink">{{ source?.name }}</strong> ·
          格式 {{ preview.format.toUpperCase() }} ·
          预计 <strong class="text-brand">{{ preview.estimated_records ?? '未知' }}</strong> 条 ·
          异常行 <strong :class="preview.invalid_rows > 0 ? 'text-sem-danger' : 'text-ink'">{{ preview.invalid_rows }}</strong> 条
        </p>
        <div v-if="preview.sample_rows.length" class="console-table-wrap">
          <table class="console-table">
            <thead>
              <tr>
                <th>位置</th>
                <th>题名</th>
                <th>校验结果</th>
                <th>说明</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in preview.sample_rows" :key="row.locator">
                <td>{{ row.locator }}</td>
                <td>{{ row.mapped_fields?.title ?? '—' }}</td>
                <td>
                  <span class="console-badge" :class="row.disposition === 'ready' ? 'console-badge--success' : 'console-badge--warning'">
                    {{ { ready: '校验通过', quarantine: '待隔离', out_of_scope: '超出范围' }[row.disposition] }}
                  </span>
                </td>
                <td>
                  <ul v-if="row.issues.length" class="m-0 pl-4 text-[12px]">
                    <li v-for="(issue, idx) in row.issues" :key="idx">{{ issue.message }}</li>
                  </ul>
                  <span v-else>—</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-if="!task" class="console-actions">
          <button class="btn-primary" :disabled="busy || !previewSeconds">
            <CheckCircle2 class="h-3.5 w-3.5" />
            <span>{{ creating ? '创建任务中…' : '确认并提交入库' }}</span>
          </button>
        </div>
        <p v-if="taskError && !task" class="console-error" role="alert">{{ taskError }}</p>
      </form>
    </template>

    <!-- Tab 2: AI Award Announcement Extraction -->
    <template v-else>
      <section class="console-card console-stack">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Sparkles class="h-4 w-4 text-brand" />
            <h2 class="m-0 text-[15px] font-semibold text-ink">AI 获奖公告智能提取</h2>
            <InfoTip text="粘贴任意官方获奖名单原文，AI 提取后经系统规则逐条校验（缺失正式授奖状态或年份的记录不会直接放行），确认后一键入库。" />
          </div>
          <button type="button" class="btn-secondary btn-sm" :disabled="extracting" @click="fillSampleAnnouncement">
            填入演示样例
          </button>
        </div>

        <form class="console-form" @submit.prevent="runAiExtraction">
          <div class="console-grid console-grid--3">
            <label>
              奖励体系（选填，留空由 AI 自动识别）
              <input v-model.trim="aiForm.awardSystem" class="field-input" maxlength="200" placeholder="如：国家科学技术奖 / 省部级科技奖" />
            </label>
            <label>
              获奖年度（选填，留空由 AI 自动识别）
              <input v-model.number="aiForm.awardYear" class="field-input tabular-nums" type="number" min="1950" max="2100" placeholder="如：2025" />
            </label>
            <label>
              官方公告 HTTPS 链接
              <input v-model.trim="aiForm.announcementUrl" class="field-input" type="url" required placeholder="https://www.most.gov.cn/..." />
            </label>
          </div>
          <label>
            官方获奖公告原文（支持表格复制、编号列表或段落文本）
            <textarea
              v-model="aiForm.rawText"
              class="field-textarea text-[13px]"
              rows="5"
              required
              placeholder="粘贴科技部、教育部、省市科委或学会官方正式授奖名单文本…"
            />
          </label>
          <div class="console-actions">
            <button class="btn-primary" :disabled="extracting || !aiForm.rawText.trim() || !aiForm.announcementUrl.trim()">
              <Sparkles class="h-3.5 w-3.5" />
              <span>{{ extracting ? '正在解析与规则校验…' : '解析并校验获奖记录' }}</span>
            </button>
          </div>
          <p v-if="extractError" class="console-error" role="alert">{{ extractError }}</p>
        </form>

        <div v-if="aiResult" class="space-y-3 border-t border-hairline pt-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2 text-[13px]">
              <span class="tag" :class="aiResult.used_llm ? 'tag-success' : 'tag-info'">
                {{ aiResult.used_llm ? `AI 模型：${aiResult.model ?? 'LLM'}` : '本地规则引擎' }}
              </span>
              <span class="tabular-nums text-ink-secondary">
                共提取 <strong class="text-ink">{{ aiResult.total }}</strong> 条 ·
                通过校验可入库 <strong class="text-brand">{{ aiResult.ready_count }}</strong> 条
              </span>
            </div>
            <button
              v-if="aiResult.ready_count > 0 && aiResult.jsonl.trim()"
              type="button"
              class="btn-primary"
              :disabled="aiImporting || !source"
              @click="commitAiExtractedRecords"
            >
              <CheckCircle2 class="h-3.5 w-3.5" />
              <span>{{ aiImporting ? '正在提交入库…' : `确认并一键入库（${aiResult.ready_count} 条）` }}</span>
            </button>
          </div>

          <p v-if="aiResult.notice" class="console-notice m-0" role="status">{{ aiResult.notice }}</p>
          <p v-if="aiImportError" class="console-error m-0" role="alert">{{ aiImportError }}</p>

          <div v-if="aiResult.records.length" class="console-table-wrap">
            <table class="console-table">
              <thead>
                <tr>
                  <th>#</th>
                  <th>项目题名</th>
                  <th>类别 / 等级 / 年度</th>
                  <th>获奖人</th>
                  <th>完成单位</th>
                  <th>系统校验</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="rec in aiResult.records" :key="rec.index">
                  <td class="tabular-nums">{{ rec.index }}</td>
                  <td><strong>{{ rec.title }}</strong></td>
                  <td>
                    {{ rec.category }}<span v-if="rec.grade"> · {{ rec.grade }}</span>
                    <span class="text-ink-muted"> · {{ rec.award_year ?? '年份待确认' }}</span>
                  </td>
                  <td>{{ rec.recipients.join('、') || '—' }}</td>
                  <td>{{ rec.completing_organizations.join('、') || '—' }}</td>
                  <td>
                    <span
                      class="console-badge"
                      :class="rec.status === 'ready' ? 'console-badge--success' : rec.status === 'needs_review' ? 'console-badge--warning' : 'console-badge--danger'"
                    >
                      {{ rec.status === 'ready' ? '校验通过' : rec.status === 'needs_review' ? '待人工确认' : '字段缺失' }}
                    </span>
                    <div v-if="rec.issues.length" class="mt-1 text-[11.5px] text-sem-danger">
                      {{ rec.issues.join('；') }}
                    </div>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </section>
    </template>
  </section>
</template>

<style scoped>
.import-dropzone {
  padding: 16px 18px;
  border: 1px dashed #cbd3ce;
  border-radius: 8px;
  background: #f7f8f7;
}
.import-dropzone input[type="file"] {
  margin-top: 8px;
  padding: 5px 8px;
  background: #ffffff;
  border: 1px solid #cbd3ce;
  border-radius: 6px;
  color: var(--console-muted);
}
</style>
