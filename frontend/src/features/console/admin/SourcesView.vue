<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { Database, Pencil, Play, Plus, RefreshCw, SlidersHorizontal, Upload } from '@lucide/vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation } from '../console-api'
import { showDate, splitEntries, useAdminPage, type Schemas } from './admin-data'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'

type Source = Schemas['Resp_DataSource']
type SourceSpec = Schemas['SourceSpec']
type SourceStatus = 'enabled' | 'disabled' | 'blocked'

interface SourcePreset {
  key: string
  label: string
  name: string
  kind: SourceSpec['kind']
  types: SourceSpec['allowed_types']
  entrypoints: string
  hosts: string
  useBasis: string
  credentialRef: string
  mapping: string
  perMinute: number
  perDay: number
  timeout: number
  reason: string
}

const sourcePresets: SourcePreset[] = [
  {
    key: 'openalex_works',
    label: 'OpenAlex 论文 API',
    name: 'OpenAlex 学术论文库',
    kind: 'api',
    types: ['paper'],
    entrypoints: 'https://api.openalex.org/works',
    hosts: 'api.openalex.org',
    useBasis: 'OpenAlex CC0 公开学术论文元数据 API',
    credentialRef: 'env:OPENALEX_API_KEY',
    mapping: 'v1',
    perMinute: 60,
    perDay: 10000,
    timeout: 30,
    reason: '登记 OpenAlex 学术论文在线数据源',
  },
  {
    key: 'openalex_awards',
    label: 'OpenAlex 科研项目 API',
    name: 'OpenAlex 科研项目库',
    kind: 'api',
    types: ['project'],
    entrypoints: 'https://api.openalex.org/awards',
    hosts: 'api.openalex.org',
    useBasis: 'OpenAlex CC0 公开科研资助项目元数据 API',
    credentialRef: 'env:OPENALEX_API_KEY',
    mapping: 'v1',
    perMinute: 60,
    perDay: 10000,
    timeout: 30,
    reason: '登记 OpenAlex 科研项目在线数据源',
  },
  {
    key: 'lens_patents',
    label: 'The Lens 专利 API',
    name: 'The Lens 专利数据库',
    kind: 'api',
    types: ['patent'],
    entrypoints: 'https://api.lens.org/patent/search',
    hosts: 'api.lens.org',
    useBasis: 'The Lens 学术研究非商业专利元数据 API',
    credentialRef: 'env:LENS_API_KEY',
    mapping: 'v1',
    perMinute: 9,
    perDay: 1000,
    timeout: 30,
    reason: '登记 The Lens 授权专利在线数据源',
  },
  {
    key: 'official_public_files',
    label: '官方公开文件源',
    name: '官方公开文件导入源',
    kind: 'file',
    types: ['award', 'paper', 'patent', 'project'],
    entrypoints: '',
    hosts: '',
    useBasis: '国家级/省部级/学会官方公开成果公报与标准结构化数据文件导入',
    credentialRef: '',
    mapping: 'v1',
    perMinute: 60,
    perDay: 1000,
    timeout: 30,
    reason: '登记官方公开成果离线文件导入源',
  },
]

const kinds: Record<SourceSpec['kind'], string> = {
  api: '在线 API',
  html: '公开网页',
  file: '离线文件',
  manual_public: '人工公开来源',
}
const workTypes: Record<SourceSpec['allowed_types'][number], string> = {
  paper: '论文',
  patent: '专利',
  project: '项目',
  award: '获奖',
}
const statuses: Record<SourceStatus, string> = {
  enabled: '启用',
  disabled: '停用',
  blocked: '阻断',
}

const formDrawerOpen = ref(false)
const editingSource = ref<Source | null>(null)
const statusDrawerSource = ref<Source | null>(null)
const statusTarget = ref<SourceStatus>('enabled')
const statusReason = ref('')
const feedback = ref('')

