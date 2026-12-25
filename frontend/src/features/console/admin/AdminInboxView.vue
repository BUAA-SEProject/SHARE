<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  CheckCircle2,
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldCheck,
  XCircle,
} from '@lucide/vue'
import { apiClient } from '../../../api/client'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'
import { fieldLabel, formatValue } from '../../public/public-format'
import { expectData, useMutation } from '../console-api'
import { showDate } from './admin-data'
import { fetchAdminInbox, type InboxItem, type InboxKind, type InboxPage } from './admin-workspace-api'

const route = useRoute()
const router = useRouter()

const kindTabs: Array<{ key: InboxKind; label: string }> = [
  { key: 'all', label: '全部待审' },
  { key: 'claim', label: '门户认领' },
  { key: 'submission', label: '成果补录' },
  { key: 'correction', label: '信息更正' },
  { key: 'privacy', label: '隐私异议' },
  { key: 'dispute', label: '归属争议' },
]

const activeKind = ref<InboxKind>('all')
const searchQuery = ref('')
const offset = ref(0)
const limit = 20

const page = ref<InboxPage | null>(null)
const loading = ref(false)
const loadError = ref('')
const notice = ref('')

// Action Drawer State
type DecisionMode =
  | 'approve'
  | 'reject'
  | 'request_supplement'
  | 'record_manual_proof'
  | 'request_changes'
  | 'dismiss'
  | 'revoke'

const activeItem = ref<InboxItem | null>(null)
const activeAction = ref<DecisionMode | null>(null)
const decisionReason = ref('')
const manualBasis = ref('')
const manualContact = ref<'institution_public_email' | 'institution_public_phone' | 'public_institution_confirmation'>('institution_public_email')
const manualEvidenceUrl = ref('')
const manualApproveToo = ref(true)
const privacyPatchField = ref<'name' | 'biography'>('biography')
const privacyPatchValue = ref('')
const { pending: submitting, error: submitError, runWrite } = useMutation()

const kindLabelMap: Record<Exclude<InboxKind, 'all'>, string> = {
  claim: '门户认领',
  submission: '成果补录',
  correction: '信息更正',
  privacy: '隐私异议',
  dispute: '归属争议',
}

const channelLabels: Record<string, string> = {
  email: '机构邮箱验证',
  orcid: 'ORCID 授权',
  manual: '人工核实',
}

const privacyTypeLabels: Record<string, string> = {
  hide_portal: '隐藏公开门户',
  correct_profile: '更正个人信息',
  other: '其他信息异议',
}

const totalPages = computed(() => {
  const total = page.value?.total ?? 0
  return Math.max(1, Math.ceil(total / limit))
})
const currentPage = computed(() => Math.floor(offset.value / limit) + 1)

let inboxAbortController: AbortController | null = null

async function load() {
  inboxAbortController?.abort()
  const controller = new AbortController()
  inboxAbortController = controller
  loading.value = true
  loadError.value = ''
  try {
    const res = await fetchAdminInbox(
      {
        kind: activeKind.value,
        q: searchQuery.value,
        offset: offset.value,
        limit,
      },
      controller.signal,
    )
    if (controller.signal.aborted) return
    page.value = res
  } catch (err) {
    if (controller.signal.aborted) return
    loadError.value = err instanceof Error ? err.message : '加载审批收件箱失败。'
  } finally {
    if (!controller.signal.aborted) {
      loading.value = false
    }
  }
}

onBeforeUnmount(() => {
  inboxAbortController?.abort()
})

function selectKind(kind: InboxKind) {
  if (activeKind.value === kind) return
  activeKind.value = kind
  offset.value = 0
  void router.replace({ path: '/console/admin/inbox', query: kind === 'all' ? {} : { kind } })
  void load()
}

function onSearch() {
  offset.value = 0
  void load()
}

function goPage(nextOffset: number) {
  offset.value = Math.max(0, nextOffset)
  void load()
}

function targetLink(item: InboxItem): string | null {
  if (item.target_type === 'scholar') return `/scholars/${item.target_id}`
  if (item.target_type === 'achievement') return `/works/${item.target_id}`
  return null
}

