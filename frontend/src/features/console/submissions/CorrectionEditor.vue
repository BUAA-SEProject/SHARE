<script setup lang="ts">
import { computed, ref } from 'vue'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import MaterialFields from './MaterialFields.vue'
import InfoTip from '../../../shared/ui/InfoTip.vue'
import { cleanMaterials, copyMaterials, lines, uuidPattern, validPublicLink } from './records'

type Schema = components['schemas']
type Correction = Schema['Resp_Correction']
type TargetType = 'achievement' | 'scholar'
type FieldRule = {
  label: string
  max?: number
  kind?: 'year' | 'list' | 'url'
  nullable?: boolean
  required?: boolean
}
type PatchRow = {
  field: string
  current: string
  proposed: string
  evidence?: Schema['Evidence'][]
}

const props = defineProps<{ draft?: Correction; targetId?: string; targetType?: TargetType }>()
const emit = defineEmits<{ saved: [record: Correction] }>()
const session = useConsoleSession()
const { pending, error, runWrite } = useMutation()
const { pending: searchingWorks, run: runSearchWorks } = useRequest()
const bindings = computed(() => session.session?.active_bindings ?? [])
const targetType = ref<TargetType>(props.draft ? props.draft.target_type === 'scholar' ? 'scholar' : 'achievement' : props.targetType ?? 'achievement')
const targetId = ref(props.draft?.target_id ?? props.targetId ?? '')
const targetVersion = ref<number | ''>(props.draft?.target_version ?? '')
const materials = ref(copyMaterials(props.draft?.materials))
const workKeyword = ref('')
const workMatches = ref<Schema['Resp_AchievementSummary'][]>([])

async function findAchievement() {
  const q = workKeyword.value.trim()
  if (!q) return
  const result = await runSearchWorks(async () => expectData(await apiClient.POST('/search/achievements', {
    body: { search_query: { mode: 'achievement', q, data_scope: 'real', page_size: 8 } },
  })))
  if (result) workMatches.value = result.results
}

const correctionFields: Record<TargetType, Record<string, FieldRule>> = {
  achievement: {
    title: { label: '题名', max: 500, required: true },
    statistical_year: { label: '统计年份', kind: 'year', nullable: true },
    keywords: { label: '关键词', kind: 'list', max: 100 },
    'type_details.venue': { label: '论文发表刊物或会议', max: 500, nullable: true },
    'type_details.abstract': { label: '论文摘要', max: 20000, nullable: true },
    'type_details.open_access_url': { label: '论文开放获取链接', kind: 'url', max: 2048, nullable: true },
    'type_details.program': { label: '项目计划或类别', max: 300, nullable: true },
    'type_details.grade': { label: '获奖等级', max: 100, nullable: true },
  },
  scholar: {
    name: { label: '姓名', max: 200, required: true },
    aliases: { label: '别名', kind: 'list', max: 200 },
    biography: { label: '简介', max: 2000 },
  },
}
const availableFields = computed(() => correctionFields[targetType.value])
const targetName = computed(() => targetType.value === 'achievement' ? '成果 ID' : '学者 ID')

function textValue(value: unknown): string {
  if (Array.isArray(value)) return value.join('\n')
  return typeof value === 'string' || typeof value === 'number' ? String(value) : ''
}

const rows = ref<PatchRow[]>(props.draft?.patch.map((row) => ({
  field: typeof row.field_name === 'string' ? row.field_name : '',
  current: textValue(row.current_value),
  proposed: textValue(row.proposed_value),
  evidence: Array.isArray(row.evidence) ? row.evidence as Schema['Evidence'][] : undefined,
})) ?? [{ field: '', current: '', proposed: '' }])

function resetTarget() {
  targetId.value = targetType.value === 'scholar' ? bindings.value[0]?.scholar_id ?? '' : ''
  targetVersion.value = ''
  rows.value = [{ field: '', current: '', proposed: '' }]
}

function parseValue(value: string, rule: FieldRule): string | number | string[] | null {
  const text = value.trim()
  if (!text && rule.required) throw new Error(`请填写${rule.label}的当前值和建议值。`)
  if (!text && rule.nullable) return null
  if (rule.kind === 'year') {
    if (!/^[1-9]\d{3}$/.test(text)) throw new Error('统计年份应在 1000–9999 之间。')
    return Number(text)
  }
  if (rule.kind === 'list') {
    const values = lines(value)
    if (values.length > 50 || values.some((item) => item.length > (rule.max ?? 200))) {
      throw new Error(`${rule.label}最多填写 50 项，每项不超过 ${rule.max} 字符。`)
    }
    return values
  }
  if (rule.kind === 'url' && !validPublicLink(text)) throw new Error(`${rule.label}须使用公开 HTTPS 地址。`)
  if (rule.max !== undefined && value.length > rule.max) throw new Error(`${rule.label}最多 ${rule.max} 字符。`)
  return rule.kind === 'url' ? text : value
}