const form = reactive({
  name: '',
  kind: 'api' as SourceSpec['kind'],
  types: ['paper'] as SourceSpec['allowed_types'],
  entrypoints: '',
  hosts: '',
  useBasis: '',
  credentialRef: '',
  mapping: 'v1',
  cron: '',
  perMinute: 60,
  perDay: 10000,
  timeout: 30,
  reason: '',
})

function statusBadgeClass(value: string) {
  if (value === 'enabled') return 'console-badge--success'
  if (value === 'blocked') return 'console-badge--danger'
  return 'console-badge--muted'
}

const page = useAdminPage<Source>(async (cursor) =>
  expectData(
    await apiClient.GET('/admin/sources', {
      params: { query: { page_size: 50, cursor } },
    }),
  ),
)
const { rows, nextCursor, pending, error } = page
const { pending: writing, error: writeError, runWrite } = useMutation()

onMounted(() => page.reload(undefined))

function applyPreset(preset: SourcePreset) {
  form.name = preset.name
  form.kind = preset.kind
  form.types = [...preset.types]
  form.entrypoints = preset.entrypoints
  form.hosts = preset.hosts
  form.useBasis = preset.useBasis
  form.credentialRef = preset.credentialRef
  form.mapping = preset.mapping
  form.perMinute = preset.perMinute
  form.perDay = preset.perDay
  form.timeout = preset.timeout
  form.reason = preset.reason
}

function openCreateDrawer() {
  editingSource.value = null
  writeError.value = ''
  form.name = ''
  form.kind = 'api'
  form.types = ['paper']
  form.entrypoints = ''
  form.hosts = ''
  form.useBasis = ''
  form.credentialRef = ''
  form.mapping = 'v1'
  form.cron = ''
  form.perMinute = 60
  form.perDay = 10000
  form.timeout = 30
  form.reason = '登记新数据源'
  formDrawerOpen.value = true
}

function openEditDrawer(source: Source) {
  editingSource.value = source
  writeError.value = ''
  form.name = source.name
  form.kind = source.kind as SourceSpec['kind']
  form.types = [...(source.allowed_types as SourceSpec['allowed_types'])]
  form.entrypoints = source.entrypoints.join('\n')
  form.hosts = source.allowed_hosts.join('\n')
  form.useBasis = source.use_basis
  form.credentialRef = source.credential_ref ?? ''
  form.mapping = source.mapping_version
  const sched = source.schedule as Record<string, unknown> | undefined
  form.cron = typeof sched?.cron === 'string' ? sched.cron : ''
  const budget = source.budget as Record<string, unknown> | undefined
  form.perMinute = Number(budget?.requests_per_minute ?? 60)
  form.perDay = Number(budget?.daily_requests ?? 10000)
  form.timeout = Number(budget?.timeout_seconds ?? 30)
  form.reason = '更新数据源配置'
  formDrawerOpen.value = true
}

function openStatusDrawer(source: Source) {
  statusDrawerSource.value = source
  statusTarget.value = source.status === 'enabled' ? 'disabled' : 'enabled'
  statusReason.value = ''
  writeError.value = ''
}

