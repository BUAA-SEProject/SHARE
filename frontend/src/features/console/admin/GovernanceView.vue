<script setup lang="ts">
import { reactive, ref } from 'vue'
import { RouterLink } from 'vue-router'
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

const label = { achievement: '成果', scholar: '学者', organization: '机构' }
const lookupKind = ref<MergeTarget>('scholar')
const lookupKeyword = ref('')
const lookupResults = ref<LookupResult[]>([])
const { pending: lookingUp, error: lookupError, run: runLookup } = useRequest()

async function searchEntities() {
  const q = lookupKeyword.value.trim()
  const kind = lookupKind.value
  const list = await runLookup(async () => {
    if (kind === 'scholar') {
      const res = expectData(await apiClient.POST('/search/scholars', {
        body: { search_query: { mode: 'scholar', q, data_scope: 'mixed', page_size: 8 } },
      }))
      return res.results.map((s) => ({
        id: s.id,
        title: s.name,
        meta: s.source_affiliation_and_years[0] ?? '公开学者门户',
        publicPath: `/scholars/${s.id}?data_scope=mixed`,
      }))
    }
    if (kind === 'achievement') {
      const res = expectData(await apiClient.POST('/search/achievements', {
        body: { search_query: { mode: 'achievement', q, data_scope: 'mixed', page_size: 8 } },
      }))
      return res.results.map((a) => ({
        id: a.id,
        title: a.title,
        meta: `${a.type} · ${a.statistical_year ?? '年份未知'} · ${a.data_scope === 'simulated' ? '模拟' : '真实'}`,
        publicPath: `/works/${a.id}?data_scope=${a.data_scope}`,
      }))
    }
    const res = expectData(await apiClient.GET('/organizations', {
      params: { query: { q: q || undefined, page_size: 8 } },
    }))
    return res.items.map((o) => ({
      id: o.id,
      title: o.name,
      meta: `标准机构 · 版本 ${o.version}`,
    }))
  })
  if (list) lookupResults.value = list
}

function applyLookup(id: string, slot: 'survivor' | 'absorbed' | 'split' | 'clear') {
  if (slot === 'survivor') {
    merge.target = lookupKind.value
    members.value[0].id = id
  } else if (slot === 'absorbed') {
    merge.target = lookupKind.value
    const emptySlot = members.value.findIndex((m, idx) => idx > 0 && !m.id)
    if (emptySlot >= 0) members.value[emptySlot].id = id
    else members.value.push({ id, version: 1 })
  } else if (slot === 'split' && lookupKind.value !== 'organization') {
    split.target = lookupKind.value
    split.id = id
  } else if (slot === 'clear' && lookupKind.value !== 'organization') {
    fields.target = lookupKind.value
    fields.id = id
  }
}

