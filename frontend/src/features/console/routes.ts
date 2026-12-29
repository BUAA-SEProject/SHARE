import type { RouteLocationNormalized, RouteRecordRaw } from 'vue-router'
import { useConsoleSession } from './session'
import { adminRoutes } from './admin/routes'

const ConsoleShell = () => import('./ConsoleShell.vue')
const authView = () => import('./AuthView.vue')

async function prepareRoute(to: RouteLocationNormalized) {
  const state = useConsoleSession()
  await state.initialize({ force: true })
  if (to.name === 'console-home' && !state.session) {
    return { name: 'console-login' }
  }
  if (to.meta.consoleAccess && !state.session) {
    return { name: 'console-login', query: { next: to.fullPath } }
  }
  if (to.meta.consoleAccess === 'admin' && !state.isAdmin) {
    return { name: 'console-home', query: { notice: 'admin-required' } }
  }
}

const pages: RouteRecordRaw[] = [
  { path: '', name: 'console-home', component: () => import('./ConsoleHomeView.vue') },
  { path: 'login', name: 'console-login', component: authView, props: { mode: 'login' } },
  { path: 'register', name: 'console-register', component: authView, props: { mode: 'register' } },
  { path: 'activate', name: 'console-activate', component: authView, props: { mode: 'activate' } },
  { path: 'reset-password', name: 'console-reset', component: authView, props: { mode: 'reset' } },
  { path: 'change-password', name: 'console-change-password', component: authView, props: { mode: 'change' }, meta: { consoleAccess: 'member' } },
  { path: 'claims', name: 'console-claims', component: () => import('./personal/ClaimListView.vue'), meta: { consoleAccess: 'member' } },
  { path: 'claims/new', name: 'console-claim-new', component: () => import('./personal/ClaimNewView.vue'), meta: { consoleAccess: 'member' } },
  { path: 'claims/:claim_id', name: 'console-claim', component: () => import('./personal/ClaimDetailView.vue'), meta: { consoleAccess: 'member' } },
  { path: 'portal', name: 'console-portal', component: () => import('./personal/PortalView.vue'), meta: { consoleAccess: 'member' } },
  { path: 'submissions', name: 'console-submissions', component: () => import('./submissions/SubmissionsView.vue') },
  ...adminRoutes,
]

export const consoleRoutes: RouteRecordRaw[] = [
  {
    path: '/console',
    component: ConsoleShell,
    children: pages.map((page) => ({ ...page, beforeEnter: page.beforeEnter ?? prepareRoute })),
  },
]