async function saveSource() {
  feedback.value = ''
  const existing = editingSource.value
  const result = await runWrite(async (key) => {
    if (!form.types.length) throw new Error('请选择至少一种允许采集的成果类型。')
    const entrypoints = splitEntries(form.entrypoints)
    if (
      entrypoints.some((entry) => {
        try {
          const url = new URL(entry)
          return url.protocol !== 'https:' || Boolean(url.username || url.password)
        } catch {
          return true
        }
      })
    ) {
      throw new Error('入口必须是 HTTPS 地址，且不得包含认证信息。')
    }
    const spec: SourceSpec = {
      name: form.name.trim(),
      kind: form.kind,
      allowed_types: form.types,
      entrypoints,
      allowed_hosts: splitEntries(form.hosts),
      use_basis: form.useBasis.trim(),
      credential_ref: form.credentialRef.trim() || null,
      mapping_version: form.mapping.trim() || 'v1',
      schedule: form.cron.trim() ? { cron: form.cron.trim(), timezone: 'Asia/Shanghai' } : null,
      budget: {
        requests_per_minute: form.perMinute,
        daily_requests: form.perDay,
        timeout_seconds: form.timeout,
      },
    }
    return expectData(
      await apiClient.POST('/admin/sources', {
        params: { header: { 'Idempotency-Key': key } },
        body: {
          ...(existing ? { source_id: existing.id } : {}),
          source_spec: spec,
          expected_version: existing?.version ?? 0,
          reason: form.reason.trim() || (existing ? '更新数据源配置' : '登记新数据源'),
        },
      }),
    )
  })
  if (result) {
    formDrawerOpen.value = false
    feedback.value = existing ? `已更新数据源「${result.name}」。` : `已登记数据源「${result.name}」。`
    await page.reload(undefined)
  }
}