function fillSpecTemplate(index: number) {
  const sample = split.target === 'scholar'
    ? { name: '示例学者姓名', aliases: [], biography: '', topic_ids: [] }
    : {
        type: 'paper',
        title: '拆分后规范成果题名',
        statistical_year: 2025,
        date_precision: 'year',
        data_scope: 'real',
        type_details: { type: 'paper', paper_kind: 'article', doi: null, venue: null, published_on: null, abstract: null, open_access_url: null },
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
const members = ref<MergeMember[]>([{ id: '', version: 1 }, { id: '', version: 1 }])
const mergeChoices = ref<ChoiceInput[]>([])
const mergeResult = ref<Schemas['Resp_MergeResult'] | null>(null)
const merger = useMutation()
const { pending: merging, error: mergeError } = merger

const split = reactive({ target: 'achievement' as Target, id: '', version: 1, retained: 0, reason: '', confirmed: false })
function newPartition(): PartitionInput {
  return { records: '', contributions: '', spec: '' }
}
const partitions = ref<PartitionInput[]>([newPartition(), newPartition()])
const splitChoices = ref<ChoiceInput[]>([])
const splitResult = ref<Schemas['Resp_SplitResult'] | null>(null)
const splitter = useMutation()
const { pending: splitting, error: splitError } = splitter

const fields = reactive({ target: 'achievement' as Target, id: '', version: 1, field: '', sourceId: '', sourceVersion: 1, reason: '' })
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
      return expectData(await apiClient.POST('/admin/organizations/merge', {
        params: { header }, body: { ...common, organization_ids: ids },
      }))
    }
    const body = { ...common, absorbed_ids: absorbed.map((item) => item.id), field_choices: buildChoices(mergeChoices.value) }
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
      return expectData(await apiClient.POST('/admin/achievements/{achievement_id}/split', {
        params: { path: { achievement_id: split.id }, header },
        body: { ...common, source_partitions: sourcePartitions, field_choices: buildChoices(splitChoices.value) },
      }))
    }
    const contributionGroups = partitions.value.map((item) => parseIds(item.contributions))
    const allContributions = contributionGroups.flat()
    if (new Set(allContributions).size !== allContributions.length) throw new Error('成果人员关联不能重复分组。')
    const contributionPartitions: Schemas['ContributionPartition'][] = partitions.value.map((item, index) => {
      if (!recordGroups[index].length && !contributionGroups[index].length) throw new Error('每组至少包含一条来源人员映射或成果人员关联。')
      return {
        source_person_mapping_ids: recordGroups[index],
        contribution_ids: contributionGroups[index],
        scholar_spec: parseJsonObject(item.spec, '学者规范') as Schemas['ScholarSpec'],
      }
    })
    return expectData(await apiClient.POST('/admin/scholars/{scholar_id}/split', {
      params: { path: { scholar_id: split.id }, header },
      body: { ...common, contribution_partitions: contributionPartitions, retained_partition: split.retained },
    }))
  })
  if (result) {
    splitResult.value = result
    split.confirmed = false
  }
}

async function clearOverride() {
  fieldSaved.value = false
  const result = await fieldWriter.runWrite(async (key) => expectData(await apiClient.POST('/admin/field-decisions/clear', {
    params: { header: { 'Idempotency-Key': key } },
    body: {
      target_type: fields.target, target_id: fields.id, field_name: fields.field,
      expected_version: fields.version, source_record_version: { source_record_id: fields.sourceId, version: fields.sourceVersion },
      reason: fields.reason.trim(),
    },
  })))
  if (result) fieldSaved.value = true
}
</script>

