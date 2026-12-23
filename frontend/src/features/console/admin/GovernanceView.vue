<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  ArrowLeftRight,
  ExternalLink,
  GitMerge,
  RotateCcw,
  Scissors,
  Search,
  Sparkles,
} from '@lucide/vue'
import CopyChip from '../../../shared/ui/CopyChip.vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { parseIds, uuidPattern, type Schemas } from './admin-data'
import { buildChoices, parseJsonObject, type ChoiceInput } from './admin-editors'
import FieldChoices from './FieldChoices.vue'

type Target = 'achievement' | 'scholar'
type MergeTarget = Target | 'organization'
type MergeMember = { id: string; version: number }
type PartitionInput = { records: string; contributions: string; spec: string }
type LookupResult = { id: string; title: string; meta: string; publicPath?: string }

const route = useRoute()
const label = { achievement: '成果', scholar: '学者', organization: '机构' }
const lookupKind = ref<MergeTarget>('scholar')
const lookupKeyword = ref('')
const lookupResults = ref<LookupResult[]>([])
const entityMeta = ref<Record<string, LookupResult>>({})
const { pending: lookingUp, error: lookupError, run: runLookup } = useRequest()

async function searchEntities() {
  const q = lookupKeyword.value.trim()
  const kind = lookupKind.value
  const list = await runLookup(async () => {
    if (kind === 'scholar') {
      const res = expectData(
        await apiClient.POST('/search/scholars', {
          body: { search_query: { mode: 'scholar', q, data_scope: 'mixed', page_size: 8 } },
        }),
      )
      return res.results.map((s) => ({
        id: s.id,
        title: s.name,
        meta: s.source_affiliation_and_years[0] ?? '公开学者门户',
        publicPath: `/scholars/${s.id}?data_scope=mixed`,
      }))
    }
    if (kind === 'achievement') {
      const res = expectData(
        await apiClient.POST('/search/achievements', {
          body: { search_query: { mode: 'achievement', q, data_scope: 'mixed', page_size: 8 } },
        }),
      )
      return res.results.map((a) => ({
        id: a.id,
        title: a.title,
        meta: `${a.type} · ${a.statistical_year ?? '年份未知'} · ${a.data_scope === 'simulated' ? '模拟' : '真实'}`,
        publicPath: `/works/${a.id}?data_scope=${a.data_scope}`,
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
      meta: `标准机构 · 版本 ${o.version}`,
    }))
  })
  if (list) {
    lookupResults.value = list
    const next = { ...entityMeta.value }
    for (const item of list) next[item.id] = item
    entityMeta.value = next
  }
}

async function fetchEntitySummary(kind: MergeTarget, id: string) {
  if (!id || entityMeta.value[id] || kind === 'organization') return
  try {
    if (kind === 'scholar') {
      const resp = await apiClient.GET('/scholars/{scholar_id}', {
        params: { path: { scholar_id: id }, query: { data_scope: 'mixed' } },
      })
      const s = resp.data?.scholar
      if (s) {
        entityMeta.value = {
          ...entityMeta.value,
          [id]: {
            id: s.id,
            title: s.name,
            meta: s.aliases.length ? `别名：${s.aliases.join('、')}` : '公开学者门户',
            publicPath: `/scholars/${s.id}?data_scope=mixed`,
          },
        }
      }
    } else if (kind === 'achievement') {
      const resp = await apiClient.GET('/achievements/{achievement_id}', {
        params: { path: { achievement_id: id }, query: { data_scope: 'mixed' } },
      })
      const a = resp.data?.achievement
      if (a) {
        entityMeta.value = {
          ...entityMeta.value,
          [id]: {
            id: a.id,
            title: a.title,
            meta: `${a.type} · ${a.statistical_year ?? '年份未知'} · ${a.data_scope === 'simulated' ? '模拟' : '真实'}`,
            publicPath: `/works/${a.id}?data_scope=${a.data_scope}`,
          },
        }
      }
    }
  } catch {
    // 忽略不可公开的实体预览
  }
}

function applyLookup(item: LookupResult, slot: 'survivor' | 'absorbed' | 'split' | 'clear') {
  entityMeta.value = { ...entityMeta.value, [item.id]: item }
  if (slot === 'survivor') {
    merge.target = lookupKind.value
    members.value[0].id = item.id
  } else if (slot === 'absorbed') {
    merge.target = lookupKind.value
    const emptySlot = members.value.findIndex((m, idx) => idx > 0 && !m.id)
    if (emptySlot >= 0) members.value[emptySlot].id = item.id
    else members.value.push({ id: item.id, version: 1 })
  } else if (slot === 'split' && lookupKind.value !== 'organization') {
    split.target = lookupKind.value
    split.id = item.id
  } else if (slot === 'clear' && lookupKind.value !== 'organization') {
    fields.target = lookupKind.value
    fields.id = item.id
  }
}

function swapPrimaryMerge() {
  if (members.value.length < 2) return
  const [first, second] = members.value
  members.value.splice(0, 2, second, first)
}

function fillSpecTemplate(index: number) {
  const sample =
    split.target === 'scholar'
      ? { name: '示例学者姓名', aliases: [], biography: '', topic_ids: [] }
      : {
          type: 'paper',
          title: '拆分后规范成果题名',
          statistical_year: 2025,
          date_precision: 'year',
          data_scope: 'real',
          type_details: {
            type: 'paper',
            paper_kind: 'article',
            doi: null,
            venue: null,
            published_on: null,
            abstract: null,
            open_access_url: null,
          },
          source_url: 'https://openalex.org/W0000000001',
          source_explanation: '按原始公开记录拆分',
          people: [],
          organizations: [],
          topic_ids: [],
          keywords: [],
        }
  partitions.value[index].spec = JSON.stringify(sample, null, 2)
}

const merge = reactive({ target: 'scholar' as MergeTarget, reason: '', confirmed: false })
const members = ref<MergeMember[]>([
  { id: '', version: 1 },
  { id: '', version: 1 },
])
const mergeChoices = ref<ChoiceInput[]>([])
const mergeResult = ref<Schemas['Resp_MergeResult'] | null>(null)
const merger = useMutation()
const { pending: merging, error: mergeError } = merger

const hasMergePreview = computed(
  () => Boolean(members.value[0]?.id && members.value[1]?.id),
)

const split = reactive({
  target: 'achievement' as Target,
  id: '',
  version: 1,
  retained: 0,
  reason: '',
  confirmed: false,
})
function newPartition(): PartitionInput {
  return { records: '', contributions: '', spec: '' }
}
const partitions = ref<PartitionInput[]>([newPartition(), newPartition()])
const splitChoices = ref<ChoiceInput[]>([])
const splitResult = ref<Schemas['Resp_SplitResult'] | null>(null)
const splitter = useMutation()
const { pending: splitting, error: splitError } = splitter

const fields = reactive({
  target: 'achievement' as Target,
  id: '',
  version: 1,
  field: '',
  sourceId: '',
  sourceVersion: 1,
  reason: '',
})
const fieldSaved = ref(false)
const fieldWriter = useMutation()
const { pending: clearing, error: clearError } = fieldWriter

function removePartition(index: number) {
  partitions.value.splice(index, 1)
  if (split.retained >= partitions.value.length) split.retained = 0
  else if (split.retained > index) split.retained -= 1
}

async function mergeObjects() {
  mergeResult.value = null
  const result = await merger.runWrite(async (key) => {
    const [survivor, ...absorbed] = members.value
    if (!survivor || !absorbed.length) throw new Error('至少需要两个待合并对象。')
    const ids = members.value.map((item) => item.id)
    if (new Set(ids).size !== ids.length) throw new Error('待合并对象 ID 不能重复。')
    const header = { 'Idempotency-Key': key }
    const common = {
      survivor_id: survivor.id,
      expected_versions: Object.fromEntries(members.value.map((item) => [item.id, item.version])),
      reason: merge.reason.trim(),
    }
    if (merge.target === 'organization') {
      return expectData(
        await apiClient.POST('/admin/organizations/merge', {
          params: { header },
          body: { ...common, organization_ids: ids },
        }),
      )
    }
    const body = {
      ...common,
      absorbed_ids: absorbed.map((item) => item.id),
      field_choices: buildChoices(mergeChoices.value),
    }
    const path = merge.target === 'achievement' ? '/admin/achievements/merge' : '/admin/scholars/merge'
    return expectData(await apiClient.POST(path, { params: { header }, body }))
  })
  if (result) {
    mergeResult.value = result
    merge.confirmed = false
  }
}

async function splitObject() {
  splitResult.value = null
  const result = await splitter.runWrite(async (key) => {
    const recordGroups = partitions.value.map((item) => parseIds(item.records))
    const allRecords = recordGroups.flat()
    if (new Set(allRecords).size !== allRecords.length) throw new Error('来源记录不能重复分组。')
    const header = { 'Idempotency-Key': key }
    const common = { expected_version: split.version, reason: split.reason.trim() }
    if (split.target === 'achievement') {
      const sourcePartitions: Schemas['SourcePartition'][] = partitions.value.map((item, index) => {
        if (!recordGroups[index].length) throw new Error('成果拆分的每组必须包含至少一条来源记录。')
        return {
          source_record_ids: recordGroups[index],
          achievement_spec: parseJsonObject(item.spec, '成果规范') as Schemas['AchievementSpec'],
        }
      })
      return expectData(
        await apiClient.POST('/admin/achievements/{achievement_id}/split', {
          params: { path: { achievement_id: split.id }, header },
          body: {
            ...common,
            source_partitions: sourcePartitions,
            field_choices: buildChoices(splitChoices.value),
          },
        }),
      )
    }
    const contributionGroups = partitions.value.map((item) => parseIds(item.contributions))
    const allContributions = contributionGroups.flat()
    if (new Set(allContributions).size !== allContributions.length) {
      throw new Error('成果人员关联不能重复分组。')
    }
    const contributionPartitions: Schemas['ContributionPartition'][] = partitions.value.map(
      (item, index) => {
        if (!recordGroups[index].length && !contributionGroups[index].length) {
          throw new Error('每组至少包含一条来源人员映射或成果人员关联。')
        }
        return {
          source_person_mapping_ids: recordGroups[index],
          contribution_ids: contributionGroups[index],
          scholar_spec: parseJsonObject(item.spec, '学者规范') as Schemas['ScholarSpec'],
        }
      },
    )
    return expectData(
      await apiClient.POST('/admin/scholars/{scholar_id}/split', {
        params: { path: { scholar_id: split.id }, header },
        body: {
          ...common,
          contribution_partitions: contributionPartitions,
          retained_partition: split.retained,
        },
      }),
    )
  })
  if (result) {
    splitResult.value = result
    split.confirmed = false
  }
}

async function clearOverride() {
  fieldSaved.value = false
  const result = await fieldWriter.runWrite(async (key) =>
    expectData(
      await apiClient.POST('/admin/field-decisions/clear', {
        params: { header: { 'Idempotency-Key': key } },
        body: {
          target_type: fields.target,
          target_id: fields.id,
          field_name: fields.field,
          expected_version: fields.version,
          source_record_version: {
            source_record_id: fields.sourceId,
            version: fields.sourceVersion,
          },
          reason: fields.reason.trim(),
        },
      }),
    ),
  )
  if (result) fieldSaved.value = true
}

// Auto-fetch readable preview when member IDs are valid UUIDs
watch(
  () => members.value.map((m) => m.id).join(','),
  () => {
    for (const m of members.value) {
      if (new RegExp(`^${uuidPattern}$`).test(m.id)) {
        void fetchEntitySummary(merge.target, m.id)
      }
    }
  },
)

// Deep-link prefill from Public Detail Page's Inline Governance Bar
onMounted(() => {
  const qAction = typeof route.query.action === 'string' ? route.query.action : ''
  const qType = typeof route.query.target_type === 'string' ? route.query.target_type : ''
  const qId = typeof route.query.target_id === 'string' ? route.query.target_id : ''
  if (!qId) return
  if (qType === 'scholar' || qType === 'achievement') {
    lookupKind.value = qType
    void fetchEntitySummary(qType, qId)
    if (qAction === 'split') {
      split.target = qType
      split.id = qId
    } else if (qAction === 'override' || qAction === 'clear') {
      fields.target = qType
      fields.id = qId
    } else {
      merge.target = qType
      members.value[0].id = qId
    }
  }
})
</script>

<template>
  <section class="space-y-5">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">对象治理</h1>
        <InfoTip text="通过上方对象查找直接点选实体并排对比，完成重复合并、按证据拆分或字段覆盖清除。" label="对象治理说明" />
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <a class="btn-secondary btn-sm" href="#gov-merge">
          <GitMerge class="h-3.5 w-3.5" />
          <span>对象合并</span>
        </a>
        <a class="btn-secondary btn-sm" href="#gov-split">
          <Scissors class="h-3.5 w-3.5" />
          <span>对象拆分</span>
        </a>
        <a class="btn-secondary btn-sm" href="#gov-clear">
          <RotateCcw class="h-3.5 w-3.5" />
          <span>清除字段覆盖</span>
        </a>
      </div>
    </header>

    <!-- Visual Entity Finder -->
    <section class="rounded-[var(--radius-md)] border border-hairline bg-surface p-4 space-y-3">
      <div class="flex items-center gap-1.5">
        <h2 class="m-0 text-[14px] font-semibold text-ink">对象快速查找助手</h2>
        <InfoTip text="按姓名、题名或机构名搜索实体并一键填入下方合并、拆分或清覆盖表单。" label="对象查找说明" />
      </div>
      <form class="flex flex-wrap items-end gap-2.5" @submit.prevent="searchEntities">
        <label class="w-36 space-y-1">
          <span class="text-[12px] font-medium text-ink-secondary">查找类型</span>
          <select v-model="lookupKind" class="field-select" @change="lookupResults = []">
            <option value="scholar">学者</option>
            <option value="achievement">成果</option>
            <option value="organization">机构</option>
          </select>
        </label>
        <label class="min-w-[220px] flex-1 space-y-1">
          <span class="text-[12px] font-medium text-ink-secondary">关键词（留空浏览前 8 项）</span>
          <input
            v-model="lookupKeyword"
            placeholder="输入姓名、题名或机构名称…"
            class="field-input"
          />
        </label>
        <button type="submit" class="btn-secondary" :disabled="lookingUp">
          <Search class="h-3.5 w-3.5" />
          <span>{{ lookingUp ? '查找中…' : '查找对象' }}</span>
        </button>
      </form>

      <p v-if="lookupError" class="console-error m-0" role="alert">{{ lookupError }}</p>

      <div v-if="lookupResults.length" class="divide-y divide-hairline border-t border-hairline">
        <div
          v-for="item in lookupResults"
          :key="item.id"
          class="flex flex-wrap items-center justify-between gap-2 py-2.5 text-[13px]"
        >
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <RouterLink
                v-if="item.publicPath"
                :to="item.publicPath"
                target="_blank"
                class="inline-flex items-center gap-1 font-medium text-ink no-underline hover:text-brand hover:underline"
              >
                <span class="truncate">{{ item.title }}</span>
                <ExternalLink class="h-3 w-3 shrink-0 text-ink-muted" />
              </RouterLink>
              <strong v-else class="truncate text-ink">{{ item.title }}</strong>
            </div>
            <div class="mt-0.5 flex flex-wrap items-center gap-2 text-[11.5px] text-ink-muted">
              <span>{{ item.meta }}</span>
              <CopyChip :value="item.id" :display="item.id.slice(0, 12) + '…'" compact />
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              class="btn-secondary btn-sm"
              @click="applyLookup(item, 'survivor')"
            >
              设为保留对象
            </button>
            <button
              type="button"
              class="btn-secondary btn-sm"
              @click="applyLookup(item, 'absorbed')"
            >
              设为被吸收对象
            </button>
            <button
              v-if="lookupKind !== 'organization'"
              type="button"
              class="btn-ghost btn-sm"
              @click="applyLookup(item, 'split')"
            >
              待拆分
            </button>
            <button
              v-if="lookupKind !== 'organization'"
              type="button"
              class="btn-ghost btn-sm"
              @click="applyLookup(item, 'clear')"
            >
              清覆盖
            </button>
          </div>
        </div>
      </div>
    </section>

    <!-- 1. Object Merge with Side-by-Side Comparison -->
    <form
      id="gov-merge"
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-4"
      @submit.prevent="mergeObjects"
    >
      <div class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-3">
        <div class="flex items-center gap-2">
          <GitMerge class="h-4 w-4 text-brand" />
          <h2 class="m-0 text-[16px] font-semibold text-ink">对象合并</h2>
          <span class="tag tag-danger">不可逆操作</span>
        </div>
        <button
          v-if="members.length >= 2 && (members[0].id || members[1].id)"
          type="button"
          class="btn-secondary btn-sm"
          @click="swapPrimaryMerge"
        >
          <ArrowLeftRight class="h-3.5 w-3.5" />
          <span>互换保留项</span>
        </button>
      </div>

      <!-- Visual Side-by-Side Comparison when 2 entities are chosen -->
      <div
        v-if="hasMergePreview"
        class="grid grid-cols-1 gap-3 rounded-[var(--radius-sm)] border border-brand/25 bg-brand-soft/35 p-3.5 md:grid-cols-2"
      >
        <div class="rounded-[var(--radius-sm)] border border-brand/30 bg-surface p-3">
          <div class="mb-1 flex items-center justify-between">
            <span class="tag tag-success">保留主对象（Survivor）</span>
            <span class="font-mono text-[11.5px] text-ink-muted">v{{ members[0].version }}</span>
          </div>
          <div class="text-[13.5px] font-semibold text-ink">
            {{ entityMeta[members[0].id]?.title ?? members[0].id }}
          </div>
          <div class="mt-0.5 text-[12px] text-ink-secondary">
            {{ entityMeta[members[0].id]?.meta ?? '已填入对象 ID' }}
          </div>
        </div>

        <div class="rounded-[var(--radius-sm)] border border-sem-danger/25 bg-surface p-3">
          <div class="mb-1 flex items-center justify-between">
            <span class="tag tag-danger">将被吸收（自动重定向至主对象）</span>
            <span class="font-mono text-[11.5px] text-ink-muted">v{{ members[1].version }}</span>
          </div>
          <div class="text-[13.5px] font-semibold text-ink">
            {{ entityMeta[members[1].id]?.title ?? members[1].id }}
          </div>
          <div class="mt-0.5 text-[12px] text-ink-secondary">
            {{ entityMeta[members[1].id]?.meta ?? '已填入对象 ID' }}
          </div>
        </div>
      </div>

      <div class="max-w-xs space-y-1">
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">对象类型</span>
          <select v-model="merge.target" class="field-select">
            <option v-for="(name, value) in label" :key="value" :value="value">{{ name }}</option>
          </select>
        </label>
      </div>

      <div class="space-y-2.5">
        <div
          v-for="(member, index) in members"
          :key="index"
          class="flex flex-wrap items-end gap-2.5"
        >
          <label class="min-w-[260px] flex-1 space-y-1">
            <span class="text-[12.5px] font-medium text-ink">
              {{ index === 0 ? '保留对象 ID' : '被吸收对象 ' + index + ' ID' }}
            </span>
            <input
              v-model.trim="member.id"
              required
              :pattern="uuidPattern"
              placeholder="可从上方助手一键填入 UUID"
              class="field-input font-mono text-[12px]"
            />
          </label>
          <label class="w-28 space-y-1">
            <span class="text-[12.5px] font-medium text-ink">当前版本</span>
            <input
              v-model.number="member.version"
              type="number"
              min="1"
              required
              class="field-input tabular-nums"
            />
          </label>
          <button
            v-if="index > 1"
            type="button"
            class="btn-danger-outline btn-sm"
            @click="members.splice(index, 1)"
          >
            移除此对象
          </button>
        </div>
      </div>

      <div v-if="members.length < (merge.target === 'organization' ? 100 : 101)">
        <button
          type="button"
          class="btn-secondary btn-sm"
          @click="members.push({ id: '', version: 1 })"
        >
          添加被吸收对象
        </button>
      </div>

      <FieldChoices v-if="merge.target !== 'organization'" v-model="mergeChoices" />

      <label class="block space-y-1">
        <span class="text-[12.5px] font-medium text-ink">合并理由</span>
        <textarea v-model.trim="merge.reason" required maxlength="1000" rows="2" class="field-textarea" />
      </label>

      <label class="inline-flex cursor-pointer items-center gap-2 text-[13px] text-ink">
        <input v-model="merge.confirmed" type="checkbox" required class="accent-brand" />
        <span>已核对全部对象版本与冲突字段，确认保留所选对象。</span>
      </label>

      <div class="flex items-center gap-2">
        <button class="btn-danger" :disabled="merging">提交合并</button>
      </div>

      <p v-if="mergeError" class="console-error m-0" role="alert">{{ mergeError }}</p>
      <p v-if="mergeResult" class="console-notice m-0" role="status">
        合并已保存。保留对象 {{ mergeResult.survivor_id }}，新版本 {{ mergeResult.new_version }}，变更编号 {{ mergeResult.change_id }}。
      </p>
    </form>

    <!-- 2. Object Split -->
    <form
      id="gov-split"
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-4"
      @submit.prevent="splitObject"
    >
      <div class="flex items-center justify-between gap-2 border-b border-hairline pb-3">
        <div class="flex items-center gap-2">
          <Scissors class="h-4 w-4 text-sem-warn" />
          <h2 class="m-0 text-[16px] font-semibold text-ink">对象拆分</h2>
          <span class="tag tag-warn">高风险变更</span>
        </div>
      </div>

      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">对象类型</span>
          <select v-model="split.target" class="field-select">
            <option value="achievement">成果</option>
            <option value="scholar">学者</option>
          </select>
        </label>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">原对象 ID</span>
          <input v-model.trim="split.id" required :pattern="uuidPattern" placeholder="输入原实体 UUID" class="field-input font-mono text-[12px]" />
        </label>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">当前版本</span>
          <input v-model.number="split.version" type="number" min="1" required class="field-input tabular-nums" />
        </label>
      </div>

      <fieldset
        v-for="(partition, index) in partitions"
        :key="index"
        class="rounded-[var(--radius-sm)] border border-hairline bg-canvas/70 p-4 space-y-3"
      >
        <legend class="px-1.5 text-[12.5px] font-semibold text-ink">分组 {{ index + 1 }}</legend>
        <label class="block space-y-1">
          <span class="text-[12px] font-medium text-ink-secondary">
            {{ split.target === 'achievement' ? '来源记录 ID' : '来源人员映射 ID' }}（逗号或换行分隔）
          </span>
          <textarea
            v-model="partition.records"
            :required="split.target === 'achievement'"
            rows="2"
            class="field-textarea font-mono text-[12px]"
          />
        </label>
        <label v-if="split.target === 'scholar'" class="block space-y-1">
          <span class="text-[12px] font-medium text-ink-secondary">
            成果人员关联 ID（逗号或换行分隔）
          </span>
          <textarea v-model="partition.contributions" rows="2" class="field-textarea font-mono text-[12px]" />
        </label>
        <label class="block space-y-1">
          <span class="text-[12px] font-medium text-ink-secondary">
            分组对象规范（{{ split.target === 'achievement' ? 'AchievementSpec' : 'ScholarSpec' }} JSON）
          </span>
          <textarea
            v-model="partition.spec"
            required
            rows="4"
            spellcheck="false"
            class="field-textarea font-mono text-[12px]"
          />
        </label>
        <div class="flex flex-wrap gap-2">
          <button type="button" class="btn-secondary btn-sm" @click="fillSpecTemplate(index)">
            <Sparkles class="h-3.5 w-3.5" />
            <span>填充规范 JSON 示例</span>
          </button>
          <button
            v-if="partitions.length > 2"
            type="button"
            class="btn-danger-outline btn-sm"
            @click="removePartition(index)"
          >
            移除此组
          </button>
        </div>
      </fieldset>

      <div>
        <button
          type="button"
          class="btn-secondary btn-sm"
          @click="partitions.push(newPartition())"
        >
          添加分组
        </button>
      </div>

      <FieldChoices v-if="split.target === 'achievement'" v-model="splitChoices" />
      <label v-else class="block max-w-xs space-y-1">
        <span class="text-[12.5px] font-medium text-ink">保留原学者 ID 的分组</span>
        <select v-model="split.retained" class="field-select">
          <option v-for="(_, index) in partitions" :key="index" :value="index">
            分组 {{ index + 1 }}
          </option>
        </select>
      </label>

      <label class="block space-y-1">
        <span class="text-[12.5px] font-medium text-ink">拆分理由</span>
        <textarea v-model.trim="split.reason" required maxlength="1000" rows="2" class="field-textarea" />
      </label>
      <label class="inline-flex cursor-pointer items-center gap-2 text-[13px] text-ink">
        <input v-model="split.confirmed" type="checkbox" required class="accent-brand" />
        <span>已核对全部证据及分组，确认拆分。</span>
      </label>
      <div>
        <button class="btn-danger" :disabled="splitting">提交拆分</button>
      </div>
      <p v-if="splitError" class="console-error m-0" role="alert">{{ splitError }}</p>
      <p v-if="splitResult" class="console-notice m-0" role="status">
        拆分已保存。结果对象 {{ splitResult.replacement_ids.join('、') }}，变更编号 {{ splitResult.change_id }}。
      </p>
    </form>

    <!-- 3. Clear Field Override -->
    <form
      id="gov-clear"
      class="rounded-[var(--radius-md)] border border-hairline bg-surface p-5 space-y-4"
      @submit.prevent="clearOverride"
    >
      <div class="flex items-center justify-between gap-2 border-b border-hairline pb-3">
        <div class="flex items-center gap-2">
          <RotateCcw class="h-4 w-4 text-ink-secondary" />
          <h2 class="m-0 text-[16px] font-semibold text-ink">清除字段人工覆盖</h2>
          <span class="tag tag-warn">恢复来源值</span>
        </div>
      </div>

      <p class="m-0 text-[12.5px] text-ink-secondary">
        指定需要重新采用的来源记录与版本，操作后该字段将重新受对应来源数据驱动。
      </p>

      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">对象类型</span>
          <select v-model="fields.target" class="field-select">
            <option value="achievement">成果</option>
            <option value="scholar">学者</option>
          </select>
        </label>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">对象 ID</span>
          <input v-model.trim="fields.id" required :pattern="uuidPattern" class="field-input font-mono text-[12px]" />
        </label>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">对象版本</span>
          <input v-model.number="fields.version" type="number" min="1" required class="field-input tabular-nums" />
        </label>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">字段名</span>
          <input v-model.trim="fields.field" required maxlength="100" placeholder="例如：title / venue" class="field-input font-mono text-[12px]" />
        </label>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">来源记录 ID</span>
          <input v-model.trim="fields.sourceId" required :pattern="uuidPattern" class="field-input font-mono text-[12px]" />
        </label>
        <label class="block space-y-1">
          <span class="text-[12.5px] font-medium text-ink">来源记录版本</span>
          <input v-model.number="fields.sourceVersion" type="number" min="1" required class="field-input tabular-nums" />
        </label>
      </div>

      <label class="block space-y-1">
        <span class="text-[12.5px] font-medium text-ink">处理理由</span>
        <textarea v-model.trim="fields.reason" required maxlength="1000" rows="2" class="field-textarea" />
      </label>
      <div>
        <button class="btn-danger-outline" :disabled="clearing">清除覆盖并采用来源</button>
      </div>
      <p v-if="clearError" class="console-error m-0" role="alert">{{ clearError }}</p>
      <p v-if="fieldSaved" class="console-notice m-0" role="status">
        已清除人工覆盖并采用所选来源版本。
      </p>
    </form>
  </section>
</template>
