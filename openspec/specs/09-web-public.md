# As-Built Spec: `09-web-public` — Vue 3 公开发现站点、统计热词洞察与 Sigma v3 合作超图

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0（ADR08、ADR10、ADR11、ADR13）/ OpenAPI 3.0.0
- **状态**：`as_built_verified`（线上生产站点 `https://share.ubaa.top` 运行）
- **历史任务包**：[`openspec/changes/archive/09-web-public/`](../changes/archive/09-web-public/proposal.md)
- **对应需求与规则**：`FR06–FR08, FR12–FR13`；`DI10, DI11, DI20–DI23, DI34, DI35`；`AC11, AC13, AC26–AC29, AC43, AC46, AC51–AC52, AC70`、`FE-PUB-01..04`

---

## 1 模块物理边界

- **独占代码目录**：`frontend/src/features/public/`（共 19 个 Vue 组件/页面 + `routes.ts`、`public-api.ts`、合作网络核心引擎 `coauthor/{graph-pipeline.ts,graph-layout.worker.ts,graph-worker-client.ts}` 及 `mocks/`）。
- **核心技术栈与底座对接**：
  - 框架与样式：Vue 3.5 + TypeScript 5.7 + Vite 6 + Tailwind CSS v4 + Pinia 3 + Reka UI + `@vueuse/core` + `@lucide/vue` + `vue-sonner`。
  - 可视化引擎：ECharts 5.6（`echarts/core` 按需引入：`BarChart`/`LineChart`/`Grid`/`Legend`/`Title`/`Tooltip`/`CanvasRenderer`）、Sigma.js v3（`sigma@^3.0.3` + `@sigma/node-border@^3.0.0` WebGL 大图渲染）、Graphology 生态（`graphology`、`graphology-communities-louvain`、`graphology-layout-forceatlas2`、`graphology-layout-noverlap`）。
  - 路由与契约：导出 `publicRoutes` 挂载至 `frontend/src/router/index.ts`；全部公开 API 均通过 `frontend/src/api/client.ts` 的强类型 `apiClient`（基于 `openapi-typescript` 生成的 `schema.d.ts`）调用；Pinia `useScopeStore`（`frontend/src/shared/scope.ts`）在生产态统一锁定 `dataScope = 'real'`。
- **数据存储 / 后台 Worker / CLI**：无数据库写入权限；前端独立维护 1 个 ES Module WebWorker（`coauthor/graph-layout.worker.ts`）。

---

## 2 前端页面路由与消费后端接口全表

### 2.1 公开站 5 条核心路由（`features/public/routes.ts`，布局 `PublicLayout.vue`）

| 路由路径 | 路由名 | 页面组件 | 核心消费后端操作（`/api/v1`） |
| --- | --- | --- | --- |
| `/` | `public-home` | `PublicHomeView.vue`（1,343L）+ `HomePortalSection.vue`（1,073L） | `GET /public/home-overview`、`POST /search/achievements`、`POST /search/scholars`、`GET /organizations`、`GET /topics` |
| `/works/:id` | `work-detail` | `WorkDetailView.vue`（963L） | `GET /achievements/{achievement_id}`（支持 `merged`/`split` 规范跳转提示） |
| `/scholars/:id` | `scholar-detail` | `ScholarDetailView.vue`（728L） | `GET /scholars/{scholar_id}`、`POST /scholars/{scholar_id}/achievements/search`、`GET /collaboration/scholars/{scholar_id}`、`GET /topics`（“认领此门户”跳 `/console/claims/new?scholar_id=:id`） |
| `/stats` | `stats` | `StatsView.vue`（1,105L）+ `KeywordInsightsPanel.vue`（991L）+ `EChartPanel.vue`（181L） | `POST /statistics/query`、`POST /statistics/keyword-insights`、`GET /organizations`、`GET /topics` |
| `/coauthor` | `coauthor` | `CoauthorView.vue`（3,295L）+ `SigmaGraphCanvas.vue`（1,879L）+ 5 个协作子组件 | `GET /collaboration/teams`、`GET /collaboration/teams/{team_id}`、`GET /collaboration/team-edges/{source_team_id}/{target_team_id}/evidence`、`GET /collaboration/scholars/{scholar_id}`、`POST /collaboration/path-direct`、`GET /collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence`、`GET /organizations`、`GET /topics` |

