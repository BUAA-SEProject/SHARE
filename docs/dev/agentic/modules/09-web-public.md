# Agentic Coding 模块证据记录：`09-web-public`

- **对应任务包（已归档）**：[`openspec/changes/archive/09-web-public/`](../../../../openspec/changes/archive/09-web-public/proposal.md)；**As-Built 现行规格**：[`openspec/specs/09-web-public.md`](../../../../openspec/specs/09-web-public.md)
- **负责人**：成员 9（姓名待团队补充）
- **实现分支**：`feat/09-web-public`（本地从 `main@0e27003` 创建；拉取时远端没有同名分支，尚待推送/PR）
- **验证日期**：2026-12-21
- **进度**：编码、review 修复与全仓门禁已完成；`make check-all` 已在配置后的本机执行并通过，真实后端联调仍为 `not_executed`

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| 场景与规则 | 实现入口 | 自动化验证 | 前端验证结果 | 真实系统验收 |
| --- | --- | --- | --- | --- |
| FE-PUB-01，DI20/DI21 公开检索、分面、排序解释、PIT 翻页与短页提示 | [PublicHomeView.vue](../../../../frontend/src/features/public/PublicHomeView.vue)、[public-query.ts](../../../../frontend/src/features/public/public-query.ts)、[EntityPicker.vue](../../../../frontend/src/features/public/components/EntityPicker.vue)、[public-api.ts](../../../../frontend/src/features/public/public-api.ts) | [logic.test.mjs](../../../../frontend/src/features/public/tests/logic.test.mjs)、[e2e-mock.mjs](../../../../frontend/src/features/public/tests/e2e-mock.mjs)、[e2e-errors.mjs](../../../../frontend/src/features/public/tests/e2e-errors.mjs) | 覆盖双模式、四类与学者、年份/领域/机构/数据范围、排序解释、真实/模拟计数、第 2 页 `visibility_adjusted` 短页、410 重新检索 | `not_executed` |
| FE-PUB-02，DI10/DI11/DI20 四类成果详情、合并拆分歧与学者门户 | [WorkDetailView.vue](../../../../frontend/src/features/public/WorkDetailView.vue)、[ScholarDetailView.vue](../../../../frontend/src/features/public/ScholarDetailView.vue)、[PublicLayout.vue](../../../../frontend/src/features/public/PublicLayout.vue) | [e2e-mock.mjs](../../../../frontend/src/features/public/tests/e2e-mock.mjs)、[logic.test.mjs](../../../../frontend/src/features/public/tests/logic.test.mjs) | Mock 通过：四类详情字段与来源、merged/split/学者合并卡片、下架 404、`/console/claims/new?scholar_id=...` 认领入口、门户成果类型筛选 | `not_executed` |
| FE-PUB-03，DI21/DI22/DI23 统计图表与合作网络 | [StatsView.vue](../../../../frontend/src/features/public/StatsView.vue)、[CoauthorView.vue](../../../../frontend/src/features/public/CoauthorView.vue)、[EChartPanel.vue](../../../../frontend/src/features/public/components/EChartPanel.vue)、[EvidenceDrawer.vue](../../../../frontend/src/features/public/components/EvidenceDrawer.vue)、[ScholarPicker.vue](../../../../frontend/src/features/public/components/ScholarPicker.vue) | [e2e-mock.mjs](../../../../frontend/src/features/public/tests/e2e-mock.mjs)、[e2e-errors.mjs](../../../../frontend/src/features/public/tests/e2e-errors.mjs)、[logic.test.mjs](../../../../frontend/src/features/public/tests/logic.test.mjs) | ECharts 机构/领域/热词切换、模拟范围计数、力导向图、点击渲染边打开证据抽屉、最短路径高亮、`found=false`、410/503 错误提示；`503 VIEW_REBUILDING` 由真实 `apiClient` 路径拦截验证并可重试恢复 | `not_executed` |
| FE-PUB-04 类型与构建门禁 | [routes.ts](../../../../frontend/src/features/public/routes.ts)、[public-query.ts](../../../../frontend/src/features/public/public-query.ts)、[mocks/index.ts](../../../../frontend/src/features/public/mocks/index.ts) | `npm run gen:api`、`npm run type-check`、`npm run build`、`node --test` | 生成类型无内容漂移；类型检查与生产构建通过；详见下方“验证记录” | 前端门禁通过 |