function detailMaterials(item: InboxItem): Array<{ url?: string; explanation?: string }> {
  const raw = item.detail?.materials ?? item.detail?.evidence
  return Array.isArray(raw) ? (raw as Array<{ url?: string; explanation?: string }>) : []
}

function detailPatch(item: InboxItem): Array<{ field_name: string; current_value: unknown; proposed_value: unknown }> {
  const raw = item.detail?.patch
  return Array.isArray(raw)
    ? (raw as Array<{ field_name: string; current_value: unknown; proposed_value: unknown }>)
    : []
}

function actionLabel(item: InboxItem, action: DecisionMode): string {
  if (action === 'approve') {
    if (item.kind === 'privacy') {
      return item.detail?.request_type === 'hide_portal' ? '批准隐藏' : '批准申请'
    }
    return '通过'
  }
  if (action === 'reject') return item.kind === 'claim' ? '直接驳回' : '驳回'
  if (action === 'request_supplement') return '退回补充'
  if (action === 'request_changes') return '退回修改'
  if (action === 'record_manual_proof') return '核实并通过'
  if (action === 'revoke') return '撤销原绑定'
  if (action === 'dismiss') return '驳回争议'
  return action
}

function defaultReasonFor(item: InboxItem, action: DecisionMode): string {
  if (action === 'approve') return '核对公开依据一致，审核通过'
  if (action === 'reject') return item.kind === 'claim' ? '身份依据不足或申请信息不符，予以驳回' : '核对依据不足，予以驳回'
  if (action === 'request_supplement' || action === 'request_changes') return '请补充能够核验身份或成果归属的公开材料'
  if (action === 'record_manual_proof') return '已通过公开主页与机构信息人工核验本人身份'
  if (action === 'revoke') return '核查存在归属异常，撤销当前门户绑定（不自动转移归属）'
  if (action === 'dismiss') return '核查原绑定有效，驳回本次归属争议'
  return ''
}