async function updateStatus() {
  const source = statusDrawerSource.value
  if (!source) return
  feedback.value = ''
  const result = await runWrite(async (key) =>
    expectData(
      await apiClient.POST('/admin/sources/{source_id}/status', {
        params: { path: { source_id: source.id }, header: { 'Idempotency-Key': key } },
        body: {
          expected_version: source.version,
          source_status: statusTarget.value,
          reason: statusReason.value.trim(),
        },
      }),
    ),
  )
  if (result) {
    statusDrawerSource.value = null
    feedback.value = `「${result.name}」状态已更新为${statuses[statusTarget.value]}。`
    await page.reload(undefined)
  }
}
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <Database class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">数据源管理</h1>
        <InfoTip text="统一登记与维护开放 API、公开网页与离线文件导入来源，配置请求预算并随时启停。" />
      </div>
      <div class="console-actions">
        <button type="button" class="btn-secondary" :disabled="pending" @click="page.reload(undefined)">
          <RefreshCw class="h-3.5 w-3.5" />
          <span>刷新</span>
        </button>
        <button type="button" class="btn-primary" @click="openCreateDrawer">
          <Plus class="h-3.5 w-3.5" />
          <span>登记数据源</span>
        </button>
      </div>
    </header>

    <p v-if="feedback" class="console-notice" role="status">{{ feedback }}</p>

    <section class="console-card console-stack">
      <div class="console-section-heading">
        <h2>已登记数据源</h2>
        <span class="console-badge console-badge--muted">共 {{ rows.length }} 个来源</span>
      </div>
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !rows.length" role="status" class="console-muted">正在加载数据源…</p>
      <div v-else-if="!rows.length" class="console-empty">
        <strong>尚未登记数据源</strong>
        <p class="console-muted">点击右上角“登记数据源”，可一键套用 OpenAlex / The Lens / 文件导入模板。</p>
      </div>
      <div v-if="rows.length" class="console-table-wrap">
        <table class="console-table">
          <thead>
            <tr>
              <th>数据源名称</th>
              <th>接入方式</th>
              <th>覆盖成果</th>
              <th>状态</th>
              <th>最近成功</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="source in rows" :key="source.id">
              <td>
                <div class="font-semibold text-ink">{{ source.name }}</div>
                <div v-if="source.entrypoints.length" class="truncate max-w-[260px] font-mono text-[11px] text-ink-muted">
                  {{ source.entrypoints[0] }}
                </div>
              </td>
              <td>{{ kinds[source.kind as SourceSpec['kind']] ?? source.kind }}</td>
              <td>
                <div class="flex flex-wrap gap-1">
                  <span
                    v-for="t in source.allowed_types"
                    :key="t"
                    class="tag tag-neutral text-[11px]"
                  >
                    {{ workTypes[t as SourceSpec['allowed_types'][number]] ?? t }}
                  </span>
                </div>
              </td>
              <td>
                <span class="console-badge" :class="statusBadgeClass(source.status)">
                  {{ statuses[source.status as SourceStatus] ?? source.status }}
                </span>
              </td>
              <td>{{ showDate(source.last_success_at) }}</td>
              <td>
                <div class="console-actions">
                  <RouterLink
                    v-if="source.status === 'enabled' && (source.kind === 'api' || source.kind === 'html')"
                    class="btn-primary btn-sm"
                    :to="{ name: 'console-admin-tasks', query: { source_id: source.id, create: '1' } }"
                  >
                    <Play class="h-3 w-3" />
                    <span>发起采集</span>
                  </RouterLink>
                  <RouterLink
                    v-else-if="source.status === 'enabled' && source.kind === 'file'"
                    class="btn-primary btn-sm"
                    :to="{ name: 'console-admin-import', query: { source_id: source.id } }"
                  >
                    <Upload class="h-3 w-3" />
                    <span>离线导入</span>
                  </RouterLink>
                  <button type="button" class="btn-secondary btn-sm" :disabled="writing" @click="openEditDrawer(source)">
                    <Pencil class="h-3 w-3" />
                    <span>编辑</span>
                  </button>
                  <button type="button" class="btn-secondary btn-sm" :disabled="writing" @click="openStatusDrawer(source)">
                    <SlidersHorizontal class="h-3 w-3" />
                    <span>启停</span>
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-if="nextCursor">
        <button class="console-secondary" :disabled="pending" @click="page.more">加载更多</button>
      </div>
    </section>

    <!-- Register / Edit Source SlideDrawer -->
    <SlideDrawer
      :open="formDrawerOpen"
      :title="editingSource ? `编辑数据源 · ${editingSource.name}` : '登记新数据源'"
      subtitle="配置数据源取得方式、允许成果类型、合法使用依据与请求限流预算"
      width="lg"
      @close="formDrawerOpen = false"
    >
      <div v-if="!editingSource" class="mb-4 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3">
        <div class="mb-2 text-[12px] font-medium text-ink-secondary">快速套用通用数据源模板：</div>
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="preset in sourcePresets"
            :key="preset.key"
            type="button"
            class="btn-secondary btn-sm"
            @click="applyPreset(preset)"
          >
            {{ preset.label }}
          </button>
        </div>
      </div>

      <form id="source-editor-form" class="console-form" @submit.prevent="saveSource">
        <div class="console-grid">
          <label>
            数据源名称
            <input v-model.trim="form.name" class="field-input" required maxlength="120" placeholder="例如：OpenAlex 学术论文库" />
          </label>
          <label>
            接入方式
            <select v-model="form.kind" class="field-select">
              <option v-for="(label, value) in kinds" :key="value" :value="value">{{ label }}</option>
            </select>
          </label>
        </div>

        <fieldset class="rounded-[var(--radius-sm)] border border-hairline px-3 py-2.5">
          <legend class="px-1 text-[12px] font-medium text-ink-secondary">允许采集的成果类型</legend>
          <div class="flex flex-wrap gap-4 pt-1 text-[13px]">
            <label v-for="(label, value) in workTypes" :key="value" class="inline-flex cursor-pointer items-center gap-1.5">
              <input v-model="form.types" type="checkbox" :value="value" class="accent-brand" />
              <span>{{ label }}</span>
            </label>
          </div>
        </fieldset>

        <template v-if="form.kind !== 'file'">
          <label>
            HTTPS 入口地址（每行一个）
            <textarea v-model="form.entrypoints" class="field-textarea font-mono text-[12px]" rows="2" placeholder="https://api.openalex.org/works" />
          </label>
          <label>
            允许访问主机白名单（每行一个）
            <textarea v-model="form.hosts" class="field-textarea font-mono text-[12px]" rows="2" placeholder="api.openalex.org" />
          </label>
        </template>

        <label>
          公开许可与使用依据
          <textarea v-model.trim="form.useBasis" class="field-textarea" required maxlength="1000" rows="2" placeholder="例如：OpenAlex CC0 公开学术元数据 API" />
        </label>

        <details class="rounded-[var(--radius-sm)] border border-hairline px-3 py-2">
          <summary class="cursor-pointer text-[12.5px] font-medium text-ink-secondary">
            高级配置（凭据引用、定时计划、速率预算与映射版本）
          </summary>
          <div class="mt-3 space-y-3">
            <div class="console-grid">
              <label>
                凭据环境变量引用（不填明文密钥）
                <input v-model.trim="form.credentialRef" class="field-input font-mono text-[12px]" maxlength="120" placeholder="env:OPENALEX_API_KEY" />
              </label>
              <label>
                映射版本
                <input v-model.trim="form.mapping" class="field-input font-mono text-[12px]" required maxlength="32" />
              </label>
            </div>
            <label>
              定时调度 Cron（留空为仅手动触发）
              <input v-model.trim="form.cron" class="field-input font-mono text-[12px]" maxlength="100" placeholder="例如：0 2 * * *" />
            </label>
            <div class="console-grid console-grid--3">
              <label>每分钟请求上限<input v-model.number="form.perMinute" class="field-input tabular-nums" type="number" min="1" max="10000" required /></label>
              <label>每日请求上限<input v-model.number="form.perDay" class="field-input tabular-nums" type="number" min="1" max="1000000" required /></label>
              <label>超时秒数<input v-model.number="form.timeout" class="field-input tabular-nums" type="number" min="1" max="300" required /></label>
            </div>
          </div>
        </details>

        <label>
          操作理由
          <input v-model.trim="form.reason" class="field-input" required maxlength="1000" />
        </label>

        <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
      </form>

      <template #footer>
        <button type="button" class="btn-secondary" :disabled="writing" @click="formDrawerOpen = false">取消</button>
        <button type="submit" form="source-editor-form" class="btn-primary" :disabled="writing">
          {{ writing ? '保存中…' : editingSource ? '保存修改' : '确认登记' }}
        </button>
      </template>
    </SlideDrawer>

    <!-- Status Change SlideDrawer -->
    <SlideDrawer
      :open="Boolean(statusDrawerSource)"
      :title="statusDrawerSource ? `调整来源状态 · ${statusDrawerSource.name}` : '调整来源状态'"
      subtitle="停用或阻断数据源时，后台将请求停止其运行中任务并保留已提交批次"
      width="md"
      @close="statusDrawerSource = null"
    >
      <form v-if="statusDrawerSource" id="source-status-form" class="console-form" @submit.prevent="updateStatus">
        <label>
          目标状态
          <select v-model="statusTarget" class="field-select">
            <option v-for="(label, value) in statuses" :key="value" :value="value">{{ label }}</option>
          </select>
        </label>
        <label>
          操作理由
          <textarea
            v-model.trim="statusReason"
            class="field-textarea"
            required
            maxlength="1000"
            rows="3"
            placeholder="请说明启用、停用或阻断的原因"
          />
        </label>
        <p v-if="statusTarget !== 'enabled'" class="console-warning">
          停用或阻断来源后，关联的运行中任务会收到停止信号，但已提交成果不受影响。
        </p>
        <p v-if="writeError" class="console-error" role="alert">{{ writeError }}</p>
      </form>
      <template #footer>
        <button type="button" class="btn-secondary" :disabled="writing" @click="statusDrawerSource = null">取消</button>
        <button
          type="submit"
          form="source-status-form"
          :class="statusTarget === 'blocked' ? 'btn-danger' : 'btn-primary'"
          :disabled="writing || !statusDrawerSource || statusTarget === statusDrawerSource.status || !statusReason.trim()"
        >
          {{ writing ? '提交中…' : '确认更新状态' }}
        </button>
      </template>
    </SlideDrawer>
  </section>
</template>