- **自动化测试**：`node --test src/features/public/tests/logic.test.mjs` 共 9 个用例全部通过；Mock 模式浏览器走查 12 条 PASS，真实 `apiClient` 错误路径走查 5 条 PASS（含证据抽屉 422 错误态与重试恢复）。
- **覆盖率说明**：本仓库前端未配置 `cargo llvm-cov` 或前端行覆盖率脚本，本次不主张覆盖率百分比；模块门禁为类型检查、生产构建与上述逻辑/浏览器测试。
- **Mock 与真实边界**：`VITE_USE_MOCK=true` 仅在开发服务器生效。Mock 由 [mocks/data.ts](../../../../frontend/src/features/public/mocks/data.ts) 与 [mocks/index.ts](../../../../frontend/src/features/public/mocks/index.ts) 提供；真实模式只通过 [apiClient](../../../../frontend/src/api/client.ts) 访问 `/api/v1`，没有直接写数据库或调用后端内部接口。

### 验证记录

- 环境：Windows，Git Bash，Node `v24.14.0`，npm `11.9.0`，Vite `6.4.6`，Rust/Cargo `1.100.1`，uv `0.13.0`，Docker Desktop `29.3.1`，微软 Edge（Playwright，`SHARE_BROWSER_CHANNEL=msedge`）。工程迁至 `D:\Code\SHARE` 后，旧工作区继承的低完整性 ACL 会阻止 esbuild 写缓存；已恢复标准 ACL 并重装前端依赖，迁库后的类型检查、生产构建与浏览器 E2E 均可直接复跑。
- `npm run gen:api`：退出码 0；生成的 `schema.d.ts` 按 Git 行尾归一后与仓库一致，`git diff --exit-code -- frontend/src/api/generated/schema.d.ts` 退出码 0。验证后已恢复生成文件的 tracked 内容，避免把行尾差异带入提交。
- `npm run type-check`：退出码 0，无类型错误。
- `npm run build`：退出码 0；`vue-tsc --noEmit && vite build`，627 个模块转换，`✓ built in 7.11s`。Vite 提示 ECharts 完整入口产生约 1,037.57 kB 的异步 chunk（gzip 344.09 kB）超过 500 kB 建议值；这是体积告警，不是构建失败，后续可按需改为按需引入 ECharts 模块。
- `node --test src/features/public/tests/logic.test.mjs`：9 passed / 0 failed。
- `node src/features/public/tests/e2e-mock.mjs`（`VITE_USE_MOCK=true`，Edge）：12 条 PASS，覆盖 FE-PUB-01~03 的检索、筛选、翻页、详情、学者门户、统计、ECharts 边点击、最短路径与边证据。
- `node src/features/public/tests/e2e-errors.mjs`（真实 API 模式 + Playwright 路由返回约定错误信封）：5 条 PASS，覆盖 410 `CURSOR_EXPIRED`、统计 503 `VIEW_REBUILDING`、合作图 503 `VIEW_REBUILDING`、证据接口 422 错误态与重试恢复，以及错误信封集合断言。
- `make check-all`（Git Bash，配置 `make`、uv、Cargo、Python 3 与 Docker 后）：退出码 0；`check-docs`、`check-contracts` 与 `cargo test --workspace` 全部通过。`cargo test --workspace` 编译并运行全部 Rust 工作区测试，包含 7 个 `foundation_freeze` 集成测试，未出现失败；`check_repo_integrity.py` 与 `validate_design_input.py` 的输出见第 5 节。
- 基础设施：Docker Desktop 已启动；PostgreSQL、Mailpit、RustFS 健康；`make verify-schema` 通过；`make init-storage` 创建私有 bucket `share-raw-sources` 与 `share-claim-proofs`。OpenSearch 2.18 镜像拉取未完成（见“未验证边界”）。

### 未验证边界

