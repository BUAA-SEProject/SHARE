import type { RouteRecordRaw } from 'vue-router'
import ConsoleHomeView from './ConsoleHomeView.vue'

// OpenSpec Change: openspec/changes/10-web-console/
export const consoleRoutes: RouteRecordRaw[] = [
  { path: '/console', name: 'console-home', component: ConsoleHomeView },
]
