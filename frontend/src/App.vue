<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterLink, RouterView, useRoute, useRouter } from 'vue-router'
import { TooltipProvider } from 'reka-ui'
import {
  BarChart3,
  Compass,
  LogIn,
  Network,
  Search,
  User,
} from '@lucide/vue'
import { useConsoleSession } from './features/console/session'

const LazyToaster = defineAsyncComponent(() => import('./shared/LazyToaster.vue'))

const route = useRoute()
const router = useRouter()
const consoleSession = useConsoleSession()

const quickSearchInput = ref<HTMLInputElement | null>(null)
const quickQuery = ref('')
const toasterMounted = ref(false)
let toasterIdleId: number | null = null
let toasterTimerId: ReturnType<typeof setTimeout> | null = null

const inConsole = computed(() => route.path.startsWith('/console'))
const isDiscoveryActive = computed(() =>
  ['public-home', 'work-detail', 'scholar-detail'].includes(String(route.name)),
)

watch(
  () => route.query.q,
  (val) => {
    const str = Array.isArray(val) ? (val[0] ?? '') : (val ?? '')
    if (route.name === 'public-home') {
      quickQuery.value = str
    }
  },
  { immediate: true },
)

function submitQuickSearch() {
  const trimmed = quickQuery.value.trim()
  void router.push({
    name: 'public-home',
    query: trimmed ? { q: trimmed } : {},
  })
}

function handleGlobalKeydown(event: KeyboardEvent) {
  if (event.key !== '/' || event.ctrlKey || event.metaKey || event.altKey) return
  const tag = document.activeElement?.tagName
  const isEditable =
    tag === 'INPUT' ||
    tag === 'TEXTAREA' ||
    tag === 'SELECT' ||
    (document.activeElement as HTMLElement | null)?.isContentEditable
  if (isEditable) return

  const targetInput =
    quickSearchInput.value ??
    (document.querySelector<HTMLInputElement>('#public-search-input, input[type="search"]'))
  if (!targetInput) return
  event.preventDefault()
  targetInput.focus()
  targetInput.select()
}

watch(inConsole, (isConsole) => {
  if (isConsole) {
    void consoleSession.initialize({ force: true })
  }
})

onMounted(() => {
  const initialForce =
    inConsole.value ||
    (typeof window !== 'undefined' && window.location.pathname.startsWith('/console'))
  void consoleSession.initialize({ force: initialForce })
  window.addEventListener('keydown', handleGlobalKeydown)
  if (typeof window !== 'undefined') {
    if ('requestIdleCallback' in window) {
      toasterIdleId = window.requestIdleCallback(
        () => {
          toasterIdleId = null
          toasterMounted.value = true
        },
        { timeout: 1500 },
      )
    } else {
      toasterTimerId = setTimeout(() => {
        toasterTimerId = null
        toasterMounted.value = true
      }, 300)
    }
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleGlobalKeydown)
  if (toasterIdleId !== null && typeof window !== 'undefined' && 'cancelIdleCallback' in window) {
    window.cancelIdleCallback(toasterIdleId)
    toasterIdleId = null
  }
  if (toasterTimerId !== null) {
    clearTimeout(toasterTimerId)
    toasterTimerId = null
  }
})
</script>

