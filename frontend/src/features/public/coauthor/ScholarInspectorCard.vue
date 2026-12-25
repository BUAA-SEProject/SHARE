<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import {
  ArrowRight,
  ExternalLink,
  FileText,
  GitBranch,
  Network,
  Target,
  X,
} from '@lucide/vue'
import type { CoauthorNodeAttrs } from './graph-pipeline'
import type { CollaborationTeamBridgeRef, ScholarSelection } from '../public-types'
import type { CoauthorLens } from './CoauthorScopeBar.vue'

const props = defineProps<{
  node: CoauthorNodeAttrs
  lens: CoauthorLens
  centerScholar: ScholarSelection | null
  centerAffiliation?: string | null
  connectedToCenterWeight: number | null
  bridgeTeams?: CollaborationTeamBridgeRef[]
}>()

const emit = defineEmits<{
  close: []
  setCenter: [scholar: ScholarSelection]
  findPathFromCenter: [target: ScholarSelection]
  setPathOrigin: [origin: ScholarSelection]
  jumpToTeam: [teamId: string]
  openEvidence: [
    payload: {
      sourceId: string
      sourceName: string
      targetId: string
      targetName: string
      weight: number
    },
  ]
}>()

const isCurrentEgoCenter = computed(
  () => props.lens === 'ego' && props.node.role === 'center',
)

const canSearchPathFromCenter = computed(
  () => Boolean(props.centerScholar && props.centerScholar.id !== props.node.scholarId),
)

const canOpenSharedPapers = computed(
  () =>
    Boolean(
      props.centerScholar &&
        props.centerScholar.id !== props.node.scholarId &&
        props.connectedToCenterWeight !== null &&
        props.connectedToCenterWeight > 0,
    ),
)

const showOrgRelationPill = computed(() => {
  if (props.lens !== 'ego' || props.node.role !== 'collaborator') return false
  if (!props.node.affiliation.trim()) return false
  if (props.centerAffiliation !== undefined && !(props.centerAffiliation ?? '').trim()) return false
  return true
})

const roleBadgeText = computed(() => {
  if (props.node.role === 'center') return '中心学者'
  if (props.node.role === 'path') return props.node.communityLabel || '路径学者'
  if (props.node.role === 'context') return '沿途关联学者'
  if (props.node.role === 'hub') return props.node.communityLabel ? `核心 · ${props.node.communityLabel}` : '核心枢纽'
  if (props.node.communityLabel) return props.node.communityLabel
  return '合作学者'
})

function onSetCenter() {
  emit('setCenter', { id: props.node.scholarId, name: props.node.label })
}

function onPathAction() {
  const scholar: ScholarSelection = { id: props.node.scholarId, name: props.node.label }
  if (canSearchPathFromCenter.value) {
    emit('findPathFromCenter', scholar)
  } else {
    emit('setPathOrigin', scholar)
  }
}

function onOpenSharedPapers() {
  if (!props.centerScholar || !props.connectedToCenterWeight) return
  emit('openEvidence', {
    sourceId: props.centerScholar.id,
    sourceName: props.centerScholar.name,
    targetId: props.node.scholarId,
    targetName: props.node.label,
    weight: props.connectedToCenterWeight,
  })
}
</script>

