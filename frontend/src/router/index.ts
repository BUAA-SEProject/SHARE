import { createRouter, createWebHistory } from 'vue-router'
import { publicRoutes } from '../features/public/routes'
import { consoleRoutes } from '../features/console/routes'

// 00-foundation 锁定挂载点：09-web-public 与 10-web-console 仅在各自 features/*/routes.ts 增删子路由
export const router = createRouter({
  history: createWebHistory(),
  routes: [...publicRoutes, ...consoleRoutes],
})
