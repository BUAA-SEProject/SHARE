<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { RouterLink, useRouter } from 'vue-router'
import {
  AlertCircle,
  ArrowRight,
  ArrowUpRight,
  BadgeCheck,
  BookOpen,
  Building2,
  Flame,
  FolderKanban,
  GraduationCap,
  Layers,
  Network,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  TrendingUp,
  Trophy,
  Users,
  X,
} from '@lucide/vue'
import SparklineSvg from './SparklineSvg.vue'
import { PublicApiError, getPublicHomeOverview } from '../public-api'
import { userFacingError } from '../public-errors'
import {
  achievementTypeLabels,
  formatBilingualScholarName,
  formatNumber,
  formatPercent,
  patentKindLabels,
} from '../public-format'
import type {
  AchievementType,
  KeywordTrendTag,
  PublicHomeOverview,
  SearchMode,
} from '../public-types'

const router = useRouter()

const heroMode = ref<SearchMode>('achievement')
const heroQuery = ref('')
const heroInputRef = ref<HTMLInputElement | null>(null)
const inputFocused = ref(false)

const overview = ref<PublicHomeOverview | null>(null)
const loading = ref(true)
const errorMessage = ref('')
let activeController: AbortController | null = null

const modeChoices: Array<{ value: SearchMode; label: string }> = [
  { value: 'achievement', label: '成果' },
  { value: 'scholar', label: '学者' },
]

const fallbackKeywords = [
  { keyword: 'Large Language Models', display_label: 'Large Language Models', trend_tag: 'surging' as KeywordTrendTag, yoy_growth: null },
  { keyword: '图神经网络', display_label: '图神经网络', trend_tag: 'rising' as KeywordTrendTag, yoy_growth: null },
  { keyword: '知识图谱', display_label: '知识图谱', trend_tag: 'rising' as KeywordTrendTag, yoy_growth: null },
  { keyword: '多模态学习', display_label: '多模态学习', trend_tag: 'emerging' as KeywordTrendTag, yoy_growth: null },
  { keyword: '锂离子电池', display_label: '锂离子电池', trend_tag: 'steady' as KeywordTrendTag, yoy_growth: null },
  { keyword: '自动驾驶', display_label: '自动驾驶', trend_tag: 'rising' as KeywordTrendTag, yoy_growth: null },
]

const heroCapsules = computed(() => {
  const rising = overview.value?.rising_keywords ?? []
  if (rising.length > 0) {
    return rising.slice(0, 6)
  }
  if (!loading.value) {
    return fallbackKeywords
  }
  return []
})

interface TypeCardMeta {
  type: AchievementType
  label: string
  subtitle: string
  count: number | null
  share: number
}

const typeCards = computed<TypeCardMeta[]>(() => {
  const totals = overview.value?.totals
  const totalAll = totals?.achievements ?? 0
  const shareOf = (n: number | undefined) =>
    totals && totalAll > 0 && typeof n === 'number' ? n / totalAll : 0

  return [
    {
      type: 'paper',
      label: '学术论文',
      subtitle: '期刊论文 · 会议录 · 预印本',
      count: totals ? totals.papers : null,
      share: shareOf(totals?.papers),
    },
    {
      type: 'patent',
      label: '发明与专利',
      subtitle: '发明专利 · 实用新型 · 授权文献',
      count: totals ? totals.patents : null,
      share: shareOf(totals?.patents),
    },
    {
      type: 'project',
      label: '科研项目',
      subtitle: '国家基金 · 重点研发 · 立项档案',
      count: totals ? totals.projects : null,
      share: shareOf(totals?.projects),
    },
    {
      type: 'award',
      label: '学术获奖',
      subtitle: '科技奖励 · 学会奖项 · 官方公报',
      count: totals ? totals.awards : null,
      share: shareOf(totals?.awards),
    },
  ]
})

const yearSpanText = computed(() => {
  const totals = overview.value?.totals
  if (!totals) return '—'
  if (totals.year_min && totals.year_max) {
    return totals.year_min === totals.year_max
      ? `${totals.year_min}`
      : `${totals.year_min}–${totals.year_max}`
  }
  if (totals.year_max) return `至 ${totals.year_max}`
  return '全周期'
})

const maxTopicCount = computed(() => {
  const list = overview.value?.top_topics ?? []
  if (!list.length) return 1
  return Math.max(1, ...list.map((t) => t.count))
})

function selectHeroMode(mode: SearchMode) {
  heroMode.value = mode
  heroInputRef.value?.focus()
}

function submitHeroSearch() {
  const trimmed = heroQuery.value.trim().slice(0, 200)
  if (heroMode.value === 'scholar') {
    void router.push({
      name: 'public-home',
      query: trimmed ? { mode: 'scholar', q: trimmed } : { mode: 'scholar' },
    })
    return
  }
  void router.push({
    name: 'public-home',
    query: trimmed ? { q: trimmed } : { browse: '1' },
  })
}

function clearHeroInput() {
  heroQuery.value = ''
  heroInputRef.value?.focus()
}

