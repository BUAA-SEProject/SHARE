<script setup lang="ts">
import { computed, ref } from 'vue'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, useMutation } from '../console-api'
import { useConsoleSession } from '../session'
import MaterialFields from './MaterialFields.vue'
import { achievementTypes, cleanMaterials, copyMaterials, httpsPattern, lines, validPublicLink } from './records'

type Schema = components['schemas']
type AchievementSpec = Schema['AchievementSpec']
type AchievementType = AchievementSpec['type']
type Submission = Schema['Resp_Submission']

const props = defineProps<{ draft?: Submission }>()
const emit = defineEmits<{ saved: [record: Submission] }>()
const session = useConsoleSession()
const { pending, error, runWrite } = useMutation()

function blankDetails(type: AchievementType): AchievementSpec['type_details'] {
  switch (type) {
    case 'paper':
      return { type, paper_kind: 'article', doi: null, venue: null, published_on: null, abstract: null, open_access_url: null }
    case 'patent':
      return {
        type, office: '', application_number: '', publication_numbers: [], patent_kind: 'unknown',
        applied_on: null, granted_on: null, grant_evidence_url: '', legal_status: null,
      }
    case 'project':
      return { type, funder: '', approval_number: '', program: null, start_on: null, end_on: null, status: 'unknown', amount: null, currency: null }
    case 'award':
      return { type, award_system: '', award_year: new Date().getFullYear(), category: '', grade: null, official_entry_id: null, announcement_url: '' }
  }
}

const previous = props.draft?.achievement_spec as AchievementSpec | undefined
const form = ref<AchievementSpec>(previous ? JSON.parse(JSON.stringify(previous)) as AchievementSpec : {
  type: 'paper', title: '', statistical_year: null, date_precision: 'unknown', data_scope: 'real',
  type_details: blankDetails('paper'), source_url: '', source_explanation: '',
  people: [], organizations: [], topic_ids: [], keywords: [],
})
const bindings = computed(() => session.session?.active_bindings ?? [])
const scholarId = ref(props.draft?.scholar_id ?? bindings.value[0]?.scholar_id ?? '')
const materials = ref(copyMaterials(props.draft?.materials))
const keywords = ref(form.value.keywords.join('\n'))
const publicationNumbers = ref(form.value.type_details.type === 'patent' ? form.value.type_details.publication_numbers.join('\n') : '')
const personNames = ref('')
const organizationNames = ref('')
const submitImmediately = ref(true)
const defaultPersonRole = (type: AchievementType): Schema['PersonInput']['role'] =>
  type === 'paper' ? 'author' : type === 'patent' ? 'inventor' : type === 'project' ? 'principal_investigator' : 'recipient'
const defaultOrgRole = (type: AchievementType): Schema['OrganizationRelation']['role'] =>
  type === 'paper' ? 'affiliation' : type === 'patent' ? 'applicant' : type === 'project' ? 'host' : 'completing_organization'
const addedPeopleRole = ref<Schema['PersonInput']['role'] | undefined>(defaultPersonRole(form.value.type))
const addedOrganizationRole = ref<Schema['OrganizationRelation']['role'] | undefined>(defaultOrgRole(form.value.type))

const personRoles: Record<AchievementType, Partial<Record<Schema['PersonInput']['role'], string>>> = {
  paper: { author: '作者' },
  patent: { inventor: '发明人', individual_applicant: '个人申请者', individual_rightsholder: '个人权利人' },
  project: { principal_investigator: '负责人', participant: '参与人' },
  award: { recipient: '获奖人' },
}
const organizationRoles: Record<AchievementType, Partial<Record<Schema['OrganizationRelation']['role'], string>>> = {
  paper: { affiliation: '署名机构' },
  patent: { applicant: '申请机构', rightsholder: '权利人机构' },
  project: { host: '依托机构', implementer: '实施机构' },
  award: { completing_organization: '完成机构' },
}

function changeType(event: Event) {
  const type = (event.target as HTMLSelectElement).value as AchievementType
  form.value.type = type
  form.value.type_details = blankDetails(type)
  form.value.people = []
  form.value.organizations = []
  publicationNumbers.value = ''
  addedPeopleRole.value = defaultPersonRole(type)
  addedOrganizationRole.value = defaultOrgRole(type)
}

