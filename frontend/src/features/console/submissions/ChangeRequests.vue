<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import { expectData, useMutation, useRequest } from '../console-api'
import { useConsoleSession } from '../session'
import CorrectionEditor from './CorrectionEditor.vue'
import SubmissionEditor from './SubmissionEditor.vue'
import { changeStates, displayTime, type ChangeRecord, type RecordType } from './records'

const props = defineProps<{
  type: RecordType
  recordId?: string
  targetId?: string
  targetType?: 'achievement' | 'scholar'
}>()
const session = useConsoleSession()
const page = ref<components['schemas']['Resp_SubmissionPage']>()
const selected = ref<ChangeRecord>()
const editing = ref(false)
const status = ref('')
const notice = ref('')
const cursors = ref<(string | undefined)[]>([undefined])
const { pending, error, run } = useRequest()
const { pending: detailPending, error: detailError, run: runDetail } = useRequest()
const { pending: updatePending, error: updateError, runWrite } = useMutation()
const label = computed(() => props.type === 'submission' ? '成果补录' : '信息更正')
const owned = computed(() => selected.value?.submitter_id === session.session?.account.id)
const editable = computed(() => owned.value && (selected.value?.status === 'draft' || selected.value?.status === 'needs_changes'))
const withdrawable = computed(() => editable.value || owned.value && selected.value?.status === 'submitted')

function recordTitle(record: ChangeRecord): string {
  if ('achievement_spec' in record) {
    return typeof record.achievement_spec.title === 'string' ? record.achievement_spec.title : record.id
  }
  return record.target_id
}

async function loadPage() {
  const response = await run(async () => expectData(await apiClient.GET('/change-requests', {
    params: {
      query: { record_type: props.type, status: status.value || undefined, cursor: cursors.value.at(-1), page_size: 20 },
    },
  })))
  if (response) page.value = response
}

async function openRecord(id: string) {
  editing.value = false
  notice.value = ''
  selected.value = undefined
  const response = await runDetail(async () => expectData(await apiClient.GET('/change-requests/{record_type}/{record_id}', {
    params: { path: { record_type: props.type, record_id: id } },
  })))
  if (response) selected.value = response.record
}

function beginDraft() {
  selected.value = undefined
  notice.value = ''
  editing.value = true
}

function filterPage() {
  cursors.value = [undefined]
  void loadPage()
}

function nextPage() {
  const next = page.value?.next_cursor
  if (!next) return
  cursors.value.push(next)
  void loadPage()
}

function previousPage() {
  cursors.value.pop()
  void loadPage()
}

function saved(record: ChangeRecord) {
  selected.value = record
  editing.value = false
  notice.value = '草稿已保存。请核对信息后送审。'
  filterPage()
}

async function update(action: 'submit' | 'withdraw') {
  const record = selected.value
  if (!record) return
  notice.value = ''
  const changed = await runWrite(async (key) => {
    const header = { 'Idempotency-Key': key }
    const body = { expected_version: record.version }
    if ('achievement_spec' in record) {
      const params = { header, path: { submission_id: record.id } }
      return action === 'submit'
        ? expectData(await apiClient.POST('/submissions/{submission_id}/submit', { params, body }))
        : expectData(await apiClient.POST('/submissions/{submission_id}/withdraw', { params, body }))
    }
    const params = { header, path: { correction_id: record.id } }
    return action === 'submit'
      ? expectData(await apiClient.POST('/corrections/{correction_id}/submit', { params, body }))
      : expectData(await apiClient.POST('/corrections/{correction_id}/withdraw', { params, body }))
  })
  if (changed) {
    selected.value = changed
    notice.value = action === 'submit' ? '已送审，当前状态为待审核。' : '已撤回。'
    void loadPage()
  }
}

watch(() => props.recordId, (id) => {
  if (id) void openRecord(id)
}, { immediate: true })

void loadPage()
</script>

