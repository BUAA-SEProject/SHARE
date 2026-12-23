<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { ExternalLink, RefreshCw, Search, UserCheck, X } from '@lucide/vue'
import CopyChip from '../../../shared/ui/CopyChip.vue'
import EmptyState from '../../../shared/ui/EmptyState.vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import { localDateInput, showDate, useAdminPage, type Schemas } from './admin-data'
import ReviewMaterials from './ReviewMaterials.vue'

type Claim = Schemas['Resp_ClaimApplication']
type Dispute = Schemas['Resp_OwnershipDispute']
type Decision = 'approve' | 'reject' | 'request_supplement'
const states: Record<string, string> = {
  submitted: '已提交',
  verifying: '验证中',
  needs_supplement: '待补充',
  pending_review: '待审核',
  approved: '已通过',
  rejected: '已驳回',
  withdrawn: '已撤回',
}
const proofLabels: Record<string, string> = {
  unverified: '未验证',
  verified: '已验证',
  expired: '已过期',
  failed: '验证失败',
  manual_verified: '人工验证通过',
}
const channels: Record<string, string> = { email: '机构邮箱', orcid: 'ORCID', manual: '人工核验' }
const contactMethods = {
  institution_public_email: '机构公开邮箱',
  institution_public_phone: '机构公开电话',
  public_institution_confirmation: '机构公开确认',
}
const session = useConsoleSession()
const claimStatus = ref('')
const claim = ref<Claim | null>(null)
const scholarNames = ref<Record<string, string>>({})
const decision = ref<Decision>('request_supplement')
const decisionReason = ref('')
const contactMethod = ref<keyof typeof contactMethods>('institution_public_email')
const sourceUrl = ref('')
const checkedAt = ref(localDateInput(Date.now()))
const proofNote = ref('')
const notice = ref('')

function claimTagClass(status: string) {
  if (status === 'approved' || status === '已通过') return 'tag-success'
  if (status === 'rejected' || status === '已驳回') return 'tag-danger'
  if (
    status === 'pending_review' ||
    status === 'needs_supplement' ||
    status === '待审核' ||
    status === '待补充'
  ) {
    return 'tag-warn'
  }
  return 'tag-neutral'
}

const self = computed(() => claim.value?.account_id === session.session?.account.id)
const canReview = computed(
  () => claim.value && !self.value && ['pending_review', '待审核'].includes(claim.value.claim_status),
)
const proofExpired = ref(false)
const proofDeadline = computed(() => {
  const current = claim.value
  if (
    !canReview.value ||
    !current?.proof_expires_at ||
    !['verified', 'manual_verified'].includes(current.control_status)
  ) {
    return NaN
  }
  return Date.parse(current.proof_expires_at)
})
const canApprove = computed(
  () => Number.isFinite(proofDeadline.value) && !proofExpired.value && !claim.value?.ownership_conflict,
)
const canRecordManual = computed(() => {
  const current = claim.value
  return (
    current &&
    session.isAdmin &&
    !self.value &&
    current.control_channel === 'manual' &&
    current.materials.length > 0 &&
    current.materials.length <= 5 &&
    ['submitted', 'verifying', 'needs_supplement', '已提交', '验证中', '待补充'].includes(
      current.claim_status,
    )
  )
})
const page = useAdminPage<Claim, string>(async (cursor, status) =>
  expectData(
    await apiClient.GET('/claims', {
      params: { query: { cursor, page_size: 20, claim_status: status || undefined } },
    }),
  ),
)
const { rows, nextCursor, pending, error } = page
const { pending: opening, error: openError, run } = useRequest()
const { pending: writing, error: writeError, runWrite } = useMutation()
const { pending: verifying, error: verifyError, runWrite: runManual } = useMutation()

const disputes = ref<Dispute[]>([])
const activeDispute = ref<Dispute | null>(null)
const disputeDecision = ref<'dismiss' | 'revoke'>('dismiss')
const disputeReason = ref('')
const disputeNotice = ref('')
const { pending: loadingDisputes, error: disputesError, run: runLoadDisputes } = useRequest()
const { pending: decidingDispute, error: disputeWriteError, runWrite: runDecideDispute } = useMutation()

async function loadDisputes() {
  const res = await runLoadDisputes(async () =>
    expectData(
      await apiClient.GET('/ownership-disputes', {
        params: { query: { page_size: 20 } },
      }),
    ),
  )
  if (res) disputes.value = res.items
}

