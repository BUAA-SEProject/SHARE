<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { Building2, Plus, RefreshCw, Search, ShieldCheck } from '@lucide/vue'
import { apiClient } from '../../../api/client'
import { expectData, useMutation, useRequest } from '../console-api'
import { showDate, splitEntries, type Schemas } from './admin-data'
import SlideDrawer from '../../../shared/ui/SlideDrawer.vue'

type OrgItem = Schemas['Resp_Organization']
type OrgDetail = Schemas['Resp_AdminOrganizationDetail']

const query = ref('')
const items = ref<OrgItem[]>([])
const nextCursor = ref<string | null>(null)
const totalCount = ref<number | null>(null)
const { pending, error, run } = useRequest()
const { pending: loadingDetail, error: detailError, run: runDetail } = useRequest()
const { pending: saving, error: saveError, runWrite } = useMutation()

const drawerOpen = ref(false)
const editingOrg = ref<OrgDetail | null>(null)
const notice = ref('')

const form = reactive({
  name: '',
  aliasesText: '',
  countryCode: 'CN',
  reason: '',
})

async function search(append = false) {
  const res = await run(async () =>
    expectData(
      await apiClient.GET('/organizations', {
        params: {
          query: {
            q: query.value.trim() || undefined,
            page_size: 30,
            cursor: append ? (nextCursor.value ?? undefined) : undefined,
          },
        },
      }),
    ),
  )
  if (res) {
    items.value = append ? [...items.value, ...res.items] : res.items
    nextCursor.value = res.next_cursor ?? null
    totalCount.value = typeof (res as { total?: number }).total === 'number' ? (res as { total?: number }).total! : null
  }
}

function openCreate() {
  editingOrg.value = null
  form.name = ''
  form.aliasesText = ''
  form.countryCode = 'CN'
  form.reason = '新增标准机构字典记录'
  saveError.value = ''
  drawerOpen.value = true
}

async function openEdit(org: OrgItem) {
  editingOrg.value = null
  saveError.value = ''
  drawerOpen.value = true
  const res = await runDetail(async () =>
    expectData(
      await apiClient.GET('/admin/organizations/{org_id}', {
        params: { path: { org_id: org.id } },
      }),
    ),
  )
  if (res) {
    editingOrg.value = res
    form.name = res.name
    form.aliasesText = res.aliases.join('\n')
    form.countryCode = res.country_code ?? ''
    form.reason = '维护标准机构名称与别名'
  }
}

async function saveOrganization() {
  notice.value = ''
  const detail = editingOrg.value
  const res = await runWrite(async (key) => {
    const aliases = splitEntries(form.aliasesText)
    const spec: Schemas['OrganizationSpec'] = {
      name: form.name.trim(),
      aliases,
      country_code: form.countryCode.trim().toUpperCase() || null,
      source_mappings: (detail?.source_mappings ?? []).map((m) => ({
        source_id: m.source_id,
        source_name: m.source_name,
        source_organization_key: m.source_organization_key,
        evidence: m.evidence,
      })),
    }
    return expectData(
      await apiClient.POST('/admin/organizations', {
        params: { header: { 'Idempotency-Key': key } },
        body: {
          ...(detail ? { organization_id: detail.id } : {}),
          organization_spec: spec,
          expected_version: detail?.version ?? 0,
          reason: form.reason.trim() || '维护标准机构字典',
        },
      }),
    )
  })
  if (res) {
    drawerOpen.value = false
    notice.value = `已保存标准机构「${res.name}」。`
    await search()
  }
}

onMounted(search)
</script>