- 真实后端尚未在 `main` 合并：`04-search-projection`、`05-portal-claim`、`07-stats-coauthor` 的搜索/详情/统计/合作网络真实 HTTP 联调未执行，当前验收状态保持 `not_executed`；`e2e-errors.mjs` 使用真实 `apiClient` 路径，但响应由测试路由拦截提供，不等同于真实服务联调。
- 本机 OpenSearch 2.18 镜像经 Docker Hub 与镜像源多次拉取均因连接中断或层校验失败未完成，故 `make init-search` 与 `make verify-search` 未执行；`make check-all` 不依赖 OpenSearch。检索索引原型与真实搜索联调应在具备 OpenSearch 2.18 的环境继续补做。
- Mock 样数据集较小：大于 200 节点的路径 `graph_omitted` 分页、5,000 节点/200,000 边上限、统计/证据多页“加载更多”有实现代码但未用大数据集在浏览器中触发；`found=false`、`found=true`、同源同表与 503 提示已有自动化覆盖。
- 浏览器走查基于桌面 1440px 视口；未完成跨浏览器、移动端真机、性能与无障碍全量审计。
- 未做真实数据的渲染和人工视觉审查签核；页面验收文本仍以 `docs/dev/design-input/contracts/acceptance.json` 中的 `not_executed` 为准。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（具体文件与工作） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | 冻结路由接入；[PublicHomeView.vue](../../../../frontend/src/features/public/PublicHomeView.vue)、[WorkDetailView.vue](../../../../frontend/src/features/public/WorkDetailView.vue)、[ScholarDetailView.vue](../../../../frontend/src/features/public/ScholarDetailView.vue)、[StatsView.vue](../../../../frontend/src/features/public/StatsView.vue)、[CoauthorView.vue](../../../../frontend/src/features/public/CoauthorView.vue)、[public-api.ts](../../../../frontend/src/features/public/public-api.ts) 与公共组件 | 按 OpenAPI 生成类型完成五个路由、双模式检索、四类详情、学者门户、三类 ECharts 统计与合作网络交互；真实模式使用 `apiClient` | 需要真实后端合入后联调；Mock 数据不代表生产数据；UI 业务规则、权限、无数据边界需模块负责人复核 |
| 代码续写与补全 | 从 `PublicHomeView.vue`/`routes.ts` 骨架扩展布局、路由懒加载、[mocks/data.ts](../../../../frontend/src/features/public/mocks/data.ts)、[mocks/index.ts](../../../../frontend/src/features/public/mocks/index.ts) 与 [tests/support.mjs](../../../../frontend/src/features/public/tests/support.mjs) | 复用 `apiClient`、冻结路由与预装 `echarts`，没有修改 `package.json`、`router/index.ts` 或 `schema.d.ts` | 没有新增依赖；浏览器 E2E 依赖宿主环境的 Playwright/Chromium/Edge，未写入 package.json |
| 代码解释与依赖梳理 | 对照 `AGENTS.md`、`openspec/specs/00-foundation.md`、09 包四份文件、OpenAPI 与 DI20—DI23 | 识别生成类型要求 `q`、`data_scope`、`page_size` 必填；区分列表查询快照、逐页下架提示、统计/边证据 503、合作图 200 节点截断规则 | 真实 API 错误码以服务端实际实现为准；仅 Mock 覆盖了部分错误码变体 |
| 单元测试与集成测试生成 | [logic.test.mjs](../../../../frontend/src/features/public/tests/logic.test.mjs)、[e2e-mock.mjs](../../../../frontend/src/features/public/tests/e2e-mock.mjs)、[e2e-errors.mjs](../../../../frontend/src/features/public/tests/e2e-errors.mjs) | 纯逻辑/Mock 不变量 9 用例；真实浏览器走查包括 ECharts 渲染边点击、路径高亮与证据抽屉 | 浏览器测试是 Mock/路由替身；未覆盖真实后端、5,000 节点压力场景和人工视觉审核 |
| 调试与缺陷修复 | 类型检查、截图走查、逻辑测试、Playwright 与 review 复核修复（见第 4 节） | 修复 CSS 优先级、路径节点排序、404 语义标题、类型字段缺失、证据抽屉错误态、PIT 上一页与嵌套 `main` 等问题并复测 | 本次没有独立人工修复记录；人工复核与真机联调仍需负责人完成 |

## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-09-01 | 初始派发：拉取任务派发单并完成成员 9 模块 | v1.0 | DeepSeek 编码智能体 / 仓库工具 | 明确成员 9 为 `09-web-public`；检查发现远端尚无该功能分支，改为从最新 `main` 创建并记录 |
| P-09-02 | 模块接手硬约束：先读基线、只改白名单、门禁与证据模板 | v1.0 | DeepSeek 编码智能体 / 仓库工具 | 代码按白名单完成；提示词里的 `openspec/changes/9/` 与仓库实际目录不一致，按 DISPATCH 链接和唯一对应任务包改为 `openspec/changes/09-web-public/` |
| P-09-03 | 按硬性约束只读 review | v1.0 | DeepSeek 编码智能体 / 仓库工具 | 发现证据抽屉错误态、上一页新快照、嵌套 `main`、门禁未执行等问题；review 阶段未修改 tracked 文件 |
| P-09-04 | 配置开发环境并继续修复 | v1.0 | DeepSeek 编码智能体 / 仓库工具 | 配置 make、uv、Rust、Docker 与基础设施；修复 review 问题并补测试，`make check-all` 通过 |

### P-09-01 提示词正文

```text
https://github.com/BUAA-SEProject/SHARE/blob/main/openspec/DISPATCH.md

拉取分支并完成成员9的任务
```

### P-09-02 提示词正文（脱敏，保留用户原文）

```text
请作为 SHARE 项目的模块开发工程师，接手 OpenSpec 任务包 `openspec/changes/9/`。

硬性约束（违反任意一条均视为失败）：
1. 开始编码前，必须先完整阅读：
   - 根目录 `AGENTS.md`
   - 已冻结底座说明 `openspec/specs/00-foundation.md`
   - 本任务包全部 4 份文件：`openspec/changes/<change-id>/{proposal.md,design.md,specs/delta.md,tasks.md}`
   - `docs/dev/contracts/openapi.json` 中本模块对应的路径与 Schema 定义
2. 严禁修改 `proposal.md` 白名单之外的任何共享文件（尤其是 `share-core`、`share-storage`、`0001_initial_schema.sql`、`backend/apps/*`、`frontend/src/router/index.ts` 及其他模块目录）。跨模块同事务一律通过 `state.tx_services` 调用冻结 trait 并在本 crate 导出自己的 `*_tx_writer()`；后台任务直接实现本 crate 预接的 `run_*_tick`；前端路由一律写在各自 `features/*/routes.ts`。如发现底座缺口立即停止并上报。
3. 后端所有外部输入结构体必须启用 `#[serde(deny_unknown_fields)]`，对外 ID 一律使用 `public_id` 小写 UUID，子路由不含 `/api/v1` 前缀且路径参数用 Axum 0.8 `{param}` 语法，Outbox 事件统一引用 `share_domain::outbox_events` 常量；严格按 `proposal.md` 操作表逐项执行鉴权、版本号乐观锁与幂等（仅 **HTTP** `idempotent: yes` 操作强制 `Idempotency-Key` 头并调用 `acquire_idempotency` / `complete_idempotency_in_tx` / `release_idempotency`；内部 `process_batch` 按 `(task_id, batch_seq)` 批次回执保证幂等；`idempotent: no` 如注册/登录/退出不强加幂等头），并写脱敏审计。前端严格遵守 `00-foundation.md` §3.3 共享路由表，JSON 请求使用 `frontend/src/api/client.ts` 的 `apiClient`，multipart 上传使用 `uploadImportFile`，ORCID 302 授权启动使用浏览器顶层导航 `startOrcidNavigation`。
4. 写代码前先按 `proposal.md` 接口组/页面清单将 `tasks.md` 细化为原子子项；预计超过 1 小时的任务，每完成 `tasks.md` 中 2 个子项即勾选 `- [x]` 并暂停汇报当前 diff 与测试结果，待人工确认后再继续。
5. 提交前必须运行本模块 `design.md` 中的验证命令、`cargo clippy --workspace --all-targets -- -D warnings`（或前端 `npm run type-check && npm run build`）以及 `make check-all`，并贴出真实输出；同步按模板完善 `docs/dev/agentic/modules/<change-id>.md`（规范映射、五类 AI 应用、提示词正文与版本、AI/人工审查对比及修正案例）。严禁虚报测试通过。
```

### P-09-03 提示词正文

在 P-09-02 的五条硬性约束正文之后追加：

```text
按照要求review
```

### P-09-04 提示词正文

```text
配置相关的环境并继续进行开发
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **AI 自查发现项（本次会话真实发生）**：
  1. 生成类型的 `SearchQuery` 要求 `q`、`data_scope`、`page_size`，初版学者成果查询缺少 `q`，`vue-tsc` 报 TS2741；补齐空查询后通过。
  2. `.public-section-heading > div` 选择器误作用到分段按钮和结果元信息条，使“成果检索/学者检索”和计数标签纵向堆叠；截图走查发现后收窄到 `> div:first-child`。
  3. Mock 的 `display_graph` 虽然包含了路径节点，却按原图的度数顺序返回，违反“先放路径节点”的契约；`logic.test.mjs` 发现后改为按路径顺序输出。
  4. 下架/不存在状态最初没有 `<h1>`；浏览器测试定位不到标题后补上语义标题，并复测。
  5. 错误路径测试最初用通用 `getByText('模拟数据')` 命中隐藏的 `<option>`；改为结果区域的 `.public-badge--simulated` 与实际统计卡片断言，避免误判。
  6. ECharts 真实边点击测试第一次点击了贝塞尔曲线控制点而非曲线上的点，未打开抽屉；测试脚本改为取二次贝塞尔 `t=0.5` 的坐标后验证通过（页面代码无需改动）。
  7. review 发现 `EvidenceDrawer.vue` 的 `error` 分支与 `loading` 成功分支没有互斥：首次证据请求失败时，同一屏会同时出现错误和“该合作边当前没有可公开的论文证据”。已改为 `loading → error → success` 的互斥分支，并新增 422 错误与重试恢复的浏览器断言。
  8. review 发现 `PublicHomeView.vue` 的“上一页”在从第 2 页回到第 1 页时传入 `cursor=null`，会新建查询快照而不是回到原快照。由于向前游标不能重放首屏且客户端缓存会绕过逐页可见性核对，已移除“上一页”，只保留同一快照内向后翻页并显示说明。
  9. review 发现共享 `App.vue` 的 `<main>` 内又嵌套了公开布局的 `<main>`；已将公开布局外壳改为 `<div>`，并在 E2E 中断言唯一 `main` 地标。