### 2.2 核心子组件清单
- **合作网络组件组（`features/public/coauthor/`）**：`SigmaGraphCanvas.vue`、`CoauthorScopeBar.vue`（541L）、`CoauthorSidebar.vue`（1,239L）、`CoauthorTuningPopover.vue`（731L）、`ScholarInspectorCard.vue`（252L）、`TeamInspectorCard.vue`（229L）、`graph-pipeline.ts`（3,430L）、`graph-layout.worker.ts`（44L）、`graph-worker-client.ts`（199L）。
- **公共展示组件组（`features/public/components/`）**：`HomePortalSection.vue`、`KeywordInsightsPanel.vue`、`EChartPanel.vue`、`EntityPicker.vue`（366L）、`ScholarPicker.vue`（297L）、`SparklineSvg.vue`（130L）。
- **历史待清理残余（如实标注）**：`components/EvidenceDrawer.vue`（238L，已被 `CoauthorView.vue` 内联抽屉替代，当前 0 引用）；`public-api.ts` 中 `getCollaborationGraph`、`getShortestPath`、`getCollaborationOverview` 保留兼容导出但页面主流程已切换至 Team Atlas 与 `findDirectCollaborationPath`。

---

## 3 集成后新增核心演进能力

1. **Sigma.js v3 WebGL 多尺度合作超图与 WebWorker 离线程布局（ADR10 / DI34）**：
   - `graph-pipeline.ts` 实现 Louvain 社区发现、ForceAtlas2 + Noverlap 2D 大陆布局、Kruskal 最大生成森林（MSF）骨干网增强、4 大构图管线（Team Super Graph / Team Detail / Ego / Direct Path）及精确镜像 Sigma v3 的坐标归一化换算；
   - `graph-worker-client.ts` 自动剥离 Vue Proxy 响应式包装后投递至 WebWorker 执行耗时力导向计算，并通过 `graph.import()` 水合回主线程，不支持 Worker 时平滑降级为主线程同步执行；
   - `SigmaGraphCanvas.vue` 使用 `@sigma/node-border` 与非响应式坐标缓存避免 `mousemove` 布局回流，提供实时调参浮层（最小团队规模、显示团队数、骨干模式、弦图模式、着色维度、桥梁高亮与标签密度）及 WebGL 异常降级提示。
2. **双模式发现首页与多维关键词趋势洞察（ADR13 / DI35 / AC70）**：
   - `PublicHomeView.vue` 在无查询词时展示 `HomePortalSection.vue` 聚合导览（全库成果概览、热门学科分布、前沿研究热词 `SparklineSvg`），输入关键词或点击热词/学科后无缝切换至分面检索视图；
   - `StatsView.vue` 集成 `KeywordInsightsPanel.vue`，支持按机构与学科联动筛选归一化热词趋势、年度同比与一键跳转对应成果检索。
3. **前端高并发与首屏性能优化（ADR11）**：
   - `public-api.ts` 实现多级客户端短缓存与在途 Promise 合并（Team Atlas 60s TTL / 24 键 LRU + 引用计数 `AbortSignal` 解耦；热门机构 5 分钟缓存；首页概览/推荐学者 30s 缓存；学科目录单例 Promise）；
   - `EChartPanel.vue` 采用 `echarts/core` 严格 Tree-shaking 按需引入 + `useResizeObserver` 自适应，显著缩小首屏 JS 包体积。

---

## 4 核心不变量、测试套件与实测验证依据

- **核心不变量**：
  - 公开站全部 5 条路由均支持免登录匿名访问与浏览器深链刷新（History 路由由 Nginx `try_files` 兜底）；
  - 所有公开 JSON API 调用均经 `openapi-fetch` 强类型 `apiClient` 对齐 `docs/dev/contracts/openapi.json`，`public-api.ts` 与 OpenAPI 0 漂移；
  - `WorkDetailView` 与 `ScholarDetailView` 遇到 `merged` / `split` 规范替换响应时明确展示跳转入口，遇到下架/隐藏 404 不泄漏历史字段；
  - 跨页跳转认领严格遵循 `00-foundation.md` 共享路由表（`/console/claims/new?scholar_id=:id`）。
- **实测验证依据（2026-12-26，`main @ fdae130`）**：
  - CI 门禁（`.github/workflows/ci.yml` `frontend-vue`）与本地构建验证：`npm run gen:api` + `npm run type-check`（`vue-tsc --noEmit`）+ `npm run build`（Vite 6 生产打包）零报错；
  - 生产公网冒烟脚本 `scripts/deploy/smoke_check.sh https://share.ubaa.top` 持续覆盖 `/`、`/stats`、`/coauthor` HTTP 200 与 `/api/v1/search/achievements` 真实检索响应；
  - 提供零依赖 Headless Chrome CDP 性能跟踪脚本 `scripts/bench/chrome_perf_trace.mjs` 采集 FCP/LCP/TBT/Max Long Task 与控制台零报错。
