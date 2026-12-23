<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { FileCheck2, RefreshCw, ShieldAlert, X } from '@lucide/vue'
import CopyChip from '../../../shared/ui/CopyChip.vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { showDate, useAdminPage, uuidPattern, type Schemas } from './admin-data'
import { buildPatch, newPatch } from './admin-editors'
import PatchFields from './PatchFields.vue'
import ReviewMaterials from './ReviewMaterials.vue'

type RecordType = 'submission' | 'correction'
type ChangeItem = Schemas['Resp_Submission'] | Schemas['Resp_Correction']
type Privacy = Schemas['Resp_PrivacyRequest']
const states: Record<string, string> = {
  draft: '草稿',
  submitted: '待审核',
  needs_changes: '待修改',
  approved: '已通过',
  rejected: '已驳回',
  withdrawn: '已撤回',
}
const privacyTypes: Record<string, string> = {
  hide_portal: '隐藏门户',
  correct_profile: '更正公开资料',
  other: '其他异议',
}
const session = useConsoleSession()
const recordType = ref<RecordType>('submission')
const status = ref('submitted')
const activeRecordType = ref<RecordType>('submission')
const record = ref<ChangeItem | null>(null)
const decision = ref<'approve' | 'reject' | 'request_changes'>('request_changes')
const reason = ref('')
const notice = ref('')
const self = computed(() => record.value?.submitter_id === session.session?.account.id)
const privacyId = ref('')
const privacy = ref<Privacy | null>(null)
const privacyQueue = ref<Schemas['Resp_AdminPrivacyRequestPage']['items']>([])
const privacyQueueTotal = ref(0)
const { pending: loadingPrivacyQueue, run: runPrivacyQueue } = useRequest()
const privacyDecision = ref<'approve' | 'reject'>('reject')
const privacyReason = ref('')
const privacyNotice = ref('')
const patchFields = ref([newPatch()])
const needsPatch = computed(
  () => privacy.value?.type === 'correct_profile' && privacyDecision.value === 'approve',
)
const ownPortal = computed(() =>
  session.session?.active_bindings.some((binding) => binding.scholar_id === privacy.value?.scholar_id),
)

const fieldDisplayLabels: Record<string, string> = {
  type: '成果类型',
  title: '成果题名',
  statistical_year: '统计年份',
  date_precision: '日期精度',
  data_scope: '数据范围',
  source_url: '来源链接',
  source_explanation: '来源说明',
  paper_kind: '论文类型',
  doi: 'DOI',
  venue: '发表载体',
  published_on: '发表日期',
  abstract: '摘要',
  open_access_url: '开放获取链接',
  office: '受理局',
  application_number: '申请号',
  patent_kind: '专利类型',
  funder: '资助机构',
  approval_number: '立项编号',
  award_system: '奖项体系',
  award_year: '获奖年份',
  category: '奖励类别',
  grade: '奖励等级',
  keywords: '关键词',
  people: '作者列表',
  organizations: '机构列表',
  topic_ids: '学科领域',
  biography: '个人简介',
  name: '姓名',
}

const enumDisplayLabels: Record<string, string> = {
  paper: '论文',
  patent: '专利',
  project: '项目',
  award: '获奖',
  article: '期刊论文',
  journal: '期刊论文',
  conference: '会议论文',
  preprint: '预印本',
  invention: '发明专利',
  utility_model: '实用新型',
  design: '外观设计',
}

const structuredRows = computed(() => {
  const current = record.value
  if (!current) return []
  const obj = 'target_version' in current ? current.patch : current.achievement_spec
  if (!obj || typeof obj !== 'object') return []
  const out: Array<{ key: string; label: string; value: string }> = []
  const appendEntry = (k: string, v: unknown) => {
    if (v === null || v === undefined || v === '') return
    if (k === 'data_scope' || k === 'date_precision') return
    if (Array.isArray(v)) {
      if (!v.length) return
      const formatted = v
        .map((item) =>
          typeof item === 'string'
            ? item
            : typeof item === 'object' && item !== null && 'name' in item
              ? String((item as Record<string, unknown>).name)
              : JSON.stringify(item),
        )
        .join('、')
      out.push({ key: k, label: fieldDisplayLabels[k] ?? k, value: formatted })
      return
    }
    if (typeof v === 'object') {
      for (const [subK, subV] of Object.entries(v as Record<string, unknown>)) {
        if (subK === 'type') continue
        appendEntry(subK, subV)
      }
      return
    }
    const rawStr = String(v)
    const displayVal =
      k === 'type' || k === 'paper_kind' || k === 'patent_kind'
        ? (enumDisplayLabels[rawStr] ?? rawStr)
        : rawStr
    out.push({ key: k, label: fieldDisplayLabels[k] ?? k, value: displayVal })
  }
  for (const [key, val] of Object.entries(obj)) {
    appendEntry(key, val)
  }
  return out
})