async function submitDisputeDecision() {
  const current = activeDispute.value
  if (!current || current.status !== 'open') return
  disputeNotice.value = ''
  const res = await runDecideDispute(async (key) =>
    expectData(
      await apiClient.POST('/admin/ownership-disputes/{dispute_id}/decision', {
        params: { path: { dispute_id: current.id }, header: { 'Idempotency-Key': key } },
        body: {
          expected_binding_version: current.expected_binding_version,
          decision: disputeDecision.value,
          reason: disputeReason.value.trim(),
        },
      }),
    ),
  )
  if (res) {
    activeDispute.value = res
    disputeNotice.value = disputeDecision.value === 'revoke' ? '已撤销原门户绑定。' : '已驳回该归属争议。'
    disputeReason.value = ''
    await loadDisputes()
  }
}

async function resolveScholarNames(ids: string[]) {
  const missing = [...new Set(ids)].filter((id) => id && !scholarNames.value[id])
  if (!missing.length) return
  await Promise.all(
    missing.map(async (id) => {
      try {
        const res = await apiClient.GET('/scholars/{scholar_id}', {
          params: { path: { scholar_id: id }, query: { data_scope: 'real' } },
        })
        if (res.data?.scholar?.name) {
          scholarNames.value = { ...scholarNames.value, [id]: res.data.scholar.name }
        }
      } catch {
        // fallback to short UUID
      }
    }),
  )
}

async function reloadQueue() {
  await page.reload(claimStatus.value)
  void resolveScholarNames(rows.value.map((r) => r.scholar_id))
  if (rows.value.length && (!claim.value || !rows.value.some((r) => r.id === claim.value?.id))) {
    void openClaim(rows.value[0].id)
  }
}

onMounted(() => {
  void reloadQueue()
  void loadDisputes()
})

function expireProof() {
  if (!claim.value || proofExpired.value) return
  proofExpired.value = true
  if (!opening.value && !writing.value) void openClaim(claim.value.id, true)
}

watch([() => claim.value?.id, proofDeadline], ([id, deadline], _, onCleanup) => {
  proofExpired.value = false
  if (!id || !Number.isFinite(deadline)) return
  let timer: number
  function checkDeadline() {
    window.clearTimeout(timer)
    const remaining = deadline - Date.now()
    if (remaining <= 0) expireProof()
    else timer = window.setTimeout(checkDeadline, Math.min(remaining, 2_147_483_647))
  }
  checkDeadline()
  document.addEventListener('visibilitychange', checkDeadline)
  onCleanup(() => {
    window.clearTimeout(timer)
    document.removeEventListener('visibilitychange', checkDeadline)
  })
})

async function openClaim(id: string, afterExpiry = false) {
  if (claim.value?.id !== id) claim.value = null
  notice.value = ''
  const result = await run(async () =>
    expectData(
      await apiClient.GET('/claims/{claim_id}', {
        params: { path: { claim_id: id } },
      }),
    ),
  )
  if (result?.id === id) {
    claim.value = result
    if (afterExpiry) {
      notice.value = '原控制证明已过期，请核对最新申请状态。'
      await page.reload(claimStatus.value)
      return
    }
    decision.value = 'request_supplement'
    decisionReason.value = ''
    sourceUrl.value = ''
    checkedAt.value = localDateInput(Date.now())
    proofNote.value = ''
  }
}

async function decide() {
  const current = claim.value
  if (!current || !canReview.value || opening.value || writing.value) return
  if (decision.value === 'approve') {
    if (proofDeadline.value <= Date.now()) expireProof()
    if (!canApprove.value) return
  }
  notice.value = ''
  const result = await runWrite(async (key) =>
    expectData(
      await apiClient.POST('/claims/{claim_id}/decision', {
        params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
        body: {
          expected_version: current.version,
          decision: decision.value,
          reason: decisionReason.value.trim(),
        },
      }),
    ),
  )
  if (result) {
    claim.value = result
    decisionReason.value = ''
    notice.value = '审核决定已保存。'
    await page.reload(claimStatus.value)
  }
}

async function verifyManually() {
  const current = claim.value
  if (!current || !canRecordManual.value) return
  notice.value = ''
  const result = await runManual(async (key) =>
    expectData(
      await apiClient.POST('/claims/{claim_id}/manual-control-evidence', {
        params: { path: { claim_id: current.id }, header: { 'Idempotency-Key': key } },
        body: {
          expected_version: current.version,
          evidence_version: current.evidence_version,
          contact_method: contactMethod.value,
          public_source_url: sourceUrl.value.trim(),
          checked_at: new Date(checkedAt.value).toISOString(),
          note: proofNote.value.trim(),
        },
      }),
    ),
  )
  if (result) {
    claim.value = result
    notice.value = '核验记录已保存，申请仍须独立审核。'
    await page.reload(claimStatus.value)
  }
}
</script>