function inferDatePrecision(statisticalYear: number | null): AchievementSpec['date_precision'] {
  const d = form.value.type_details
  const hasExactDate =
    (d.type === 'paper' && Boolean(d.published_on?.trim())) ||
    (d.type === 'patent' && Boolean(d.granted_on?.trim() || d.applied_on?.trim())) ||
    (d.type === 'project' && Boolean(d.start_on?.trim())) ||
    (d.type === 'award' && Boolean(d.announcement_date?.trim()))
  if (hasExactDate) return 'day'
  if (statisticalYear !== null) return 'year'
  return 'unknown'
}

function bindingLabel(binding: (typeof bindings.value)[number], idx: number): string {
  const enriched = binding as typeof binding & { scholar_name?: string }
  return enriched.scholar_name || `我的学者门户 #${idx + 1}`
}

function textOrNull(value: string | null): string | null {
  return value?.trim() || null
}

function cleanDetails(): AchievementSpec['type_details'] {
  const details = form.value.type_details
  switch (details.type) {
    case 'paper': {
      const accessUrl = textOrNull(details.open_access_url)
      if (accessUrl && !validPublicLink(accessUrl)) throw new Error('开放获取链接须使用公开 HTTPS 地址。')
      return { ...details, doi: textOrNull(details.doi), venue: textOrNull(details.venue),
        published_on: textOrNull(details.published_on), abstract: textOrNull(details.abstract), open_access_url: accessUrl }
    }
    case 'patent': {
      const numbers = lines(publicationNumbers.value)
      if (!numbers.length || numbers.length > 30 || numbers.some((number) => number.length > 64)) {
        throw new Error('请填写 1–30 个公开号，每行一个，单个最多 64 字符。')
      }
      if (!validPublicLink(details.grant_evidence_url)) throw new Error('授权依据须使用公开 HTTPS 地址。')
      return { ...details, office: details.office.trim().toUpperCase(), application_number: details.application_number.trim(),
        publication_numbers: numbers, applied_on: textOrNull(details.applied_on), granted_on: textOrNull(details.granted_on),
        legal_status: textOrNull(details.legal_status) }
    }
    case 'project': {
      const start = textOrNull(details.start_on)
      const end = textOrNull(details.end_on)
      const currency = textOrNull(details.currency)?.toUpperCase() ?? null
      const amount = typeof details.amount === 'number' ? details.amount : null
      if (start && end && start > end) throw new Error('项目开始日期不能晚于结束日期。')
      if ((amount === null) !== (currency === null)) throw new Error('项目金额和币种须同时填写或同时留空。')
      return { ...details, funder: details.funder.trim(), approval_number: details.approval_number.trim(),
        program: textOrNull(details.program), start_on: start, end_on: end, amount, currency }
    }
    case 'award':
      if (!validPublicLink(details.announcement_url)) throw new Error('官方公示链接须使用公开 HTTPS 地址。')
      if (!textOrNull(details.official_entry_id) && !textOrNull(details.local_sequence ?? null)) {
        throw new Error('请填写正式名单标识或能在官方公示中定位条目的局部序号。')
      }
      return { ...details, award_system: details.award_system.trim(), category: details.category.trim(),
        grade: textOrNull(details.grade), official_entry_id: textOrNull(details.official_entry_id),
        issuer: textOrNull(details.issuer ?? null), announcement_date: textOrNull(details.announcement_date ?? null),
        local_sequence: textOrNull(details.local_sequence ?? null),
        identifier_type: textOrNull(details.official_entry_id) ? 'official' : 'local' }
  }
}