function openDecision(item: InboxItem, action: DecisionMode) {
  activeItem.value = item
  activeAction.value = action
  submitError.value = ''
  decisionReason.value = defaultReasonFor(item, action)
  manualBasis.value = '官网师资主页与公开署名核对一致'
  manualContact.value = 'institution_public_email'
  manualEvidenceUrl.value =
    detailMaterials(item).find((m) => typeof m.url === 'string' && /^https:\/\//i.test(m.url))?.url ?? ''
  manualApproveToo.value = true
  privacyPatchValue.value = ''
}

async function submitDecision() {
  const item = activeItem.value
  const action = activeAction.value
  if (!item || !action) return
  const reason = decisionReason.value.trim()
  if (!reason) return
  notice.value = ''

  const ok = await runWrite(async (key) => {
    const header = { 'Idempotency-Key': key }
    if (item.kind === 'claim') {
      if (action === 'record_manual_proof') {
        const evidenceVersion = Number(item.detail?.evidence_version ?? 1)
        const origin = typeof window !== 'undefined' ? window.location.origin : 'https://share.ubaa.top'
        const sourceUrl = manualEvidenceUrl.value.trim() || `${origin}/scholars/${item.target_id}`
        const recorded = expectData(
          await apiClient.POST('/claims/{claim_id}/manual-control-evidence', {
            params: { path: { claim_id: item.id }, header },
            body: {
              expected_version: item.version,
              evidence_version: evidenceVersion,
              contact_method: manualContact.value,
              public_source_url: sourceUrl,
              checked_at: new Date().toISOString(),
              note: manualBasis.value.trim() || reason,
            },
          }),
        )
        if (manualApproveToo.value) {
          expectData(
            await apiClient.POST('/claims/{claim_id}/decision', {
              params: {
                path: { claim_id: item.id },
                header: { 'Idempotency-Key': `${key}-approve`.slice(0, 128) },
              },
              body: {
                decision: 'approve',
                expected_version: recorded.version,
                reason,
              },
            }),
          )
        }
        return true
      }
      expectData(
        await apiClient.POST('/claims/{claim_id}/decision', {
          params: { path: { claim_id: item.id }, header },
          body: {
            decision: action as 'approve' | 'reject' | 'request_supplement',
            expected_version: item.version,
            reason,
          },
        }),
      )
      return true
    }

    if (item.kind === 'submission') {
      expectData(
        await apiClient.POST('/admin/submissions/{submission_id}/decision', {
          params: { path: { submission_id: item.id }, header },
          body: {
            decision: action as 'approve' | 'reject' | 'request_changes',
            expected_version: item.version,
            reason,
          },
        }),
      )
      return true
    }

    if (item.kind === 'correction') {
      expectData(
        await apiClient.POST('/admin/corrections/{correction_id}/decision', {
          params: { path: { correction_id: item.id }, header },
          body: {
            decision: action as 'approve' | 'reject' | 'request_changes',
            expected_version: item.version,
            target_version: Number(item.detail?.target_version ?? 1),
            reason,
          },
        }),
      )
      return true
    }

    if (item.kind === 'privacy') {
      const isCorrectApprove = action === 'approve' && item.detail?.request_type === 'correct_profile'
      const origin = typeof window !== 'undefined' ? window.location.origin : 'https://share.ubaa.top'
      expectData(
        await apiClient.POST('/admin/privacy-requests/{privacy_request_id}/decision', {
          params: { path: { privacy_request_id: item.id }, header },
          body: {
            decision: action as 'approve' | 'reject',
            expected_version: item.version,
            reason,
            ...(isCorrectApprove && privacyPatchValue.value.trim()
              ? {
                  patch: [
                    {
                      field_name: privacyPatchField.value,
                      current_value: null,
                      proposed_value: privacyPatchValue.value.trim(),
                      evidence: [
                        {
                          kind: 'public_url' as const,
                          url: `${origin}/scholars/${item.target_id}`,
                          explanation: reason,
                        },
                      ],
                    },
                  ],
                }
              : {}),
          },
        }),
      )
      return true
    }

    if (item.kind === 'dispute') {
      const expectedBindingVersion = Number(
        item.detail?.expected_binding_version ?? item.detail?.binding_version ?? item.version,
      )
      expectData(
        await apiClient.POST('/admin/ownership-disputes/{dispute_id}/decision', {
          params: { path: { dispute_id: item.id }, header },
          body: {
            decision: action as 'dismiss' | 'revoke',
            expected_binding_version: expectedBindingVersion,
            reason,
          },
        }),
      )
      return true
    }
    return false
  })

  if (ok) {
    notice.value = `已完成处理：${item.title}（${actionLabel(item, action)}）。`
    activeItem.value = null
    activeAction.value = null
    await load()
  }
}

watch(
  () => route.query.kind,
  (q) => {
    const valid = kindTabs.some((t) => t.key === q)
    const next: InboxKind = valid ? (q as InboxKind) : 'all'
    if (next !== activeKind.value) {
      activeKind.value = next
      offset.value = 0
      void load()
    }
  },
)

onMounted(() => {
  const q = route.query.kind
  if (typeof q === 'string' && kindTabs.some((t) => t.key === q)) {
    activeKind.value = q as InboxKind
  }
  void load()
})
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <CheckSquare class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">统一审批收件箱</h1>
        <span v-if="page" class="tag tag-brand tabular-nums">
          待处理 {{ page.counts.all.toLocaleString('zh-CN') }} 项
        </span>
      </div>
      <button type="button" class="btn-secondary btn-sm" :disabled="loading" @click="load">
        <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': loading }" />
        <span>刷新</span>
      </button>
    </header>

    <!-- Category Filter Bar with Live Counts -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="inline-flex flex-wrap gap-1 rounded-[var(--radius-md)] border border-hairline bg-surface p-1">
        <button
          v-for="tab in kindTabs"
          :key="tab.key"
          type="button"
          :class="[
            'inline-flex cursor-pointer items-center gap-1.5 rounded-[var(--radius-sm)] border-0 px-3 py-1.5 text-[12.5px] font-medium transition-colors',
            activeKind === tab.key
              ? 'bg-brand text-white'
              : 'bg-transparent text-ink-secondary hover:bg-subtle hover:text-ink',
          ]"
          @click="selectKind(tab.key)"
        >
          <span>{{ tab.label }}</span>
          <span
            v-if="page"
            :class="[
              'rounded-full px-1.5 py-0 font-mono text-[10.5px] tabular-nums',
              activeKind === tab.key ? 'bg-white/20 text-white' : 'bg-subtle text-ink-muted',
            ]"
          >
            {{ page.counts[tab.key] }}
          </span>
        </button>
      </div>

      <form class="flex items-center gap-1.5" @submit.prevent="onSearch">
        <input
          v-model.trim="searchQuery"
          type="search"
          class="field-input h-[34px] w-[220px] text-[12.5px]"
          placeholder="搜索申请人、学者或题名…"
        />
        <button type="submit" class="btn-secondary btn-sm h-[34px]" :disabled="loading">
          <Search class="h-3.5 w-3.5" />
        </button>
      </form>
    </div>

    <p v-if="notice" class="console-notice m-0" role="status">{{ notice }}</p>
    <p v-if="loadError" class="console-error m-0" role="alert">{{ loadError }}</p>
    <p v-else-if="loading && !page" class="console-muted m-0" role="status">正在加载待审批事项…</p>

    <div v-else-if="page && !page.items.length" class="console-card console-empty">
      <strong>当前队列已全部处理完成</strong>
      <p class="console-muted">暂无需要人工审批的{{ activeKind === 'all' ? '事项' : kindLabelMap[activeKind] }}。</p>
    </div>

    <!-- Clean Single-Scroll Approval Cards (Zero UUIDs, Direct Action Buttons!) -->
    <div v-else-if="page" class="space-y-3">
      <article
        v-for="item in page.items"
        :key="`${item.kind}-${item.id}`"
        class="console-card space-y-3"
      >
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="min-w-0 space-y-1">
            <div class="flex flex-wrap items-center gap-2">
              <span class="tag tag-brand">{{ kindLabelMap[item.kind] }}</span>
              <span class="tag tag-warn">{{ item.status_label }}</span>
              <span class="text-[12px] text-ink-muted tabular-nums">{{ showDate(item.created_at) }}</span>
            </div>
            <h2 class="m-0 text-[15.5px] font-semibold text-ink">{{ item.title }}</h2>
            <div class="flex flex-wrap items-center gap-2 text-[12.5px] text-ink-secondary">
              <span>
                申请人：<strong class="text-ink">{{ item.applicant_name }}</strong>
                <span v-if="item.applicant_username" class="text-ink-muted"> (@{{ item.applicant_username }})</span>
              </span>
              <span aria-hidden="true">·</span>
              <RouterLink
                v-if="targetLink(item)"
                :to="targetLink(item)!"
                target="_blank"
                class="inline-flex items-center gap-1 font-medium text-brand no-underline hover:underline"
              >
                <span>目标：{{ item.target_name }}</span>
                <ExternalLink class="h-3 w-3" />
              </RouterLink>
              <span v-else>目标：{{ item.target_name }}</span>
            </div>
          </div>

          <!-- Direct Action Buttons Right On Card -->
          <div class="flex shrink-0 flex-wrap items-center gap-1.5">
            <template v-if="item.allowed_actions.length">
              <button
                v-if="item.allowed_actions.includes('approve')"
                type="button"
                class="btn-primary btn-sm"
                @click="openDecision(item, 'approve')"
              >
                <CheckCircle2 class="h-3.5 w-3.5" />
                <span>{{ actionLabel(item, 'approve') }}</span>
              </button>
              <button
                v-if="item.allowed_actions.includes('record_manual_proof')"
                type="button"
                class="btn-primary btn-sm"
                @click="openDecision(item, 'record_manual_proof')"
              >
                <ShieldCheck class="h-3.5 w-3.5" />
                <span>核实并通过</span>
              </button>
              <button
                v-if="item.allowed_actions.includes('revoke')"
                type="button"
                class="btn-danger btn-sm"
                @click="openDecision(item, 'revoke')"
              >
                <span>撤销原绑定</span>
              </button>
              <button
                v-if="item.allowed_actions.includes('request_supplement')"
                type="button"
                class="btn-secondary btn-sm"
                @click="openDecision(item, 'request_supplement')"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                <span>退回补充</span>
              </button>
              <button
                v-if="item.allowed_actions.includes('request_changes')"
                type="button"
                class="btn-secondary btn-sm"
                @click="openDecision(item, 'request_changes')"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                <span>退回修改</span>
              </button>
              <button
                v-if="item.allowed_actions.includes('reject')"
                type="button"
                class="btn-danger-outline btn-sm"
                @click="openDecision(item, 'reject')"
              >
                <XCircle class="h-3.5 w-3.5" />
                <span>{{ actionLabel(item, 'reject') }}</span>
              </button>
              <button
                v-if="item.allowed_actions.includes('dismiss')"
                type="button"
                class="btn-secondary btn-sm"
                @click="openDecision(item, 'dismiss')"
              >
                <span>驳回争议</span>
              </button>
            </template>
            <span v-else-if="item.blocked_reason" class="tag tag-neutral">
              {{ item.blocked_reason }}
            </span>
          </div>
        </div>

        <!-- Contextual Summary & Evidence Preview -->
        <div class="space-y-2 rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 px-3.5 py-2.5 text-[13px]">
          <p v-if="item.summary" class="m-0 text-ink">{{ item.summary }}</p>

          <!-- Claim specifics -->
          <div v-if="item.kind === 'claim'" class="flex flex-wrap gap-x-4 gap-y-1 text-[12px] text-ink-secondary">
            <span>验证渠道：<strong>{{ channelLabels[String(item.detail?.channel ?? '')] ?? item.detail?.channel ?? '—' }}</strong></span>
            <span v-if="item.detail?.email_masked">联系邮箱：{{ item.detail.email_masked }}</span>
            <span v-if="item.detail?.proof_expires_at">证明有效至：{{ showDate(String(item.detail.proof_expires_at)) }}</span>
            <span v-if="item.detail?.multi_portal_reason">多门户说明：{{ item.detail.multi_portal_reason }}</span>
          </div>

          <!-- Privacy specifics -->
          <div v-if="item.kind === 'privacy'" class="text-[12px] text-ink-secondary">
            申请类型：<strong>{{ privacyTypeLabels[String(item.detail?.request_type ?? '')] ?? item.detail?.request_type }}</strong>
          </div>

          <!-- Dispute specifics -->
          <div v-if="item.kind === 'dispute'" class="text-[12px] text-ink-secondary">
            当前门户维护者：<strong>{{ item.detail?.current_holder_name || '未知' }}</strong>
          </div>

          <!-- Correction Before -> After Diff -->
          <div v-if="item.kind === 'correction' && detailPatch(item).length" class="space-y-1.5 pt-1">
            <div
              v-for="(p, idx) in detailPatch(item)"
              :key="idx"
              class="grid grid-cols-1 gap-1.5 rounded border border-hairline bg-surface p-2 text-[12px] sm:grid-cols-[120px_1fr_1fr]"
            >
              <strong class="text-ink">{{ fieldLabel(String(p.field_name).replace(/^type_details\./, '')) }}</strong>
              <span class="text-ink-muted">原值：{{ formatValue(p.current_value) }}</span>
              <span class="font-medium text-brand-ink">建议：{{ formatValue(p.proposed_value) }}</span>
            </div>
          </div>

          <!-- Materials List -->
          <div v-if="detailMaterials(item).length" class="space-y-1 border-t border-hairline/70 pt-2 text-[12px]">
            <div class="font-medium text-ink-secondary">提交依据材料：</div>
            <div v-for="(m, idx) in detailMaterials(item)" :key="idx" class="flex flex-wrap items-baseline gap-2">
              <a
                v-if="m.url && /^https:\/\//i.test(m.url)"
                :href="m.url"
                target="_blank"
                rel="noopener noreferrer"
                class="break-all text-brand hover:underline"
              >
                {{ m.url }}
              </a>
              <span v-if="m.explanation" class="text-ink-secondary">{{ m.explanation }}</span>
            </div>
          </div>
        </div>
      </article>

      <!-- Real Pagination Controls -->
      <div
        v-if="page.total > limit"
        class="flex flex-wrap items-center justify-between gap-2 pt-2 text-[12.5px] text-ink-muted"
      >
        <span class="tabular-nums">第 {{ currentPage }} / {{ totalPages }} 页 · 共 {{ page.total }} 项</span>
        <div class="flex items-center gap-2">
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="loading || offset === 0"
            @click="goPage(offset - limit)"
          >
            <ChevronLeft class="h-3.5 w-3.5" />
            <span>上一页</span>
          </button>
          <button
            type="button"
            class="btn-secondary btn-sm"
            :disabled="loading || offset + limit >= page.total"
            @click="goPage(offset + limit)"
          >
            <span>下一页</span>
            <ChevronRight class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>

    <!-- Clean Decision Confirmation Drawer -->
    <SlideDrawer
      :open="Boolean(activeItem && activeAction)"
      :title="activeItem && activeAction ? `${actionLabel(activeItem, activeAction)} · ${kindLabelMap[activeItem.kind]}` : '审批处理'"
      :subtitle="activeItem ? activeItem.title : ''"
      width="md"
      @close="activeItem = null; activeAction = null"
    >
      <form v-if="activeItem && activeAction" id="inbox-decision-form" class="console-form" @submit.prevent="submitDecision">
        <template v-if="activeAction === 'record_manual_proof'">
          <label>
            人工核验依据说明
            <input v-model.trim="manualBasis" class="field-input" required maxlength="300" />
          </label>
          <label>
            核实联系方式 / 渠道
            <select v-model="manualContact" class="field-select" required>
              <option value="institution_public_email">机构公开邮箱核实</option>
              <option value="institution_public_phone">机构公开电话核实</option>
              <option value="public_institution_confirmation">机构官方公开确认</option>
            </select>
          </label>
          <label>
            公开核验链接（HTTPS，选填）
            <input v-model.trim="manualEvidenceUrl" class="field-input" type="url" placeholder="https://..." />
          </label>
          <label class="inline-flex cursor-pointer items-center gap-2 text-[13px]">
            <input v-model="manualApproveToo" type="checkbox" class="accent-brand" />
            <span>登记人工核验后立即批准通过该认领</span>
          </label>
        </template>

        <template v-if="activeItem.kind === 'privacy' && activeAction === 'approve' && activeItem.detail?.request_type === 'correct_profile'">
          <label>
            更正学者字段
            <select v-model="privacyPatchField" class="field-select">
              <option value="biography">个人简介</option>
              <option value="name">学者姓名</option>
            </select>
          </label>
          <label>
            更正后的内容
            <textarea v-model.trim="privacyPatchValue" class="field-textarea" rows="3" required />
          </label>
        </template>

        <label>
          处理意见（将通知申请人并写入审计日志）
          <textarea
            v-model.trim="decisionReason"
            class="field-textarea"
            rows="3"
            maxlength="1000"
            required
          />
        </label>

        <p v-if="submitError" class="console-error m-0" role="alert">{{ submitError }}</p>
      </form>

      <template #footer>
        <button type="button" class="btn-secondary" :disabled="submitting" @click="activeItem = null; activeAction = null">
          取消
        </button>
        <button
          type="submit"
          form="inbox-decision-form"
          :class="activeAction === 'reject' || activeAction === 'revoke' ? 'btn-danger' : 'btn-primary'"
          :disabled="submitting || !decisionReason.trim()"
        >
          {{ submitting ? '提交中…' : activeItem && activeAction ? `确认${actionLabel(activeItem, activeAction)}` : '确认' }}
        </button>
      </template>
    </SlideDrawer>
  </section>
</template>
