import type { RouteRecordRaw } from 'vue-router'

const adminAccess = { consoleAccess: 'admin' }

export const adminRoutes: RouteRecordRaw[] = [
  { path: 'admin', redirect: { name: 'console-admin-overview' } },

  // === 4 Consolidated Product-Grade Admin Workspaces ===
  // 1. Overview & Collection
  { path: 'admin/overview', name: 'console-admin-overview', meta: adminAccess, component: () => import('./AdminOverviewView.vue') },
  { path: 'admin/collection', name: 'console-admin-collection', meta: adminAccess, component: () => import('./AdminCollectionView.vue') },

  // 2. Unified Approval Inbox
  { path: 'admin/inbox', name: 'console-admin-inbox', meta: adminAccess, component: () => import('./AdminInboxView.vue') },

  // 3. AI Auto-Governance & Remaining Queue
  { path: 'admin/ai-governance', name: 'console-admin-ai-governance', meta: adminAccess, component: () => import('./AdminAiGovernanceView.vue') },

  // 4. Users & Data / Operations Catalog
  { path: 'admin/users', name: 'console-admin-users', meta: adminAccess, component: () => import('./AdminUsersView.vue') },
  { path: 'admin/catalog', name: 'console-admin-catalog', meta: adminAccess, component: () => import('./AdminCatalogView.vue') },

  // === Smooth Legacy Redirects (Zero Broken Links / Bookmarks) ===
  {
    path: 'admin/tasks',
    name: 'console-admin-tasks',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/collection', query: { ...to.query, tab: 'tasks' } }),
  },
  {
    path: 'admin/sources',
    name: 'console-admin-sources',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/collection', query: { ...to.query, tab: 'sources' } }),
  },
  {
    path: 'admin/import',
    name: 'console-admin-import',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/collection', query: { ...to.query, tab: 'import' } }),
  },
  {
    path: 'admin/claims',
    name: 'console-admin-claims',
    meta: adminAccess,
    redirect: (to) => ({
      path: '/console/admin/inbox',
      query: { ...to.query, kind: to.query.tab === 'disputes' ? 'dispute' : 'claim' },
    }),
  },
  {
    path: 'admin/changes',
    name: 'console-admin-changes',
    meta: adminAccess,
    redirect: (to) => ({
      path: '/console/admin/inbox',
      query: { ...to.query, kind: to.query.tab === 'privacy' ? 'privacy' : 'submission' },
    }),
  },
  {
    path: 'admin/reviews',
    name: 'console-admin-reviews',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/ai-governance', query: { ...to.query } }),
  },
  {
    path: 'admin/organizations',
    name: 'console-admin-organizations',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/catalog', query: { ...to.query, tab: 'organizations' } }),
  },
  {
    path: 'admin/governance',
    name: 'console-admin-governance',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/catalog', query: { ...to.query, tab: 'governance' } }),
  },
  {
    path: 'admin/audit',
    name: 'console-admin-audit',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/catalog', query: { ...to.query, tab: 'audit' } }),
  },
  {
    path: 'admin/dead-letters',
    name: 'console-admin-dead-letters',
    meta: adminAccess,
    redirect: (to) => ({ path: '/console/admin/catalog', query: { ...to.query, tab: 'dead-letters' } }),
  },
]