async function save(andSubmit = true) {
  submitImmediately.value = andSubmit
  const record = await runWrite(async (key) => {
    if (!bindings.value.some((binding) => binding.scholar_id === scholarId.value)) {
      throw new Error('请选择当前绑定的学者门户。')
    }
    const sourceUrl = form.value.source_url.trim()
    const sourceExplanation = form.value.source_explanation.trim() || '成果原始公开详情链接'
    if (!validPublicLink(sourceUrl) || !form.value.title.trim()) {
      throw new Error('请填写成果题名与公开 HTTPS 来源链接。')
    }
    const keywordList = lines(keywords.value)
    if (keywordList.length > 50 || keywordList.some((keyword) => keyword.length > 100)) {
      throw new Error('关键词最多 50 项，每项不超过 100 字符。')
    }
    const evidence: Schema['Evidence'][] = [{ kind: 'public_url', url: sourceUrl, explanation: sourceExplanation }]
    const people = [...form.value.people]
    const organizations = [...form.value.organizations]
    const names = lines(personNames.value)
    const orgNames = lines(organizationNames.value)
    const personRole = addedPeopleRole.value ?? defaultPersonRole(form.value.type)
    const organizationRole = addedOrganizationRole.value ?? defaultOrgRole(form.value.type)
    if (people.length + names.length > 5000 || names.some((name) => name.length > 200) ||
      organizations.length + orgNames.length > 500 || orgNames.some((name) => name.length > 300)) {
      throw new Error('人员姓名最多 200 字符，机构名称最多 300 字符。')
    }
    if (names.length) {
      const lastOrder = people.reduce((last, person) => Math.max(last, person.order ?? 0), 0)
      people.push(...names.map((name, index) => ({
        name, role: personRole, order: lastOrder + index + 1, source_person_key: null, scholar_id: null, evidence,
      })))
    }
    if (orgNames.length) {
      organizations.push(...orgNames.map((display_name) => ({ display_name, role: organizationRole, organization_id: null, evidence })))
    }
    const statisticalYear = typeof form.value.statistical_year === 'number' ? form.value.statistical_year : null
    const filledMaterials = materials.value.filter((m) => m.url.trim() || m.explanation.trim())
    const finalMaterials = filledMaterials.length
      ? cleanMaterials(filledMaterials)
      : [{ kind: 'achievement' as const, url: sourceUrl, explanation: sourceExplanation }]

    const savedDraft = expectData(await apiClient.POST('/submissions', {
      params: { header: { 'Idempotency-Key': key } },
      body: {
        scholar_id: scholarId.value,
        ...(props.draft ? { submission_id: props.draft.id } : {}),
        expected_version: props.draft?.version ?? 0,
        achievement_spec: {
          ...form.value, title: form.value.title.trim(), statistical_year: statisticalYear,
          date_precision: inferDatePrecision(statisticalYear),
          source_url: sourceUrl, source_explanation: sourceExplanation,
          type_details: cleanDetails(), keywords: keywordList, people, organizations,
        },
        materials: finalMaterials,
      },
    }))
    if (!andSubmit) return savedDraft
    try {
      return expectData(await apiClient.POST('/submissions/{submission_id}/submit', {
        params: {
          path: { submission_id: savedDraft.id },
          header: { 'Idempotency-Key': `${key}-submit`.slice(0, 128) },
        },
        body: { expected_version: savedDraft.version },
      }))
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
      <span>成果补录需要先绑定本人学者门户，当前表单处于只读预览状态。</span>
      <RouterLink class="console-secondary" to="/console/claims/new">发起门户认领</RouterLink>
    </div>
    <fieldset :disabled="pending || !bindings.length" class="min-w-0">
      <legend>成果信息</legend>
      <div class="console-stack pt-1">
      <div class="console-grid">
        <label>
          关联门户
          <select v-model="scholarId" class="field-select" required>
            <option value="" disabled>选择已绑定的学者门户</option>
            <option v-for="(binding, idx) in bindings" :key="binding.id" :value="binding.scholar_id">
              {{ bindingLabel(binding, idx) }}
            </option>
          </select>
        </label>
        <label>
          成果类型
          <select :value="form.type" class="field-select" @change="changeType">
            <option v-for="(label, value) in achievementTypes" :key="value" :value="value">{{ label }}</option>
          </select>
        </label>
      </div>
      <div class="console-grid">
        <label class="sm:col-span-2">题名 <input v-model.trim="form.title" class="field-input" required maxlength="500" placeholder="填写完整成果题名" /></label>
        <label>发表 / 公布年份 <input v-model.number="form.statistical_year" class="field-input tabular-nums" type="number" min="1900" max="2035" step="1" placeholder="例如 2025" /></label>
      </div>

      <template v-if="form.type_details.type === 'paper'">
        <div class="console-grid">
          <label>
            论文类别
            <select v-model="form.type_details.paper_kind" class="field-select">
              <option value="article">期刊论文</option>
              <option value="conference-paper">会议论文</option>
              <option value="preprint">预印本</option>
            </select>
          </label>
          <label>DOI <input v-model.trim="form.type_details.doi" class="field-input font-mono text-[12.5px]" maxlength="255" /></label>
          <label>发表刊物或会议 <input v-model.trim="form.type_details.venue" class="field-input" maxlength="500" /></label>
          <label>发表日期 <input v-model="form.type_details.published_on" class="field-input" type="date" /></label>
        </div>
        <label>开放获取链接 <input v-model.trim="form.type_details.open_access_url" class="field-input" type="url" :pattern="httpsPattern" maxlength="2048" /></label>
        <label>摘要 <textarea v-model.trim="form.type_details.abstract" class="field-textarea" rows="3" maxlength="20000" /></label>
      </template>
      <template v-else-if="form.type_details.type === 'patent'">
        <div class="console-grid console-grid--3">
          <label>专利局代码 <input v-model.trim="form.type_details.office" class="field-input" required pattern="[A-Za-z]{2}" maxlength="2" placeholder="例如 CN" /></label>
          <label>申请号 <input v-model.trim="form.type_details.application_number" class="field-input font-mono text-[12.5px]" required maxlength="64" /></label>
          <label>
            专利类别
            <select v-model="form.type_details.patent_kind" class="field-select">
              <option value="unknown">未知</option>
              <option value="invention">发明</option>
              <option value="utility_model">实用新型</option>
              <option value="design">外观设计</option>
            </select>
          </label>
          <label>法律状态 <input v-model.trim="form.type_details.legal_status" class="field-input" maxlength="200" /></label>
          <label>申请日期 <input v-model="form.type_details.applied_on" class="field-input" type="date" /></label>
          <label>授权日期 <input v-model="form.type_details.granted_on" class="field-input" type="date" /></label>
        </div>
        <label>公开号（每行一个） <textarea v-model.trim="publicationNumbers" class="field-textarea font-mono text-[12px]" required rows="2" /></label>
        <label>授权依据 <input v-model.trim="form.type_details.grant_evidence_url" class="field-input" type="url" required :pattern="httpsPattern" maxlength="2048" /></label>
      </template>
      <template v-else-if="form.type_details.type === 'project'">
        <div class="console-grid">
          <label>资助机构 <input v-model.trim="form.type_details.funder" class="field-input" required maxlength="300" /></label>
          <label>批准号 <input v-model.trim="form.type_details.approval_number" class="field-input font-mono text-[12.5px]" required maxlength="128" /></label>
          <label>计划或项目类别 <input v-model.trim="form.type_details.program" class="field-input" maxlength="300" /></label>
          <label>
            项目状态
            <select v-model="form.type_details.status" class="field-select">
              <option value="unknown">未知</option>
              <option value="planned">计划中</option>
              <option value="ongoing">进行中</option>
              <option value="completed">已完成</option>
              <option value="terminated">已终止</option>
            </select>
          </label>
          <label>开始日期 <input v-model="form.type_details.start_on" class="field-input" type="date" /></label>
          <label>结束日期 <input v-model="form.type_details.end_on" class="field-input" type="date" /></label>
          <label>资助金额 <input v-model.number="form.type_details.amount" class="field-input tabular-nums" type="number" min="0" step="any" /></label>
          <label>币种 <input v-model.trim="form.type_details.currency" class="field-input" pattern="[A-Za-z]{3}" maxlength="3" placeholder="例如 CNY" /></label>
        </div>
      </template>
      <template v-else>
        <div class="console-grid">
          <label>获奖体系 <input v-model.trim="form.type_details.award_system" class="field-input" required maxlength="300" /></label>
          <label>获奖年度 <input v-model.number="form.type_details.award_year" class="field-input tabular-nums" type="number" required min="1000" max="9999" step="1" /></label>
          <label>奖种 <input v-model.trim="form.type_details.category" class="field-input" required maxlength="200" /></label>
          <label>等级 <input v-model.trim="form.type_details.grade" class="field-input" maxlength="100" /></label>
          <label>正式名单标识 <input v-model.trim="form.type_details.official_entry_id" class="field-input font-mono text-[12.5px]" maxlength="200" /></label>
          <label>名单局部序号 <input v-model.trim="form.type_details.local_sequence" class="field-input" maxlength="100" /></label>
          <label>发布机构 <input v-model.trim="form.type_details.issuer" class="field-input" maxlength="300" /></label>
          <label>公示日期 <input v-model="form.type_details.announcement_date" class="field-input" type="date" /></label>
        </div>
        <label>官方公示链接 <input v-model.trim="form.type_details.announcement_url" class="field-input" type="url" required :pattern="httpsPattern" maxlength="2048" /></label>
      </template>
      <label>
        公开来源链接（HTTPS）
        <input v-model.trim="form.source_url" class="field-input" type="url" :pattern="httpsPattern" required maxlength="2048" placeholder="https://..." />
      </label>
      <p v-if="form.type_details.type === 'paper' && !form.type_details.doi" class="console-muted m-0">未填写 DOI 时，公开来源须能唯一定位论文详情。</p>
      <label>来源说明（选填） <textarea v-model.trim="form.source_explanation" class="field-textarea" rows="2" maxlength="1000" placeholder="可说明出处或页码，留空自动使用来源链接说明" /></label>

      <!-- Always-visible Authors / Organizations section (no hidden <details>!) -->
      <div class="console-stack border-t border-hairline pt-3">
        <div class="text-[13px] font-semibold text-ink">作者 / 机构与关键词</div>
        <ul v-if="form.people.length" class="m-0 space-y-1.5 pl-4 text-[13px]">
          <li v-for="(person, index) in form.people" :key="index">
            {{ person.name }} · {{ personRoles[form.type][person.role] }}
            <button type="button" class="btn-secondary btn-sm ml-2" @click="form.people.splice(index, 1)">移除</button>
          </li>
        </ul>
        <div class="console-grid">
          <div class="console-stack">
            <label>
              人员角色
              <select v-model="addedPeopleRole" class="field-select">
                <option v-for="(label, value) in personRoles[form.type]" :key="value" :value="value">{{ label }}</option>
              </select>
            </label>
            <label>人员姓名（每行一人） <textarea v-model.trim="personNames" class="field-textarea" rows="2" placeholder="每行输入一位作者/发明人姓名" /></label>
          </div>
          <div class="console-stack">
            <label>
              机构角色
              <select v-model="addedOrganizationRole" class="field-select">
                <option v-for="(label, value) in organizationRoles[form.type]" :key="value" :value="value">{{ label }}</option>
              </select>
            </label>
            <label>机构名称（每行一个） <textarea v-model.trim="organizationNames" class="field-textarea" rows="2" placeholder="每行输入一个署名或依托机构" /></label>
          </div>
        </div>
        <ul v-if="form.organizations.length" class="m-0 space-y-1.5 pl-4 text-[13px]">
          <li v-for="(organization, index) in form.organizations" :key="index">
            {{ organization.display_name }} · {{ organizationRoles[form.type][organization.role] }}
            <button type="button" class="btn-secondary btn-sm ml-2" @click="form.organizations.splice(index, 1)">移除</button>
          </li>
        </ul>
        <label>关键词（每行一个，选填） <textarea v-model.trim="keywords" class="field-textarea" rows="2" /></label>
      </div>

      <details class="border-t border-hairline pt-3">
        <summary class="cursor-pointer text-[12.5px] font-medium text-ink-secondary hover:text-ink">
          补充更多佐证材料（选填，默认自动复用公开来源链接）
        </summary>
        <div class="pt-2">
          <MaterialFields v-model="materials" />
        </div>
      </details>

      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <div class="flex flex-wrap items-center gap-2 border-t border-hairline pt-3">
        <button type="submit" class="btn-primary" :disabled="pending">
          {{ pending && submitImmediately ? '正在提交审核…' : '保存并提交审核' }}
        </button>
        <button type="button" class="btn-secondary" :disabled="pending" @click="save(false)">
          {{ pending && !submitImmediately ? '正在保存…' : '仅存为草稿' }}
        </button>
      </div>
      </div>
    </fieldset>
  </form>
</template>