async function save() {
  const record = await runWrite(async (key) => {
    const version = targetVersion.value
    if (typeof version !== 'number' || !Number.isInteger(version) || version < 1) {
      throw new Error('请输入有效的目标数据版本。')
    }
    const cleaned = cleanMaterials(materials.value)
    const evidence: Schema['Evidence'][] = cleaned.map(({ url, explanation }) => ({ kind: 'public_url', url, explanation }))
    const selected = new Set<string>()
    const patch = rows.value.map((row) => {
      const rule = availableFields.value[row.field]
      if (!rule || selected.has(row.field)) throw new Error('每个可更正字段只能选择一次。')
      selected.add(row.field)
      const current = parseValue(row.current, rule)
      const proposed = parseValue(row.proposed, rule)
      if (JSON.stringify(current) === JSON.stringify(proposed)) throw new Error(`${rule.label}的建议值须与当前值不同。`)
      return {
        field_name: row.field, current_value: current, proposed_value: proposed,
        evidence: row.evidence?.length ? row.evidence : evidence,
      }
    })
    return expectData(await apiClient.POST('/corrections', {
      params: { header: { 'Idempotency-Key': key } },
      body: {
        target_type: targetType.value, target_id: targetId.value, target_version: version,
        ...(props.draft ? { correction_id: props.draft.id } : {}),
        expected_version: props.draft?.version ?? 0, patch, materials: cleaned,
      },
    }))
  })
  if (record) emit('saved', record)
}
</script>

<template>
  <form class="console-form console-stack" @submit.prevent="save">
    <h3>{{ draft ? '编辑更正草稿' : '新建信息更正' }}</h3>
    <div v-if="!bindings.length" class="console-warning console-section-heading" style="align-items: center">
      <span>提交更正需要先绑定本人学者门户，当前表单处于只读预览状态。</span>
      <RouterLink class="console-secondary" to="/console/claims/new">发起门户认领</RouterLink>
    </div>
    <fieldset :disabled="pending || !bindings.length" class="min-w-0">
      <legend>更正对象</legend>
      <div class="console-stack pt-1">
      <div v-if="targetType === 'achievement' && bindings.length" class="console-filter-bar">
        <label class="console-filter-grow">
          按题名查找成果（选填，辅助填入成果 ID）
          <input v-model="workKeyword" class="field-input" placeholder="输入论文/专利/项目/获奖题名关键词" @keydown.enter.prevent="findAchievement" />
        </label>
        <div class="console-actions">
          <button type="button" class="btn-secondary" :disabled="searchingWorks || !workKeyword.trim()" @click="findAchievement">
            {{ searchingWorks ? '查找中…' : '查找成果' }}
          </button>
        </div>
      </div>
      <div v-if="targetType === 'achievement' && workMatches.length" class="divide-y divide-hairline rounded-[var(--radius-sm)] border border-hairline bg-canvas/50 px-3">
        <div v-for="work in workMatches" :key="work.id" class="flex items-center justify-between gap-3 py-2 text-[13px]">
          <span class="text-ink">{{ work.title }}</span>
          <button type="button" class="btn-secondary btn-sm shrink-0" @click="targetId = work.id">填入此成果 ID</button>
        </div>
      </div>
      <div class="console-grid console-grid--3">
        <label>
          对象类型
          <select v-model="targetType" class="field-select" @change="resetTarget">
            <option value="achievement">关联本人门户的成果</option>
            <option value="scholar">本人门户</option>
          </select>
        </label>
        <label v-if="targetType === 'scholar'">
          {{ targetName }}
          <select v-model="targetId" class="field-select font-mono text-[12.5px]" required>
            <option value="" disabled>选择已绑定的学者门户</option>
            <option v-for="binding in bindings" :key="binding.id" :value="binding.scholar_id">{{ binding.scholar_id }}</option>
          </select>
        </label>
        <label v-else>
          {{ targetName }}
          <input v-model.trim="targetId" class="field-input font-mono text-[12.5px]" required :pattern="uuidPattern" />
        </label>
        <label>
          <span class="inline-flex items-center gap-1">
            <span>目标数据版本</span>
            <InfoTip text="核对目标的当前版本与字段值后填写。身份标识、人员或机构关联及分类异议须走治理复核。" />
          </span>
          <input v-model.number="targetVersion" class="field-input tabular-nums" type="number" required min="1" step="1" />
        </label>
      </div>
      <fieldset v-for="(row, index) in rows" :key="index" class="min-w-0">
        <legend>更正字段 {{ index + 1 }}</legend>
        <div class="console-stack pt-1">
        <div class="console-grid">
          <label>
            字段
            <select v-model="row.field" class="field-select" required @change="row.current = ''; row.proposed = ''; row.evidence = undefined">
              <option value="" disabled>选择字段</option>
              <option v-for="(field, key) in availableFields" :key="key" :value="key"
                :disabled="rows.some((other, rowIndex) => rowIndex !== index && other.field === key)"
              >{{ field.label }}</option>
            </select>
          </label>
        </div>
        <p v-if="availableFields[row.field]?.kind === 'list'" class="console-muted m-0">每行填写一项。</p>
        <div class="console-grid">
          <label>当前值 <textarea v-model="row.current" class="field-textarea" :required="availableFields[row.field]?.required" rows="2" /></label>
          <label>建议值 <textarea v-model="row.proposed" class="field-textarea" :required="availableFields[row.field]?.required" rows="2" /></label>
        </div>
        <div v-if="rows.length > 1">
          <button type="button" class="btn-secondary btn-sm" @click="rows.splice(index, 1)">删除字段 {{ index + 1 }}</button>
        </div>
        </div>
      </fieldset>
      <div v-if="rows.length < Object.keys(availableFields).length">
        <button type="button" class="btn-secondary btn-sm" @click="rows.push({ field: '', current: '', proposed: '' })">添加更正字段</button>
      </div>
      <MaterialFields v-model="materials" />
      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <div class="border-t border-hairline pt-3"><button type="submit" class="btn-primary">{{ pending ? '正在保存…' : '保存更正草稿' }}</button></div>
      </div>
    </fieldset>
  </form>
</template>