<template>
  <section class="space-y-4">
    <header class="flex items-center justify-between gap-2 border-b border-hairline pb-3">
      <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">认领审核</h1>
    </header>

    <form
      class="flex flex-wrap items-end gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface p-3"
      @submit.prevent="reloadQueue()"
    >
      <label class="min-w-[160px] space-y-1">
        <span class="text-[12px] font-medium text-ink-secondary">申请状态</span>
        <select v-model="claimStatus" class="field-select">
          <option value="">全部状态</option>
          <option v-for="(label, state) in states" :key="state" :value="state">{{ label }}</option>
        </select>
      </label>
      <button class="btn-primary" :disabled="pending">
        <Search class="h-3.5 w-3.5" />
        <span>查询申请</span>
      </button>
    </form>

    <p v-if="error" class="console-error m-0" role="alert">{{ error }}</p>
    <p v-if="openError" class="console-error m-0" role="alert">{{ openError }}</p>

    <div class="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(280px,0.88fr)_minmax(0,1.4fr)]">
      <!-- Left Master Queue -->
      <section class="overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface">
        <div class="flex items-center justify-between border-b border-hairline bg-subtle/60 px-3.5 py-2.5 text-[12px] text-ink-muted">
          <span>认领申请队列（{{ rows.length }}）</span>
          <span v-if="pending" role="status">加载中…</span>
        </div>

        <div v-if="pending && !rows.length" class="space-y-2 p-4" role="status">
          <div v-for="n in 4" :key="n" class="h-14 animate-pulse rounded bg-subtle" />
        </div>

        <div v-else-if="!rows.length" class="p-4">
          <EmptyState
            :icon="UserCheck"
            title="暂无符合条件的认领申请"
            description="当科研人员提交门户认领申请后，将自动出现在此处供独立审核。"
          />
        </div>

        <div v-else class="max-h-[calc(100dvh-260px)] divide-y divide-hairline overflow-y-auto">
          <div
            v-for="item in rows"
            :key="item.id"
            :class="[
              'flex items-center justify-between gap-3 px-3.5 py-3 transition-colors',
              claim?.id === item.id ? 'bg-brand-soft/65' : 'hover:bg-subtle/60',
            ]"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <span :class="['tag', claimTagClass(item.claim_status)]">
                  {{ states[item.claim_status] ?? item.claim_status }}
                </span>
                <span v-if="item.ownership_conflict" class="tag tag-danger">归属冲突</span>
              </div>
              <div class="truncate text-[13px] font-medium text-ink">
                {{ scholarNames[item.scholar_id] || `门户 ${item.scholar_id.slice(0, 8)}…` }}
              </div>
              <div class="text-[11.5px] text-ink-muted tabular-nums">
                申请 {{ item.id.slice(0, 8) }}… · {{ showDate(item.created_at) }}
              </div>
            </div>
            <button
              type="button"
              :class="claim?.id === item.id ? 'btn-primary btn-sm' : 'btn-secondary btn-sm'"
              :disabled="opening || writing || verifying"
              @click="openClaim(item.id)"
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

      <!-- Right Sticky Inspector -->
      <section class="min-w-0 lg:sticky lg:top-[68px] lg:self-start">
        <div
          v-if="!claim"
          class="rounded-[var(--radius-md)] border border-dashed border-border-strong bg-surface/70 px-6 py-16 text-center"
        >
          <p class="m-0 text-[14px] font-semibold text-ink">选择左侧认领申请查看详情</p>
          <p class="mt-1 mb-0 text-[12.5px] text-ink-muted">
            右侧将展示控制渠道、证明有效期、公开材料与审核裁决区。
          </p>
        </div>

        <div
          v-else
          class="space-y-4 rounded-[var(--radius-md)] border border-hairline bg-surface p-5"
        >
          <div class="flex flex-wrap items-start justify-between gap-2 border-b border-hairline pb-3">
            <div class="space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="m-0 text-[16px] font-semibold text-ink">申请详情</h2>
                <span :class="['tag', claimTagClass(claim.claim_status)]">
                  {{ states[claim.claim_status] ?? claim.claim_status }}
                </span>
              </div>
              <div class="flex flex-wrap items-center gap-2 text-[12px] text-ink-muted">
                <CopyChip :value="claim.id" :display="claim.id.slice(0, 12) + '…'" compact />
                <span class="tabular-nums">申请版本 {{ claim.version }}</span>
                <span class="tabular-nums">材料版本 {{ claim.evidence_version }}</span>
              </div>
            </div>
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                class="btn-secondary btn-sm"
                :disabled="opening || writing || verifying"
                @click="openClaim(claim.id)"
              >
                <RefreshCw class="h-3 w-3" />
                <span>刷新详情</span>
              </button>
              <button
                type="button"
                class="btn-ghost btn-sm h-7 w-7 p-0"
                aria-label="关闭"
                @click="claim = null"
              >
                <X class="h-4 w-4" />
              </button>
            </div>
          </div>

          <dl class="m-0 grid grid-cols-1 gap-2 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 text-[12.5px] sm:grid-cols-2">
            <div>
              <dt class="text-ink-muted">目标学者门户</dt>
              <dd class="m-0 mt-0.5">
                <RouterLink
                  :to="'/scholars/' + claim.scholar_id"
                  class="inline-flex items-center gap-1 font-mono text-[12px] text-brand hover:underline"
                >
                  <span>{{ claim.scholar_id }}</span>
                  <ExternalLink class="h-3 w-3" />
                </RouterLink>
              </dd>
            </div>
            <div>
              <dt class="text-ink-muted">申请人账号</dt>
              <dd class="m-0 mt-0.5 font-mono text-[12px] text-ink">{{ claim.account_id }}</dd>
            </div>
            <div>
              <dt class="text-ink-muted">验证通道与证明状态</dt>
              <dd class="m-0 mt-0.5 font-medium text-ink">
                {{ channels[claim.control_channel] ?? claim.control_channel }} ·
                {{ proofLabels[claim.control_status] ?? claim.control_status }}
              </dd>
            </div>
            <div v-if="claim.proof_expires_at">
              <dt class="text-ink-muted">证明有效期至</dt>
              <dd class="m-0 mt-0.5 tabular-nums text-ink">{{ showDate(claim.proof_expires_at) }}</dd>
            </div>
          </dl>

          <p v-if="proofExpired && !notice" class="console-warning m-0" role="status">
            控制证明已过期，无法通过审核。
          </p>
          <p v-if="claim.reason" class="console-notice m-0">已有审核理由 · {{ claim.reason }}</p>
          <p v-if="claim.multi_portal_reason" class="console-notice m-0">
            多门户说明：{{ claim.multi_portal_reason.replace(/。+$/, '') }}。
          </p>
          <p v-if="claim.ownership_conflict" class="console-error m-0" role="status">
            存在门户归属冲突，请先核对相关归属再处理批准。
          </p>
          <p v-if="self" class="console-error m-0" role="status">
            该申请由当前账号提交，须由另一位符合资格的管理员处理。
          </p>

          <ReviewMaterials :materials="claim.materials" />

          <p v-if="notice" class="console-notice m-0" role="status">{{ notice }}</p>
          <p v-if="verifyError || writeError" class="console-error m-0" role="alert">
            {{ verifyError || writeError }}
          </p>

          <form
            v-if="canRecordManual"
            class="space-y-3 border-t border-hairline pt-4"
            @submit.prevent="verifyManually"
          >
            <h3 class="m-0 text-[14px] font-semibold text-ink">登记人工核验</h3>
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label class="block space-y-1">
                <span class="text-[12.5px] font-medium text-ink">联系渠道</span>
                <select v-model="contactMethod" class="field-select">
                  <option v-for="(label, value) in contactMethods" :key="value" :value="value">
                    {{ label }}
                  </option>
                </select>
              </label>
              <label class="block space-y-1">
                <span class="text-[12.5px] font-medium text-ink">核验时间</span>
                <input
                  v-model="checkedAt"
                  type="datetime-local"
                  :max="localDateInput(Date.now())"
                  required
                  class="field-input"
                />
              </label>
              <label class="block space-y-1 sm:col-span-2">
                <span class="text-[12.5px] font-medium text-ink">公开来源 HTTPS 链接</span>
                <input
                  v-model.trim="sourceUrl"
                  type="url"
                  pattern="https://.+"
                  maxlength="2048"
                  required
                  class="field-input"
                />
              </label>
              <label class="block space-y-1 sm:col-span-2">
                <span class="text-[12.5px] font-medium text-ink">核验说明</span>
                <textarea v-model.trim="proofNote" required maxlength="1000" rows="2" class="field-textarea" />
              </label>
            </div>
            <button class="btn-primary" :disabled="verifying || opening">保存核验记录</button>
          </form>

          <form
            v-if="canReview"
            class="space-y-3 border-t border-hairline pt-4"
            @submit.prevent="decide"
          >
            <h3 class="m-0 text-[14px] font-semibold text-ink">审核决定</h3>
            <label class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">决定</span>
              <select v-model="decision" class="field-select">
                <option value="request_supplement">要求补充材料</option>
                <option value="approve" :disabled="!canApprove">通过</option>
                <option value="reject">驳回</option>
              </select>
            </label>
            <label class="block space-y-1">
              <span class="text-[12.5px] font-medium text-ink">理由</span>
              <textarea v-model.trim="decisionReason" required maxlength="1000" rows="2" class="field-textarea" />
            </label>
            <button
              class="btn-primary"
              :disabled="writing || opening || (decision === 'approve' && !canApprove)"
            >
              提交审核决定
            </button>
          </form>
        </div>
      </section>
    </div>

    <!-- Ownership Disputes Resolution Queue -->
    <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-3">
        <div>
          <h2 class="m-0 text-[15.5px] font-semibold text-ink">门户归属争议裁决</h2>
          <p class="mt-0.5 mb-0 text-[12.5px] text-ink-secondary">
            处理科研人员对已绑定学者门户发起的归属争议，支持驳回争议或撤销原绑定。
          </p>
        </div>
        <button type="button" class="btn-secondary btn-sm" :disabled="loadingDisputes" @click="loadDisputes">
          <RefreshCw class="h-3.5 w-3.5" />
          <span>刷新争议（{{ disputes.length }}）</span>
        </button>
      </div>
      <p v-if="disputesError" class="console-error m-0">{{ disputesError }}</p>
      <div v-if="disputes.length" class="console-table-wrap">
        <table class="console-table">
          <thead>
            <tr>
              <th>学者门户</th>
              <th>争议状态</th>
              <th>提交时间</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="d in disputes" :key="d.id">
              <td>
                <RouterLink :to="`/scholars/${d.scholar_id}`" class="font-mono text-[12px]">
                  {{ d.scholar_id.slice(0, 8) }}…
                </RouterLink>
              </td>
              <td><span class="tag" :class="d.status === 'open' ? 'tag-warn' : 'tag-neutral'">{{ d.status === 'open' ? '待裁决' : d.status }}</span></td>
              <td>{{ showDate(d.created_at) }}</td>
              <td>
                <button type="button" class="btn-secondary btn-sm" @click="activeDispute = d; disputeNotice = ''; disputeReason = ''">
                  查看裁决
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else-if="!loadingDisputes" class="m-0 text-[12.5px] text-ink-muted">当前没有待裁决的门户归属争议。</p>

      <div v-if="activeDispute" class="space-y-3 rounded-[var(--radius-sm)] border border-hairline bg-canvas p-4">
        <div class="flex flex-wrap items-center justify-between gap-2 text-[13px]">
          <span class="font-semibold text-ink">争议单 {{ activeDispute.id.slice(0, 8) }}… · 门户 {{ activeDispute.scholar_id.slice(0, 8) }}…</span>
          <button type="button" class="btn-ghost btn-sm" @click="activeDispute = null">收起</button>
        </div>
        <p v-if="disputeNotice" class="console-notice m-0" role="status">{{ disputeNotice }}</p>
        <p v-if="disputeWriteError" class="console-error m-0" role="alert">{{ disputeWriteError }}</p>
        <form v-if="activeDispute.status === 'open'" class="space-y-3" @submit.prevent="submitDisputeDecision">
          <div class="console-grid">
            <label>
              裁决结果
              <select v-model="disputeDecision" class="field-select">
                <option value="dismiss">驳回争议（维持原绑定）</option>
                <option value="revoke">撤销原门户绑定</option>
              </select>
            </label>
            <label>
              裁决理由
              <input v-model.trim="disputeReason" class="field-input" required maxlength="1000" placeholder="填写核查依据" />
            </label>
          </div>
          <button type="submit" class="btn-primary" :disabled="decidingDispute || !disputeReason.trim()">
            {{ decidingDispute ? '提交中…' : '提交争议裁决' }}
          </button>
        </form>
      </div>
    </section>
  </section>
</template>