<template>
  <TooltipProvider :delay-duration="180">
  <div
    class="share-shell flex min-h-dvh flex-col bg-canvas text-ink"
    :style="{ '--share-header-offset': '52px' }"
  >
    <header
      class="sticky top-0 z-40 h-[52px] border-b border-hairline bg-surface/95 backdrop-blur supports-[backdrop-filter]:bg-surface/85"
    >
      <div class="mx-auto flex h-full max-w-[1440px] items-center justify-between gap-2 px-3 sm:gap-3 sm:px-4 lg:px-6">
        <!-- Left: Brand + Primary Navigation -->
        <div class="flex min-w-0 items-center gap-2.5 sm:gap-5">
          <RouterLink
            :to="{ name: 'public-home', query: {} }"
            class="flex shrink-0 items-center gap-2 text-ink no-underline transition-opacity hover:opacity-85"
          >
            <span
              class="inline-grid h-7 w-7 place-items-center rounded-[6px] bg-brand font-sans text-[13px] font-bold tracking-tight text-white"
              aria-hidden="true"
            >
              S
            </span>
            <span class="text-[15px] font-semibold tracking-tight text-ink">SHARE</span>
          </RouterLink>

          <nav class="flex items-center gap-0.5 sm:gap-1" aria-label="主导航">
            <RouterLink
              :to="{ name: 'public-home', query: {} }"
              :class="[
                'inline-flex h-[52px] shrink-0 items-center gap-1.5 whitespace-nowrap border-b-2 px-2 sm:px-2.5 text-[13px] sm:text-[13.5px] font-medium no-underline transition-colors',
                isDiscoveryActive
                  ? 'border-brand text-brand'
                  : 'border-transparent text-ink-secondary hover:text-ink',
              ]"
            >
              <Compass class="hidden h-3.5 w-3.5 shrink-0 sm:inline-block" />
              <span>发现</span>
            </RouterLink>

            <RouterLink
              :to="{ name: 'stats' }"
              :class="[
                'inline-flex h-[52px] shrink-0 items-center gap-1.5 whitespace-nowrap border-b-2 px-2 sm:px-2.5 text-[13px] sm:text-[13.5px] font-medium no-underline transition-colors',
                route.name === 'stats'
                  ? 'border-brand text-brand'
                  : 'border-transparent text-ink-secondary hover:text-ink',
              ]"
            >
              <BarChart3 class="hidden h-3.5 w-3.5 shrink-0 sm:inline-block" />
              <span>统计</span>
            </RouterLink>

            <RouterLink
              :to="{ name: 'coauthor' }"
              :class="[
                'inline-flex h-[52px] shrink-0 items-center gap-1.5 whitespace-nowrap border-b-2 px-2 sm:px-2.5 text-[13px] sm:text-[13.5px] font-medium no-underline transition-colors',
                route.name === 'coauthor'
                  ? 'border-brand text-brand'
                  : 'border-transparent text-ink-secondary hover:text-ink',
              ]"
            >
              <Network class="hidden h-3.5 w-3.5 shrink-0 sm:inline-block" />
              <span>合作网络</span>
            </RouterLink>
          </nav>
        </div>

        <!-- Center: Global Quick Search -->
        <form
          v-if="route.name !== 'public-home'"
          class="hidden max-w-[340px] flex-1 md:block"
          role="search"
          aria-label="全局快速检索"
          @submit.prevent="submitQuickSearch"
        >
          <div class="relative flex items-center">
            <Search class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-ink-muted" />
            <input
              id="global-quick-search"
              ref="quickSearchInput"
              v-model="quickQuery"
              name="q"
              type="search"
              placeholder="快速检索成果、学者、DOI…"
              aria-label="快速检索成果或学者"
              class="h-8 w-full rounded-[var(--radius-sm)] border border-hairline bg-subtle pl-8 pr-8 text-[12.5px] text-ink placeholder:text-ink-muted transition-colors focus:border-brand focus:bg-surface focus:outline-none"
            />
            <kbd
              class="pointer-events-none absolute right-2 hidden rounded border border-hairline bg-surface px-1.5 py-0.5 font-mono text-[10px] text-ink-muted lg:inline-block"
            >
              /
            </kbd>
          </div>
        </form>

        <!-- Right: Single Clean Workspace / Login Entry -->
        <div class="flex shrink-0 items-center gap-2">
          <template v-if="consoleSession.session">
            <RouterLink
              :to="consoleSession.isAdmin ? '/console/admin/overview' : { name: 'console-home' }"
              :class="[
                'btn-sm inline-flex items-center gap-1.5 whitespace-nowrap rounded-[var(--radius-sm)] border px-2.5 text-[12.5px] font-medium no-underline transition-colors',
                inConsole
                  ? 'border-brand/30 bg-brand-soft text-brand-ink'
                  : 'border-hairline bg-surface text-ink hover:bg-subtle',
              ]"
            >
              <User class="h-3.5 w-3.5 shrink-0 text-brand" />
              <span class="max-w-[110px] truncate">{{ consoleSession.session.account.display_name }}</span>
            </RouterLink>
          </template>
          <template v-else-if="route.name !== 'console-login'">
            <RouterLink
              :to="{ name: 'console-login' }"
              :class="[
                'btn-sm inline-flex items-center gap-1.5 whitespace-nowrap rounded-[var(--radius-sm)] border px-2.5 sm:px-3 text-[12.5px] font-medium no-underline transition-colors',
                inConsole
                  ? 'border-hairline bg-subtle text-ink-secondary'
                  : 'border-border-strong bg-surface text-ink hover:bg-subtle',
              ]"
            >
              <LogIn class="h-3.5 w-3.5 shrink-0" />
              <span>登录</span>
            </RouterLink>
          </template>
        </div>
      </div>
    </header>

    <main class="flex-1">
      <RouterView />
    </main>

    <LazyToaster v-if="toasterMounted" />
  </div>
  </TooltipProvider>
</template>
