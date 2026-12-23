import type { RouteRecordRaw } from 'vue-router'
import PublicLayout from './PublicLayout.vue'

// OpenSpec Change: openspec/changes/09-web-public/
export const publicRoutes: RouteRecordRaw[] = [
  {
    path: '/',
    component: PublicLayout,
    children: [
      {
        path: '',
        name: 'public-home',
        component: () => import('./PublicHomeView.vue'),
      },
      {
        path: 'works/:id',
        name: 'work-detail',
        component: () => import('./WorkDetailView.vue'),
      },
      {
        path: 'scholars/:id',
        name: 'scholar-detail',
        component: () => import('./ScholarDetailView.vue'),
      },
      {
        path: 'stats',
        name: 'stats',
        component: () => import('./StatsView.vue'),
      },
      {
        path: 'coauthor',
        name: 'coauthor',
        component: () => import('./CoauthorView.vue'),
      },
    ],
  },
]