const page = useAdminPage<ChangeItem, { record_type: RecordType; status?: string }>(
  async (cursor, filters) => {
    const result = expectData(
      await apiClient.GET('/change-requests', {
        params: { query: { ...filters, cursor, page_size: 20 } },
      }),
    )
    activeRecordType.value = filters.record_type
    return result
  },
)
const { rows, nextCursor, pending, error } = page
const { pending: opening, error: openError, run } = useRequest()
const { pending: writing, error: writeError, runWrite } = useMutation()
const { pending: openingPrivacy, error: privacyError, run: runPrivacy } = useRequest()
const { pending: writingPrivacy, error: privacyWriteError, runWrite: runPrivacyWrite } = useMutation()

async function loadPrivacyQueue() {
  const res = await runPrivacyQueue(async () =>
    expectData(
      await apiClient.GET('/admin/privacy-requests', {
        params: { query: { status: 'submitted', page_size: 20 } },
      }),
    ),
  )
  if (res) {
    privacyQueue.value = res.items
    privacyQueueTotal.value = res.total
  }
}

async function reload() {
  void loadPrivacyQueue()
  await page.reload({ record_type: recordType.value, status: status.value || undefined })
  if (rows.value.length && (!record.value || !rows.value.some((r) => r.id === record.value?.id))) {
    void openRecord(rows.value[0].id, activeRecordType.value)
  }
}
onMounted(() => void reload())

function recordTitle(item: ChangeItem) {
  if ('achievement_spec' in item) {
    return typeof item.achievement_spec.title === 'string' ? item.achievement_spec.title : item.id
  }
  return item.target_id
}

async function openRecord(id: string, type: RecordType) {
  if (record.value?.id !== id) record.value = null
  const result = await run(async () =>
    expectData(
      await apiClient.GET('/change-requests/{record_type}/{record_id}', {
        params: { path: { record_type: type, record_id: id } },
      }),
    ),
  )
  if (result) {
    record.value = result.record
    reason.value = ''
    notice.value = ''
    decision.value = 'request_changes'
  }
}

async function decide() {
  const current = record.value
  if (!current || self.value || current.status !== 'submitted') return
  const body = { expected_version: current.version, decision: decision.value, reason: reason.value.trim() }
  const result = await runWrite<ChangeItem>(async (key) => {
    const header = { 'Idempotency-Key': key }
    if ('target_version' in current) {
      return expectData(
        await apiClient.POST('/admin/corrections/{correction_id}/decision', {
          params: { path: { correction_id: current.id }, header },
          body: { ...body, target_version: current.target_version },
        }),
      )
    }
    return expectData(
      await apiClient.POST('/admin/submissions/{submission_id}/decision', {
        params: { path: { submission_id: current.id }, header },
        body,
      }),
    )
  })
  if (result) {
    record.value = result
    notice.value = '审核决定已保存。'
    await reload()
  }
}

async function openPrivacy() {
  privacyNotice.value = ''
  if (privacy.value?.id !== privacyId.value) privacy.value = null
  const result = await runPrivacy(async () =>
    expectData(
      await apiClient.GET('/privacy-requests/{privacy_request_id}', {
        params: { path: { privacy_request_id: privacyId.value } },
      }),
    ),
  )
  if (result) {
    privacy.value = result
    privacyDecision.value = 'reject'
    privacyReason.value = ''
    patchFields.value = [newPatch()]
  }
}