<template>
  <article class="console-card console-stack">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="m-0 text-[15px] font-semibold text-ink">{{ label }}</h2>
      <button type="button" class="btn-primary" :disabled="detailPending || updatePending" @click="beginDraft">新建{{ label }}</button>
    </div>
    <div class="console-filter-bar">
      <label>
        筛选状态
        <select v-model="status" class="field-select" :disabled="pending" @change="filterPage">
          <option value="">所有状态</option>
          <option v-for="(state, key) in changeStates" :key="key" :value="key">{{ state }}</option>
        </select>
      </label>
      <div class="console-actions">
        <button type="button" class="btn-secondary" :disabled="pending" @click="loadPage">刷新列表</button>
      </div>
    </div>
    <p v-if="error" class="console-error" role="alert">{{ error }}</p>
    <p v-if="pending" class="console-muted" role="status">正在读取{{ label }}…</p>
    <div v-else-if="page && !page.items.length" class="console-empty">
      <strong>暂无符合条件的{{ label }}</strong>
      <p class="console-muted">点击右上角“新建{{ label }}”可起草并提交审核。</p>
    </div>
    <div v-if="page?.items.length" class="console-table-wrap">
      <table class="console-table">
        <thead><tr><th scope="col">{{ type === 'submission' ? '成果题名' : '更正对象 ID' }}</th><th scope="col">状态</th><th scope="col">更新时间</th><th scope="col">详情</th></tr></thead>
        <tbody>
          <tr v-for="record in page.items" :key="record.id">
            <td>{{ recordTitle(record) }}</td>
            <td><span class="console-badge">{{ changeStates[record.status] ?? record.status }}</span></td>
            <td>{{ displayTime(record.updated_at) }}</td>
            <td><button type="button" class="console-secondary" :disabled="detailPending || updatePending" @click="openRecord(record.id)">打开详情</button></td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="cursors.length > 1 || page?.next_cursor" class="console-actions">
      <button type="button" class="console-secondary" :disabled="pending || cursors.length <= 1" @click="previousPage">上一页</button>
      <button type="button" class="console-secondary" :disabled="pending || !page?.next_cursor" @click="nextPage">下一页</button>
    </div>
  </article>
  <article v-if="selected || editing || detailPending || detailError" class="console-card console-stack">
    <p v-if="detailPending" class="console-muted" role="status">正在读取详情…</p>
    <p v-if="detailError" class="console-error" role="alert">{{ detailError }}</p>
    <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
    <p v-if="updateError" class="console-error" role="alert">{{ updateError }}</p>
    <template v-if="editing">
      <SubmissionEditor v-if="type === 'submission'"
        :key="selected?.id ?? 'new'"
        :draft="selected && 'achievement_spec' in selected ? selected : undefined"
        @saved="saved"
      />
      <CorrectionEditor v-else
        :key="selected?.id ?? 'new'"
        :draft="selected && 'patch' in selected ? selected : undefined"
        :target-id="targetId" :target-type="targetType"
        @saved="saved"
      />
      <div><button type="button" class="console-secondary" @click="editing = false">关闭编辑</button></div>
    </template>
    <template v-else-if="selected">
      <h3>{{ recordTitle(selected) }}</h3>
      <dl class="record-meta">
        <dt>单据 ID</dt><dd>{{ selected.id }}</dd>
        <dt>状态</dt><dd>{{ changeStates[selected.status] ?? selected.status }}</dd>
        <dt>当前版本</dt><dd>{{ selected.version }}</dd>
        <template v-if="'target_version' in selected">
          <dt>目标数据版本</dt><dd>{{ selected.target_version }}</dd>
        </template>
        <template v-else>
          <dt>关联门户</dt><dd>{{ selected.scholar_id }}</dd>
          <dt v-if="selected.result_achievement_id">发布成果</dt>
          <dd v-if="selected.result_achievement_id"><RouterLink :to="`/works/${selected.result_achievement_id}`">查看公开成果</RouterLink></dd>
        </template>
        <dt v-if="selected.reason">审核意见</dt><dd v-if="selected.reason">{{ selected.reason }}</dd>
      </dl>
      <div v-if="'patch' in selected">
        <h4>更正字段</h4>
        <ul>
          <li v-for="(field, index) in selected.patch" :key="index">{{ field.field_name }}：{{ field.current_value }} → {{ field.proposed_value }}</li>
        </ul>
      </div>
      <details v-if="selected.materials.length">
        <summary>公开证明材料（{{ selected.materials.length }}）</summary>
        <ul>
          <li v-for="(material, index) in selected.materials" :key="index">{{ material.url }} · {{ material.explanation }}</li>
        </ul>
      </details>
      <div class="console-actions">
        <button v-if="editable" type="button" class="console-secondary" :disabled="updatePending" @click="editing = true">编辑草稿</button>
        <button v-if="editable" type="button" :disabled="updatePending" @click="update('submit')">提交审核</button>
        <button v-if="withdrawable" type="button" class="console-secondary" :disabled="updatePending" @click="update('withdraw')">撤回申请</button>
        <button type="button" class="console-secondary" :disabled="detailPending || updatePending" @click="openRecord(selected.id)">刷新详情</button>
      </div>
    </template>
  </article>
</template>

<style scoped>
.record-meta {
  display: grid;
  grid-template-columns: max-content 1fr;
  gap: 0.375rem 1rem;
}

.record-meta dd {
  margin: 0;
  overflow-wrap: anywhere;
}
</style>
