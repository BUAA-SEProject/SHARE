<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { apiClient } from '../../../api/client'
import type { components } from '../../../api/generated/schema'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'
import { fieldLabel, formatValue } from '../../public/public-format'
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
const drawerOpen = ref(false)
const editing = ref(false)
const status = ref('')
const notice = ref('')
const cursors = ref<(string | undefined)[]>([undefined])
const { pending, error, run } = useRequest()
const { pending: detailPending, error: detailError, run: runDetail } = useRequest()
const { pending: updatePending, error: updateError, runWrite } = useMutation()
const label = computed(() => (props.type === 'submission' ? '成果补录' : '信息更正'))
const owned = computed(() => selected.value?.submitter_id === session.session?.account.id)
const editable = computed(
  () => owned.value && (selected.value?.status === 'draft' || selected.value?.status === 'needs_changes'),
)
const withdrawable = computed(() => editable.value || (owned.value && selected.value?.status === 'submitted'))

function recordTitle(record: ChangeRecord): string {
  const enriched = record as ChangeRecord & { target_title?: string; scholar_name?: string }
  if ('achievement_spec' in record) {
    return typeof record.achievement_spec.title === 'string' && record.achievement_spec.title.trim()
      ? record.achievement_spec.title
      : '未命名成果补录'
  }
  return enriched.target_title || enriched.scholar_name || (record.target_type === 'scholar' ? '学者门户更正' : '成果信息更正')
}

function statusBadgeClass(s: string): string {
  if (s === 'approved') return 'tag tag-success'
  if (s === 'rejected') return 'tag tag-danger'
  if (s === 'needs_changes') return 'tag tag-warn'
  if (s === 'submitted') return 'tag tag-brand'
  return 'tag tag-neutral'
}

async function loadPage() {
  const response = await run(async () =>
    expectData(
      await apiClient.GET('/change-requests', {
        params: {
          query: {
            record_type: props.type,
            scope: 'mine',
            status: status.value || undefined,
            cursor: cursors.value.at(-1),
            page_size: 20,
          },
        },
      }),
    ),
  )
  if (response) {
    const mine = session.isAdmin
      ? response.items.filter((r) => r.submitter_id === session.session?.account.id)
      : response.items
    page.value = { ...response, items: mine }
  }
}

async function openRecord(id: string) {
  editing.value = false
  notice.value = ''
  selected.value = undefined
  drawerOpen.value = true
  const response = await runDetail(async () =>
    expectData(
      await apiClient.GET('/change-requests/{record_type}/{record_id}', {
        params: { path: { record_type: props.type, record_id: id } },
      }),
    ),
  )
  if (response) selected.value = response.record
}

