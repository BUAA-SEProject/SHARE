<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import {
  ArrowRight,
  Building2,
  ExternalLink,
  FileText,
  Network,
  Tag,
  Users,
  X,
} from '@lucide/vue'
import { formatNumber } from '../public-format'
import type {
  CollaborationTeamSummary,
  ScholarSelection,
} from '../public-types'

export interface PartnerTeamItem {
  team_id: string
  title: string
  weight: number
}

const props = defineProps<{
  team: CollaborationTeamSummary
  accentColor: string
  partnerTeams: PartnerTeamItem[]
}>()

const emit = defineEmits<{
  close: []
  openTeamDetail: [teamId: string]
  focusScholar: [scholar: ScholarSelection]
  openTeamEdgeEvidence: [
    payload: {
      sourceTeamId: string
      sourceTeamName: string
      targetTeamId: string
      targetTeamName: string
      weight: number
    },
  ]
}>()

const topLeaders = computed(() => props.team.leaders.slice(0, 5))
const topPartners = computed(() => props.partnerTeams.slice(0, 5))
</script>

<template>
  <aside
    class="flex max-h-[calc(100%-1rem)] w-[316px] max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-[var(--radius-md)] border border-hairline bg-surface/96 shadow-[var(--shadow-float)] backdrop-blur"
    aria-label="研究团队详情检视卡"
  >
    <!-- Header -->
    <div class="shrink-0 border-b border-hairline/80 px-3.5 pt-3.5 pb-2.5">
      <div class="flex items-start justify-between gap-2">
        <div class="flex min-w-0 items-start gap-2">
          <span
            class="mt-1.5 h-2.5 w-2.5 shrink-0 rounded-full ring-2 ring-surface"
            :style="{ backgroundColor: accentColor }"
            aria-hidden="true"
          />
          <h2
            class="m-0 line-clamp-2 text-[14px] font-semibold leading-snug text-ink"
            :title="team.title"
          >
            {{ team.title }}
          </h2>
        </div>
        <button
          type="button"
          aria-label="关闭团队检视卡"
          class="btn-ghost h-6 w-6 shrink-0 p-0 text-ink-muted hover:text-ink"
          @click="emit('close')"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>

      <!-- Primary Topic & Primary Org Pills -->
      <div class="mt-2 flex flex-wrap items-center gap-1.5">
        <span
          v-if="team.primary_topic"
          class="tag tag-brand max-w-full truncate text-[11px]"
          :title="team.primary_topic.name"
        >
          <Tag class="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
          <span class="truncate">{{ team.primary_topic.name }}</span>
        </span>
        <span
          v-if="team.primary_org"
          class="tag tag-neutral max-w-full truncate text-[11px]"
          :title="team.primary_org.name"
        >
          <Building2 class="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
          <span class="truncate">{{ team.primary_org.name }}</span>
        </span>
      </div>

      <!-- Compact 3-Metric Strip -->
      <div
        class="mt-2.5 grid grid-cols-3 gap-1.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas/85 px-2.5 py-2 tabular-nums"
      >
        <div class="min-w-0">
          <div class="text-[10.5px] text-ink-muted">团队规模</div>
          <div class="text-[13px] font-semibold text-ink">
            {{ formatNumber(team.member_count) }} 人
          </div>
        </div>
        <div class="min-w-0">
          <div class="text-[10.5px] text-ink-muted">合著论文</div>
          <div class="text-[13px] font-semibold text-ink">
            {{ formatNumber(team.paper_count) }} 篇
          </div>
        </div>
        <div class="min-w-0">
          <div class="text-[10.5px] text-ink-muted">跨团连接</div>
          <div class="text-[13px] font-semibold text-brand">
            {{ formatNumber(team.bridge_degree) }} 个
          </div>
        </div>
      </div>
    </div>

    <!-- Scrollable Leaders & Partner Teams -->
    <div class="min-h-0 flex-1 space-y-3 overflow-y-auto px-3.5 py-3">
      <!-- Core Leaders -->
      <section v-if="topLeaders.length" class="space-y-1.5">
        <div class="flex items-center justify-between text-[11px] font-medium text-ink-muted">
          <span class="inline-flex items-center gap-1">
            <Users class="h-3 w-3 text-brand" aria-hidden="true" />
            <span>核心带头人</span>
          </span>
          <span>点击进入个人合作圈</span>
        </div>

        <div class="space-y-1">
          <div
            v-for="leader in topLeaders"
            :key="leader.scholar_id"
            class="flex items-center justify-between gap-2 rounded-[var(--radius-xs)] border border-transparent bg-canvas/65 px-2 py-1.5 transition-colors hover:border-hairline hover:bg-subtle/75"
          >
            <button
              type="button"
              class="min-w-0 flex-1 cursor-pointer border-0 bg-transparent p-0 text-left"
              :title="`查看 ${leader.name} 的个人合作圈`"
              @click="emit('focusScholar', { id: leader.scholar_id, name: leader.name })"
            >
              <div class="truncate text-[12.5px] font-semibold text-ink hover:text-brand">
                {{ leader.name }}
              </div>
              <div class="truncate text-[10.5px] text-ink-muted tabular-nums">
                <template v-if="leader.affiliation">{{ leader.affiliation }} · </template>
                {{ formatNumber(leader.paper_count) }} 篇
              </div>
            </button>
            <RouterLink
              :to="`/scholars/${leader.scholar_id}`"
              :title="`打开 ${leader.name} 学者主页`"
              :aria-label="`打开 ${leader.name} 学者主页`"
              class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded text-ink-muted transition-colors hover:bg-surface hover:text-brand"
            >
              <ExternalLink class="h-3 w-3" aria-hidden="true" />
            </RouterLink>
          </div>
        </div>
      </section>

      <!-- Top Partner Teams -->
      <section v-if="topPartners.length" class="space-y-1.5">
        <div class="flex items-center justify-between text-[11px] font-medium text-ink-muted">
          <span class="inline-flex items-center gap-1">
            <Network class="h-3 w-3 text-brand" aria-hidden="true" />
            <span>紧密合作团队</span>
          </span>
          <span>点击查跨团论文</span>
        </div>

        <div class="space-y-1">
          <button
            v-for="partner in topPartners"
            :key="partner.team_id"
            type="button"
            class="flex w-full cursor-pointer items-center justify-between gap-2 rounded-[var(--radius-xs)] border border-hairline/75 bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-brand/40 hover:bg-brand-soft/35"
            :title="`查看与 ${partner.title} 的跨团队合著论文`"
            @click="
              emit('openTeamEdgeEvidence', {
                sourceTeamId: team.team_id,
                sourceTeamName: team.title,
                targetTeamId: partner.team_id,
                targetTeamName: partner.title,
                weight: partner.weight,
              })
            "
          >
            <span class="min-w-0 flex-1 truncate text-[12px] font-medium text-ink">
              {{ partner.title }}
            </span>
            <span class="tag tag-brand h-[19px] shrink-0 px-1.5 text-[10.5px] tabular-nums">
              <FileText class="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
              <span>{{ formatNumber(partner.weight) }} 篇</span>
            </span>
          </button>
        </div>
      </section>

      <p
        v-else-if="team.bridge_degree === 0"
        class="m-0 rounded-[var(--radius-xs)] bg-canvas/75 px-2.5 py-2 text-[11.5px] text-ink-muted"
      >
        当前切片内该团队暂无跨团队合著连线。
      </p>
    </div>

    <!-- Primary CTA Footer -->
    <div class="shrink-0 border-t border-hairline/80 bg-canvas/55 p-3">
      <button
        type="button"
        class="btn-primary h-[34px] w-full justify-center text-[12.5px] font-semibold"
        @click="emit('openTeamDetail', team.team_id)"
      >
        <span>展开团队内部网络</span>
        <ArrowRight class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      </button>
    </div>
  </aside>
</template>