<template>
  <aside
    class="w-[292px] max-w-[calc(100vw-2rem)] rounded-[var(--radius-md)] border border-hairline bg-surface/95 p-3.5 shadow-[var(--shadow-float)] backdrop-blur"
    aria-label="学者节点检视卡"
  >
    <!-- Header -->
    <div class="flex items-start justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <span
          class="mt-0.5 h-2.5 w-2.5 shrink-0 rounded-full ring-2 ring-surface"
          :style="{ backgroundColor: node.color }"
          aria-hidden="true"
        />
        <h2 class="m-0 truncate text-[14px] font-semibold leading-snug text-ink" :title="node.label">
          {{ node.label }}
        </h2>
      </div>
      <button
        type="button"
        aria-label="关闭学者检视卡"
        class="btn-ghost h-6 w-6 shrink-0 p-0 text-ink-muted hover:text-ink"
        @click="emit('close')"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>

    <!-- Affiliation -->
    <p
      v-if="node.affiliation"
      class="mt-1 mb-0 line-clamp-2 text-[12px] leading-snug text-ink-secondary"
      :title="node.affiliation"
    >
      {{ node.affiliation }}
    </p>
    <p v-else class="mt-1 mb-0 text-[11.5px] text-ink-muted">
      暂无近期署名机构信息
    </p>

    <!-- Role & Org Relation Pills -->
    <div class="mt-2 flex flex-wrap items-center gap-1.5">
      <span class="tag tag-neutral max-w-full truncate text-[11px]" :title="roleBadgeText">
        {{ roleBadgeText }}
      </span>
      <span
        v-if="showOrgRelationPill"
        :class="[
          'tag text-[11px]',
          node.sameOrg ? 'tag-brand' : 'tag-info',
        ]"
      >
        {{ node.sameOrg ? '同机构' : '跨机构' }}
      </span>
    </div>

    <!-- Metrics -->
    <div class="mt-2.5 grid grid-cols-2 gap-1.5 rounded-[var(--radius-sm)] border border-hairline bg-canvas/85 px-2.5 py-2 tabular-nums">
      <div class="min-w-0">
        <div class="text-[10.5px] text-ink-muted">图内连接</div>
        <div class="text-[13px] font-semibold text-ink">{{ node.degree }} 人</div>
      </div>
      <div v-if="node.weightToCenter !== undefined" class="min-w-0">
        <div class="text-[10.5px] text-ink-muted">与中心合作</div>
        <div class="text-[13px] font-semibold text-brand">{{ node.weightToCenter }} 篇</div>
      </div>
      <div v-else-if="node.paperCount !== undefined" class="min-w-0">
        <div class="text-[10.5px] text-ink-muted">切片成果</div>
        <div class="text-[13px] font-semibold text-ink">{{ node.paperCount }} 篇</div>
      </div>
      <div v-if="node.latestYear !== undefined" class="col-span-2 border-t border-hairline/80 pt-1 text-[11px] text-ink-muted">
        最近合作年份：<strong class="font-medium text-ink-secondary">{{ node.latestYear }} 年</strong>
      </div>
    </div>

    <!-- External Bridge Partner Teams (Level 1 Team Internal View) -->
    <div
      v-if="bridgeTeams && bridgeTeams.length"
      class="mt-2.5 space-y-1.5 rounded-[var(--radius-sm)] border border-amber-700/20 bg-amber-50/55 p-2.5"
    >
      <div class="flex items-center justify-between text-[11px] font-medium text-amber-900">
        <span class="inline-flex items-center gap-1">
          <Network class="h-3 w-3 shrink-0" aria-hidden="true" />
          <span>对外桥梁团队（{{ bridgeTeams.length }}）</span>
        </span>
        <span class="text-[10px] text-amber-800/80">点击直达</span>
      </div>
      <div class="max-h-[112px] space-y-1 overflow-y-auto">
        <button
          v-for="bt in bridgeTeams.slice(0, 5)"
          :key="bt.team_id"
          type="button"
          class="flex w-full cursor-pointer items-center justify-between gap-1.5 rounded-[var(--radius-xs)] border border-amber-700/15 bg-surface/90 px-2 py-1 text-left text-[11.5px] transition-colors hover:border-amber-700/40 hover:bg-surface"
          :title="`跳转到 ${bt.title} 内部网络`"
          @click="emit('jumpToTeam', bt.team_id)"
        >
          <span class="min-w-0 flex-1 truncate font-medium text-ink">{{ bt.title }}</span>
          <span class="inline-flex shrink-0 items-center gap-0.5 text-[10.5px] font-medium text-amber-900 tabular-nums">
            <span>{{ bt.weight }}篇</span>
            <ArrowRight class="h-2.5 w-2.5" aria-hidden="true" />
          </span>
        </button>
      </div>
    </div>

    <!-- Action Buttons -->
    <div class="mt-3 grid grid-cols-2 gap-1.5">
      <button
        v-if="!isCurrentEgoCenter"
        type="button"
        class="btn-primary btn-sm h-[30px] justify-center px-2 text-[12px]"
        @click="onSetCenter"
      >
        <Target class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
        <span class="truncate">设为合作圈中心</span>
      </button>

      <button
        type="button"
        :class="[
          'btn-secondary btn-sm h-[30px] justify-center px-2 text-[12px]',
          isCurrentEgoCenter ? 'col-span-1' : '',
        ]"
        @click="onPathAction"
      >
        <GitBranch class="h-3.5 w-3.5 shrink-0 text-brand" aria-hidden="true" />
        <span class="truncate">{{ canSearchPathFromCenter ? '查与中心路径' : '设为路径起点' }}</span>
      </button>

      <button
        v-if="canOpenSharedPapers"
        type="button"
        class="btn-secondary btn-sm col-span-2 h-[30px] justify-center border-brand/30 bg-brand-soft/65 px-2 text-[12px] text-brand-ink hover:bg-brand-soft tabular-nums"
        @click="onOpenSharedPapers"
      >
        <FileText class="h-3.5 w-3.5 shrink-0 text-brand" aria-hidden="true" />
        <span>共同署名论文（{{ connectedToCenterWeight }} 篇）</span>
      </button>

      <RouterLink
        :to="`/scholars/${node.scholarId}`"
        :class="[
          'btn-ghost btn-sm h-[30px] justify-center border border-hairline bg-surface px-2 text-[12px] text-ink-secondary hover:border-border-strong hover:text-ink',
          isCurrentEgoCenter ? 'col-span-1' : 'col-span-2',
        ]"
      >
        <span>学者主页</span>
        <ExternalLink class="h-3 w-3 shrink-0" aria-hidden="true" />
      </RouterLink>
    </div>
  </aside>
</template>
