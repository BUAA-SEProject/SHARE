# As-Built Spec: `10-web-console` — Vue 3 科研人员工作台与 4 大管理员治理工作区

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0（ADR08、ADR09）/ OpenAPI 3.0.0
- **状态**：`as_built_verified`（线上生产站点 `https://share.ubaa.top/console` 运行）
- **历史任务包**：[`openspec/changes/archive/10-web-console/`](../changes/archive/10-web-console/proposal.md)
- **对应需求与规则**：`FR01–FR05, FR09–FR11, FR14–FR16`；`DI01–DI04, DI07, DI09, DI12–DI19, DI24, DI32, DI33`；`AC01–AC05, AC07, AC14–AC25, AC30–AC32, AC34–AC42, AC44–AC45, AC47–AC50, AC53–AC60, AC62, AC64–AC65`、`FE-CON-01..04`

---

## 1 模块物理边界

- **独占代码目录**：`frontend/src/features/console/`（包含外壳 `ConsoleShell.vue`、统一认证 `AuthView.vue`、科研首页 `ConsoleHomeView.vue`、个人认领与门户 `personal/`、补录更正通知隐私 `submissions/`、管理员后台 `admin/`、`routes.ts`、`admin/routes.ts`、会话状态 `session.ts`、`console-http.ts`、`admin/admin-ai.ts`、`admin/admin-workspace-api.ts` 及 `mock/`）。
- **与底座对接**：
  - 导出 `consoleRoutes` 挂载至 `frontend/src/router/index.ts`，顶层 `/console` 子路由统一注入 `beforeEnter: prepareRoute`（强制 `session.initialize({ force: true })`，按 `meta.consoleAccess: 'member' | 'admin'` 守卫准入与 `?next=` 回跳）；
  - 复用 `frontend/src/api/client.ts`：`apiClient`（同源 Cookie + 内存态 `X-CSRF-Token` 自动捕获回传）、`uploadImportFile`（`multipart/form-data` + `Idempotency-Key` + `X-CSRF-Token`）、`startOrcidNavigation`（携带 `evidence_version` 的浏览器顶层导航）、`generateIdempotencyKey`；
  - `admin-workspace-api.ts` 封装了 AI 治理 v4/v5（7 端点）、门户疑似署名建议（2 端点）、用户管理（3 端点）与统一收件箱（1 端点），其中 9 项 AI v4/v5 与门户建议端点已随 OpenAPI 3.0.0 正式纳管契约（后续可逐步切换回 `apiClient` 消除手写 `requestJson` 差异）。
- **数据存储 / 后台 Worker / CLI**：无数据库直接写入权限。

---

## 2 前端路由全景与消费后端能力全表

### 2.1 科研人员与公共控制台路由（11 条，布局 `ConsoleShell.vue`）

| 路由路径 | 路由名 | 准入控制 | 页面组件 | 核心功能与消费接口 |
| --- | --- | --- | --- | --- |
| `/console` | `console-home` | 登录（未登跳登录） | `ConsoleHomeView.vue`（417L） | 科研人员首页：已绑定门户入口、认领/通知摘要、**AI 疑似本人署名成果建议**（`GET /portal/suggested-contributions`、`POST /portal/suggested-contributions/{case_id}/respond`） |
| `/console/login` | `console-login` | 公开 | `AuthView.vue`（451L, `mode=login`） | 账号登录、错误码提示与会话初始化 |
| `/console/register` | `console-register` | 公开 | `AuthView.vue`（`mode=register`） | 结合 `/capabilities` 控制注册显隐与重发激活 |
| `/console/activate` | `console-activate` | 公开 | `AuthView.vue`（`mode=activate`） | 承接邮件 `?token=...` 激活账号 |
| `/console/reset-password` | `console-reset` | 公开 | `AuthView.vue`（`mode=reset`） | 发起重置与 `?token=...` 确认重设密码 |
| `/console/change-password` | `console-change-password` | `member` | `AuthView.vue`（`mode=change`） | 登录后修改密码（带 `Idempotency-Key`） |
| `/console/claims` | `console-claims` | `member` | `personal/ClaimListView.vue`（112L） | 我的门户认领申请列表 |
| `/console/claims/new` | `console-claim-new` | `member` | `personal/ClaimNewView.vue`（315L） | 发起认领（支持 `?scholar_id=...` 预填、`ClaimMaterials` 1–5 条 HTTPS 材料、多门户原因及 `OwnershipDisputeForm` 冲突转争议） |
| `/console/claims/:claim_id` | `console-claim` | `member` | `personal/ClaimDetailView.vue`（394L） | 7 态认领详情、机构邮箱挑战/核验、`startOrcidNavigation` 302 跳转与 `?orcid=completed` 回调读取、补材料、撤回 |
| `/console/portal` | `console-portal` | `member` | `personal/PortalView.vue`（569L） | 读取门户快照、编辑简介/展示主题/置顶成果排序（乐观锁）与解除绑定 |
| `/console/submissions` | `console-submissions` | 混合（匿名仅放行隐私 Tab） | `submissions/SubmissionsView.vue`（112L）+ 5 子视图 | 4 Tab：`submissions`（成果补录）、`corrections`（信息更正）、`privacy`（DI32 隐私异议免登提交/查询/撤回）、`notifications`（站内通知与标记已读） |

### 2.2 管理员后台 6 条活跃路由与 11 条向后兼容重定向（`admin/routes.ts`，均强制 `consoleAccess: 'admin'`）