- **人工审查额外发现项（AI 漏检）**：未执行独立人工审查；本次编码会话没有人工代码修正或签核记录。上述条目是 AI 自查/自动化测试发现，不等同于人工审查。
- **关键 AI→工程修正案例**：问题现象 → 发现方式 → 修改与复测。
  - CSS 堆叠问题：浏览器截图看到切换按钮文字竖排 → 对比选择器优先级定位到 `.public-section-heading > div` → 收窄选择器并用 E2E 重新走查通过。
  - 路径展示排序：`display_graph.nodes[0]` 不是起点 → 新增断言失败 → 修改 `graphDisplay` 的节点输出顺序并重跑测试全部通过。
  - 游标失效：真实 `apiClient` 路径收到 410 → 页面显示重新检索引导，重试恢复 12 条结果（E2E 通过）。
  - 证据错误态混入空态：review 代码复核发现错误分支不是互斥 `v-else-if` → 重构模板分支 → 用 Playwright 拦截证据请求返回 422，断言错误时无空态文案，点击“重新加载”后出现论文证据（E2E 通过）。
  - “上一页”跨快照：review 对照 DI21 发现返回第 1 页会重新建快照 → 删除该入口，仅保留向后翻页并补充说明 → E2E 断言第 2 页无“上一页”、下一页禁用且显示快照提示。
  - 嵌套主地标：review 对照 `App.vue` 发现双重 `<main>` → 将 `PublicLayout.vue` 外壳改为 `<div>` → E2E 断言页面仅有 1 个 `main`。
- **人工责任**：最终 PR 需要模块负责人复核页面取舍、真实后端联调结果、验收状态和人工签核；在获得确认前不得把本文档的 AI 测试记为人工验收。

## 5 实际命令输出摘录（脱敏）

