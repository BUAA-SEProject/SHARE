# Agentic Coding 模块证据记录：`10-web-console`

- **对应任务包**：[`openspec/changes/10-web-console/`](../../../../openspec/changes/10-web-console/proposal.md)
- **负责人**：孔祥超凡
- **实现分支**：`feat/10-web-console`，基于 `main` 的 `0e27003`
- **验证日期**：2026-12-02

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| 场景与规则 | 实现入口 | 自动化验证 | 前端验证结果 | 真实系统验收 |
| --- | --- | --- | --- | --- |
| FE-CON-01，DI02/03/17/24，AC01/03/04 | [会话 Store](../../../../frontend/src/features/console/session.ts)、[账号页面](../../../../frontend/src/features/console/AuthView.vue)、[路由](../../../../frontend/src/features/console/routes.ts) | [浏览器测试入口](../../../../frontend/src/features/console/tests/smoke.mjs) | Mock 通过，覆盖注册、激活、登录、管理员路由、刷新恢复、改密、重置和退出 | `not_executed` |
| FE-CON-02，DI12/17/18/24/32，AC14–17/57 | [发起认领](../../../../frontend/src/features/console/personal/ClaimNewView.vue)、[认领详情](../../../../frontend/src/features/console/personal/ClaimDetailView.vue)、[个人门户](../../../../frontend/src/features/console/personal/PortalView.vue) | [认领与门户测试](../../../../frontend/src/features/console/tests/claims.mjs) | Mock 通过，覆盖七态显示、公开 HTTPS 材料、ORCID 回调、邮箱验证、版本和排序保存 | `not_executed` |
| FE-CON-03，来源与任务、认领审核、复核、治理、审计和 DI31 | [后台路由](../../../../frontend/src/features/console/admin/routes.ts)、[导入](../../../../frontend/src/features/console/admin/ImportView.vue)、[治理](../../../../frontend/src/features/console/admin/GovernanceView.vue) | [后台测试](../../../../frontend/src/features/console/tests/admin.mjs) | Mock 通过，覆盖来源登记启用、真实 multipart 请求体、30 分钟预览、任务启停恢复、审核复核、合并拆分、审计分页、死信重发及 422 错误编号 | `not_executed` |
| DI12/19/30/32，个人补录、更正、通知与隐私异议 | [业务办理](../../../../frontend/src/features/console/submissions/SubmissionsView.vue)、[后台决定](../../../../frontend/src/features/console/admin/ChangesReviewView.vue) | [业务办理测试](../../../../frontend/src/features/console/tests/business.mjs) | Mock 通过，覆盖补录保存/送审/撤回、更正送审、站内已读、本人查询与匿名撤回 | `not_executed` |
| FE-CON-04 | [统一 OpenAPI 契约](../../contracts/openapi.json) | `npm run gen:api`、`npm run type-check`、`npm run build` | 全部通过，生成类型零内容差异 | 前端门禁通过 |

### 验证记录

- 在 Windows 的 Edge Chromium 上执行 `node src/features/console/tests/smoke.mjs`。该入口以 `VITE_USE_MOCK=true` 启动 Vite，测试结束后关闭浏览器和服务。运行环境需能导入 Playwright，可通过 `SHARE_PLAYWRIGHT_MODULE` 指向已安装的模块入口，`SHARE_BROWSER_CHANNEL=msedge` 可选用本机 Edge。
- 全仓 `make check-all` 通过。文档和契约检查覆盖 97 个逻辑操作、40 份 Schema、31 条 Schema 示例和 60 项验收场景定义。Rust 工作区 22 项测试通过，其中 7 项为底座集成测试，涉及数据库的用例连接了 PostgreSQL 17.12 测试库。
- 真实账号、采集、认领、治理及通知路由尚待相关后端模块合入。Mock 中使用演示数据，邮件投递、ORCID 服务和真实数据持久化仍待集成验证。当前未采集行覆盖率。
- 冻结 ORCID 导航助手只接收认领 ID，OpenAPI 要求 `evidence_version`。认领页沿用底座 URL 构造器并附上版本，以浏览器顶层导航发起授权。另以关闭 Mock 的页面和本地 HTTP 响应验证了导航请求、302 回调及回调后的认领状态读取。
- 公开门户详情只返回 `PublicScholar`。编辑需读取 `portal_version`、完整的 `ordered_achievement_ids` 和当前主题。当前门户在有完整数据时允许保存，在缺少版本或顺序时展示只读简介。真实接口的编辑快照由集成联调处理。
- 当前契约无隐私异议列表，页面以提交回执和按 ID 查询衔接撤回及管理端决定。更正表单采集目标版本，由服务端核对。

