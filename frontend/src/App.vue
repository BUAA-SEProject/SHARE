<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink, RouterView, useRoute, useRouter } from 'vue-router'
import { useMagicKeys, whenever } from '@vueuse/core'
import { TooltipProvider } from 'reka-ui'
import { Toaster } from 'vue-sonner'
import {
  BarChart3,
  Compass,
  LogIn,
  Network,
  Search,
  ShieldCheck,
  User,
} from '@lucide/vue'
import { useConsoleSession } from './features/console/session'

const route = useRoute()
const router = useRouter()
const consoleSession = useConsoleSession()

const quickSearchInput = ref<HTMLInputElement | null>(null)
const quickQuery = ref('')

const inConsole = computed(() => route.path.startsWith('/console'))
const inAdmin = computed(() => route.path.startsWith('/console/admin'))
const isDiscoveryActive = computed(() =>
  ['public-home', 'work-detail', 'scholar-detail'].includes(String(route.name)),
)

// Keep topbar search box synchronized with home search query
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

// Keyboard shortcut: press `/` outside inputs to focus global search
const keys = useMagicKeys()
whenever(
  () => Boolean(keys['/']?.value),
  () => {
    const tag = document.activeElement?.tagName
    const isEditable =
      tag === 'INPUT' ||
      tag === 'TEXTAREA' ||
      tag === 'SELECT' ||
      (document.activeElement as HTMLElement | null)?.isContentEditable
    if (!isEditable && quickSearchInput.value) {
      quickSearchInput.value.focus()
      quickSearchInput.value.select()
    }
  },
)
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
      <div class="mx-auto flex h-full max-w-[1440px] items-center justify-between gap-3 px-4 lg:px-6">
        <!-- Left: Brand + Primary Navigation -->
        <div class="flex min-w-0 items-center gap-5">
          <RouterLink
            :to="{ name: 'public-home' }"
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
              :to="{ name: 'public-home' }"
              :class="[
                'inline-flex h-[52px] items-center gap-1.5 border-b-2 px-2 sm:px-2.5 text-[13px] sm:text-[13.5px] font-medium no-underline transition-colors',
                isDiscoveryActive
                  ? 'border-brand text-brand'
                  : 'border-transparent text-ink-secondary hover:text-ink',
              ]"
            >
              <Compass class="h-3.5 w-3.5 shrink-0" />
              <span>发现</span>
            </RouterLink>

            <RouterLink
              :to="{ name: 'stats' }"
              :class="[
                'inline-flex h-[52px] items-center gap-1.5 border-b-2 px-2 sm:px-2.5 text-[13px] sm:text-[13.5px] font-medium no-underline transition-colors',
                route.name === 'stats'
                  ? 'border-brand text-brand'
                  : 'border-transparent text-ink-secondary hover:text-ink',
              ]"
            >
              <BarChart3 class="h-3.5 w-3.5 shrink-0" />
              <span>统计</span>
            </RouterLink>

            <RouterLink
              :to="{ name: 'coauthor' }"
              :class="[
                'inline-flex h-[52px] items-center gap-1.5 border-b-2 px-2 sm:px-2.5 text-[13px] sm:text-[13.5px] font-medium no-underline transition-colors',
                route.name === 'coauthor'
                  ? 'border-brand text-brand'
                  : 'border-transparent text-ink-secondary hover:text-ink',
              ]"
            >
              <Network class="h-3.5 w-3.5 shrink-0" />
              <span>合作网络</span>
            </RouterLink>
          </nav>
        </div>

        <!-- Center: Global Quick Search (visible when not on home or on wide screens) -->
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
              ref="quickSearchInput"
              v-model="quickQuery"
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

        <!-- Right: User / Console Area -->
        <div class="flex shrink-0 items-center gap-2.5">

          <template v-if="consoleSession.session">
            <RouterLink
              :to="{ name: 'console-home' }"
              :class="[
                'btn-ghost btn-sm gap-1.5',
                inConsole && !inAdmin ? 'bg-brand-soft text-brand-ink' : '',
              ]"
            >
              <User class="h-3.5 w-3.5" />
              <span>{{ consoleSession.session.account.display_name }}</span>
            </RouterLink>
            <RouterLink
              v-if="consoleSession.isAdmin"
              to="/console/admin"
              :class="[
                'btn-sm inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] border px-2.5 text-[12.5px] font-medium no-underline transition-colors',
                inAdmin
                  ? 'border-brand bg-brand text-white'
                  : 'border-border-strong bg-surface text-ink hover:bg-subtle',
              ]"
            >
              <ShieldCheck class="h-3.5 w-3.5" />
              <span>治理台</span>
            </RouterLink>
          </template>
          <template v-else>
            <RouterLink
              :to="{ name: 'console-login' }"
              :class="[
                'btn-sm inline-flex items-center gap-1.5 rounded-[var(--radius-sm)] border px-3 text-[12.5px] font-medium no-underline transition-colors',
                inConsole
                  ? 'border-hairline bg-subtle text-ink-secondary'
                  : 'border-border-strong bg-surface text-ink hover:bg-subtle',
              ]"
            >
              <LogIn class="h-3.5 w-3.5" />
              <span>登录</span>
            </RouterLink>
          </template>
        </div>
      </div>
    </header>

    <main class="flex-1">
      <RouterView />
    </main>

    <Toaster position="bottom-right" :toast-options="{ class: 'text-[13px]' }" />
  </div>
  </TooltipProvider>
</template>