```text
$ cd frontend && npm run type-check
> share-frontend@0.1.0 type-check
> vue-tsc --noEmit
（退出码 0，无报错）

$ npm run build
vite v6.4.6 building for production...
✓ 627 modules transformed.
dist/assets/index-*.js                                             122.10 kB │ gzip: 47.95 kB
dist/assets/EChartPanel.vue_vue_type_script_setup_true_lang-*.js 1,037.57 kB │ gzip: 344.09 kB
✓ built in 7.11s
（退出码 0；Vite 对 >500 kB 的 ECharts chunk 给出体积告警，非失败）

$ node --test src/features/public/tests/logic.test.mjs
✔ 搜索表单：规范化查询并强制模式相关性
✔ 统计与图查询：按统计口径附加角色和分类体系
✔ 格式化与枚举映射保持稳定
✔ 成果检索：默认真实范围、组合筛选、精确 DOI 与游标短页提示
✔ 学者检索：模式隔离与门户链接
✔ 详情：四类字段、合并拆分歧与数据范围兼容
✔ 统计：机构名次、领域分布、热词覆盖率与 422 角色校验
✔ 合作网络：完整图、机构/年份诱导子图、确定性最短路径与边证据
✔ 公开字典：分类体系版本与机构搜索
ℹ tests 9 ℹ pass 9 ℹ fail 0

$ node src/features/public/tests/e2e-mock.mjs
PASS FE-PUB-01 PIT paging + visibility_adjusted short page
PASS FE-PUB-01 exact DOI search
PASS FE-PUB-01 combined type + year + topic filters
PASS FE-PUB-01 organization facet
PASS FE-PUB-02 typed detail fields for patent/project/award
PASS FE-PUB-02 merged/split/merged-scholar redirect cards and 404
PASS FE-PUB-02 scholar search -> portal claim link + public achievement filter
PASS FE-PUB-03 ECharts institution/topic/keyword views + simulated counts
PASS FE-PUB-03 clicking a rendered ECharts collaboration edge opens evidence
PASS FE-PUB-03 shortest path highlight + per-hop evidence drawer
PASS FE-PUB-03 filtered induced graph + found=false state
PASS all mock-mode public browser checks

$ node src/features/public/tests/e2e-errors.mjs
PASS 410 CURSOR_EXPIRED guidance + restart recovery
PASS 503 VIEW_REBUILDING stats notice + retry recovery
PASS 503 VIEW_REBUILDING graph notice + retry recovery
PASS evidence request error state + retry recovery
PASS all real-API error-handling public browser checks

$ python scripts/check_repo_integrity.py
{"markdown_files_checked": 104, "local_links_checked": 458, "json_files_checked": 14, "operations_bijection": {"total": 97, "http": 94, "internal_only": 3}, "acceptance_statuses": {"not_executed": 60}, "puml_png_pairs": 8, "component_docx_checked": 6, "secret_files_scanned": 155, "secret_findings": [], "errors": {"broken_links": [], "json_errors": [], "missing_png": [], "docx_errors": []}}

$ python scripts/validate_design_input.py
{"status": "passed", "operations": 97, "fields": 116, "rules": 32, "functional_requirements": 16, "use_cases": 12, "acceptance_scenarios": 60, "schemas": 40, "schema_examples": 31, "scenario_execution": "not_executed; requirements only"}

$ make check-all
python3 scripts/check_repo_integrity.py
{ ... "errors": {"broken_links": [], "json_errors": [], "missing_png": [], "docx_errors": []} }
uv run --with jsonschema python3 scripts/validate_design_input.py
{"status": "passed", "operations": 97, ... "scenario_execution": "not_executed; requirements only"}
bash -lc 'set -a; [ -f .env ] && source .env; set +a; cd backend && cargo test --workspace'
   Finished `test` profile [unoptimized + debuginfo] target(s) in 6m 02s
   Running tests\foundation_freeze.rs
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
（其余工作区单元测试均为 ok；整体退出码 0）

$ make verify-schema
BEGIN
INSERT 0 3
...
ROLLBACK
（退出码 0）

$ make init-storage
Created private bucket: share-raw-sources
Created private bucket: share-claim-proofs
（退出码 0）
```

### 2026-12-21 公开站复审与回归

输入为 `feat/09-web-public@6fe6c6f`、Baseline 2.2、Architecture 1.4 和 FE-PUB-02、FE-PUB-03。GPT 按用户原始提示词「review成员9的任务」「修复问题」复现并修正以下行为。用户授权修复，人工签核待完成。