### 真实后端联调记录

- 从远端同步后，`origin/main` 仍为 `0e27003`。在 Windows 临时 PostgreSQL 17.12 上执行 Schema v2 初始迁移和 `verify_schema_v2.sql`，均通过。测试库使用本地回环地址。
- 启动基线 `share-api` 并连接临时数据库进行 HTTP 检查。`GET /api/v1/health` 返回 200 且数据库状态为 `ok`，`GET /api/v1/capabilities` 返回 200 及五项能力字段。`GET /api/v1/auth/session`、`GET /api/v1/claims`、`GET /api/v1/scholars/{scholar_id}` 和 `PATCH /api/v1/scholars/{scholar_id}/portal` 均返回 404。
- 真实门户验收需账号、认领和检索模块完成接口联调。编辑快照须由有权限的用户读取，包含与保存请求一致的版本号、当前主题及完整的成果排序。会话中的绑定版本用于解绑。相关业务验收仍为 `not_executed`。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | 冻结路由、会话、工作台与后台页面 | 按生成类型实现请求和响应展示 | 生产行为需要对应后端模块支持 |
| 代码续写与补全 | 现有 `ConsoleHomeView.vue` 与 `routes.ts` 骨架 | 补齐入口、权限导航和各业务页面 | 路由接入通过冻结导出完成 |
| 代码解释与依赖梳理 | 对照 OpenAPI 与冻结前端底座 | 识别 ORCID 版本参数、门户编辑快照与隐私异议查询边界 | 相关底座缺口需由接口所有者确认 |
| 单元测试与集成测试生成 | 浏览器 Mock 测试 | 验证主要页面交互、请求形状和失败提示 | 真实 Cookie 签发、邮件和数据库行为待集成测试 |
| 调试与缺陷修复 | 账号页面的浏览器测试与 TypeScript 检查 | 修正注册测试定位时序、改密幂等头和 Mock 状态值 | 由人工复核测试覆盖范围与验收判定 |

## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-10-01 | 范围和契约审查 | v1.0 | Codex | 确认远端基线、独占目录和冻结接口 |
| P-10-02 | 后台浏览器验证 | v1.0 | Codex / Playwright | 覆盖上传、任务、审核、审计与死信主链路 |

### P-10-01

```text
Independently review 10-web-console proposal/design/tasks/spec and existing implementation once SHARE clone appears under cwd, read repo instructions. Check expected scope, existing upstream branches/allowed files, integration/test constraints and acceptance gaps. Read-only, no changes; report promptly.
```

### P-10-02

```text
Please author `console/tests/admin.mjs` exporting async `checkAdmin(page, expectText)` to be invoked from my Playwright runner with page already admin logged in /console. Cover at least source page sample, real multipart JSONL upload, preview expiry display, make task, stop/resume, claims review and audit pagination/dead-letter retry. Use SPA links rather than goto where state must persist. Check `mock/admin.ts` for fixture mismatch (dead status I will align; review case statuses etc please note). Helpers `expectText(locator, RegExp|string)` waits for matching text. No deps edits, only allowlist.
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **AI 审查发现项**：原 ORCID URL 缺少版本参数，公开门户响应无法提供编辑的并发版本和现有排序。
- **人工审查额外发现项（AI 漏检）**：本次未取得人工代码审查结论。
- **关键修正记录**：浏览器测试点击注册链接后输入到了即将切换的登录表单。增加注册标题等待后重跑，注册链路通过。该修改由智能体完成，人工复核待进行。