| 活跃路由路径 | 路由名 | 页面组件 | 核心功能与消费接口 |
| --- | --- | --- | --- |
| `/console/admin/overview` | `console-admin-overview` | `AdminOverviewView.vue`（358L） | 运行总览（`GET /admin/overview`：5 类待办计数与近期采集任务） |
| `/console/admin/collection` | `console-admin-collection` | `AdminCollectionView.vue`（54L）→ `TasksView`（1,289L）/ `SourcesView`（553L）/ `ImportView`（581L） | 采集与导入 3 Tab：任务列表/实体联想/规模预估/创建/进度/明细/停复、数据源配置启停、S3 离线文件上传预检入库与 AI 获奖公报抽取（`POST /admin/ai/extract-awards`） |
| `/console/admin/inbox` | `console-admin-inbox` | `AdminInboxView.vue`（700L） | 统一审批收件箱（`GET /admin/inbox`）：单页筛选 + 侧滑抽屉完成认领（含人工核验与有效期校验）、补录、更正、隐私异议、归属争议 5 类审批 |
| `/console/admin/ai-governance` | `console-admin-ai-governance` | `AdminAiGovernanceView.vue`（1,589L） | AI 自动治理 v4/v5 工作台（总览覆盖率与日预算、策略配置 `PUT /policy`、触发全库 `POST /sweep`、待判 Case 队列裁决 `POST /cases/{id}/decide`、决策流水与一键可逆回滚 `POST /decisions/{id}/undo`） |
| `/console/admin/users` | `console-admin-users` | `AdminUsersView.vue`（353L） | 账号列表查询、角色授予/撤销（`POST /admin/accounts/{id}/role`）与状态启停（`POST /admin/accounts/{id}/status`） |
| `/console/admin/catalog` | `console-admin-catalog` | `AdminCatalogView.vue`（58L）→ `OrganizationsView` / `GovernanceView` / `AuditView` / `DeadLettersView` | 机构与运维 4 Tab：机构字典维护、高级实体治理（实体上下文、机构合并、学者拆分、人工字段覆盖/清除）、脱敏审计日志分页查询、邮件死信列表与重发 |

- **11 条向后兼容重定向路由**：`/console/admin` → `overview`；`/tasks`、`/sources`、`/import` → `collection?tab=...`；`/claims`、`/changes` → `inbox?kind=...`；`/reviews` → `ai-governance`；`/organizations`、`/governance`、`/audit`、`/dead-letters` → `catalog?tab=...`。
- **历史待清理残余（如实标注）**：`admin/{FieldChoices,PatchFields,PipelineStepper,ReviewMaterials}.vue`（4 个旧子组件，当前 0 引用）；`admin-workspace-api.ts` 中 8 个旧 v3 批跑/分组候选函数及 `admin-ai.ts` 中 3 个旧候选函数已无页面调用。

---

## 3 集成后新增核心演进能力

1. **管理员后台重构为 4 大核心工作区 + 总览与用户管理（6 项单侧边导航）**：将早期零散的 10 个后台路由收拢为「运行总览」「采集与导入」「统一审批」「AI 自动治理」「用户管理」「机构与运维」，同时保留全部 10 条旧 URL 重定向保证书签与外部文档链接零失效。
2. **3-Tab AI 自动治理 v4/v5 工作台（`AdminAiGovernanceView.vue`，DI33 / AC64–AC65）**：一站式呈现四类署名覆盖率、今日 Token/亚分费用与模型/向量就绪态；支持在线调参（自治开关、阈值、日预算、并发度 `1..48`）、触发全库异步 Sweep、按证据包裁决待判案件（`link`/`merge`/`keep_separate`/`defer`），并在决策流水中执行带排除选项的一键事务级 `undo` 回滚。
3. **科研人员疑似成果一键自确认（`ConsoleHomeView.vue`，DI33）**：登录首页自动拉取 `/portal/suggested-contributions`，支持学者本人直接确认或拒绝高疑似未归属成果，形成人机协同闭环。
4. **并发与错误体验加固**：请求防竞态覆盖（任务详情/轮询不覆盖新建任务）、网络重试沿用同一幂等键、受保护接口 401 自动复核并清理过期会话态、403/409/422 统一展示服务端错误消息与 `X-Request-Id`。

---

## 4 核心不变量、测试套件与实测验证依据

- **核心不变量**：
  - 所有管理端路由均由 `prepareRoute` 强制校验实时会话与 `is_admin`，非管理员跳转回 `/console?notice=admin-required`；
  - 所有非 `GET/HEAD/OPTIONS` 变更请求自动携带内存态 `X-CSRF-Token`（永不写入 `localStorage`），并在对应写接口注入 DI17 合规 `Idempotency-Key`；
  - `/console/submissions` 未登录访问仅放行 DI32 匿名隐私异议 Tab，其余需登录 Tab 明确拦截；
  - 认领审批前实时检查控制证明是否超期，自审/旧版本冲突等由后端返回 403/409 并在 UI 清晰反馈。
- **实测验证依据（2026-12-26，`main @ fdae130`）**：
  - CI 门禁（`.github/workflows/ci.yml` `frontend-vue`）与本地构建验证：`npm run gen:api` + `npm run type-check`（`vue-tsc --noEmit`）+ `npm run build` 零报错；
  - 生产公网冒烟脚本 `scripts/deploy/smoke_check.sh https://share.ubaa.top` 持续覆盖 `/console/login` HTTP 200 与 `/api/v1/capabilities`；
  - 历史 Mock 浏览器验证记录与完整人工签核跟踪留存于 [`docs/dev/agentic/modules/10-web-console.md`](../../docs/dev/agentic/modules/10-web-console.md)。