| 依据 | 原行为与修改 | 浏览器回归结果 |
| --- | --- | --- |
| DI21、DI23，任务 7.1 | `CoauthorView.vue` 与 `EvidenceDrawer.vue` 收到当前路径或边证据的重建响应时撤下旧图、路径和抽屉，避免继续显示已失效的关系。 | 两个接口分别返回 503 后，图和抽屉消失，重试重新取图。 |
| DI23，任务 7.2 | `CoauthorView.vue` 在端点变化时立即作废旧请求，避免迟到的响应覆盖新选择。 | 新端点零跳结果保留，旧成功响应和旧 503 均未覆盖它。 |
| DI21、DI23，任务 7.3 | `ScholarDetailView.vue` 和 `EvidenceDrawer.vue` 按后续游标保留加载入口，避免把整页下架误判为无结果。 | 两处首批 20 项均隐藏，均可读取下一页，证据请求沿用同一版本。 |
| DI21，任务 7.4 | `ScholarDetailView.vue` 在游标失效后重新发起首屏查询，避免循环重试旧游标。 | 返回 410 后重试保留论文筛选，未携带旧游标。 |

验证使用 Node.js 24、Edge 和 Playwright。逻辑测试 9/9 通过，原有 Mock 浏览器脚本及扩展后的 [错误与边界回归脚本](../../../../frontend/src/features/public/tests/e2e-errors.mjs) 均通过。OpenAPI 类型生成无漂移，类型检查、生产构建和 `make check-all` 通过。构建仍提示 ECharts 分块超过 500 kB。此次多页验证采用受控接口响应，未覆盖真实业务后端、大规模数据或性能验收，AC 状态保持 `not_executed`。

## 6 人工复核（待办）

| 项目 | 核对范围 | 状态 |
| --- | --- | --- |
| 改动与任务勾选 | 对照分支 diff、白名单与冻结路由核对五个页面和任务清单 | `not_executed`，待模块负责人/成员 9 确认 |
| 真实后端联调 | 用真实 `share-api` 与检索、认领、统计、合作网络模块逐项验证 | `not_executed`，待相关后端合入 |
| 验收状态 | 结合真机结果更新 AC、证据与发布状态 | `not_executed`，保持 `docs/dev/design-input/contracts/acceptance.json` 的 `not_executed` |

当前分支已完成前端编码、review 修复、Mock/真实 `apiClient` 错误路径验证与 `make check-all`；真实系统验收仍未执行，不得将本记录作为真实系统验收已通过的依据。

## 7 2026-12-23 至 2026-12-26 基线 3.0 演进与实测收口（DI34 / DI35 / ADR10 / ADR11 / ADR13）

- **真实演进提交（`main`）**：
  - **视觉重塑与真机交互收口**：`2e5632e`、`fc4851d`、`8857760`、`c574b64`、`1c15b5d`、`1086420`、`6e9cc36`、`31425d1`、`d8d7f03`（升级 Tailwind CSS v4 + Pinia + Reka UI；BibTeX 导出、分面即时筛选、滑动加载条 `LoadingBar.vue`、双语学者展示）。
  - **Sigma.js v3 WebGL 多尺度合作超图与 WebWorker 离线程布局**：`c2cdbfe`、`54aa939`、`a98cf96`、`1d76897`、`c42cf50`、`8b4fa36`、`071780b`、`5117713`、`cb631a9`、`0824987`（全面重构 `CoauthorView.vue` 并拆分 `SigmaGraphCanvas.vue`、`CoauthorScopeBar.vue`、`CoauthorSidebar.vue`、`CoauthorTuningPopover.vue`、`TeamInspectorCard.vue`、`ScholarInspectorCard.vue`、`graph-pipeline.ts`、`graph-layout.worker.ts`、`graph-worker-client.ts`；支持 Louvain 社区、ForceAtlas2 + Noverlap 2D 大陆布局、零碰撞标签网格、MSF 桥梁高亮、`O(deg)` `partialGraph` 零闪烁悬停，并在 `0824987` 剥离 Vue Proxy 解决 WebWorker `postMessage` 克隆故障）。
  - **Wave 3 前端性能与竞态保护**：`cb631a9`、`ef64a44`、`c13932e`（`EChartPanel.vue` 按需引入 `echarts/core` 完成 Tree-shaking；`public-api.ts` 加入全链路 `AbortController` 取消与 30s–5m 短缓存/在途 Promise 合并）。
  - **双模式发现首页与多维关键词趋势洞察**：`fdae130`（新增 `HomePortalSection.vue`、`KeywordInsightsPanel.vue`、`SparklineSvg.vue`，对接 `GET /public/home-overview` 与 `POST /statistics/keyword-insights`）。
