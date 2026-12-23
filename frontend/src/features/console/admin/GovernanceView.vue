<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  ArrowLeftRight,
  CheckCircle2,
  ExternalLink,
  GitMerge,
  Link2,
  RefreshCw,
  RotateCcw,
  Scissors,
  Search,
  Sparkles,
} from '@lucide/vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { type Schemas } from './admin-data'
import {
  disambiguateScholarsWithAi,
  listAiScholarCandidates,
  type AiDisambiguateResponse,
  type AiScholarCandidate,
} from './admin-ai'

type Target = 'achievement' | 'scholar'
type MergeTarget = Target | 'organization'
type EntityCtx = Schemas['Resp_AdminEntityContext']
type LookupResult = { id: string; title: string; meta: string; publicPath?: string }

const route = useRoute()
const activeTab = ref<'ai' | 'merge' | 'split' | 'fields'>('ai')
const label: Record<MergeTarget, string> = { achievement: '成果', scholar: '学者', organization: '机构' }

// ===== Tab 1: AI Cross-Lingual Disambiguation =====
const aiCandidates = ref<AiScholarCandidate[]>([])
const aiModelLabel = ref<string | null>(null)
const aiConfigured = ref(false)
const aiVerdicts = ref<Record<string, AiDisambiguateResponse>>({})
const aiSelectedContribs = ref<Record<string, string[]>>({})
const aiJudgingKey = ref('')
const aiLinkingKey = ref('')
const aiActionNotice = ref('')
const aiActionError = ref('')
const { pending: loadingCandidates, error: candidatesError, run: runLoadCandidates } = useRequest()
const { runWrite: runBatchLink } = useMutation()

function candidateKey(item: AiScholarCandidate): string {
  if (item.pair_kind === 'scholar_merge' && item.secondary_scholar) {
    return `merge:${item.primary_scholar.id}:${item.secondary_scholar.id}`
  }
  const raw = item.unlinked_contributions[0]?.raw_name ?? ''
  return `link:${item.primary_scholar.id}:${raw}`
}

async function loadAiCandidates() {
  aiActionError.value = ''
  const res = await runLoadCandidates(() => listAiScholarCandidates({ limit: 20 }))
  if (res) {
    aiCandidates.value = res.items
    aiConfigured.value = res.ai_configured
    aiModelLabel.value = res.model
    const nextSel: Record<string, string[]> = {}
    for (const item of res.items) {
      if (item.pair_kind === 'contribution_link') {
        nextSel[candidateKey(item)] = item.unlinked_contributions.slice(0, 50).map((c) => c.contribution_id)
      }
    }
    aiSelectedContribs.value = nextSel
  }
}

async function judgeCandidate(item: AiScholarCandidate) {
  const key = candidateKey(item)
  aiJudgingKey.value = key
  aiActionError.value = ''
  try {
    const selectedIds = aiSelectedContribs.value[key] ?? item.unlinked_contributions.slice(0, 50).map((c) => c.contribution_id)
    const res = await disambiguateScholarsWithAi({
      primary_scholar_id: item.primary_scholar.id,
      secondary_scholar_id: item.secondary_scholar?.id,
      contribution_ids: selectedIds.slice(0, 50),
      raw_name: item.unlinked_contributions[0]?.raw_name,
    })
    aiVerdicts.value = { ...aiVerdicts.value, [key]: res }
  } catch (err) {
    aiActionError.value = err instanceof Error ? err.message : 'AI 研判调用失败，请稍后重试。'
  } finally {
    aiJudgingKey.value = ''
  }
}

function toggleContribSelection(key: string, contribId: string) {
  const list = aiSelectedContribs.value[key] ?? []
  if (list.includes(contribId)) {
    aiSelectedContribs.value = { ...aiSelectedContribs.value, [key]: list.filter((id) => id !== contribId) }
  } else if (list.length < 50) {
    aiSelectedContribs.value = { ...aiSelectedContribs.value, [key]: [...list, contribId] }
  }
}

async function batchLinkSelected(item: AiScholarCandidate) {
  const key = candidateKey(item)
  const chosenIds = (aiSelectedContribs.value[key] ?? []).slice(0, 50)
  if (!chosenIds.length) {
    aiActionError.value = '请至少勾选 1 条待关联成果。'
    return
  }
  aiLinkingKey.value = key
  aiActionError.value = ''
  aiActionNotice.value = ''
  const verdict = aiVerdicts.value[key]
  const chosenItems = item.unlinked_contributions.filter((c) => chosenIds.includes(c.contribution_id))
  const firstEvidenceUrl = chosenItems.find((c) => c.source_url)?.source_url ?? null
  const reason = verdict
    ? `跨语种消歧人工复核确认（AI 置信度 ${verdict.confidence}%）：${verdict.reasons[0] ?? item.match_reason}`
    : `同机构跨语种学者成果人工确认关联：${item.match_reason}`

  try {
    const result = await runBatchLink(async (idemKey) =>
      expectData(
        await apiClient.POST('/admin/contributions/batch-link', {
          params: { header: { 'Idempotency-Key': idemKey } },
          body: {
            scholar_id: item.primary_scholar.id,
            contribution_ids: chosenIds,
            reason,
            evidence_url: firstEvidenceUrl,
            evidence_note: `人工逐条核对 ${chosenIds.length} 项署名记录并确认归属「${item.primary_scholar.name}」`,
          },
        }),
      ),
    )
    if (result) {
      aiActionNotice.value = `已完成批量挂接：成功 ${result.succeeded_count} 项${result.failed_count > 0 ? `，失败 ${result.failed_count} 项` : ''}，关联至「${item.primary_scholar.name}」。`
      await loadAiCandidates()
    }
  } catch (err) {
    aiActionError.value = err instanceof Error ? err.message : '批量关联失败，请稍后重试。'
  } finally {
    aiLinkingKey.value = ''
  }
}

