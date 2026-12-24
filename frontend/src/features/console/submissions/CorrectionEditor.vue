<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import MaterialFields from './MaterialFields.vue'
import { cleanMaterials, copyMaterials, lines, uuidPattern, validPublicLink } from './records'

type Schema = components['schemas']
type Correction = Schema['Resp_Correction']
type TargetContext = Schema['Resp_CorrectionTargetContext']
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
const { pending: loadingContext, error: contextError, run: runLoadContext } = useRequest()

const bindings = computed(() => session.session?.active_bindings ?? [])
const targetType = ref<TargetType>(
  props.draft
    ? props.draft.target_type === 'scholar'
      ? 'scholar'
      : 'achievement'
    : props.targetType ?? 'achievement',
)
const targetId = ref(props.draft?.target_id ?? props.targetId ?? '')
const targetVersion = ref<number | ''>(props.draft?.target_version ?? '')
const targetContext = ref<TargetContext | null>(null)
const materials = ref(copyMaterials(props.draft?.materials))
const workKeyword = ref('')
const workMatches = ref<Schema['Resp_AchievementSummary'][]>([])
const submitImmediately = ref(true)

function bindingLabel(binding: (typeof bindings.value)[number], idx: number): string {
  const enriched = binding as typeof binding & { scholar_name?: string }
  return enriched.scholar_name || `我的学者门户 #${idx + 1}`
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

const availableFields = computed(() => {
  const all = correctionFields[targetType.value]
  if (!targetContext.value) return all
  const allowed = new Set(targetContext.value.editable_fields.map((f) => f.field_name))
  const filtered: Record<string, FieldRule> = {}
  for (const [k, v] of Object.entries(all)) {
    if (allowed.has(k)) filtered[k] = v
  }
  return Object.keys(filtered).length ? filtered : all
})

function textValue(value: unknown): string {
  if (Array.isArray(value)) return value.join('\n')
  return typeof value === 'string' || typeof value === 'number' ? String(value) : ''
}

const rows = ref<PatchRow[]>(
  props.draft?.patch.map((row) => ({
    field: typeof row.field_name === 'string' ? row.field_name : '',
    current: textValue(row.current_value),
    proposed: textValue(row.proposed_value),
    evidence: Array.isArray(row.evidence) ? (row.evidence as Schema['Evidence'][]) : undefined,
  })) ?? [{ field: '', current: '', proposed: '' }],
)

function currentFieldTextFromContext(fieldName: string): string {
  const found = targetContext.value?.editable_fields.find((f) => f.field_name === fieldName)
  return found ? textValue(found.current_value) : ''
}

function onSelectField(row: PatchRow) {
  row.current = currentFieldTextFromContext(row.field)
  row.proposed = row.current
  row.evidence = undefined
}

async function loadTargetContext(id: string, type: TargetType) {
  targetContext.value = null
  if (!id || !new RegExp(`^${uuidPattern}$`).test(id)) return
  const ctx = await runLoadContext(async () =>
    expectData(
      await apiClient.GET('/correction-targets/{target_type}/{target_id}', {
        params: { path: { target_type: type, target_id: id } },
      }),
    ),
  )
  if (ctx) {
    targetContext.value = ctx
    targetVersion.value = ctx.version
    for (const row of rows.value) {
      if (row.field) {
        row.current = currentFieldTextFromContext(row.field)
      }
    }
  }
}

async function findAchievement() {
  const q = workKeyword.value.trim()
  if (!q) return
  const result = await runSearchWorks(async () =>
    expectData(
      await apiClient.POST('/search/achievements', {
        body: { search_query: { mode: 'achievement', q, data_scope: 'real', page_size: 8 } },
      }),
    ),
  )
  if (result) workMatches.value = result.results
}

function chooseWork(work: Schema['Resp_AchievementSummary']) {
  targetId.value = work.id
  workMatches.value = []
}

function resetTarget() {
  targetId.value = targetType.value === 'scholar' ? bindings.value[0]?.scholar_id ?? '' : ''
  targetVersion.value = ''
  targetContext.value = null
  rows.value = [{ field: '', current: '', proposed: '' }]
}

watch(
  [targetId, targetType],
  ([id, type]) => {
    if (id && new RegExp(`^${uuidPattern}$`).test(id)) {
      void loadTargetContext(id, type)
    }
  },
  { immediate: true },
)

onMounted(() => {
  if (!targetId.value && targetType.value === 'scholar' && bindings.value.length) {
    targetId.value = bindings.value[0].scholar_id
  }
})

function parseValue(value: string, rule: FieldRule): string | number | string[] | null {
  const text = value.trim()
  if (!text && rule.required) throw new Error(`请填写${rule.label}的新建议值。`)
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

async function save(andSubmit = true) {
  submitImmediately.value = andSubmit
  const record = await runWrite(async (key) => {
    const version = targetVersion.value
    if (typeof version !== 'number' || !Number.isInteger(version) || version < 1) {
      throw new Error('请先选择有效的更正对象，等待系统读取最新内容后再提交。')
    }
    const cleaned = cleanMaterials(materials.value)
    const evidence: Schema['Evidence'][] = cleaned.map(({ url, explanation }) => ({
      kind: 'public_url',
      url,
      explanation,
    }))
    const selected = new Set<string>()
    const patch = rows.value.map((row) => {
      const rule = availableFields.value[row.field]
      if (!rule || selected.has(row.field)) throw new Error('每个可更正字段只能选择一次。')
      selected.add(row.field)
      const ctxField = targetContext.value?.editable_fields.find((f) => f.field_name === row.field)
      const current = ctxField ? ctxField.current_value : parseValue(row.current, rule)
      const proposed = parseValue(row.proposed, rule)
      if (JSON.stringify(current) === JSON.stringify(proposed)) {
        throw new Error(`${rule.label}的建议值须与当前值不同。`)
      }
      return {
        field_name: row.field,
        current_value: current,
        proposed_value: proposed,
        evidence: row.evidence?.length ? row.evidence : evidence,
      }
    })
    const savedDraft = expectData(
      await apiClient.POST('/corrections', {
        params: { header: { 'Idempotency-Key': key } },
        body: {
          target_type: targetType.value,
          target_id: targetId.value,
          target_version: version,
          ...(props.draft ? { correction_id: props.draft.id } : {}),
          expected_version: props.draft?.version ?? 0,
          patch,
          materials: cleaned,
        },
      }),
    )
    if (!andSubmit) return savedDraft
    try {
      return expectData(
        await apiClient.POST('/corrections/{correction_id}/submit', {
          params: {
            path: { correction_id: savedDraft.id },
            header: { 'Idempotency-Key': `${key}-submit`.slice(0, 128) },
          },
          body: { expected_version: savedDraft.version },
        }),
      )
    } catch {
      return savedDraft
    }
  })
  if (record) emit('saved', record)
}
</script>

<template>
  <form class="console-form console-stack" @submit.prevent="save(true)">
    <div v-if="!bindings.length" class="console-warning console-section-heading" style="align-items: center">
      <span>提交更正需要先绑定本人学者门户，当前表单处于只读预览状态。</span>
      <RouterLink class="console-secondary" to="/console/claims/new">发起门户认领</RouterLink>
    </div>

    <fieldset :disabled="pending || !bindings.length" class="min-w-0">
      <legend>第一步：选择要更正的对象</legend>
      <div class="console-stack pt-1">
        <div class="console-grid">
          <label>
            对象类型
            <select v-model="targetType" class="field-select" @change="resetTarget">
              <option value="achievement">我的公开成果</option>
              <option value="scholar">我的学者门户</option>
            </select>
          </label>
          <label v-if="targetType === 'scholar'">
            选择已绑定门户
            <select v-model="targetId" class="field-select" required>
              <option value="" disabled>选择门户</option>
              <option v-for="(binding, idx) in bindings" :key="binding.id" :value="binding.scholar_id">
                {{ bindingLabel(binding, idx) }}
              </option>
            </select>
          </label>
          <div v-else class="flex items-end gap-2">
            <label class="flex-1">
              搜索成果题名
              <input
                v-model="workKeyword"
                class="field-input"
                placeholder="输入论文/专利/项目/获奖题名关键词"
                @keydown.enter.prevent="findAchievement"
              />
            </label>
            <button type="button" class="btn-secondary shrink-0" :disabled="searchingWorks || !workKeyword.trim()" @click="findAchievement">
              {{ searchingWorks ? '查找中…' : '查找成果' }}
            </button>
          </div>
        </div>

        <div
          v-if="targetType === 'achievement' && workMatches.length"
          class="divide-y divide-hairline rounded-[var(--radius-sm)] border border-hairline bg-canvas/50 px-3"
        >
          <div v-for="work in workMatches" :key="work.id" class="flex items-center justify-between gap-3 py-2 text-[13px]">
            <span class="text-ink">{{ work.title }}</span>
            <button type="button" class="btn-secondary btn-sm shrink-0" @click="chooseWork(work)">选择此成果</button>
          </div>
        </div>

        <p v-if="loadingContext" class="console-muted m-0" role="status">正在自动读取当前对象信息与字段值…</p>
        <p v-else-if="contextError" class="console-error m-0" role="alert">{{ contextError }}</p>
        <div
          v-else-if="targetContext"
          class="rounded-[var(--radius-sm)] border border-brand/30 bg-brand-soft/20 px-3.5 py-2.5 text-[13px]"
        >
          <div class="font-semibold text-ink">{{ targetContext.title }}</div>
          <div class="text-[12px] text-ink-secondary">{{ targetContext.summary }} · 系统已自动同步最新版本</div>
        </div>

        <fieldset v-for="(row, index) in rows" :key="index" class="min-w-0">
          <legend>更正字段 {{ index + 1 }}</legend>
          <div class="console-stack pt-1">
            <div class="console-grid">
              <label>
                选择字段
                <select v-model="row.field" class="field-select" required @change="onSelectField(row)">
                  <option value="" disabled>选择要更正的字段</option>
                  <option
                    v-for="(field, key) in availableFields"
                    :key="key"
                    :value="key"
                    :disabled="rows.some((other, rowIndex) => rowIndex !== index && other.field === key)"
                  >
                    {{ field.label }}
                  </option>
                </select>
              </label>
            </div>
            <p v-if="availableFields[row.field]?.kind === 'list'" class="console-muted m-0">每行填写一项。</p>
            <div class="console-grid">
              <label>
                系统当前值（自动带入）
                <textarea :value="row.current || '（当前为空）'" class="field-textarea bg-canvas text-ink-secondary" readonly rows="2" />
              </label>
              <label>
                建议修改为
                <textarea
                  v-model="row.proposed"
                  class="field-textarea"
                  :required="availableFields[row.field]?.required"
                  rows="2"
                  placeholder="填写核实后的新内容"
                />
              </label>
            </div>
            <div v-if="rows.length > 1">
              <button type="button" class="btn-secondary btn-sm" @click="rows.splice(index, 1)">删除此字段</button>
            </div>
          </div>
        </fieldset>

        <div v-if="rows.length < Object.keys(availableFields).length">
          <button type="button" class="btn-secondary btn-sm" @click="rows.push({ field: '', current: '', proposed: '' })">
            添加更多更正字段
          </button>
        </div>

        <MaterialFields v-model="materials" />
        <p v-if="error" class="console-error" role="alert">{{ error }}</p>
        <div class="flex flex-wrap items-center gap-2 border-t border-hairline pt-3">
          <button type="submit" class="btn-primary" :disabled="pending || loadingContext || !targetContext">
            {{ pending && submitImmediately ? '正在提交审核…' : '保存并提交审核' }}
          </button>
          <button type="button" class="btn-secondary" :disabled="pending || loadingContext || !targetContext" @click="save(false)">
            {{ pending && !submitImmediately ? '正在保存…' : '仅存为草稿' }}
          </button>
        </div>
      </div>
    </fieldset>
  </form>
</template>