- **现行路由与构建验证**：保持 5 个公开路由（`/`、`/works/:id`、`/scholars/:id`、`/stats`、`/coauthor`），通过生产构建（`npm run type-check && npm run build`）并部署于 `https://share.ubaa.top`，由 `scripts/deploy/smoke_check.sh` 覆盖公网路由冒烟。未在前端配置独立 JS 行覆盖率工具；百万级长时压测与跨端无障碍全量审计保持 `not_executed`。

## 2026-12-29 · 公开站首屏拆包、去重打包与并发瀑布消除（Wave 4 / ADR11）

- **改动范围**：[`session.ts`](../../../../frontend/src/features/console/session.ts)、[`routes.ts`](../../../../frontend/src/features/console/routes.ts)、[`App.vue`](../../../../frontend/src/App.vue)、[`main.ts`](../../../../frontend/src/main.ts)、[`LazyToaster.vue`](../../../../frontend/src/shared/LazyToaster.vue)、[`vite.config.ts`](../../../../frontend/vite.config.ts)、[`PublicHomeView.vue`](../../../../frontend/src/features/public/PublicHomeView.vue)、[`WorkDetailView.vue`](../../../../frontend/src/features/public/WorkDetailView.vue)、[`CoauthorView.vue`](../../../../frontend/src/features/public/CoauthorView.vue)、[`graph-core.ts`](../../../../frontend/src/features/public/coauthor/graph-core.ts)、[`graph-pipeline.ts`](../../../../frontend/src/features/public/coauthor/graph-pipeline.ts)、[`graph-layout.worker.ts`](../../../../frontend/src/features/public/coauthor/graph-layout.worker.ts)、[`graph-worker-client.ts`](../../../../frontend/src/features/public/coauthor/graph-worker-client.ts)、[`SigmaGraphCanvas.vue`](../../../../frontend/src/features/public/coauthor/SigmaGraphCanvas.vue)、[`CoauthorSidebar.vue`](../../../../frontend/src/features/public/coauthor/CoauthorSidebar.vue)、[`EChartPanel.vue`](../../../../frontend/src/features/public/components/EChartPanel.vue)、[`KeywordInsightsPanel.vue`](../../../../frontend/src/features/public/components/KeywordInsightsPanel.vue)、[`public-api.ts`](../../../../frontend/src/features/public/public-api.ts)。
- **核心改进**：匿名公开路由跳过无条件 `/api/v1/capabilities`；懒加载 `ConsoleShell.vue`（剥离 `.console-*` CSS）与空闲挂载 `LazyToaster.vue`（剥离 `vue-sonner` CSS），首屏 `index-*.css` 由 `101.57 KB` 降至 `72.44 KB`（`-28.7%`）；拆分 `graph-core.ts` 消除 `/coauthor` 主包重复打包的 `louvain`/`forceAtlas2`/`noverlap`（`CoauthorView-*.js` 由 `413.76 KB` 降至 `184.87 KB`，`-55.3%`），超 200 团队超图离线程构建并在卸载时释放空闲 Worker；并行化 `/coauthor` 默认学者探测并中止落败请求；配置 Vite `manualChunks` 合并碎片化图标 chunk（首页 JS 文件数由 `23 → 11`）；节流 `ResizeObserver`、默认折叠热词二次明细表、分页团队成员列表、补齐 `AbortSignal` 与 30s 会话短缓存。
- **验证结果**：`npm run type-check`、`npm run build`、`logic.test.mjs`（12/12）与 `graph-pipeline.test.mjs`（14/14）全绿；`https://share.ubaa.top` 线上 Chrome CDP 实测全部 5 条公开路由零报错、零多余 `/capabilities`、TBT 0ms，`/` 热连接 FCP `872 ms` / LCP `1,192 ms`。