async function openMergeFromCandidate(item: AiScholarCandidate) {
  if (!item.secondary_scholar) return
  merge.target = 'scholar'
  const verdict = aiVerdicts.value[candidateKey(item)]
  merge.reason = verdict
    ? `跨语种学者消歧人工确认（置信度 ${verdict.confidence}%）：${verdict.reasons[0] ?? item.match_reason}`
    : `同机构学者人工确认合并：${item.match_reason}`
  activeTab.value = 'merge'
  await Promise.all([
    loadMergeEntity('scholar', item.primary_scholar.id, 'survivor'),
    loadMergeEntity('scholar', item.secondary_scholar.id, 'absorbed'),
  ])
}

// ===== Shared Entity Lookup Helper =====
const lookupKind = ref<MergeTarget>('scholar')
const lookupKeyword = ref('')
const lookupResults = ref<LookupResult[]>([])
const { pending: lookingUp, error: lookupError, run: runLookup } = useRequest()

async function searchEntities(kindOverride?: MergeTarget) {
  const kind = kindOverride ?? lookupKind.value
  const q = lookupKeyword.value.trim()
  const list = await runLookup(async () => {
    if (kind === 'scholar') {
      const res = expectData(
        await apiClient.POST('/search/scholars', {
          body: { search_query: { mode: 'scholar', q, data_scope: 'real', page_size: 8 } },
        }),
      )
      return res.results.map((s) => ({
        id: s.id,
        title: s.name,
        meta: s.source_affiliation_and_years[0] ?? '公开学者门户',
        publicPath: `/scholars/${s.id}`,
      }))
    }
    if (kind === 'achievement') {
      const res = expectData(
        await apiClient.POST('/search/achievements', {
          body: { search_query: { mode: 'achievement', q, data_scope: 'real', page_size: 8 } },
        }),
      )
      return res.results.map((a) => ({
        id: a.id,
        title: a.title,
        meta: `${a.type} · ${a.statistical_year ?? '年份未知'}`,
        publicPath: `/works/${a.id}`,
      }))
    }
    const res = expectData(
      await apiClient.GET('/organizations', {
        params: { query: { q: q || undefined, page_size: 8 } },
      }),
    )
    return res.items.map((o) => ({
      id: o.id,
      title: o.name,
      meta: `标准机构 · ${o.source_mappings.length} 条来源映射`,
    }))
  })
  if (list) lookupResults.value = list
}

async function fetchAdminEntity(entityType: MergeTarget, entityId: string): Promise<EntityCtx | null> {
  const resp = await apiClient.GET('/admin/entities/{entity_type}/{entity_id}', {
    params: { path: { entity_type: entityType, entity_id: entityId } },
  })
  return resp.data ?? null
}

// ===== Tab 2: Visual Entity Merge (Zero Manual Version Input) =====
const merge = reactive({ target: 'scholar' as MergeTarget, reason: '', confirmed: false })
const survivorEntity = ref<EntityCtx | null>(null)
const absorbedEntities = ref<EntityCtx[]>([])
const mergeResult = ref<Schemas['Resp_MergeResult'] | null>(null)
const loadingMergeEntity = ref(false)
const merger = useMutation()
const { pending: merging, error: mergeError } = merger

async function loadMergeEntity(kind: MergeTarget, id: string, slot: 'survivor' | 'absorbed') {
  loadingMergeEntity.value = true
  mergeError.value = ''
  try {
    const ctx = await fetchAdminEntity(kind, id)
    if (!ctx) {
      mergeError.value = '未能读取该实体的最新治理上下文。'
      return
    }
    if (slot === 'survivor') {
      if (absorbedEntities.value.some((e) => e.id === ctx.id)) {
        absorbedEntities.value = absorbedEntities.value.filter((e) => e.id !== ctx.id)
      }
      survivorEntity.value = ctx
    } else {
      if (survivorEntity.value?.id === ctx.id) return
      if (!absorbedEntities.value.some((e) => e.id === ctx.id)) {
        absorbedEntities.value = [...absorbedEntities.value, ctx]
      }
    }
  } finally {
    loadingMergeEntity.value = false
  }
}

function swapPrimaryMerge() {
  if (!survivorEntity.value || !absorbedEntities.value.length) return
  const oldSurvivor = survivorEntity.value
  const [firstAbsorbed, ...rest] = absorbedEntities.value
  survivorEntity.value = firstAbsorbed
  absorbedEntities.value = [oldSurvivor, ...rest]
}

async function executeMerge() {
  mergeResult.value = null
  const survivor = survivorEntity.value
  const absorbed = absorbedEntities.value
  if (!survivor || !absorbed.length) return
  const all = [survivor, ...absorbed]
  const res = await merger.runWrite(async (key) => {
    const header = { 'Idempotency-Key': key }
    const common = {
      survivor_id: survivor.id,
      expected_versions: Object.fromEntries(all.map((item) => [item.id, item.version])),
      reason: merge.reason.trim(),
    }
    if (merge.target === 'organization') {
      return expectData(
        await apiClient.POST('/admin/organizations/merge', {
          params: { header },
          body: { ...common, organization_ids: all.map((i) => i.id) },
        }),
      )
    }
    const path = merge.target === 'achievement' ? '/admin/achievements/merge' : '/admin/scholars/merge'
    return expectData(
      await apiClient.POST(path, {
        params: { header },
        body: { ...common, absorbed_ids: absorbed.map((i) => i.id), field_choices: {} },
      }),
    )
  })
  if (res) {
    mergeResult.value = res
    merge.confirmed = false
    absorbedEntities.value = []
    const refreshed = await fetchAdminEntity(merge.target, res.survivor_id)
    if (refreshed) survivorEntity.value = refreshed
  }
}