async function decidePrivacy() {
  const current = privacy.value
  if (!current || ownPortal.value || current.status !== 'submitted') return
  const result = await runPrivacyWrite(async (key) =>
    expectData(
      await apiClient.POST('/admin/privacy-requests/{privacy_request_id}/decision', {
        params: { path: { privacy_request_id: current.id }, header: { 'Idempotency-Key': key } },
        body: {
          expected_version: current.version,
          decision: privacyDecision.value,
          reason: privacyReason.value.trim(),
          ...(needsPatch.value ? { patch: buildPatch(patchFields.value) } : {}),
        },
      }),
    ),
  )
  if (result) {
    privacy.value = result
    privacyNotice.value = '异议处理决定已保存。'
  }
}
</script>

<template>
  <section class="space-y-5">
    <header class="flex items-center justify-between gap-2 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">变更与隐私</h1>
    </header>

    <!-- Auto-applied Filter Bar -->
    <div class="flex flex-wrap items-end gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-3">
      <label for="changes-type" class="min-w-[150px] space-y-1">
        <span class="text-[12px] font-medium text-ink-secondary">申请类型</span>
        <select id="changes-type" v-model="recordType" name="record_type" class="field-select" @change="reload">
          <option value="submission">成果补录</option>
          <option value="correction">信息更正</option>
        </select>
      </label>
      <label for="changes-status" class="min-w-[140px] space-y-1">
        <span class="text-[12px] font-medium text-ink-secondary">状态</span>
        <select id="changes-status" v-model="status" name="status" class="field-select" @change="reload">
          <option value="">全部状态</option>
          <option v-for="(label, value) in states" :key="value" :value="value">{{ label }}</option>
        </select>
      </label>
    </div>

    <p v-if="error" class="console-error m-0" role="alert">{{ error }}</p>
    <p v-if="openError" class="console-error m-0" role="alert">{{ openError }}</p>

    <!-- Master-Detail Split View -->
    <div class="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(280px,0.88fr)_minmax(0,1.4fr)]">
      <section class="overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface">
        <div class="flex items-center justify-between border-b border-hairline bg-subtle/60 px-3.5 py-2.5 text-[12px] text-ink-muted">
          <span>{{ recordType === 'submission' ? '成果补录队列' : '信息更正队列' }}（{{ rows.length }}）</span>
          <span v-if="pending" role="status">加载中…</span>
        </div>

        <div v-if="pending && !rows.length" class="space-y-2 p-4" role="status">
          <div v-for="n in 4" :key="n" class="h-14 animate-pulse rounded bg-subtle" />
        </div>

        <div v-else-if="!rows.length" class="p-4">
          <EmptyState
            :icon="FileCheck2"
            title="暂无符合条件的申请"
            :description="`当前状态筛选下没有待处理的${recordType === 'submission' ? '成果补录' : '信息更正'}单据。`"
          />
        </div>

        <div v-else class="max-h-[460px] divide-y divide-hairline overflow-y-auto">
          <div
            v-for="item in rows"
            :key="item.id"
            :class="[
              'flex items-center justify-between gap-3 px-3.5 py-3 transition-colors',
              record?.id === item.id ? 'bg-brand-soft/65' : 'hover:bg-subtle/60',
            ]"
          >
            <div class="min-w-0 space-y-1">
              <div class="truncate text-[13px] font-semibold text-ink">{{ recordTitle(item) }}</div>
              <div class="flex flex-wrap items-center gap-1.5 text-[11.5px] text-ink-muted">
                <span
                  :class="[
                    'tag',
                    item.status === 'submitted'
                      ? 'tag-warn'
                      : item.status === 'approved'
                        ? 'tag-success'
                        : 'tag-neutral',
                  ]"
                >
                  {{ states[item.status] ?? item.status }}
                </span>
                <span class="font-mono">{{ item.submitter_id.slice(0, 8) }}…</span>
                <span class="tabular-nums">{{ showDate(item.updated_at) }}</span>
              </div>
            </div>
            <button
              type="button"
              :class="record?.id === item.id ? 'btn-primary btn-sm' : 'btn-secondary btn-sm'"
              :disabled="opening || writing"
              @click="openRecord(item.id, activeRecordType)"
            >
              查看
            </button>
          </div>
        </div>

        <div v-if="nextCursor" class="border-t border-hairline p-3 text-center">
          <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="page.more">
            加载更多
          </button>
        </div>
      </section>

      <!-- Right Detail & Structured Field Diff Inspector -->
      <section class="min-w-0 lg:sticky lg:top-[68px] lg:self-start">
        <div
          v-if="!record"
          class="rounded-[var(--radius-md)] border border-dashed border-border-strong bg-surface/70 px-6 py-16 text-center"
        >
          <p class="m-0 text-[14px] font-semibold text-ink">选择左侧单据查看结构化内容</p>
          <p class="mt-1 mb-0 text-[12.5px] text-ink-muted">
            右侧将逐字段展示补录内容或更正差异、证明材料与审核裁决表单。
          </p>
        </div>

        <div v-else class="space-y-4 rounded-[var(--radius-md)] border border-hairline bg-surface p-5">
          <div class="flex flex-wrap items-start justify-between gap-2 border-b border-hairline pb-3">
            <div class="space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="m-0 text-[16px] font-semibold text-ink">
                  {{ 'target_version' in record ? '更正详情' : '补录详情' }}
                </h2>
                <span class="tag tag-warn">{{ states[record.status] ?? record.status }}</span>
              </div>
              <div class="flex flex-wrap items-center gap-2 text-[12px] text-ink-muted">
                <CopyChip :value="record.id" :display="record.id.slice(0, 12) + '…'" compact />
                <span class="tabular-nums">版本 v{{ record.version }}</span>
                <span v-if="'target_version' in record" class="font-mono">
                  目标 {{ record.target_id.slice(0, 8) }}… (v{{ record.target_version }})
                </span>
              </div>
            </div>
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                class="btn-secondary btn-sm"
                :disabled="opening || writing"
                @click="openRecord(record.id, 'target_version' in record ? 'correction' : 'submission')"
              >
                <RefreshCw class="h-3 w-3" />
                <span>刷新详情</span>
              </button>
              <button
                type="button"
                class="btn-ghost btn-sm h-7 w-7 p-0"
                aria-label="关闭"
                @click="record = null"
              >
                <X class="h-4 w-4" />
              </button>
            </div>
          </div>

          <p v-if="record.reason" class="console-notice m-0">处理理由 · {{ record.reason }}</p>
          <p v-if="self" class="console-error m-0" role="status">
            该申请由当前账号提交，请交由另一位管理员审核。
          </p>

          <!-- Clean Field Diff / Spec Table -->
          <div
            v-if="structuredRows.length"
            class="overflow-hidden rounded-[var(--radius-sm)] border border-hairline"
          >
            <div class="border-b border-hairline bg-subtle/70 px-3 py-2 text-[12px] font-semibold text-ink-secondary">
              {{ 'target_version' in record ? '拟更正字段内容（Patch）' : '补录成果字段内容' }}
            </div>
            <dl class="m-0 divide-y divide-hairline bg-surface text-[13px]">
              <div
                v-for="row in structuredRows"
                :key="row.key"
                class="grid grid-cols-[110px_minmax(0,1fr)] gap-3 px-3.5 py-2.5"
              >
                <dt class="font-medium text-ink-muted">{{ row.label }}</dt>
                <dd class="m-0 min-w-0 break-words text-ink">{{ row.value }}</dd>
              </div>
            </dl>
          </div>

          <ReviewMaterials :materials="record.materials" />

          <p v-if="notice" class="console-notice m-0" role="status">{{ notice }}</p>
          <p v-if="writeError" class="console-error m-0" role="alert">{{ writeError }}</p>

          <form
            v-if="!self && record.status === 'submitted'"
            class="space-y-3 border-t border-hairline pt-4"
            @submit.prevent="decide"
          >
            <label class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">审核决定</span>
              <select v-model="decision" class="field-select">
                <option value="request_changes">要求修改</option>
                <option value="approve">通过</option>
                <option value="reject">驳回</option>
              </select>
            </label>
            <label class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">理由</span>
              <textarea v-model.trim="reason" required maxlength="1000" rows="2" class="field-textarea" />
            </label>
            <button class="btn-primary" :disabled="writing || opening">保存审核决定</button>
          </form>
        </div>
      </section>
    </div>

    <!-- Privacy Request Queue & Lookup Section -->
    <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-4">
      <div class="flex flex-wrap items-start justify-between gap-2.5 border-b border-hairline pb-3">
        <div class="flex items-start gap-2.5">
          <ShieldAlert class="mt-0.5 h-4 w-4 shrink-0 text-sem-warn" />
          <div>
            <h2 class="m-0 text-[15.5px] font-semibold text-ink">隐私异议审核</h2>
            <p class="mt-0.5 mb-0 text-[12.5px] text-ink-secondary">
              待办队列仅展示脱敏摘要，点选任意待审异议或输入单号 UUID 即可调阅审核。
            </p>
          </div>
        </div>
        <button type="button" class="btn-secondary btn-sm" :disabled="loadingPrivacyQueue" @click="loadPrivacyQueue">
          <RefreshCw class="h-3.5 w-3.5" />
          <span>刷新队列（{{ privacyQueueTotal }}）</span>
        </button>
      </div>

      <div v-if="privacyQueue.length" class="console-table-wrap">
        <table class="console-table">
          <thead>
            <tr>
              <th>异议类型</th>
              <th>目标对象</th>
              <th>提交时间</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in privacyQueue" :key="item.id">
              <td><span class="tag tag-warn">{{ privacyTypes[item.request_kind] ?? item.request_kind }}</span></td>
              <td class="console-mono">{{ item.target_id.slice(0, 8) }}…</td>
              <td>{{ showDate(item.created_at) }}</td>
              <td>
                <button
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="openingPrivacy"
                  @click="privacyId = item.id; openPrivacy()"
                >
                  调阅审核
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else-if="!loadingPrivacyQueue" class="m-0 text-[12.5px] text-ink-muted">当前没有待处理的隐私异议。</p>

      <form class="flex flex-wrap items-end gap-2.5" @submit.prevent="openPrivacy">
        <label class="min-w-[260px] flex-1 space-y-1">
          <span class="text-[12px] font-medium text-ink-secondary">或按单号调阅</span>
          <input
            v-model.trim="privacyId"
            :pattern="uuidPattern"
            required
            placeholder="输入隐私异议单号 UUID"
            class="field-input font-mono text-[12px]"
          />
        </label>
        <button class="btn-secondary" :disabled="openingPrivacy || writingPrivacy">按单号查看</button>
      </form>

      <p v-if="privacyError" class="console-error m-0" role="alert">{{ privacyError }}</p>

      <div v-if="privacy" class="space-y-3 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-4">
        <div class="flex flex-wrap items-center gap-2 text-[13px]">
          <span class="tag tag-warn">{{ privacyTypes[privacy.type] ?? privacy.type }}</span>
          <span class="tag tag-neutral">{{ states[privacy.status] ?? privacy.status }}</span>
          <span class="font-mono text-[12px] text-ink-muted">版本 v{{ privacy.version }}</span>
        </div>
        <p class="m-0 text-[12.5px] text-ink-secondary">
          门户 <span class="font-mono">{{ privacy.scholar_id }}</span> · {{ showDate(privacy.created_at) }}
        </p>
        <p v-if="privacy.reason" class="m-0 text-[13px] text-ink">理由 · {{ privacy.reason }}</p>
        <ReviewMaterials :materials="privacy.materials" />
        <p v-if="ownPortal" class="console-error m-0" role="status">
          当前账号绑定了该门户，请交由另一位管理员处理。
        </p>
        <p v-if="privacyNotice" class="console-notice m-0" role="status">{{ privacyNotice }}</p>
        <p v-if="privacyWriteError" class="console-error m-0" role="alert">{{ privacyWriteError }}</p>
        <form
          v-if="privacy.status === 'submitted' && !ownPortal"
          class="space-y-3 border-t border-hairline pt-3"
          @submit.prevent="decidePrivacy"
        >
          <label class="block space-y-1">
            <span class="text-[12.5px] font-medium text-ink">审核决定</span>
            <select v-model="privacyDecision" class="field-select">
              <option value="reject">驳回</option>
              <option value="approve">批准</option>
            </select>
          </label>
          <PatchFields v-if="needsPatch" v-model="patchFields" target="scholar" />
          <label class="block space-y-1">
            <span class="text-[12.5px] font-medium text-ink">审核理由</span>
            <textarea v-model.trim="privacyReason" required maxlength="1000" rows="2" class="field-textarea" />
          </label>
          <button class="btn-primary" :disabled="writingPrivacy || openingPrivacy">
            保存隐私异议决定
          </button>
        </form>
      </div>
    </section>
  </section>
</template>