function formatGrowthBadge(tag: KeywordTrendTag, yoy: number | null): { text: string; cls: string } {
  if (tag === 'emerging') {
    return { text: '新晋', cls: 'tag tag-brand' }
  }
  if (yoy !== null && Number.isFinite(yoy)) {
    const pct = Math.round(yoy * 100)
    const signed = pct > 0 ? `+${pct}%` : `${pct}%`
    if (tag === 'surging') return { text: signed, cls: 'tag tag-success' }
    if (tag === 'rising') return { text: signed, cls: 'tag tag-brand' }
    if (tag === 'cooling') return { text: signed, cls: 'tag tag-warn' }
    return { text: signed, cls: 'tag tag-neutral' }
  }
  if (tag === 'surging') return { text: '飙升', cls: 'tag tag-success' }
  if (tag === 'rising') return { text: '上升', cls: 'tag tag-brand' }
  if (tag === 'cooling') return { text: '降温', cls: 'tag tag-warn' }
  return { text: '平稳', cls: 'tag tag-neutral' }
}

function achievementTagClass(type: AchievementType): string {
  switch (type) {
    case 'paper':
      return 'tag tag-brand'
    case 'patent':
      return 'tag tag-info'
    case 'project':
      return 'tag tag-success'
    case 'award':
      return 'tag tag-warn'
  }
}

function formatWorkMeta(work: PublicHomeOverview['recent_achievements'][number]): string {
  const meta = work.venue_or_meta
  if (!meta) return ''
  if (work.type === 'patent' && Object.prototype.hasOwnProperty.call(patentKindLabels, meta)) {
    return patentKindLabels[meta]!
  }
  return meta
}

function formatAuthorsShort(authors: string[]): string {
  if (!authors.length) return '署名待补充'
  if (authors.length <= 4) return authors.join('、')
  return `${authors.slice(0, 4).join('、')} 等 ${authors.length} 人`
}

function scholarAvatarText(name: string, aliases: string[]): string {
  const bilingual = formatBilingualScholarName(name, aliases)
  const primary = bilingual.primary.trim()
  if (!primary) return '学'
  if (/[\u4e00-\u9fff]/.test(primary[0] ?? '')) {
    return primary[0]!
  }
  const parts = primary.split(/\s+/).filter(Boolean)
  if (parts.length >= 2) {
    return `${parts[0]![0] ?? ''}${parts[parts.length - 1]![0] ?? ''}`.toUpperCase()
  }
  return primary.slice(0, 2).toUpperCase()
}

async function fetchOverview(force = false) {
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  loading.value = true
  errorMessage.value = ''
  try {
    const data = await getPublicHomeOverview(controller.signal, { force })
    if (controller.signal.aborted) return
    overview.value = data
  } catch (cause) {
    if (controller.signal.aborted) return
    errorMessage.value =
      cause instanceof PublicApiError ? userFacingError(cause) : '概览数据暂时无法加载。'
  } finally {
    if (!controller.signal.aborted) {
      loading.value = false
    }
  }
}

onMounted(() => {
  void fetchOverview(false)
})

onBeforeUnmount(() => {
  activeController?.abort()
})
</script>