watch(
  () => merge.target,
  (next) => {
    lookupKind.value = next
    lookupResults.value = []
    survivorEntity.value = null
    absorbedEntities.value = []
    mergeResult.value = null
  },
)

// ===== Tab 3: Visual Entity Split (Checkbox Partitioning, Zero Hand-Typed Version) =====
const splitTarget = ref<Target>('scholar')
const splitEntity = ref<EntityCtx | null>(null)
const splitGroupBIds = ref<string[]>([])
const splitNewName = ref('')
const splitReason = ref('')
const splitConfirmed = ref(false)
const splitResult = ref<Schemas['Resp_SplitResult'] | null>(null)
const splitter = useMutation()
const { pending: splitting, error: splitError } = splitter

async function selectSplitEntity(kind: Target, id: string) {
  splitTarget.value = kind
  splitResult.value = null
  splitGroupBIds.value = []
  splitError.value = ''
  const ctx = await fetchAdminEntity(kind, id)
  if (ctx) {
    splitEntity.value = ctx
    splitNewName.value = `${ctx.title}（拆分独立）`
  }
}

const splitItems = computed(() => {
  if (!splitEntity.value) return []
  return splitTarget.value === 'achievement'
    ? splitEntity.value.source_records.map((r) => ({ id: r.id, title: `${r.source_name} · ${r.title}`, meta: r.quality_status }))
    : splitEntity.value.contributions.map((c) => ({ id: c.id, title: `${c.raw_name}${c.affiliation_name ? ` (${c.affiliation_name})` : ''}`, meta: c.role }))
})

async function executeSplit() {
  const ctx = splitEntity.value
  if (!ctx) return
  splitResult.value = null
  const groupA = splitItems.value.map((i) => i.id).filter((id) => !splitGroupBIds.value.includes(id))
  const groupB = splitGroupBIds.value
  const res = await splitter.runWrite(async (key) => {
    if (!groupA.length || !groupB.length) {
      throw new Error('原对象保留组与拆出新对象组均须至少保留 1 条记录。')
    }
    const header = { 'Idempotency-Key': key }
    if (splitTarget.value === 'scholar') {
      return expectData(
        await apiClient.POST('/admin/scholars/{scholar_id}/split', {
          params: { path: { scholar_id: ctx.id }, header },
          body: {
            expected_version: ctx.version,
            reason: splitReason.value.trim(),
            retained_partition: 0,
            contribution_partitions: [
              {
                source_person_mapping_ids: [],
                contribution_ids: groupA,
                scholar_spec: {
                  name: ctx.title,
                  aliases: ctx.aliases,
                  biography: '',
                  topic_ids: [],
                  source_author_key: null,
                  orcid: null,
                  evidence: [{ kind: 'public_url', url: 'https://openalex.org/', explanation: splitReason.value.trim() || '保留学者主体' }],
                },
              },
              {
                source_person_mapping_ids: [],
                contribution_ids: groupB,
                scholar_spec: {
                  name: splitNewName.value.trim() || ctx.title,
                  aliases: [],
                  biography: '',
                  topic_ids: [],
                  source_author_key: null,
                  orcid: null,
                  evidence: [{ kind: 'public_url', url: 'https://openalex.org/', explanation: splitReason.value.trim() || '拆出独立学者' }],
                },
              },
            ],
          },
        }),
      )
    }
    return expectData(
      await apiClient.POST('/admin/achievements/{achievement_id}/split', {
        params: { path: { achievement_id: ctx.id }, header },
        body: {
          expected_version: ctx.version,
          reason: splitReason.value.trim(),
          field_choices: {},
          source_partitions: [
            {
              source_record_ids: groupA,
              achievement_spec: {
                type: 'paper',
                title: ctx.title,
                statistical_year: null,
                date_precision: 'year',
                data_scope: 'real',
                type_details: { type: 'paper', paper_kind: 'article', doi: null, venue: null, published_on: null, abstract: null, open_access_url: null },
                source_url: 'https://openalex.org/',
                source_explanation: splitReason.value.trim(),
                people: [],
                organizations: [],
                topic_ids: [],
                keywords: [],
              },
            },
            {
              source_record_ids: groupB,
              achievement_spec: {
                type: 'paper',
                title: splitNewName.value.trim() || `${ctx.title}（拆分）`,
                statistical_year: null,
                date_precision: 'year',
                data_scope: 'real',
                type_details: { type: 'paper', paper_kind: 'article', doi: null, venue: null, published_on: null, abstract: null, open_access_url: null },
                source_url: 'https://openalex.org/',
                source_explanation: splitReason.value.trim(),
                people: [],
                organizations: [],
                topic_ids: [],
                keywords: [],
              },
            },
          ],
        },
      }),
    )
  })
  if (res) {
    splitResult.value = res
    splitConfirmed.value = false
    await selectSplitEntity(splitTarget.value, ctx.id)
  }
}