<template>
  <section class="console-stack">
    <header class="console-section-heading">
      <div class="console-heading-copy">
        <h1>数据治理</h1>
        <p>高风险治理操作：合并重复实体、按证据拆分实体，或清除字段人工覆盖。</p>
      </div>
      <div class="console-actions">
        <a class="console-pill-link" href="#gov-merge">对象合并</a>
        <a class="console-pill-link" href="#gov-split">对象拆分</a>
        <a class="console-pill-link" href="#gov-clear">清除字段覆盖</a>
      </div>
    </header>

    <section class="console-card console-card--soft console-stack">
      <div class="console-heading-copy">
        <h2>对象快速查找助手</h2>
        <p class="console-muted">按姓名、题名或机构名搜索真实/模拟实体，一键填入下方合并、拆分或覆盖清除表单，无需手工抄录 UUID。</p>
      </div>
      <form class="console-filter-bar" @submit.prevent="searchEntities">
        <label>查找类型
          <select v-model="lookupKind" @change="lookupResults = []">
            <option value="scholar">学者</option>
            <option value="achievement">成果</option>
            <option value="organization">机构</option>
          </select>
        </label>
        <label class="console-filter-grow">关键词（留空浏览前 8 项）
          <input v-model="lookupKeyword" placeholder="输入姓名、题名或机构名称" />
        </label>
        <div class="console-actions">
          <button type="submit" class="console-secondary" :disabled="lookingUp">{{ lookingUp ? '查找中…' : '查找对象' }}</button>
        </div>
      </form>
      <p v-if="lookupError" class="console-error" role="alert">{{ lookupError }}</p>
      <div v-if="lookupResults.length" class="console-table-wrap">
        <table class="console-table">
          <thead><tr><th>名称 / 题名</th><th>概要</th><th>快速填入</th></tr></thead>
          <tbody>
            <tr v-for="item in lookupResults" :key="item.id">
              <td>
                <RouterLink v-if="item.publicPath" :to="item.publicPath" target="_blank"><strong>{{ item.title }}</strong> ↗</RouterLink>
                <strong v-else>{{ item.title }}</strong>
                <div class="console-mono console-muted">{{ item.id }}</div>
              </td>
              <td class="console-muted">{{ item.meta }}</td>
              <td>
                <div class="console-actions">
                  <button type="button" class="console-pill-link" @click="applyLookup(item.id, 'survivor')">保留对象</button>
                  <button type="button" class="console-pill-link" @click="applyLookup(item.id, 'absorbed')">被吸收对象</button>
                  <button v-if="lookupKind !== 'organization'" type="button" class="console-pill-link" @click="applyLookup(item.id, 'split')">待拆分</button>
                  <button v-if="lookupKind !== 'organization'" type="button" class="console-pill-link" @click="applyLookup(item.id, 'clear')">清覆盖</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <form id="gov-merge" class="console-card console-form" @submit.prevent="mergeObjects">
      <div class="console-section-heading">
        <h2>对象合并</h2>
        <span class="console-badge console-badge--danger">不可逆操作</span>
      </div>
      <div class="console-grid">
        <label>对象类型<select v-model="merge.target"><option v-for="(name, value) in label" :key="value" :value="value">{{ name }}</option></select></label>
      </div>
      <div v-for="(member, index) in members" :key="index" class="console-filter-bar">
        <label class="console-filter-grow">{{ index === 0 ? '保留对象 ID' : '被吸收对象 ' + index + ' ID' }}<input v-model.trim="member.id" required :pattern="uuidPattern" placeholder="可从上方助手一键填入 UUID"></label>
        <label style="max-width: 10rem">当前版本<input v-model.number="member.version" type="number" min="1" required></label>
        <div v-if="index > 1" class="console-actions"><button type="button" class="console-danger-outline" @click="members.splice(index, 1)">移除此对象</button></div>
      </div>
      <div v-if="members.length < (merge.target === 'organization' ? 100 : 101)"><button type="button" class="console-secondary" @click="members.push({ id: '', version: 1 })">添加被吸收对象</button></div>
      <FieldChoices v-if="merge.target !== 'organization'" v-model="mergeChoices" />
      <label>合并理由<textarea v-model.trim="merge.reason" required maxlength="1000" rows="2"></textarea></label>
      <label><input v-model="merge.confirmed" type="checkbox" required> 已核对全部对象版本与冲突字段，确认保留所选对象。</label>
      <div class="console-actions"><button class="console-danger" :disabled="merging">提交合并</button></div>
      <p v-if="mergeError" class="console-error" role="alert">{{ mergeError }}</p>
      <p v-if="mergeResult" class="console-notice" role="status">合并已保存。保留对象 {{ mergeResult.survivor_id }}，新版本 {{ mergeResult.new_version }}，变更编号 {{ mergeResult.change_id }}。</p>
    </form>
    <form id="gov-split" class="console-card console-form" @submit.prevent="splitObject">
      <div class="console-section-heading">
        <h2>对象拆分</h2>
        <span class="console-badge console-badge--warning">高风险变更</span>
      </div>
      <div class="console-grid console-grid--3">
        <label>对象类型<select v-model="split.target"><option value="achievement">成果</option><option value="scholar">学者</option></select></label>
        <label>原对象 ID<input v-model.trim="split.id" required :pattern="uuidPattern" placeholder="输入原实体 UUID"></label>
        <label>当前版本<input v-model.number="split.version" type="number" min="1" required></label>
      </div>
      <fieldset v-for="(partition, index) in partitions" :key="index" class="console-form">
        <legend>分组 {{ index + 1 }}</legend>
        <label>{{ split.target === 'achievement' ? '来源记录 ID' : '来源人员映射 ID' }}（逗号或换行分隔）
          <textarea v-model="partition.records" :required="split.target === 'achievement'" rows="2"></textarea>
        </label>
        <label v-if="split.target === 'scholar'">成果人员关联 ID（逗号或换行分隔）
          <textarea v-model="partition.contributions" rows="2"></textarea>
        </label>
        <label>分组对象规范（{{ split.target === 'achievement' ? 'AchievementSpec' : 'ScholarSpec' }} JSON）
          <textarea v-model="partition.spec" required rows="4" spellcheck="false"></textarea>
        </label>
        <div class="console-actions">
          <button type="button" class="console-secondary" @click="fillSpecTemplate(index)">填充规范 JSON 示例</button>
          <button v-if="partitions.length > 2" type="button" class="console-danger-outline" @click="removePartition(index)">移除此组</button>
        </div>
      </fieldset>
      <div><button type="button" class="console-secondary" @click="partitions.push(newPartition())">添加分组</button></div>
      <FieldChoices v-if="split.target === 'achievement'" v-model="splitChoices" />
      <label v-else>保留原学者 ID 的分组
        <select v-model="split.retained"><option v-for="(_, index) in partitions" :key="index" :value="index">分组 {{ index + 1 }}</option></select>
      </label>
      <label>拆分理由<textarea v-model.trim="split.reason" required maxlength="1000" rows="2"></textarea></label>
      <label><input v-model="split.confirmed" type="checkbox" required> 已核对全部证据及分组，确认拆分。</label>
      <div class="console-actions"><button class="console-danger" :disabled="splitting">提交拆分</button></div>
      <p v-if="splitError" class="console-error" role="alert">{{ splitError }}</p>
      <p v-if="splitResult" class="console-notice" role="status">拆分已保存。结果对象 {{ splitResult.replacement_ids.join('、') }}，变更编号 {{ splitResult.change_id }}。</p>
    </form>
    <form id="gov-clear" class="console-card console-form" @submit.prevent="clearOverride">
      <div class="console-section-heading">
        <h2>清除字段人工覆盖</h2>
        <span class="console-badge console-badge--warning">恢复来源值</span>
      </div>
      <p class="console-muted">请选择要重新采用的具体来源记录和版本，操作后该字段将重新受对应来源数据驱动。</p>
      <div class="console-grid console-grid--3">
        <label>对象类型<select v-model="fields.target"><option value="achievement">成果</option><option value="scholar">学者</option></select></label>
        <label>对象 ID<input v-model.trim="fields.id" required :pattern="uuidPattern"></label>
        <label>对象版本<input v-model.number="fields.version" type="number" min="1" required></label>
        <label>字段名<input v-model.trim="fields.field" required maxlength="100" placeholder="例如：title / venue"></label>
        <label>来源记录 ID<input v-model.trim="fields.sourceId" required :pattern="uuidPattern"></label>
        <label>来源记录版本<input v-model.number="fields.sourceVersion" type="number" min="1" required></label>
      </div>
      <label>处理理由<textarea v-model.trim="fields.reason" required maxlength="1000" rows="2"></textarea></label>
      <div class="console-actions"><button class="console-danger-outline" :disabled="clearing">清除覆盖并采用来源</button></div>
      <p v-if="clearError" class="console-error" role="alert">{{ clearError }}</p>
      <p v-if="fieldSaved" class="console-notice" role="status">已清除人工覆盖并采用所选来源版本。</p>
    </form>
  </section>
</template>