<template>
  <div class="space-y-6 pb-4">
    <!-- 1. Editorial Hero Discovery Stage -->
    <section
      class="portal-hero-stage relative overflow-hidden rounded-[var(--radius-lg)] border border-hairline bg-surface px-4 py-7 sm:px-8 sm:py-9 lg:px-12 lg:py-10"
      aria-label="学术检索与平台概览"
    >
      <!-- Subtle Academic Coordinate Dot-Grid + Soft Emerald Top Glow -->
      <div
        class="pointer-events-none absolute inset-0 opacity-100"
        style="
          background-image:
            radial-gradient(64% 95% at 50% 0%, rgba(15, 81, 66, 0.075) 0%, rgba(15, 81, 66, 0) 76%),
            radial-gradient(rgba(15, 81, 66, 0.11) 0.75px, transparent 0.75px);
          background-size: 100% 100%, 20px 20px;
          mask-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0.55) 70%, rgba(0, 0, 0, 0.15) 100%);
          -webkit-mask-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0.55) 70%, rgba(0, 0, 0, 0.15) 100%);
        "
        aria-hidden="true"
      />

      <div class="relative mx-auto max-w-[780px] text-center">
        <div
          class="mb-3 inline-flex items-center gap-1.5 rounded-full border border-brand/20 bg-brand-soft/65 px-3 py-1 text-[11.5px] font-medium tracking-wide text-brand-ink"
        >
          <GraduationCap class="h-3.5 w-3.5 text-brand" />
          <span>开放学术成果聚合与科研合作图谱平台</span>
        </div>

        <h1
          class="m-0 text-[22px] font-semibold tracking-tight text-ink sm:text-[27px] lg:text-[30px] lg:leading-[1.24]"
        >
          探索多源学术成果、学者谱系与合作网络
        </h1>
        <p
          class="mx-auto mt-2 mb-0 max-w-[620px] text-[13px] leading-relaxed text-ink-secondary sm:text-[14px]"
        >
          汇聚论文、专利、科研项目与学术获奖权威公开档案，支持多维分面检索、清洗热词洞察与跨机构研究团队超图探索。
        </p>

        <!-- Centered Unified Search Bar (48px Desktop, Responsive Mobile) -->
        <form
          class="mx-auto mt-6 max-w-[720px]"
          role="search"
          aria-label="门户主检索"
          @submit.prevent="submitHeroSearch"
        >
          <div
            class="flex flex-col gap-2 rounded-[var(--radius-md)] border border-border-strong bg-surface p-1.5 shadow-[0_2px_12px_rgba(17,24,22,0.045)] transition-all focus-within:border-brand focus-within:shadow-[0_0_0_3px_rgba(15,81,66,0.12)] sm:h-[48px] sm:flex-row sm:items-center sm:gap-1.5 sm:p-1"
          >
            <!-- Embedded Achievement / Scholar Switch -->
            <div
              class="inline-flex h-[36px] shrink-0 items-center rounded-[6px] bg-subtle p-0.5 sm:h-full"
              role="group"
              aria-label="检索目标切换"
            >
              <button
                v-for="choice in modeChoices"
                :key="choice.value"
                type="button"
                :aria-pressed="heroMode === choice.value"
                :class="[
                  'inline-flex h-full flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-[5px] px-3 text-[12.5px] font-medium whitespace-nowrap transition-all sm:flex-initial',
                  heroMode === choice.value
                    ? 'bg-surface font-semibold text-brand shadow-2xs'
                    : 'text-ink-secondary hover:text-ink',
                ]"
                @click="selectHeroMode(choice.value)"
              >
                <BookOpen v-if="choice.value === 'achievement'" class="h-3.5 w-3.5 shrink-0" />
                <Users v-else class="h-3.5 w-3.5 shrink-0" />
                <span>{{ choice.label }}</span>
              </button>
            </div>

            <!-- Main Search Input -->
            <div class="relative flex min-w-0 flex-1 items-center">
              <label for="public-search-input" class="sr-only">
                {{ heroMode === 'scholar' ? '检索学者姓名、英文别名或研究领域' : '检索成果题名、研究主题、作者、DOI 或专利号' }}
              </label>
              <Search class="pointer-events-none ml-2.5 h-4 w-4 shrink-0 text-ink-muted" />
              <input
                id="public-search-input"
                ref="heroInputRef"
                v-model="heroQuery"
                name="q"
                type="search"
                maxlength="200"
                autocomplete="off"
                :placeholder="
                  heroMode === 'scholar'
                    ? '输入学者姓名、英文别名、所属机构或研究方向…'
                    : '输入题名、研究关键词、作者、DOI 或专利号…'
                "
                class="h-[38px] w-full min-w-0 border-0 bg-transparent pr-8 pl-2.5 text-[13.5px] text-ink placeholder:text-ink-muted focus:outline-none sm:h-full sm:text-[14px]"
                @focus="inputFocused = true"
                @blur="inputFocused = false"
              />
              <button
                v-if="heroQuery"
                type="button"
                aria-label="清空输入"
                class="mr-1 inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-full border-0 bg-transparent text-ink-muted transition-colors hover:bg-subtle hover:text-ink"
                @click="clearHeroInput"
              >
                <X class="h-3.5 w-3.5" />
              </button>
              <kbd
                v-else-if="!inputFocused"
                class="pointer-events-none mr-2 hidden rounded border border-hairline bg-subtle/80 px-1.5 py-0.5 font-mono text-[10.5px] text-ink-muted md:inline-block"
                title="按 / 键快速聚焦搜索框"
              >
                /
              </kbd>
            </div>

            <!-- Deep Emerald Primary CTA -->
            <button
              type="submit"
              class="btn-primary h-[38px] shrink-0 px-5 text-[13.5px] font-semibold sm:h-full"
            >
              <Search class="h-3.5 w-3.5 sm:hidden" />
              <span>检索</span>
            </button>
          </div>
        </form>

        <!-- Frontier Research Quick Capsules -->
        <div
          class="mx-auto mt-3.5 flex max-w-[720px] flex-wrap items-center justify-center gap-1.5 text-[12px]"
          aria-label="前沿研究快捷检索"
        >
          <span class="inline-flex items-center gap-1 font-medium text-ink-muted">
            <TrendingUp class="h-3.5 w-3.5 text-brand" />
            <span>前沿风向：</span>
          </span>

          <template v-if="loading && !heroCapsules.length">
            <span
              v-for="n in 5"
              :key="`sk-pill-${n}`"
              class="inline-block h-[24px] w-24 animate-pulse rounded-full bg-subtle"
            />
          </template>
          <template v-else>
            <RouterLink
              v-for="kw in heroCapsules"
              :key="kw.keyword"
              :to="{ name: 'public-home', query: { q: kw.keyword } }"
              class="group inline-flex h-[25px] max-w-[220px] items-center gap-1 rounded-full border border-hairline bg-surface/90 px-2.5 text-[12px] font-medium text-ink-secondary no-underline transition-all hover:border-brand/40 hover:bg-brand-soft/65 hover:text-brand-ink"
            >
              <Flame
                v-if="kw.trend_tag === 'surging'"
                class="h-3 w-3 shrink-0 text-sem-success transition-transform group-hover:scale-110"
              />
              <Sparkles
                v-else-if="kw.trend_tag === 'emerging'"
                class="h-3 w-3 shrink-0 text-brand"
              />
              <span class="truncate">{{ kw.display_label }}</span>
            </RouterLink>
          </template>
        </div>
      </div>

      <!-- Real-Time Corpus Metrics Strip -->
      <div class="relative mx-auto mt-7 max-w-[960px] border-t border-hairline/90 pt-4">
        <div
          class="grid grid-cols-2 gap-y-3 gap-x-4 text-center sm:grid-cols-3 lg:grid-cols-5 lg:divide-x lg:divide-hairline"
          aria-label="平台实时收录规模"
        >
          <div class="px-2">
            <div class="text-[11.5px] font-medium text-ink-muted">学术成果</div>
            <div
              v-if="loading && !overview"
              class="mx-auto mt-1 h-5 w-20 animate-pulse rounded bg-subtle"
            />
            <div v-else class="mt-0.5 text-[17px] font-semibold text-ink tabular-nums">
              {{ overview ? formatNumber(overview.totals.achievements) : '—' }}
            </div>
          </div>

          <div class="px-2">
            <div class="text-[11.5px] font-medium text-ink-muted">公开学者</div>
            <div
              v-if="loading && !overview"
              class="mx-auto mt-1 h-5 w-16 animate-pulse rounded bg-subtle"
            />
            <div v-else class="mt-0.5 text-[17px] font-semibold text-ink tabular-nums">
              {{ overview ? formatNumber(overview.totals.scholars) : '—' }}
            </div>
          </div>

          <div class="px-2">
            <div class="text-[11.5px] font-medium text-ink-muted">研究团队</div>
            <div
              v-if="loading && !overview"
              class="mx-auto mt-1 h-5 w-16 animate-pulse rounded bg-subtle"
            />
            <div v-else class="mt-0.5 text-[17px] font-semibold text-ink tabular-nums">
              {{ overview ? formatNumber(overview.totals.teams) : '—' }}
            </div>
          </div>

          <div class="px-2">
            <div class="text-[11.5px] font-medium text-ink-muted">合作连线</div>
            <div
              v-if="loading && !overview"
              class="mx-auto mt-1 h-5 w-16 animate-pulse rounded bg-subtle"
            />
            <div v-else class="mt-0.5 text-[17px] font-semibold text-ink tabular-nums">
              {{ overview ? formatNumber(overview.totals.team_edges) : '—' }}
            </div>
          </div>

          <div class="col-span-2 px-2 sm:col-span-1">
            <div class="text-[11.5px] font-medium text-ink-muted">年份跨度</div>
            <div
              v-if="loading && !overview"
              class="mx-auto mt-1 h-5 w-20 animate-pulse rounded bg-subtle"
            />
            <div v-else class="mt-0.5 font-mono text-[16px] font-semibold text-brand tabular-nums">
              {{ yearSpanText }}
            </div>
          </div>
        </div>
      </div>
    </section>

    <!-- Gentle Non-Blocking Degradation Notice if Overview API Fails -->
    <div
      v-if="errorMessage && !overview"
      class="flex flex-wrap items-center justify-between gap-3 rounded-[var(--radius-md)] border border-hairline bg-surface px-4 py-3 text-[12.5px] text-ink-secondary"
      role="status"
    >
      <div class="flex items-center gap-2">
        <AlertCircle class="h-4 w-4 shrink-0 text-sem-warn" />
        <span>门户概览统计暂未就绪（{{ errorMessage }}），上方检索栏与下方四类成果入口仍可正常使用。</span>
      </div>
      <button
        type="button"
        class="btn-secondary btn-sm shrink-0"
        :disabled="loading"
        @click="fetchOverview(true)"
      >
        <RefreshCw :class="['h-3 w-3', loading ? 'animate-spin' : '']" />
        <span>重新加载</span>
      </button>
    </div>

    <!-- 2. Four Achievement Type Entry Cards (4 cols desktop, 2x2 mobile) -->
    <section aria-label="按成果类型探索">
      <div class="grid grid-cols-2 gap-3 lg:grid-cols-4 lg:gap-4">
        <RouterLink
          v-for="card in typeCards"
          :key="card.type"
          :to="{ name: 'public-home', query: { type: card.type } }"
          class="group relative flex flex-col justify-between overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface p-3 no-underline transition-all duration-150 hover:-translate-y-0.5 hover:border-brand/45 hover:shadow-[0_6px_20px_rgba(15,81,66,0.06)] sm:p-4"
        >
          <!-- Top Emerald Accent Line on Hover -->
          <span
            class="pointer-events-none absolute inset-x-0 top-0 h-[2.5px] bg-brand opacity-0 transition-opacity duration-150 group-hover:opacity-100"
            aria-hidden="true"
          />

          <div class="flex items-start justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2.5">
              <span
                class="inline-grid h-8 w-8 shrink-0 place-items-center rounded-[var(--radius-sm)] bg-brand-soft/80 text-brand transition-colors group-hover:bg-brand group-hover:text-white"
              >
                <BookOpen v-if="card.type === 'paper'" class="h-4 w-4" />
                <ShieldCheck v-else-if="card.type === 'patent'" class="h-4 w-4" />
                <FolderKanban v-else-if="card.type === 'project'" class="h-4 w-4" />
                <Trophy v-else class="h-4 w-4" />
              </span>
              <span class="truncate text-[14px] font-semibold text-ink group-hover:text-brand">
                {{ card.label }}
              </span>
            </div>
            <ArrowUpRight
              class="h-4 w-4 shrink-0 text-ink-muted transition-transform duration-150 group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-brand"
            />
          </div>

          <div class="mt-3.5">
            <div v-if="loading && !overview" class="h-7 w-24 animate-pulse rounded bg-subtle" />
            <div v-else-if="card.count !== null" class="flex flex-wrap items-baseline justify-between gap-x-1.5 gap-y-0.5">
              <span class="text-[18px] font-semibold tracking-tight text-ink tabular-nums sm:text-[23px]">
                {{ formatNumber(card.count) }}
              </span>
              <span class="font-mono text-[11.5px] text-ink-muted tabular-nums">
                {{ overview && overview.totals.achievements > 0 ? formatPercent(card.share) : '0.0%' }}
              </span>
            </div>
            <div v-else class="text-[13.5px] font-medium text-brand">
              进入分面检索 →
            </div>

            <!-- Micro Share Progress Bar -->
            <div class="mt-2 h-1 w-full overflow-hidden rounded-full bg-subtle">
              <div
                class="h-full rounded-full bg-brand/85 transition-all duration-300 group-hover:bg-brand"
                :style="{
                  width:
                    card.count && card.count > 0
                      ? `${Math.max(4, Math.min(100, Number((card.share * 100).toFixed(1))))}%`
                      : '0%',
                }"
              />
            </div>

            <p class="mt-2 mb-0 truncate text-[11.5px] text-ink-muted">
              {{ card.subtitle }}
            </p>
          </div>
        </RouterLink>
      </div>
    </section>

    <!-- Skeleton Bento while initial load -->
    <div v-if="loading && !overview" class="grid grid-cols-1 gap-4 lg:grid-cols-12" aria-hidden="true">
      <div class="h-[310px] animate-pulse rounded-[var(--radius-md)] border border-hairline bg-surface lg:col-span-7" />
      <div class="h-[310px] animate-pulse rounded-[var(--radius-md)] border border-hairline bg-surface lg:col-span-5" />
      <div class="h-[240px] animate-pulse rounded-[var(--radius-md)] border border-hairline bg-surface lg:col-span-5" />
      <div class="h-[240px] animate-pulse rounded-[var(--radius-md)] border border-hairline bg-surface lg:col-span-7" />
    </div>

    <!-- 3. Asymmetric 12-Column Bento Discovery Matrix -->
    <section
      v-else-if="overview"
      class="grid grid-cols-1 gap-4 lg:grid-cols-12"
      aria-label="多维学术态势探索"
    >
      <!-- Top-Left (7 Cols): Top Disciplines Distribution -->
      <div
        class="flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-4 sm:p-5 lg:col-span-7"
      >
        <div>
          <div class="mb-3.5 flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-2.5">
            <div class="flex items-center gap-2">
              <Layers class="h-4 w-4 text-brand" />
              <h2 class="m-0 text-[15px] font-semibold text-ink">热门学科领域分布</h2>
            </div>
            <RouterLink
              :to="{ name: 'stats', query: { statistic: 'topic_distribution' } }"
              class="inline-flex items-center gap-1 text-[12.5px] font-medium text-brand no-underline hover:underline"
            >
              <span>全部学科统计</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </RouterLink>
          </div>

          <div v-if="overview.top_topics.length" class="space-y-1">
            <RouterLink
              v-for="(topic, idx) in overview.top_topics.slice(0, 8)"
              :key="topic.topic_id"
              :to="{
                name: 'public-home',
                query: { topic_id: topic.topic_id, topic_name: topic.name },
              }"
              class="group flex items-center gap-3 rounded-[var(--radius-sm)] px-2 py-1.5 no-underline transition-colors hover:bg-subtle/85"
            >
              <span class="w-5 shrink-0 font-mono text-[11.5px] text-ink-muted tabular-nums">
                {{ String(idx + 1).padStart(2, '0') }}
              </span>
              <span
                class="w-[108px] shrink-0 truncate text-[13px] font-medium text-ink transition-colors group-hover:text-brand sm:w-[156px]"
              >
                {{ topic.name }}
              </span>
              <div class="h-2 min-w-0 flex-1 overflow-hidden rounded-full bg-subtle">
                <div
                  class="h-full rounded-full bg-brand/75 transition-all duration-300 group-hover:bg-brand"
                  :style="{
                    width: `${Math.max(4, Math.min(100, Math.round((topic.count / maxTopicCount) * 100)))}%`,
                  }"
                />
              </div>
              <span class="w-[68px] shrink-0 text-right text-[12.5px] font-semibold text-ink tabular-nums">
                {{ formatNumber(topic.count) }}
              </span>
              <span
                class="hidden w-[48px] shrink-0 text-right font-mono text-[11.5px] text-ink-muted tabular-nums sm:inline-block"
              >
                {{ formatPercent(topic.share) }}
              </span>
            </RouterLink>
          </div>
          <p v-else class="py-8 text-center text-[13px] text-ink-muted">暂无学科聚合数据</p>
        </div>
      </div>

      <!-- Top-Right (5 Cols): Frontier Research Vanguard (Rising Keywords + Sparkline) -->
      <div
        class="flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-4 sm:p-5 lg:col-span-5"
      >
        <div>
          <div class="mb-3.5 flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-2.5">
            <div class="flex items-center gap-2">
              <TrendingUp class="h-4 w-4 text-brand" />
              <h2 class="m-0 text-[15px] font-semibold text-ink">前沿研究风向标</h2>
            </div>
            <RouterLink
              :to="{ name: 'stats', query: { statistic: 'keyword_trend' } }"
              class="inline-flex items-center gap-1 text-[12.5px] font-medium text-brand no-underline hover:underline"
            >
              <span>热词趋势</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </RouterLink>
          </div>

          <div v-if="overview.rising_keywords.length" class="divide-y divide-hairline/70">
            <RouterLink
              v-for="kw in overview.rising_keywords.slice(0, 6)"
              :key="kw.keyword"
              :to="{ name: 'public-home', query: { q: kw.keyword } }"
              class="group flex items-center justify-between gap-2.5 rounded-[var(--radius-sm)] px-2 py-2 no-underline transition-colors first:pt-1 last:pb-1 hover:bg-subtle/80"
            >
              <div class="min-w-0 flex-1">
                <div
                  class="truncate text-[13.5px] font-medium text-ink transition-colors group-hover:text-brand"
                >
                  {{ kw.display_label }}
                </div>
                <div class="mt-0.5 text-[11.5px] text-ink-muted tabular-nums">
                  {{ kw.latest_year ? `${kw.latest_year} 年 ${formatNumber(kw.latest_count)} 项` : `累计 ${formatNumber(kw.total_count)} 项` }}
                </div>
              </div>

              <div class="flex shrink-0 items-center gap-2.5">
                <SparklineSvg
                  :values="kw.series.map((pt) => pt.count)"
                  :trend="kw.trend_tag"
                  :width="60"
                  :height="20"
                  class="inline-block"
                />
                <span
                  :class="[
                    formatGrowthBadge(kw.trend_tag, kw.yoy_growth).cls,
                    'min-w-[52px] justify-center tabular-nums',
                  ]"
                >
                  {{ formatGrowthBadge(kw.trend_tag, kw.yoy_growth).text }}
                </span>
              </div>
            </RouterLink>
          </div>
          <p v-else class="py-8 text-center text-[13px] text-ink-muted">暂无前沿热词趋势数据</p>
        </div>
      </div>

      <!-- Bottom-Left (5 Cols): Academic Collaboration Hypergraph Feature Card -->
      <div
        class="relative flex flex-col justify-between overflow-hidden rounded-[var(--radius-md)] border border-[#146351]/60 p-5 text-white lg:col-span-5"
        style="background: linear-gradient(155deg, #0f5142 0%, #0b3f33 62%, #09362c 100%)"
      >
        <!-- Vector Network Topology Constellation Watermark SVG -->
        <svg
          class="pointer-events-none absolute -top-3 -right-3 h-[196px] w-[236px] opacity-90 select-none"
          viewBox="0 0 240 200"
          fill="none"
          aria-hidden="true"
        >
          <g stroke="rgba(230, 242, 238, 0.16)" stroke-width="1.15">
            <path d="M168 42 C132 52, 108 78, 92 108" />
            <path d="M168 42 C188 74, 202 98, 210 136" />
            <path d="M92 108 C128 116, 166 124, 210 136" />
            <path d="M168 42 L214 56" />
            <path d="M92 108 L54 76" />
            <path d="M92 108 L64 152" />
            <path d="M144 156 L92 108" />
            <path d="M144 156 L210 136" />
          </g>
          <circle cx="168" cy="42" r="15" stroke="rgba(167, 243, 208, 0.24)" stroke-width="1" />
          <circle cx="168" cy="42" r="5.5" fill="rgba(167, 243, 208, 0.45)" />
          <circle cx="92" cy="108" r="11" stroke="rgba(167, 243, 208, 0.2)" stroke-width="1" />
          <circle cx="92" cy="108" r="4.5" fill="rgba(230, 242, 238, 0.38)" />
          <circle cx="210" cy="136" r="4" fill="rgba(167, 243, 208, 0.34)" />
          <circle cx="214" cy="56" r="3" fill="rgba(230, 242, 238, 0.28)" />
          <circle cx="54" cy="76" r="3" fill="rgba(230, 242, 238, 0.25)" />
          <circle cx="64" cy="152" r="3" fill="rgba(230, 242, 238, 0.22)" />
          <circle cx="144" cy="156" r="3.5" fill="rgba(167, 243, 208, 0.3)" />
        </svg>

        <div class="relative z-10">
          <div
            class="inline-flex items-center gap-1.5 rounded-full border border-white/18 bg-white/10 px-2.5 py-0.5 text-[11px] font-medium tracking-wide text-white/90"
          >
            <Network class="h-3 w-3" />
            <span>学术合作网络超图</span>
          </div>

          <h2 class="mt-3 mb-1.5 text-[17px] font-semibold tracking-tight text-white">
            跨机构研究团队与学者合作图谱
          </h2>
          <p class="m-0 max-w-[380px] text-[12.5px] leading-relaxed text-white/80">
            基于公开合著论文证据自动识别研究团队簇，支持学者自我网络、跨团队桥梁连线与逐跳证据溯源。
          </p>

          <!-- Real Collaboration Metrics -->
          <div class="mt-4 grid grid-cols-2 gap-3 rounded-[var(--radius-sm)] border border-white/14 bg-black/14 px-3.5 py-2.5">
            <div>
              <div class="text-[11px] text-white/70">识别研究团队</div>
              <div class="mt-0.5 text-[18px] font-semibold text-white tabular-nums">
                {{ formatNumber(overview.collaboration_snapshot.total_teams) }}
              </div>
            </div>
            <div>
              <div class="text-[11px] text-white/70">跨团队合作连线</div>
              <div class="mt-0.5 text-[18px] font-semibold text-[#a7f3d0] tabular-nums">
                {{ formatNumber(overview.collaboration_snapshot.total_edges) }}
              </div>
            </div>
          </div>

          <!-- Sample Teams Quick Links -->
          <div
            v-if="overview.collaboration_snapshot.sample_teams.length"
            class="mt-3.5 flex flex-wrap items-center gap-1.5"
          >
            <RouterLink
              v-for="team in overview.collaboration_snapshot.sample_teams.slice(0, 3)"
              :key="team.team_id"
              :to="{ name: 'coauthor', query: { lens: 'landscape', team: team.team_id } }"
              class="inline-flex max-w-full items-center gap-1 rounded-full border border-white/18 bg-white/10 px-2.5 py-1 text-[11.5px] text-white/92 no-underline transition-colors hover:border-white/35 hover:bg-white/18"
            >
              <span class="truncate max-w-[160px]">{{ team.label }}</span>
              <span class="shrink-0 font-mono text-[10.5px] text-white/70 tabular-nums">
                {{ team.member_count }}人
              </span>
            </RouterLink>
          </div>
        </div>

        <div class="relative z-10 mt-5 pt-1">
          <RouterLink
            :to="{ name: 'coauthor', query: { lens: 'landscape' } }"
            class="inline-flex h-[36px] w-full items-center justify-center gap-1.5 rounded-[var(--radius-sm)] bg-white px-4 text-[13px] font-semibold text-[#0b3f33] no-underline transition-colors hover:bg-[#e6f2ee] sm:w-auto"
          >
            <span>探索合作网络超图</span>
            <ArrowRight class="h-3.5 w-3.5" />
          </RouterLink>
        </div>
      </div>

      <!-- Bottom-Right (7 Cols): Top Institutions Matrix (2 cols x 4 rows) -->
      <div
        class="flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-4 sm:p-5 lg:col-span-7"
      >
        <div>
          <div class="mb-3.5 flex flex-wrap items-center justify-between gap-2 border-b border-hairline pb-2.5">
            <div class="flex items-center gap-2">
              <Building2 class="h-4 w-4 text-brand" />
              <h2 class="m-0 text-[15px] font-semibold text-ink">高产高校与科研院所</h2>
            </div>
            <RouterLink
              :to="{ name: 'stats', query: { statistic: 'institution_ranking' } }"
              class="inline-flex items-center gap-1 text-[12.5px] font-medium text-brand no-underline hover:underline"
            >
              <span>完整机构排行</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </RouterLink>
          </div>

          <div
            v-if="overview.top_organizations.length"
            class="grid grid-cols-1 gap-2.5 sm:grid-cols-2"
          >
            <RouterLink
              v-for="org in overview.top_organizations.slice(0, 8)"
              :key="org.organization_id"
              :to="{
                name: 'public-home',
                query: { organization_id: org.organization_id, organization_name: org.name },
              }"
              class="group flex items-center justify-between gap-2.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas/55 px-3 py-2.5 no-underline transition-all hover:border-brand/40 hover:bg-surface"
            >
              <div class="flex min-w-0 items-center gap-2.5">
                <span
                  :class="[
                    'inline-grid h-6 w-6 shrink-0 place-items-center rounded-[5px] font-mono text-[11.5px] font-semibold tabular-nums',
                    org.rank <= 3
                      ? 'bg-brand-soft text-brand-ink'
                      : 'bg-subtle text-ink-secondary',
                  ]"
                >
                  {{ org.rank }}
                </span>
                <span
                  class="truncate text-[13px] font-medium text-ink transition-colors group-hover:text-brand"
                >
                  {{ org.name }}
                </span>
              </div>
              <span class="shrink-0 text-[12.5px] font-semibold text-ink-secondary tabular-nums group-hover:text-ink">
                {{ formatNumber(org.count) }}
              </span>
            </RouterLink>
          </div>
          <p v-else class="py-8 text-center text-[13px] text-ink-muted">暂无机构统计数据</p>
        </div>
      </div>
    </section>

    <!-- 4a. Recent Curated Multi-Type Achievements -->
    <section
      v-if="overview && overview.recent_achievements.length"
      class="space-y-3"
      aria-label="近期收录精选"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="m-0 text-[16px] font-semibold tracking-tight text-ink">近期收录精选</h2>
          <p class="mt-0.5 mb-0 text-[12.5px] text-ink-muted">
            覆盖论文、专利、科研项目与学术获奖的多类型公开代表档案
          </p>
        </div>

        <RouterLink
          :to="{ name: 'public-home', query: { browse: '1' } }"
          class="btn-secondary"
        >
          <span>
            浏览全部
            {{ overview.totals.achievements > 0 ? `${formatNumber(overview.totals.achievements)} 项` : '' }}成果
          </span>
          <ArrowRight class="h-3.5 w-3.5 text-brand" />
        </RouterLink>
      </div>

      <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
        <article
          v-for="work in overview.recent_achievements.slice(0, 6)"
          :key="work.id"
          class="group flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-4 transition-colors hover:border-brand/40"
        >
          <div>
            <div class="mb-1.5 flex flex-wrap items-center gap-2 text-[12px]">
              <span :class="achievementTagClass(work.type)">
                {{ achievementTypeLabels[work.type] }}
              </span>
              <span
                v-if="work.statistical_year"
                class="font-mono text-[12px] text-ink-muted tabular-nums"
              >
                {{ work.statistical_year }} 年
              </span>
              <span
                v-if="work.venue_or_meta"
                class="max-w-[240px] truncate text-[12px] text-ink-muted"
              >
                · {{ formatWorkMeta(work) }}
              </span>
            </div>

            <h3 class="m-0 line-clamp-2 text-[14.5px] font-semibold leading-snug text-ink">
              <RouterLink
                :to="{ name: 'work-detail', params: { id: work.id } }"
                class="text-ink no-underline transition-colors group-hover:text-brand hover:underline"
              >
                {{ work.title }}
              </RouterLink>
            </h3>
          </div>

          <div
            class="mt-2.5 flex flex-wrap items-center justify-between gap-2 border-t border-hairline/60 pt-2 text-[12px]"
          >
            <span class="max-w-[60%] truncate text-ink-secondary">
              {{ formatAuthorsShort(work.authors_display) }}
            </span>
            <span v-if="work.organization_name" class="max-w-[38%] truncate text-ink-muted">
              {{ work.organization_name }}
            </span>
          </div>
        </article>
      </div>
    </section>

    <!-- 4b. Featured Active Scholars -->
    <section
      v-if="overview && overview.featured_scholars.length"
      class="space-y-3"
      aria-label="活跃学者精选"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="m-0 text-[16px] font-semibold tracking-tight text-ink">活跃学者精选</h2>
          <p class="mt-0.5 mb-0 text-[12.5px] text-ink-muted">
            具备规范机构归属与代表性成果的公开学者门户
          </p>
        </div>
        <RouterLink
          :to="{ name: 'public-home', query: { mode: 'scholar' } }"
          class="inline-flex items-center gap-1 text-[13px] font-medium text-brand no-underline hover:underline"
        >
          <span>检索全部学者</span>
          <ArrowRight class="h-3.5 w-3.5" />
        </RouterLink>
      </div>

      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <article
          v-for="scholar in overview.featured_scholars.slice(0, 6)"
          :key="scholar.id"
          class="flex flex-col justify-between rounded-[var(--radius-md)] border border-hairline bg-surface p-4 transition-colors hover:border-brand/40"
        >
          <div>
            <div class="flex items-start gap-3">
              <RouterLink
                :to="{ name: 'scholar-detail', params: { id: scholar.id } }"
                class="inline-grid h-9 w-9 shrink-0 place-items-center rounded-full border border-brand/15 bg-brand-soft font-sans text-[13.5px] font-semibold text-brand-ink no-underline"
                aria-hidden="true"
                tabindex="-1"
              >
                {{ scholarAvatarText(scholar.name, scholar.aliases) }}
              </RouterLink>

              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <h3 class="m-0 truncate text-[14.5px] font-semibold text-ink">
                    <RouterLink
                      :to="{ name: 'scholar-detail', params: { id: scholar.id } }"
                      class="text-ink no-underline transition-colors hover:text-brand hover:underline"
                    >
                      {{ formatBilingualScholarName(scholar.name, scholar.aliases).primary }}
                    </RouterLink>
                  </h3>
                  <span
                    v-if="scholar.claim_state === 'claimed'"
                    class="tag tag-success h-[19px] px-1.5 text-[10.5px]"
                  >
                    <BadgeCheck class="h-3 w-3" />
                    <span>已认证</span>
                  </span>
                </div>
                <div
                  v-if="formatBilingualScholarName(scholar.name, scholar.aliases).secondary"
                  class="truncate text-[12px] text-ink-muted"
                >
                  {{ formatBilingualScholarName(scholar.name, scholar.aliases).secondary }}
                </div>
              </div>
            </div>

            <div class="mt-2.5 space-y-1 text-[12.5px]">
              <div class="flex items-center gap-1.5 text-ink-secondary">
                <Building2 class="h-3.5 w-3.5 shrink-0 text-ink-muted" />
                <span class="truncate">{{ scholar.affiliation || '公开学者门户' }}</span>
              </div>
              <div
                v-if="scholar.representative_work_title"
                class="line-clamp-1 text-[12px] text-ink-muted"
              >
                <span class="text-ink-secondary">代表作：</span>
                <RouterLink
                  v-if="scholar.representative_work_id"
                  :to="{ name: 'work-detail', params: { id: scholar.representative_work_id } }"
                  class="text-ink-secondary no-underline hover:text-brand hover:underline"
                >
                  {{ scholar.representative_work_title }}
                </RouterLink>
                <span v-else>{{ scholar.representative_work_title }}</span>
              </div>
            </div>
          </div>

          <div
            class="mt-3 flex items-center justify-between border-t border-hairline/70 pt-2.5 text-[12px] font-medium"
          >
            <RouterLink
              :to="{ name: 'scholar-detail', params: { id: scholar.id } }"
              class="text-ink-secondary no-underline transition-colors hover:text-brand"
            >
              门户详情
            </RouterLink>
            <RouterLink
              :to="{
                name: 'coauthor',
                query: { scholar: scholar.id, scholar_name: scholar.name },
              }"
              class="inline-flex items-center gap-0.5 text-brand no-underline hover:underline"
            >
              <span>合作网络</span>
              <ArrowRight class="h-3 w-3" />
            </RouterLink>
          </div>
        </article>
      </div>
    </section>

    <!-- 4c. Bottom Scholar Portal Claim Guidance Banner -->
    <section
      class="flex flex-col justify-between gap-3.5 rounded-[var(--radius-md)] border border-brand/25 bg-brand-soft/45 px-5 py-4 sm:flex-row sm:items-center"
      aria-label="学者门户认领引导"
    >
      <div class="space-y-0.5">
        <h2 class="m-0 text-[14px] font-semibold text-brand-ink">
          科研学者？认领您的个人学术门户，核验代表成果并维护学术档案
        </h2>
        <p class="m-0 text-[12.5px] text-ink-secondary">
          支持机构邮箱验证、ORCID 授权绑定或人工凭证审核，认领后可管理个人简介与成果归属。
        </p>
      </div>
      <div class="flex shrink-0 flex-wrap items-center gap-2">
        <RouterLink to="/console/claims/new" class="btn-primary">
          认领门户
        </RouterLink>
        <RouterLink :to="{ name: 'public-home', query: { mode: 'scholar' } }" class="btn-secondary">
          检索学者
        </RouterLink>
      </div>
    </section>
  </div>
</template>