// ===== Tab 4: Field Override & Restore (Both Override AND Clear) =====
const fieldTarget = ref<Target>('achievement')
const fieldEntity = ref<EntityCtx | null>(null)
const fieldMode = ref<'override' | 'clear'>('override')
const fieldName = ref('')
const fieldManualValue = ref('')
const fieldEvidenceUrl = ref('')
const fieldSourceRecordId = ref('')
const fieldReason = ref('')
const fieldNotice = ref('')
const fieldWriter = useMutation()
const { pending: savingField, error: fieldError } = fieldWriter

const editableFieldOptions = computed(() =>
  fieldTarget.value === 'scholar'
    ? [
        { value: 'name', label: '学者姓名' },
        { value: 'biography', label: '个人简介' },
      ]
    : [
        { value: 'title', label: '成果题名' },
        { value: 'statistical_year', label: '统计年份' },
      ],
)

async function selectFieldEntity(kind: Target, id: string) {
  fieldTarget.value = kind
  fieldNotice.value = ''
  fieldError.value = ''
  const ctx = await fetchAdminEntity(kind, id)
  if (ctx) {
    fieldEntity.value = ctx
    fieldName.value = editableFieldOptions.value[0]?.value ?? ''
    fieldSourceRecordId.value = ctx.source_records[0]?.id ?? ''
  }
}

async function submitFieldDecision() {
  const ctx = fieldEntity.value
  if (!ctx || !fieldName.value) return
  fieldNotice.value = ''
  const res = await fieldWriter.runWrite(async (key) => {
    const header = { 'Idempotency-Key': key }
    if (fieldMode.value === 'override') {
      const value = fieldName.value === 'statistical_year' ? Number(fieldManualValue.value) : fieldManualValue.value.trim()
      const ev: Schemas['Evidence'][] = [
        {
          kind: 'public_url',
          url: fieldEvidenceUrl.value.trim(),
          explanation: fieldReason.value.trim(),
        },
      ]
      return expectData(
        await apiClient.POST('/admin/field-decisions/manual', {
          params: { header },
          body: {
            target_type: fieldTarget.value,
            target_id: ctx.id,
            field_name: fieldName.value,
            expected_version: ctx.version,
            value_choice: {
              kind: 'manual',
              value,
              evidence: ev,
            },
            evidence: ev,
            reason: fieldReason.value.trim(),
          },
        }),
      )
    }
    const src = ctx.source_records.find((r) => r.id === fieldSourceRecordId.value)
    if (!src) throw new Error('请选择用于恢复字段值的原始来源记录。')
    return expectData(
      await apiClient.POST('/admin/field-decisions/clear', {
        params: { header },
        body: {
          target_type: fieldTarget.value,
          target_id: ctx.id,
          field_name: fieldName.value,
          expected_version: ctx.version,
          source_record_version: {
            source_record_id: src.id,
            version: src.version,
          },
          reason: fieldReason.value.trim(),
        },
      }),
    )
  })
  if (res) {
    fieldNotice.value = fieldMode.value === 'override' ? '已保存人工字段覆盖决定。' : '已清除人工覆盖并恢复来源值。'
    fieldManualValue.value = ''
    await selectFieldEntity(fieldTarget.value, ctx.id)
  }
}

