import type { RouteRecordRaw } from 'vue-router'
import PublicHomeView from './PublicHomeView.vue'

// OpenSpec Change: openspec/changes/09-web-public/
export const publicRoutes: RouteRecordRaw[] = [
  { path: '/', name: 'public-home', component: PublicHomeView },
]
