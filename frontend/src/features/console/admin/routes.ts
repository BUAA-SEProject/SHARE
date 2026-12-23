import type { RouteRecordRaw } from 'vue-router'

const adminAccess = { consoleAccess: 'admin' }

export const adminRoutes: RouteRecordRaw[] = [
  { path: 'admin', redirect: { name: 'console-admin-overview' } },
  { path: 'admin/overview', name: 'console-admin-overview', meta: adminAccess, component: () => import('./AdminOverviewView.vue') },
  { path: 'admin/sources', name: 'console-admin-sources', meta: adminAccess, component: () => import('./SourcesView.vue') },
  { path: 'admin/import', name: 'console-admin-import', meta: adminAccess, component: () => import('./ImportView.vue') },
  { path: 'admin/tasks', name: 'console-admin-tasks', meta: adminAccess, component: () => import('./TasksView.vue') },
  { path: 'admin/claims', name: 'console-admin-claims', meta: adminAccess, component: () => import('./ClaimsReviewView.vue') },
  { path: 'admin/reviews', name: 'console-admin-reviews', meta: adminAccess, component: () => import('./ReviewsView.vue') },
  { path: 'admin/changes', name: 'console-admin-changes', meta: adminAccess, component: () => import('./ChangesReviewView.vue') },
  { path: 'admin/governance', name: 'console-admin-governance', meta: adminAccess, component: () => import('./GovernanceView.vue') },
  { path: 'admin/organizations', name: 'console-admin-organizations', meta: adminAccess, component: () => import('./OrganizationsView.vue') },
  { path: 'admin/audit', name: 'console-admin-audit', meta: adminAccess, component: () => import('./AuditView.vue') },
  { path: 'admin/dead-letters', name: 'console-admin-dead-letters', meta: adminAccess, component: () => import('./DeadLettersView.vue') },
]