onMounted(async () => {
  void loadAiCandidates()
  const qTarget = route.query.target
  const qId = typeof route.query.id === 'string' ? route.query.id : ''
  const qAction = route.query.action
  if (qId && (qTarget === 'achievement' || qTarget === 'scholar' || qTarget === 'organization')) {
    if (qAction === 'merge') {
      activeTab.value = 'merge'
      merge.target = qTarget
      await loadMergeEntity(qTarget, qId, 'survivor')
    } else if (qAction === 'split' && qTarget !== 'organization') {
      activeTab.value = 'split'
      await selectSplitEntity(qTarget, qId)
    } else if ((qAction === 'override' || qAction === 'clear') && qTarget !== 'organization') {
      activeTab.value = 'fields'
      fieldMode.value = qAction === 'clear' ? 'clear' : 'override'
      await selectFieldEntity(qTarget, qId)
    }
  }
})
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <GitMerge class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[18px] font-semibold tracking-tight text-ink">数据治理与 AI 消歧</h1>
        <InfoTip text="自动读取实体最新版本号与来源上下文，无需手填 UUID、版本号或 JSON。所有写入操作均留存完整审计轨迹。" />
      </div>
    </header>

    <!-- 4-Tab Governance Switcher -->
    <div class="inline-flex flex-wrap rounded-[var(--radius-md)] border border-hairline bg-surface p-1">
      <button
        type="button"
        :class="['inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors', activeTab === 'ai' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink']"
        @click="activeTab = 'ai'"
      >
        <Sparkles class="h-3.5 w-3.5" />
        <span>AI 跨语种消歧</span>
      </button>
      <button
        type="button"
        :class="['inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors', activeTab === 'merge' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink']"
        @click="activeTab = 'merge'"
      >
        <GitMerge class="h-3.5 w-3.5" />
        <span>实体合并</span>
      </button>
      <button
        type="button"
        :class="['inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors', activeTab === 'split' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink']"
        @click="activeTab = 'split'"
      >
        <Scissors class="h-3.5 w-3.5" />
        <span>实体拆分</span>
      </button>
      <button
        type="button"
        :class="['inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] px-3.5 py-1.5 text-[13px] font-medium transition-colors', activeTab === 'fields' ? 'bg-brand text-white' : 'text-ink-secondary hover:text-ink']"
        @click="activeTab = 'fields'"
      >
        <RotateCcw class="h-3.5 w-3.5" />
        <span>字段覆写与恢复</span>
      </button>
    </div>

    <!-- TAB 1: AI Cross-Lingual Disambiguation -->
    <section v-if="activeTab === 'ai'" class="console-card console-stack">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="m-0 text-[15px] font-semibold text-ink">同机构中英文学者消歧队列</h2>
          <span class="tag" :class="aiConfigured ? 'tag-success' : 'tag-info'">
            {{ aiConfigured ? `AI 已就绪：${aiModelLabel ?? 'LLM'}` : '规则研判模式' }}
          </span>
        </div>
        <button type="button" class="btn-secondary btn-sm" :disabled="loadingCandidates" @click="loadAiCandidates">
          <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': loadingCandidates }" />
          <span>{{ loadingCandidates ? '扫描中…' : '刷新候选队列' }}</span>
        </button>
      </div>

      <p v-if="candidatesError" class="console-error m-0">{{ candidatesError }}</p>
      <p v-if="aiActionError" class="console-error m-0">{{ aiActionError }}</p>
      <p v-if="aiActionNotice" class="console-notice m-0" role="status">{{ aiActionNotice }}</p>

      <div v-if="loadingCandidates && !aiCandidates.length" class="py-6 text-center text-[13px] text-ink-muted">
        正在基于本人署名机构与拼音规则扫描候选…
      </div>
      <div v-else-if="!aiCandidates.length" class="console-empty">
        <strong>当前未检出待消歧的跨语种学者候选</strong>
        <p class="console-muted">当库中同时存在英文论文学者与同校中文项目/专利/获奖署名时，候选会自动出现在此处。</p>
      </div>

      <div v-else class="space-y-3">
        <article
          v-for="item in aiCandidates"
          :key="candidateKey(item)"
          class="rounded-[var(--radius-md)] border border-hairline bg-canvas p-3.5 space-y-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2 text-[12.5px]">
              <span class="tag" :class="item.pair_kind === 'scholar_merge' ? 'tag-brand' : 'tag-info'">
                {{ item.pair_kind === 'scholar_merge' ? '学者合并候选' : '成果跨源归属候选' }}
              </span>
              <span class="font-semibold text-ink">{{ item.organization_name }}</span>
              <span class="text-ink-secondary">· {{ item.match_reason }}</span>
              <span class="tag tag-neutral tabular-nums">规则匹配 {{ item.deterministic_score }} 分</span>
            </div>
            <button
              type="button"
              class="btn-secondary btn-sm"
              :disabled="aiJudgingKey === candidateKey(item)"
              @click="judgeCandidate(item)"
            >
              <Sparkles class="h-3.5 w-3.5" />
              <span>{{ aiJudgingKey === candidateKey(item) ? '研判中…' : 'AI 语义研判' }}</span>
            </button>
          </div>

          <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
            <div class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3 space-y-1">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[11px] font-semibold text-brand">保留主学者</span>
                <RouterLink :to="`/scholars/${item.primary_scholar.id}`" class="inline-flex items-center gap-1 text-[11.5px]">
                  <span>门户</span>
                  <ExternalLink class="h-3 w-3" />
                </RouterLink>
              </div>
              <div class="text-[14px] font-semibold text-ink">{{ item.primary_scholar.name }}</div>
              <div class="text-[12px] text-ink-secondary">已关联 {{ item.primary_scholar.work_count }} 项成果</div>
              <ul v-if="item.primary_scholar.sample_titles.length" class="m-0 pl-4 text-[11.5px] text-ink-muted">
                <li v-for="(t, i) in item.primary_scholar.sample_titles" :key="i" class="truncate">{{ t }}</li>
              </ul>
            </div>

            <div v-if="item.pair_kind === 'scholar_merge' && item.secondary_scholar" class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3 space-y-1">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[11px] font-semibold text-sem-warn">待并入学者</span>
                <RouterLink :to="`/scholars/${item.secondary_scholar.id}`" class="inline-flex items-center gap-1 text-[11.5px]">
                  <span>门户</span>
                  <ExternalLink class="h-3 w-3" />
                </RouterLink>
              </div>
              <div class="text-[14px] font-semibold text-ink">{{ item.secondary_scholar.name }}</div>
              <div class="text-[12px] text-ink-secondary">已关联 {{ item.secondary_scholar.work_count }} 项成果</div>
              <ul v-if="item.secondary_scholar.sample_titles.length" class="m-0 pl-4 text-[11.5px] text-ink-muted">
                <li v-for="(t, i) in item.secondary_scholar.sample_titles" :key="i" class="truncate">{{ t }}</li>
              </ul>
            </div>

            <div v-else class="rounded-[var(--radius-sm)] border border-hairline bg-surface p-3 space-y-2">
              <div class="flex items-center justify-between text-[11.5px]">
                <span class="font-semibold text-sem-warn">
                  待确认归属的未关联成果（已勾选 {{ (aiSelectedContribs[candidateKey(item)] ?? []).length }} / {{ item.unlinked_contributions.length }}）
                </span>
              </div>
              <div class="max-h-44 overflow-y-auto divide-y divide-hairline rounded border border-hairline bg-canvas/50">
                <label
                  v-for="c in item.unlinked_contributions"
                  :key="c.contribution_id"
                  class="flex cursor-pointer items-start gap-2 px-2.5 py-1.5 text-[12px]"
                >
                  <input
                    type="checkbox"
                    class="mt-0.5 accent-brand"
                    :checked="(aiSelectedContribs[candidateKey(item)] ?? []).includes(c.contribution_id)"
                    @change="toggleContribSelection(candidateKey(item), c.contribution_id)"
                  />
                  <span class="min-w-0 flex-1">
                    <span class="block truncate font-medium text-ink">{{ c.achievement_title }}</span>
                    <span class="block text-[11px] text-ink-muted">
                      署名 {{ c.raw_name }} · {{ c.achievement_type }} · {{ c.year ?? '年份未知' }}
                      <a v-if="c.source_url" :href="c.source_url" target="_blank" rel="noopener noreferrer" class="ml-1.5">来源证据</a>
                    </span>
                  </span>
                </label>
              </div>
            </div>
          </div>

          <!-- AI Verdict Card -->
          <div
            v-if="aiVerdicts[candidateKey(item)]"
            class="rounded-[var(--radius-sm)] border border-brand/30 bg-surface p-3 space-y-1.5 text-[12.5px]"
          >
            <div class="flex flex-wrap items-center gap-2">
              <span
                class="tag"
                :class="aiVerdicts[candidateKey(item)].verdict === 'likely_same' ? 'tag-success' : aiVerdicts[candidateKey(item)].verdict === 'different' ? 'tag-danger' : 'tag-warn'"
              >
                {{ aiVerdicts[candidateKey(item)].verdict === 'likely_same' ? '建议认定同一人' : aiVerdicts[candidateKey(item)].verdict === 'different' ? '建议认定不同人' : '存在不确定性，建议人工复核' }}
              </span>
              <span class="tabular-nums font-semibold text-ink">置信度 {{ aiVerdicts[candidateKey(item)].confidence }}%</span>
              <span class="text-ink-muted">· 建议规范名：{{ aiVerdicts[candidateKey(item)].recommended_name }}</span>
            </div>
            <ul class="m-0 pl-4 text-ink-secondary">
              <li v-for="(r, idx) in aiVerdicts[candidateKey(item)].reasons" :key="idx">{{ r }}</li>
            </ul>
          </div>

          <div class="flex flex-wrap items-center justify-end gap-2">
            <button
              v-if="item.pair_kind === 'scholar_merge'"
              type="button"
              class="btn-primary btn-sm"
              @click="openMergeFromCandidate(item)"
            >
              <GitMerge class="h-3.5 w-3.5" />
              <span>进入并排合并确认</span>
            </button>
            <button
              v-else
              type="button"
              class="btn-primary btn-sm"
              :disabled="aiLinkingKey === candidateKey(item) || !(aiSelectedContribs[candidateKey(item)] ?? []).length"
              @click="batchLinkSelected(item)"
            >
              <Link2 class="h-3.5 w-3.5" />
              <span>
                {{ aiLinkingKey === candidateKey(item) ? '批量关联中…' : `确认关联已勾选的 ${(aiSelectedContribs[candidateKey(item)] ?? []).length} 项成果` }}
              </span>
            </button>
          </div>
        </article>
      </div>
    </section>

    <!-- TAB 2: Visual Entity Merge -->
    <section v-else-if="activeTab === 'merge'" class="console-stack">
      <div class="console-card console-stack">
        <form class="console-filter-bar" @submit.prevent="searchEntities(merge.target)">
          <label>
            合并对象类型
            <select v-model="merge.target" class="field-select">
              <option value="scholar">学者</option>
              <option value="achievement">成果</option>
              <option value="organization">机构</option>
            </select>
          </label>
          <label class="console-filter-grow">
            搜索待合并的{{ label[merge.target] }}
            <input v-model.trim="lookupKeyword" class="field-input" placeholder="输入姓名、成果题名或机构名称" />
          </label>
          <div class="console-actions">
            <button type="submit" class="btn-primary" :disabled="lookingUp">
              <Search class="h-3.5 w-3.5" />
              <span>{{ lookingUp ? '搜索中…' : '查找' }}</span>
            </button>
          </div>
        </form>
        <p v-if="lookupError" class="console-error m-0">{{ lookupError }}</p>
        <div v-if="lookupResults.length" class="divide-y divide-hairline rounded border border-hairline bg-canvas px-3">
          <div v-for="item in lookupResults" :key="item.id" class="flex flex-wrap items-center justify-between gap-2 py-2 text-[13px]">
            <div class="min-w-0">
              <strong class="text-ink">{{ item.title }}</strong>
              <span class="ml-2 text-[12px] text-ink-muted">{{ item.meta }}</span>
            </div>
            <div class="flex items-center gap-1.5">
              <button type="button" class="btn-secondary btn-sm" :disabled="loadingMergeEntity" @click="loadMergeEntity(merge.target, item.id, 'survivor')">
                设为主保留对象
              </button>
              <button type="button" class="btn-secondary btn-sm" :disabled="loadingMergeEntity" @click="loadMergeEntity(merge.target, item.id, 'absorbed')">
                加入待并入列表
              </button>
            </div>
          </div>
        </div>
      </div>

      <form class="console-card console-form" @submit.prevent="executeMerge">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="m-0 text-[15px] font-semibold text-ink">并排对比与合并确认</h2>
          <button
            v-if="survivorEntity && absorbedEntities.length"
            type="button"
            class="btn-secondary btn-sm"
            @click="swapPrimaryMerge"
          >
            <ArrowLeftRight class="h-3.5 w-3.5" />
            <span>互换主保留与首个并入对象</span>
          </button>
        </div>

        <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
          <div class="rounded-[var(--radius-sm)] border border-brand/35 bg-brand-soft/15 p-3.5 space-y-1.5">
            <div class="text-[11.5px] font-semibold text-brand">保留对象（合并后主实体）</div>
            <template v-if="survivorEntity">
              <div class="text-[15px] font-semibold text-ink">{{ survivorEntity.title }}</div>
              <div class="text-[12px] text-ink-secondary">{{ survivorEntity.summary || survivorEntity.status }}</div>
              <div v-if="survivorEntity.aliases.length" class="text-[12px] text-ink-muted">别名：{{ survivorEntity.aliases.join('、') }}</div>
              <div class="text-[11.5px] text-ink-muted">
                来源记录 {{ survivorEntity.source_records.length }} 条 · 关联贡献 {{ survivorEntity.contributions.length }} 条
              </div>
            </template>
            <p v-else class="m-0 text-[12.5px] text-ink-muted">请先在上方搜索并选择主保留对象。</p>
          </div>

          <div class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 space-y-2">
            <div class="text-[11.5px] font-semibold text-sem-warn">待并入对象（共 {{ absorbedEntities.length }} 项）</div>
            <div v-if="absorbedEntities.length" class="space-y-2">
              <div
                v-for="item in absorbedEntities"
                :key="item.id"
                class="flex items-start justify-between gap-2 rounded border border-hairline bg-surface p-2.5"
              >
                <div class="min-w-0">
                  <div class="font-semibold text-[13.5px] text-ink">{{ item.title }}</div>
                  <div class="text-[12px] text-ink-secondary">{{ item.summary || item.status }}</div>
                </div>
                <button
                  type="button"
                  class="btn-ghost btn-sm text-ink-muted hover:text-sem-danger"
                  @click="absorbedEntities = absorbedEntities.filter((e) => e.id !== item.id)"
                >
                  移除
                </button>
              </div>
            </div>
            <p v-else class="m-0 text-[12.5px] text-ink-muted">请至少加入 1 个待并入对象。</p>
          </div>
        </div>

        <label>
          合并理由（将写入审计日志）
          <textarea v-model.trim="merge.reason" class="field-textarea" required maxlength="1000" rows="2" placeholder="说明确认为同一实体的依据" />
        </label>

        <label class="inline-flex cursor-pointer items-center gap-2 text-[13px]">
          <input v-model="merge.confirmed" type="checkbox" class="accent-brand" required />
          <span>我已核对所有参与合并的对象信息，确认将待并入对象的关联关系迁移至主保留对象。</span>
        </label>

        <p v-if="mergeError" class="console-error m-0">{{ mergeError }}</p>
        <p v-if="mergeResult" class="console-notice m-0" role="status">
          <CheckCircle2 class="inline h-4 w-4 mr-1" />
          已完成合并！主实体最新版本号为 v{{ mergeResult.new_version }}，已吸收 {{ mergeResult.absorbed_ids.length }} 个对象。
        </p>

        <div class="console-actions">
          <button
            type="submit"
            class="btn-primary"
            :disabled="merging || !survivorEntity || !absorbedEntities.length || !merge.confirmed || !merge.reason.trim()"
          >
            {{ merging ? '正在执行合并…' : '确认合并' }}
          </button>
        </div>
      </form>
    </section>

    <!-- TAB 3: Visual Entity Split -->
    <section v-else-if="activeTab === 'split'" class="console-stack">
      <div class="console-card console-stack">
        <form class="console-filter-bar" @submit.prevent="searchEntities(splitTarget)">
          <label>
            拆分对象类型
            <select v-model="splitTarget" class="field-select" @change="splitEntity = null; lookupResults = []">
              <option value="scholar">学者（按成果贡献拆分为两人）</option>
              <option value="achievement">成果（按来源记录拆分为两项）</option>
            </select>
          </label>
          <label class="console-filter-grow">
            搜索待拆分的{{ label[splitTarget] }}
            <input v-model.trim="lookupKeyword" class="field-input" placeholder="输入姓名或成果题名" />
          </label>
          <div class="console-actions">
            <button type="submit" class="btn-primary" :disabled="lookingUp">查找</button>
          </div>
        </form>
        <div v-if="lookupResults.length" class="divide-y divide-hairline rounded border border-hairline bg-canvas px-3">
          <div v-for="item in lookupResults" :key="item.id" class="flex items-center justify-between gap-2 py-2 text-[13px]">
            <span><strong>{{ item.title }}</strong> <span class="text-ink-muted ml-1.5">{{ item.meta }}</span></span>
            <button type="button" class="btn-secondary btn-sm" @click="selectSplitEntity(splitTarget, item.id)">加载可拆分明细</button>
          </div>
        </div>
      </div>

      <form v-if="splitEntity" class="console-card console-form" @submit.prevent="executeSplit">
        <h2 class="m-0 text-[15px] font-semibold text-ink">拆分对象：{{ splitEntity.title }}</h2>
        <p class="m-0 text-[12.5px] text-ink-secondary">
          勾选需要<strong>拆出到新对象</strong>的{{ splitTarget === 'scholar' ? '成果署名记录' : '原始来源记录' }}（未勾选的保留在原对象中，两组均须至少包含 1 条）：
        </p>

        <div v-if="splitItems.length" class="max-h-60 overflow-y-auto divide-y divide-hairline rounded border border-hairline bg-canvas">
          <label v-for="row in splitItems" :key="row.id" class="flex cursor-pointer items-center gap-2.5 px-3 py-2 text-[12.5px]">
            <input v-model="splitGroupBIds" type="checkbox" :value="row.id" class="accent-brand" />
            <span class="flex-1 truncate font-medium text-ink">{{ row.title }}</span>
            <span class="tag tag-neutral text-[11px]">{{ row.meta }}</span>
          </label>
        </div>
        <p v-else class="console-warning m-0">该对象当前没有可供拆分的独立关联记录。</p>

        <div class="console-grid">
          <label>
            拆出新对象的{{ splitTarget === 'scholar' ? '姓名' : '题名' }}
            <input v-model.trim="splitNewName" class="field-input" required maxlength="300" />
          </label>
          <label>
            拆分理由
            <input v-model.trim="splitReason" class="field-input" required maxlength="1000" placeholder="例如：两位同名学者被错误合并，按所属单位拆分" />
          </label>
        </div>

        <label class="inline-flex cursor-pointer items-center gap-2 text-[13px]">
          <input v-model="splitConfirmed" type="checkbox" class="accent-brand" required />
          <span>确认将已勾选的 {{ splitGroupBIds.length }} 条记录拆出为独立对象。</span>
        </label>

        <p v-if="splitError" class="console-error m-0">{{ splitError }}</p>
        <p v-if="splitResult" class="console-notice m-0" role="status">
          拆分成功！已创建新对象并保留原对象标识。
        </p>

        <div class="console-actions">
          <button type="submit" class="btn-primary" :disabled="splitting || !splitConfirmed || !splitGroupBIds.length || splitGroupBIds.length >= splitItems.length">
            {{ splitting ? '拆分中…' : '确认执行拆分' }}
          </button>
        </div>
      </form>
    </section>

    <!-- TAB 4: Field Override & Restore -->
    <section v-else class="console-stack">
      <div class="console-card console-stack">
        <form class="console-filter-bar" @submit.prevent="searchEntities(fieldTarget)">
          <label>
            对象类型
            <select v-model="fieldTarget" class="field-select" @change="fieldEntity = null; lookupResults = []">
              <option value="achievement">成果</option>
              <option value="scholar">学者</option>
            </select>
          </label>
          <label class="console-filter-grow">
            搜索{{ label[fieldTarget] }}
            <input v-model.trim="lookupKeyword" class="field-input" placeholder="输入成果题名或学者姓名" />
          </label>
          <div class="console-actions">
            <button type="submit" class="btn-primary" :disabled="lookingUp">查找</button>
          </div>
        </form>
        <div v-if="lookupResults.length" class="divide-y divide-hairline rounded border border-hairline bg-canvas px-3">
          <div v-for="item in lookupResults" :key="item.id" class="flex items-center justify-between gap-2 py-2 text-[13px]">
            <span><strong>{{ item.title }}</strong> <span class="text-ink-muted ml-1.5">{{ item.meta }}</span></span>
            <button type="button" class="btn-secondary btn-sm" @click="selectFieldEntity(fieldTarget, item.id)">加载字段状态</button>
          </div>
        </div>
      </div>

      <form v-if="fieldEntity" class="console-card console-form" @submit.prevent="submitFieldDecision">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="m-0 text-[15px] font-semibold text-ink">字段治理：{{ fieldEntity.title }}</h2>
          <div class="inline-flex rounded border border-hairline bg-canvas p-0.5 text-[12px]">
            <button type="button" :class="['rounded px-2.5 py-1 font-medium', fieldMode === 'override' ? 'bg-brand text-white' : 'text-ink-secondary']" @click="fieldMode = 'override'">
              设置人工覆写
            </button>
            <button type="button" :class="['rounded px-2.5 py-1 font-medium', fieldMode === 'clear' ? 'bg-brand text-white' : 'text-ink-secondary']" @click="fieldMode = 'clear'">
              清除覆写恢复来源
            </button>
          </div>
        </div>

        <div v-if="fieldEntity.field_decisions.length" class="rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3 space-y-1">
          <div class="text-[12px] font-semibold text-ink-secondary">当前生效字段决定：</div>
          <div v-for="d in fieldEntity.field_decisions" :key="d.field_name" class="flex flex-wrap items-center gap-2 text-[12px]">
            <span class="tag tag-neutral font-mono">{{ d.field_name }}</span>
            <span class="tag" :class="d.source_type === 'manual' ? 'tag-warn' : 'tag-info'">{{ d.source_type === 'manual' ? '人工覆盖' : '来源值' }}</span>
            <span class="text-ink">{{ typeof d.value === 'string' ? d.value : JSON.stringify(d.value) }}</span>
          </div>
        </div>

        <div class="console-grid">
          <label>
            目标字段
            <select v-model="fieldName" class="field-select" required>
              <option v-for="opt in editableFieldOptions" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
            </select>
          </label>
          <label v-if="fieldMode === 'override'">
            人工覆盖新值
            <input v-model="fieldManualValue" class="field-input" required placeholder="输入核实后的规范值" />
          </label>
          <label v-else>
            恢复自原始来源记录
            <select v-model="fieldSourceRecordId" class="field-select" required>
              <option v-for="src in fieldEntity.source_records" :key="src.id" :value="src.id">
                {{ src.source_name }} · {{ src.title }}
              </option>
            </select>
          </label>
        </div>

        <label v-if="fieldMode === 'override'">
          公开核验依据 HTTPS 链接
          <input v-model.trim="fieldEvidenceUrl" class="field-input" type="url" required placeholder="https://..." />
        </label>

        <label>
          操作理由
          <input v-model.trim="fieldReason" class="field-input" required maxlength="1000" placeholder="说明覆写或恢复的原因" />
        </label>

        <p v-if="fieldError" class="console-error m-0">{{ fieldError }}</p>
        <p v-if="fieldNotice" class="console-notice m-0" role="status">{{ fieldNotice }}</p>

        <div class="console-actions">
          <button type="submit" class="btn-primary" :disabled="savingField">
            {{ savingField ? '保存中…' : fieldMode === 'override' ? '保存人工覆写' : '恢复来源值' }}
          </button>
        </div>
      </form>
    </section>
  </section>
</template>