function beginDraft() {
  selected.value = undefined
  notice.value = ''
  editing.value = true
  drawerOpen.value = true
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
  notice.value =
    record.status === 'submitted'
      ? '已保存并提交审核，请等待管理员处理。'
      : '草稿已保存，核对无误后可点击“提交审核”。'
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

watch(
  () => props.recordId,
  (id) => {
    if (id) void openRecord(id)
  },
  { immediate: true },
)

// Deep-link from WorkDetailView "信息纠错" automatically opens the correction editor!
watch(
  [() => props.targetId, () => props.type],
  ([targetId, type]) => {
    if (targetId && type === 'correction' && !props.recordId) {
      selected.value = undefined
      notice.value = ''
      editing.value = true
      drawerOpen.value = true
    }
  },
  { immediate: true },
)

void loadPage()
</script>

<template>
  <article class="console-card console-stack">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="m-0 text-[15px] font-semibold text-ink">{{ label }}</h2>
      <button
        type="button"
        class="btn-primary btn-sm"
        :disabled="detailPending || updatePending"
        @click="beginDraft"
      >
        新建{{ label }}
      </button>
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
        <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="loadPage">
          刷新
        </button>
      </div>
    </div>

    <p v-if="error" class="console-error" role="alert">{{ error }}</p>
    <p v-if="pending" class="console-muted" role="status">正在读取{{ label }}…</p>
    <div v-else-if="page && !page.items.length" class="console-empty">
      <strong>暂无符合条件的{{ label }}</strong>
      <p class="console-muted">点击右上角“新建{{ label }}”可直接填写并提交审核。</p>
    </div>
    <div v-if="page?.items.length" class="console-table-wrap">
      <table class="console-table">
        <thead>
          <tr>
            <th scope="col">{{ type === 'submission' ? '成果题名' : '更正对象' }}</th>
            <th scope="col">状态</th>
            <th scope="col">更新时间</th>
            <th scope="col">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="record in page.items" :key="record.id">
            <td class="font-medium text-ink">{{ recordTitle(record) }}</td>
            <td>
              <span :class="statusBadgeClass(record.status)">
                {{ changeStates[record.status] ?? record.status }}
              </span>
            </td>
            <td class="tabular-nums text-ink-muted">{{ displayTime(record.updated_at) }}</td>
            <td>
              <button
                type="button"
                class="btn-secondary btn-sm"
                :disabled="detailPending || updatePending"
                @click="openRecord(record.id)"
              >
                查看
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="cursors.length > 1 || page?.next_cursor" class="console-actions">
      <button
        type="button"
        class="btn-secondary btn-sm"
        :disabled="pending || cursors.length <= 1"
        @click="previousPage"
      >
        上一页
      </button>
      <button
        type="button"
        class="btn-secondary btn-sm"
        :disabled="pending || !page?.next_cursor"
        @click="nextPage"
      >
        下一页
      </button>
    </div>
  </article>

  <SlideDrawer
    :open="drawerOpen"
    :title="editing ? (selected ? `编辑${label}` : `新建${label}`) : `${label}详情`"
    width="xl"
    @close="drawerOpen = false"
  >
    <div class="space-y-4">
      <p v-if="detailPending" class="console-muted" role="status">正在读取详情…</p>
      <p v-if="detailError" class="console-error" role="alert">{{ detailError }}</p>
      <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>
      <p v-if="updateError" class="console-error" role="alert">{{ updateError }}</p>

      <template v-if="editing">
        <SubmissionEditor
          v-if="type === 'submission'"
          :key="selected?.id ?? 'new'"
          :draft="selected && 'achievement_spec' in selected ? selected : undefined"
          @saved="saved"
        />
        <CorrectionEditor
          v-else
          :key="selected?.id ?? (targetId || 'new')"
          :draft="selected && 'patch' in selected ? selected : undefined"
          :target-id="targetId"
          :target-type="targetType"
          @saved="saved"
        />
      </template>

      <template v-else-if="selected">
        <div class="space-y-3">
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="m-0 text-[16px] font-semibold text-ink">{{ recordTitle(selected) }}</h3>
            <span :class="statusBadgeClass(selected.status)">
              {{ changeStates[selected.status] ?? selected.status }}
            </span>
          </div>

          <dl class="record-meta rounded-[var(--radius-sm)] border border-hairline bg-canvas p-3.5 text-[13px]">
            <dt class="text-ink-muted">更新时间</dt>
            <dd class="tabular-nums">{{ displayTime(selected.updated_at) }}</dd>
            <template v-if="!('target_version' in selected) && selected.result_achievement_id">
              <dt class="text-ink-muted">已发布成果</dt>
              <dd>
                <RouterLink
                  :to="`/works/${selected.result_achievement_id}`"
                  class="font-medium text-brand hover:underline"
                >
                  查看公开成果 →
                </RouterLink>
              </dd>
            </template>
            <dt v-if="selected.reason" class="text-ink-muted">审核意见</dt>
            <dd v-if="selected.reason" class="text-ink">{{ selected.reason }}</dd>
          </dl>

          <div v-if="'patch' in selected" class="space-y-2">
            <h4 class="m-0 text-[13.5px] font-semibold text-ink">更正对照</h4>
            <div class="divide-y divide-hairline rounded-[var(--radius-sm)] border border-hairline bg-surface">
              <div
                v-for="(field, index) in selected.patch"
                :key="index"
                class="space-y-1 p-3 text-[13px]"
              >
                <div class="font-medium text-ink">
                  {{ fieldLabel(String(field.field_name).replace(/^type_details\./, '')) }}
                </div>
                <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  <div class="rounded bg-canvas px-2.5 py-1.5 text-[12.5px] text-ink-muted">
                    原值：{{ formatValue(field.current_value) }}
                  </div>
                  <div class="rounded bg-brand-soft/60 px-2.5 py-1.5 text-[12.5px] text-brand-ink">
                    建议：{{ formatValue(field.proposed_value) }}
                  </div>
                </div>
              </div>
            </div>
          </div>

          <div v-if="selected.materials.length" class="space-y-1.5">
            <h4 class="m-0 text-[13.5px] font-semibold text-ink">证明材料</h4>
            <ul class="m-0 list-none space-y-1.5 p-0 text-[12.5px]">
              <li
                v-for="(material, index) in selected.materials"
                :key="index"
                class="rounded bg-canvas px-3 py-2"
              >
                <a
                  v-if="typeof material.url === 'string' && /^https:\/\//i.test(material.url)"
                  :href="material.url"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="break-all font-medium text-brand hover:underline"
                >
                  {{ material.url }}
                </a>
                <p v-if="material.explanation" class="mt-0.5 mb-0 text-ink-secondary">
                  {{ material.explanation }}
                </p>
              </li>
            </ul>
          </div>

          <div class="flex flex-wrap gap-2 border-t border-hairline pt-3">
            <button
              v-if="editable"
              type="button"
              class="btn-primary btn-sm"
              :disabled="updatePending"
              @click="update('submit')"
            >
              提交审核
            </button>
            <button
              v-if="editable"
              type="button"
              class="btn-secondary btn-sm"
              :disabled="updatePending"
              @click="editing = true"
            >
              编辑草稿
            </button>
            <button
              v-if="withdrawable"
              type="button"
              class="btn-danger-outline btn-sm"
              :disabled="updatePending"
              @click="update('withdraw')"
            >
              撤回申请
            </button>
          </div>
        </div>
      </template>
    </div>
  </SlideDrawer>
</template>

<style scoped>
.record-meta {
  display: grid;
  grid-template-columns: max-content 1fr;
  gap: 0.45rem 1rem;
}

.record-meta dd {
  margin: 0;
  overflow-wrap: anywhere;
}
</style>