<template>
  <section class="console-stack">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-hairline pb-3">
      <div class="flex items-center gap-2">
        <Building2 class="h-4 w-4 text-brand" />
        <h1 class="m-0 text-[19px] font-semibold tracking-tight text-ink">机构字典</h1>
      </div>
      <div class="console-actions">
        <button type="button" class="btn-secondary" :disabled="pending" @click="search(false)">
          <RefreshCw class="h-3.5 w-3.5" />
          <span>刷新</span>
        </button>
        <button type="button" class="btn-primary" @click="openCreate">
          <Plus class="h-3.5 w-3.5" />
          <span>新增机构</span>
        </button>
      </div>
    </header>

    <p v-if="notice" class="console-notice" role="status">{{ notice }}</p>

    <section class="console-card console-stack">
      <form class="console-filter-bar" @submit.prevent="search(false)">
        <label class="console-filter-grow">
          搜索标准机构名称或别名
          <input
            v-model.trim="query"
            class="field-input"
            placeholder="输入高校或科研院所中英文名称…"
          />
        </label>
        <div class="console-actions">
          <button type="submit" class="btn-primary" :disabled="pending">
            <Search class="h-3.5 w-3.5" />
            <span>搜索</span>
          </button>
        </div>
      </form>

      <p v-if="error" class="console-error" role="alert">{{ error }}</p>
      <p v-else-if="pending && !items.length" class="console-muted" role="status">正在加载机构字典…</p>
      <div v-else-if="!items.length" class="console-empty">
        <strong>未找到匹配机构</strong>
        <p class="console-muted">可尝试更换关键词，或点击右上角“新增机构”录入新高校/科研单位。</p>
      </div>

      <div v-if="items.length" class="space-y-3">
        <div class="text-[12px] text-ink-muted tabular-nums">
          当前显示 {{ items.length }} 家机构<template v-if="totalCount !== null">（共 {{ totalCount.toLocaleString('zh-CN') }} 家）</template>
        </div>
        <div class="console-table-wrap">
          <table class="console-table">
            <thead>
              <tr>
                <th>标准机构名称</th>
                <th>来源映射数</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="org in items" :key="org.id">
                <td><strong>{{ org.name }}</strong></td>
                <td class="tabular-nums">{{ org.source_mappings.length }} 条映射</td>
                <td>
                  <button type="button" class="btn-secondary btn-sm" @click="openEdit(org)">
                    详情与编辑
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-if="nextCursor" class="pt-1">
          <button type="button" class="btn-secondary btn-sm" :disabled="pending" @click="search(true)">
            {{ pending ? '加载中…' : '加载更多机构' }}
          </button>
        </div>
      </div>
    </section>

    <SlideDrawer
      :open="drawerOpen"
      :title="editingOrg ? `编辑机构 · ${editingOrg.name}` : '新增标准机构'"
      subtitle="保存时自动携带当前版本，保留已验证的来源映射与机构域名"
      width="lg"
      @close="drawerOpen = false"
    >
      <p v-if="loadingDetail" class="console-muted" role="status">正在加载机构完整详情…</p>
      <p v-else-if="detailError" class="console-error" role="alert">{{ detailError }}</p>

      <form v-else id="org-editor-form" class="console-form" @submit.prevent="saveOrganization">
        <div class="console-grid">
          <label>
            标准名称
            <input v-model.trim="form.name" class="field-input" required maxlength="200" placeholder="例如：浙江大学" />
          </label>
          <label>
            国家/地区代码（ISO 2 位）
            <input v-model.trim="form.countryCode" class="field-input uppercase" maxlength="2" placeholder="CN / US / GB" />
          </label>
        </div>

        <label>
          中英文别名（每行一个，用于跨语种识别与检索）
          <textarea
            v-model="form.aliasesText"
            class="field-textarea text-[12.5px]"
            rows="4"
            placeholder="Zhejiang University&#10;ZJU"
          />
        </label>

        <label>
          操作理由
          <input v-model.trim="form.reason" class="field-input" required maxlength="1000" />
        </label>

        <div v-if="editingOrg" class="space-y-3 border-t border-hairline pt-3">
          <div>
            <h3 class="m-0 mb-1.5 flex items-center gap-1.5 text-[13px] font-semibold text-ink">
              <ShieldCheck class="h-3.5 w-3.5 text-brand" />
              <span>已登记认证邮箱域名（{{ editingOrg.email_domains.length }}）</span>
            </h3>
            <div v-if="editingOrg.email_domains.length" class="flex flex-wrap gap-1.5">
              <span
                v-for="d in editingOrg.email_domains"
                :key="d.domain"
                class="tag"
                :class="d.status === 'active' ? 'tag-success' : 'tag-neutral'"
                :title="`${d.public_basis} · ${showDate(d.verified_at)}`"
              >
                @{{ d.domain }}
              </span>
            </div>
            <p v-else class="m-0 text-[12px] text-ink-muted">暂未登记机构邮箱域名。</p>
          </div>

          <div>
            <h3 class="m-0 mb-1.5 text-[13px] font-semibold text-ink">
              已确认上游来源映射（{{ editingOrg.source_mappings.length }}）
            </h3>
            <div v-if="editingOrg.source_mappings.length" class="space-y-1.5">
              <div
                v-for="m in editingOrg.source_mappings"
                :key="`${m.source_id}:${m.source_organization_key}`"
                class="flex items-center justify-between gap-2 rounded border border-hairline bg-canvas px-2.5 py-1.5 text-[12px]"
              >
                <span class="font-medium text-ink">{{ m.source_name }}</span>
                <span class="console-mono text-ink-secondary">{{ m.source_organization_key }}</span>
              </div>
            </div>
            <p v-else class="m-0 text-[12px] text-ink-muted">暂无上游来源映射。</p>
          </div>
        </div>

        <p v-if="saveError" class="console-error" role="alert">{{ saveError }}</p>
      </form>

      <template #footer>
        <button type="button" class="btn-secondary" :disabled="saving" @click="drawerOpen = false">取消</button>
        <button type="submit" form="org-editor-form" class="btn-primary" :disabled="saving || loadingDetail">
          {{ saving ? '保存中…' : '保存机构' }}
        </button>
      </template>
    </SlideDrawer>
  </section>
</template>
