# Agentic Coding 模块证据记录：`10-web-console`

- **对应任务包（已归档）**：[`openspec/changes/archive/10-web-console/`](../../../../openspec/changes/archive/10-web-console/proposal.md)；**As-Built 现行规格**：[`openspec/specs/10-web-console.md`](../../../../openspec/specs/10-web-console.md)
- **负责人**：孔祥超凡
- **实现分支**：`feat/10-web-console`，基于 `main` 的 `0e27003`
- **验证日期**：2026-12-02

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| 场景与规则 | 实现入口 | 自动化验证 | 前端验证结果 | 真实系统验收 |
| --- | --- | --- | --- | --- |
| FE-CON-01，DI02/03/17/24，AC01/03/04 | [会话 Store](../../../../frontend/src/features/console/session.ts)、[账号页面](../../../../frontend/src/features/console/AuthView.vue)、[路由](../../../../frontend/src/features/console/routes.ts) | [浏览器测试入口](../../../../frontend/src/features/console/tests/smoke.mjs) | Mock 通过，覆盖注册、激活、登录、管理员路由、刷新恢复、改密、重置和退出 | `not_executed` |
| FE-CON-02，DI12/17/18/24/32，AC14–17/57 | [发起认领](../../../../frontend/src/features/console/personal/ClaimNewView.vue)、[认领详情](../../../../frontend/src/features/console/personal/ClaimDetailView.vue)、[绑定争议](../../../../frontend/src/features/console/personal/OwnershipDisputeForm.vue)、[个人门户](../../../../frontend/src/features/console/personal/PortalView.vue) | [认领与门户测试](../../../../frontend/src/features/console/tests/claims.mjs) | Mock 通过，覆盖七态显示、公开 HTTPS 材料、ORCID 回调、邮箱验证、绑定争议提交、版本和排序保存 | `not_executed` |
| FE-CON-03，来源与任务、认领审核、复核、治理、审计和 DI31 | [后台路由](../../../../frontend/src/features/console/admin/routes.ts)、[导入](../../../../frontend/src/features/console/admin/ImportView.vue)、[治理](../../../../frontend/src/features/console/admin/GovernanceView.vue) | [后台测试](../../../../frontend/src/features/console/tests/admin.mjs) | Mock 通过，覆盖来源登记启用、真实 multipart 请求体、30 分钟预览、任务启停恢复、审核复核、合并拆分、审计分页、死信重发及 403、409、422 的错误消息和请求编号 | `not_executed` |
| DI12/19/30/32，个人补录、更正、通知与隐私异议 | [业务办理](../../../../frontend/src/features/console/submissions/SubmissionsView.vue)、[统一审批收件箱](../../../../frontend/src/features/console/admin/AdminInboxView.vue) | [业务办理测试](../../../../frontend/src/features/console/tests/business.mjs) | Mock 通过，覆盖补录保存/送审/撤回、更正送审、站内已读、本人查询与匿名撤回 | `not_executed` |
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
- 绑定争议表单已通过 Mock 提交验证。真实争议需要由认领模块提供针对目标门户的当前绑定版本，生产表单在版本接口合入前禁用提交。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | 冻结路由、会话、工作台与后台页面 | 按生成类型实现请求和响应展示 | 生产行为需要对应后端模块支持 |
| 代码续写与补全 | 现有 `ConsoleHomeView.vue` 与 `routes.ts` 骨架 | 补齐入口、权限导航和各业务页面 | 路由接入通过冻结导出完成 |
| 代码解释与依赖梳理 | 对照 OpenAPI 与冻结前端底座 | 识别 ORCID 版本参数、门户编辑快照与隐私异议查询边界 | 相关底座缺口需由接口所有者确认 |
| 单元测试与集成测试生成 | 浏览器 Mock 测试 | 验证主要页面交互、请求形状和失败提示 | 真实 Cookie 签发、邮件和数据库行为待集成测试 |
| 调试与缺陷修复 | 账号页面的浏览器测试与 TypeScript 检查 | 修正注册测试定位时序、改密幂等头和 Mock 状态值 | 由模块负责人确认验证范围与待联调事项 |

## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-10-01 | 范围和契约审查 | v1.0 | Codex | 确认远端基线、独占目录和冻结接口 |
| P-10-02 | 后台浏览器验证 | v1.0 | Codex / Playwright | 覆盖上传、任务、审核、审计与死信主链路 |
| P-10-03 | 403 和 409 回归验证 | v1.0 | Codex / Playwright | 用现有隐私异议和来源状态 Mock 处理逻辑触发错误，匹配界面消息和请求编号 |

### P-10-01

```text
Independently review 10-web-console proposal/design/tasks/spec and existing implementation once SHARE clone appears under cwd, read repo instructions. Check expected scope, existing upstream branches/allowed files, integration/test constraints and acceptance gaps. Read-only, no changes; report promptly.
```

### P-10-02

```text
Please author `console/tests/admin.mjs` exporting async `checkAdmin(page, expectText)` to be invoked from my Playwright runner with page already admin logged in /console. Cover at least source page sample, real multipart JSONL upload, preview expiry display, make task, stop/resume, claims review and audit pagination/dead-letter retry. Use SPA links rather than goto where state must persist. Check `mock/admin.ts` for fixture mismatch (dead status I will align; review case statuses etc please note). Helpers `expectText(locator, RegExp|string)` waits for matching text. No deps edits, only allowlist.
```

### P-10-03

```text
Confirmed: privacy request self-review via existing Mock handler and genuine version drift are both suitable. Please emit descriptive PASS lines for each new case to support captured evidence. I'll rerun full smoke after your patch is ready.
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **AI 审查发现项**：原 ORCID URL 缺少版本参数，公开门户响应无法提供编辑的并发版本和现有排序。
- **人工审查额外发现项（AI 漏检）**：模块负责人根据本轮核对确认改动范围和验证记录，未提出额外代码问题。
- **关键修正记录**：浏览器测试点击注册链接后输入到了即将切换的登录表单。增加注册标题等待后重跑，注册链路通过。该修改由智能体完成，本次确认未产生人工代码修正。

## 5 ORCID 底座问题上报

**拟上报给集成负责人**。`10-web-console` 的设计与 FE-CON-02 要求使用冻结助手 `startOrcidNavigation(claimId)` 发起浏览器顶层导航。助手只接收认领 ID，但 `GET /api/v1/claims/{claim_id}/orcid/start` 的 OpenAPI 契约要求查询参数 `evidence_version`。

使用现有助手会漏传必填参数。工作台现用底座 URL 构造器追加 `evidence_version` 后发起顶层导航，已通过本地 HTTP 302 回调验证。请集成负责人确认并同步共享助手的版本参数。同步后由本模块改回调用共享助手并复测。真实 ORCID 服务仍待联调。

- [技术设计](../../../../openspec/changes/archive/10-web-console/design.md)
- [FE-CON-02 验收要求](../../../../openspec/changes/archive/10-web-console/specs/delta.md#fe-con-02-门户认领-7-态向导orcid-302-跳转与门户维护)
- [冻结导航助手](../../../../frontend/src/api/client.ts)
- [工作台当前调用](../../../../frontend/src/features/console/personal/ClaimDetailView.vue)

## 6 人工复核

| 项目 | 核对范围 | 确认结果 |
| --- | --- | --- |
| 改动与勾选 | 对照分支 diff、白名单、冻结路由和接口契约核对任务清单。 | 2026-12-02，孔祥超凡依据本次核对确认改动范围和任务勾选准确。 |
| 测试与待联调事项 | 将命令输出与原始记录对照，核对 Mock 和真实系统验收状态。 | 2026-12-02，孔祥超凡依据本次核对确认验证记录和待联调事项准确。 |

以上确认覆盖 403 和 409 补测时的分支改动及证据（`ee43fd4`）。开发阶段的逐批确认仍未完成。底座与认领后端的具体接手人待团队确认，模块由孔祥超凡跟进。复验需共享 ORCID 助手能传版本、认领后端提供争议所需绑定版本、门户接口提供编辑快照后再执行对应真实链路。


## 7 实际命令输出

2026-12-02 在 `feat/10-web-console` 上复跑提交 `d91982f` 的代码，以下输出采集于本次文档补录前。API 类型生成在临时副本执行，生成结果按换行归一后与仓库完全一致。

<details>
<summary>前端类型生成、类型检查、构建和浏览器 Mock</summary>

```text
SHARE frontend validation (source commit d91982f, Node v24.22.3)

npm run gen:api [isolated frontend copy]

> share-frontend@0.1.0 gen:api
> openapi-typescript ../docs/dev/contracts/openapi.json -o src/api/generated/schema.d.ts

✨ openapi-typescript 7.13.0
🚀 ../docs/dev/contracts/openapi.json → src/api/generated/schema.d.ts [604.5ms]
exit code: 0
PASS generated schema matches tracked schema after LF normalization

npm run type-check

> share-frontend@0.1.0 type-check
> vue-tsc --noEmit

exit code: 0
npm run build

> share-frontend@0.1.0 build
> vue-tsc --noEmit && vite build

vite v6.4.6 building for production...
transforming...
✓ 121 modules transformed.
rendering chunks...
computing gzip size...
dist/index.html                                                                0.43 kB │ gzip:  0.32 kB
dist/assets/ReviewsView-Bjw6G6l2.css                                           0.07 kB │ gzip:  0.08 kB
dist/assets/ChangesReviewView-DFe8t10d.css                                     0.07 kB │ gzip:  0.08 kB
dist/assets/AuditView-BXdxdOgs.css                                             0.07 kB │ gzip:  0.08 kB
dist/assets/ClaimMaterials-CpXfmCcL.css                                        0.15 kB │ gzip:  0.13 kB
dist/assets/ClaimNewView-CUjzA3kq.css                                          0.19 kB │ gzip:  0.15 kB
dist/assets/ClaimDetailView-GruBeU0s.css                                       0.57 kB │ gzip:  0.28 kB
dist/assets/PortalView-CepSTLJT.css                                            0.61 kB │ gzip:  0.29 kB
dist/assets/SubmissionsView-Ccw3XQoF.css                                       0.76 kB │ gzip:  0.36 kB
dist/assets/AuthView-BqIZyJA8.css                                              0.78 kB │ gzip:  0.37 kB
dist/assets/index-DmrOmFwz.css                                                 5.01 kB │ gzip:  1.57 kB
dist/assets/_plugin-vue_export-helper-DlAUqK2U.js                              0.09 kB │ gzip:  0.10 kB
dist/assets/ReviewMaterials.vue_vue_type_script_setup_true_lang-CEI_GYNN.js    0.87 kB │ gzip:  0.58 kB
dist/assets/admin-data-DKitVV_p.js                                             1.09 kB │ gzip:  0.71 kB
dist/assets/claims-BzrftJEH.js                                                 1.49 kB │ gzip:  0.84 kB
dist/assets/admin-editors-DKQXE1oZ.js                                          1.79 kB │ gzip:  0.97 kB
dist/assets/ClaimMaterials-BSeYSzfN.js                                         2.03 kB │ gzip:  1.11 kB
dist/assets/PatchFields.vue_vue_type_script_setup_true_lang-Jn-ye-qc.js        2.75 kB │ gzip:  1.29 kB
dist/assets/ConsoleHomeView-CepPScsf.js                                        2.78 kB │ gzip:  1.27 kB
dist/assets/ClaimListView-BfKh2pF0.js                                          2.85 kB │ gzip:  1.50 kB
dist/assets/DeadLettersView-Cq0YpI-a.js                                        3.49 kB │ gzip:  1.69 kB
dist/assets/AuditView-BemjEB2z.js                                              3.92 kB │ gzip:  1.93 kB
dist/assets/ClaimNewView-QWMHOEDl.js                                           5.50 kB │ gzip:  2.57 kB
dist/assets/AuthView-BF9K2NPT.js                                               6.98 kB │ gzip:  2.88 kB
dist/assets/ImportView-D7o6BSQi.js                                             7.42 kB │ gzip:  3.32 kB
dist/assets/SourcesView-Bf3BZnIH.js                                            8.33 kB │ gzip:  3.30 kB
dist/assets/ClaimsReviewView-Bbd7IjQK.js                                       9.02 kB │ gzip:  3.59 kB
dist/assets/TasksView-6gMi_dgQ.js                                              9.14 kB │ gzip:  3.55 kB
dist/assets/ChangesReviewView-B0fo-BvW.js                                      9.98 kB │ gzip:  3.66 kB
dist/assets/PortalView-BGDfw0FJ.js                                            10.22 kB │ gzip:  3.95 kB
dist/assets/ClaimDetailView-tNRgLldR.js                                       11.86 kB │ gzip:  4.41 kB
dist/assets/ReviewsView-f-5ABv3l.js                                           12.59 kB │ gzip:  4.76 kB
dist/assets/GovernanceView-Do9md5t_.js                                        13.73 kB │ gzip:  4.32 kB
dist/assets/SubmissionsView-BHp0bvm8.js                                       50.84 kB │ gzip: 14.97 kB
dist/assets/index-D5yNsOYu.js                                                122.73 kB │ gzip: 47.40 kB
✓ built in 1.65s
exit code: 0

node src/features/console/tests/smoke.mjs [VITE_USE_MOCK=true, Edge]
PASS FE-CON-01 Mock account forms, Cookie session restoration and CSRF
PASS FE-CON-02 Mock claims and portal editing
PASS Mock changes, notifications and privacy
PASS FE-CON-03 Mock admin workflows
exit code: 0
```

</details>

<details>
<summary>make check-all 完整输出（退出码 0）</summary>

Rust 测试连接临时 PostgreSQL 17.12。输出中的本机临时目录替换为 `<TEMP>`。

```text
python3 scripts/check_repo_integrity.py
{
  "markdown_files_checked": 104,
  "local_links_checked": 436,
  "json_files_checked": 14,
  "operations_bijection": {
    "total": 97,
    "http": 94,
    "internal_only": 3
  },
  "acceptance_statuses": {
    "not_executed": 60
  },
  "puml_png_pairs": 8,
  "component_docx_checked": 6,
  "secret_files_scanned": 177,
  "secret_findings": [],
  "errors": {
    "broken_links": [],
    "json_errors": [],
    "missing_png": [],
    "docx_errors": []
  }
}
uv run --with jsonschema python3 scripts/validate_design_input.py
{"status": "passed", "operations": 97, "fields": 116, "rules": 32, "functional_requirements": 16, "use_cases": 12, "acceptance_scenarios": 60, "schemas": 40, "schema_examples": 31, "scenario_execution": "not_executed; requirements only"}
bash -lc 'set -a; [ -f .env ] && source .env; set +a; cd backend && cargo test --workspace'
/etc/profile: line 118: which: command not found
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.98s
     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-api/33a43d885f3fc52f\out\share_api-33a43d885f3fc52f.exe)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\main.rs (<TEMP>\share-check-all-tools\target\debug\build\share-api/7e7d6846d7d2e3cc\out\share_api-7e7d6846d7d2e3cc.exe)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests\foundation_freeze.rs (<TEMP>\share-check-all-tools\target\debug\build\share-api/3d49fa166ec2ca2e\out\foundation_freeze-3d49fa166ec2ca2e.exe)

running 7 tests
test app_config_debug_redacts_secrets_and_csrf_derivation_is_deterministic ... ok
test error_response_matches_request_id_header_and_sets_retry_after_on_429 ... ok
test tcp_connect_info_populates_client_ip_extension_for_rate_limiting ... ok
test middleware_sets_request_id_and_no_store_on_health_and_capabilities ... ok
test idempotency_replays_rejects_mismatch_and_releases_on_rollback ... ok
test outbox_and_audit_transaction_rolls_back_and_commits_atomically ... ok
test lookup_active_session_slides_idle_window_capped_by_absolute_expiry ... ok

test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s

     Running unittests src\main.rs (<TEMP>\share-check-all-tools\target\debug\build\share-collector/1a5a71b657ad57cc\out\share_collector-1a5a71b657ad57cc.exe)

running 1 test
test tests::pass_runs_subsequent_ticks_and_propagates_first_error_for_once_mode ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-core/7e7050b86456fe54\out\share_core-7e7050b86456fe54.exe)

running 2 tests
test tests::maps_conflict_to_error_response ... ok
test tests::extracts_session_cookie_and_validates_idempotency_key ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-domain/5f27b8397cfce8ce\out\share_domain-5f27b8397cfce8ce.exe)

running 3 tests
test tests::idempotency_key_matches_di17_rules ... ok
test tests::achievement_status_tagged_serialization ... ok
test tests::error_response_rejects_unknown_fields ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-auth/fb4c128a334785ec\out\share_mod_auth-fb4c128a334785ec.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-claim/9ea8889e000fb2b6\out\share_mod_claim-9ea8889e000fb2b6.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-collection/bf67b33c3e8b37e8\out\share_mod_collection-bf67b33c3e8b37e8.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-etl/21bca43a142e6b5f\out\share_mod_etl-21bca43a142e6b5f.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-governance/06003c09820a030c\out\share_mod_governance-06003c09820a030c.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-ops/f0f3b0bec38fa120\out\share_mod_ops-f0f3b0bec38fa120.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-search/0bf64425abd615a3\out\share_mod_search-0bf64425abd615a3.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-mod-stats/b88c099fef8ce5b4\out\share_mod_stats-b88c099fef8ce5b4.exe)

running 1 test
test tests::module_identity_matches_openspec_change ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\main.rs (<TEMP>\share-check-all-tools\target\debug\build\share-projector/034eacb6e2d89abf\out\share_projector-034eacb6e2d89abf.exe)

running 1 test
test tests::pass_isolates_failures_and_propagates_first_error_for_once_mode ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src\lib.rs (<TEMP>\share-check-all-tools\target\debug\build\share-storage/27eba57bf5472ca9\out\share_storage-27eba57bf5472ca9.exe)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_api

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_core

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_domain

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_auth

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_claim

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_collection

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_etl

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_governance

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_ops

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_search

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_mod_stats

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests share_storage

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

</details>

### 403 和 409 回归验证

2026-12-02 在 `feat/10-web-console` 上运行 `node src/features/console/tests/smoke.mjs`，使用无头 Edge 和 `VITE_USE_MOCK=true`，测试通过。

- **403 自审拒绝**：管理员发起隐私异议，再通过管理端提交自己的审核决定。Mock 返回「此异议需要另一名管理员处理。」。
- **409 旧版本冲突**：打开来源状态表单后，用另一条 Mock 写请求推进来源版本，再从原表单提交。Mock 返回「版本已更新，请刷新后重试。」。刷新后按当前版本提交成功。
- 两个场景均断言页面警告显示响应消息和同一个请求编号。响应体中的编号与 `X-Request-Id` 一致。真实后端仍须复验。

浏览器测试实际输出

```text
PASS FE-CON-01 Mock account forms, Cookie session restoration and CSRF
PASS FE-CON-02 Mock claims and portal editing
PASS Mock changes, notifications and privacy
PASS FE-CON-03 Mock HTTP 409 optimistic version conflict shows message and request_id
PASS FE-CON-03 Mock HTTP 403 privacy self-review refusal shows message and request_id
PASS FE-CON-03 Mock admin workflows
```

同次变更的 API 类型生成、类型检查、构建及 `make check-all` 复跑通过。生成类型无内容差异，Rust 工作区 22 项测试通过。

### 门户绑定争议补测

2026-12-02 在 `feat/10-web-console` 上运行完整无头 Edge Mock 测试。认领他人已绑定的演示门户返回 409，页面显示冲突消息和请求编号并提供争议入口。HTTP 链接被表单拒绝，使用合规材料及版本 2 提交返回 201，页面显示争议编号和待处理状态，原绑定保持有效。

另用生产构建和本地 HTTP 夹具验证，缺少真实绑定版本时表单禁止提交，未发送争议写请求。真实后端验收保持 `not_executed`。

实际输出

```text
PASS FE-CON-01 Mock account forms, Cookie session restoration and CSRF
PASS FE-CON-02 Mock bound portal conflict leads to ownership dispute submission
PASS FE-CON-02 Mock claims and portal editing
PASS Mock changes, notifications and privacy
PASS FE-CON-03 Mock HTTP 409 optimistic version conflict shows message and request_id
PASS FE-CON-03 Mock HTTP 403 privacy self-review refusal shows message and request_id
PASS FE-CON-03 Mock admin workflows
PASS production build: ownership dispute requires a live binding version and does not submit without it
```

同次变更的 API 类型生成、类型检查、构建和 `make check-all` 均通过。生成类型无内容差异，Rust 工作区 22 项测试通过。

## 8 2026-12-17 第一批复核记录

基线为 `feat/10-web-console` 的 `6644ae8`。本轮覆盖 [任务清单第 7 节](../../../../openspec/changes/archive/10-web-console/tasks.md) 第一批两项。上文的人工确认仅限当时的版本，本轮待复核。

### 规范、实现与测试

| 依据 | 修正 | 验证与边界 |
| --- | --- | --- |
| FE-CON-03、DI09、DI17 | `admin/TasksView.vue` 按当前选中的任务接收详情、轮询结果和错误。切换任务清空旧理由，停止和恢复前校验任务编号和状态。 | `tests/admin.mjs` 延迟 A，创建 B 后直接停止。重新读取 A 保持 queued v1，B 变为 stopped v2。编辑编号后两个控制按钮均消失。生产构建另用 A v8、B v1 验证只向 B 发出一次带幂等键的停止请求。 |
| FE-CON-03、DI18、DI31 | `admin/ClaimsReviewView.vue` 允许其他管理员核验具有 1 至 5 条材料的人工申请。`mock/claims.ts` 在首次提交和材料变化时清空核验信息，核验成功时写入操作人与时间。 | `tests/claims.mjs` 核对初始空值，`tests/admin.mjs` 核验后单独要求补正。生产构建覆盖已提交、验证中、待补充。本人、已通过、已撤回、待审核、无材料、材料超量和邮箱渠道均无核验入口。核验传申请版本 11 和材料版本 4，单独通过时传申请版本 12，两次幂等键不同。 |
| FE-CON-04 | 保持共享客户端和生成类型原样。 | 在临时目录使用仓库脚本和同一 OpenAPI 生成类型，与 Git 和工作区比对。使用项目内的前端依赖执行类型检查和打包。 |

### 五类 AI 应用

| 任务 | 本批产出 | 仍须核实 |
| --- | --- | --- |
| 模块与代码生成 | 为任务选择实现 `resetSelection` 和 `showTask` | 真实队列更新期间的操作反馈 |
| 续写与补全 | 补全人工核验和补正后的 Mock 字段变化、最近 24 小时校验 | 业务服务端的时间校验和审计记录 |
| 解释与依赖梳理 | 对照 OpenAPI 和 05 分支 `b4ccbc3`，识别核验成功后才写入的字段 | 05 合入后复验真实响应 |
| 测试生成 | 增加两条浏览器回归，另用本地 HTTP 响应模拟不同任务和材料版本 | 真实业务接口联调 |
| 调试与缺陷修复 | 隔离过期请求，移除首次核验的错误前提，修正浏览器测试定位 | 负责人复核页面行为与改动范围 |

### 提示词 P-10-04 · Codex

v1.0 为本轮修改指令，保留正文并还原聊天转义。v1.1 再次明确必须按约束执行。执行结果为先细化任务，再按两项一批交付，未扩大到共享底座。

```text
可以在满足硬性约束（违反任意一条均视为失败）：
1. 开始编码前，必须先完整阅读：
   - 根目录 `AGENTS.md`
   - 已冻结底座说明 `openspec/specs/00-foundation.md`
   - 本任务包全部 4 份文件：`openspec/changes/<change-id>/{proposal.md,design.md,specs/delta.md,tasks.md}`
   - `docs/dev/contracts/openapi.json` 中本模块对应的路径与 Schema 定义
2. 严禁修改 `proposal.md` 白名单之外的任何共享文件（尤其是 `share-core`、`share-storage`、`0001_initial_schema.sql`、`backend/apps/*`、`frontend/src/router/index.ts` 及其他模块目录）。跨模块同事务一律通过 `state.tx_services` 调用冻结 trait 并在本 crate 导出自己的 `*_tx_writer()`；后台任务直接实现本 crate 预接的 `run_*_tick`；前端路由一律写在各自 `features/*/routes.ts`。如发现底座缺口立即停止并上报。
3. 后端所有外部输入结构体必须启用 `#[serde(deny_unknown_fields)]`，对外 ID 一律使用 `public_id` 小写 UUID，子路由不含 `/api/v1` 前缀且路径参数用 Axum 0.8 `{param}` 语法，Outbox 事件统一引用 `share_domain::outbox_events` 常量；严格按 `proposal.md` 操作表逐项执行鉴权、版本号乐观锁与幂等（仅 **HTTP** `idempotent: yes` 操作强制 `Idempotency-Key` 头并调用 `acquire_idempotency` / `complete_idempotency_in_tx` / `release_idempotency`；内部 `process_batch` 按 `(task_id, batch_seq)` 批次回执保证幂等；`idempotent: no` 如注册/登录/退出不强加幂等头），并写脱敏审计。前端严格遵守 `00-foundation.md` §3.3 共享路由表，JSON 请求使用 `frontend/src/api/client.ts` 的 `apiClient`，multipart 上传使用 `uploadImportFile`，ORCID 302 授权启动使用浏览器顶层导航 `startOrcidNavigation`。
4. 写代码前先按 `proposal.md` 接口组/页面清单将 `tasks.md` 细化为原子子项；预计超过 1 小时的任务，每完成 `tasks.md` 中 2 个子项即勾选 `- [x]` 并暂停汇报当前 diff 与测试结果，待人工确认后再继续。
5. 提交前必须运行本模块 `design.md` 中的验证命令、`cargo clippy --workspace --all-targets -- -D warnings`（或前端 `npm run type-check && npm run build`）以及 `make check-all`，并贴出真实输出；同步按模板完善 `docs/dev/agentic/modules/<change-id>.md`（规范映射、五类 AI 应用、提示词正文与版本、AI/人工审查对比及修正案例）。严禁虚报测试通过。要求的情况下去改
```

v1.1 补充原文

```text
满足硬性约束的前提去处理
```

### AI 与人工审查

AI 复现了旧详情覆盖新任务和首次人工核验入口缺失。首轮测试出现 `locator.selectOption: Timeout 8000ms exceeded`，精确标签匹配未找到“决定”下拉框。AI 改为按 `combobox` 角色和可访问名称定位，重跑通过。任务测试最初在停止前重新读取了 B，可能掩盖错选。删去这一步后直接停止，再查询 A 和 B 的状态与版本。

人工提出了范围、验证和分批确认要求。本批代码审查待确认，尚无人工纠错案例或验收结论。真实 FE-CON-01 至 03 业务联调仍为 `not_executed`。第 5 节的 ORCID 缺口、门户编辑快照和绑定版本仍由接口所有者处理。

### 本批实际输出节选

浏览器使用无头 Edge。前两条为仓库内的 Mock 回归，后三条为基于生产构建和一次性本地 HTTP 响应的检查。

```text
PASS FE-CON-03 late task detail cannot replace or stop the wrong task
PASS FE-CON-03 initial manual verification, separate review and supplement
PASS production: delayed poll A v8, immediate stop B v1, one keyed POST
PASS production: 3 eligible manual states, 7 blocked cases including self
PASS production: manual verification v11/e4, separate approval v12, distinct keys
```

`node src/features/console/tests/smoke.mjs` 共输出 9 条 PASS，退出码为 0。生产构建检查也以 0 退出。

`npm run gen:api` 在临时目录运行，使用同一份 `package.json`、OpenAPI 和已安装的前端依赖。初次直接比较工作区字节时发现差异。复查确认工作区采用 CRLF，生成文件和 Git 中的原文件使用 LF，后二者逐字节一致。仓库内运行的 `npm run type-check && npm run build` 退出码为 0。

```text
HEAD bytes = 261573 working bytes = 269153 generated bytes = 261573
generated === HEAD: true ; normalized working === generated: true ; normalized HEAD === generated: true
> share-frontend@0.1.0 type-check
> vue-tsc --noEmit
> share-frontend@0.1.0 build
> vue-tsc --noEmit && vite build
✓ 123 modules transformed.
✓ built in 1.28s
```

首次运行 `make check-all` 缺少 `uv`，停在 `check-contracts`。在临时目录补齐工具，用本机隔离的 PostgreSQL 17 和独立测试库复跑，退出码为 0。Rust 工作区共 22 项测试通过，其中包含连接数据库的底座测试。下方仅摘录契约检查与底座测试输出。60 项验收场景仍为需求定义。

```text
{"status": "passed", "operations": 97, "fields": 116, "rules": 32, "functional_requirements": 16, "use_cases": 12, "acceptance_scenarios": 60, "schemas": 40, "schema_examples": 31, "scenario_execution": "not_executed; requirements only"}
test idempotency_replays_rejects_mismatch_and_releases_on_rollback ... ok
test lookup_active_session_slides_idle_window_capped_by_absolute_expiry ... ok
test middleware_sets_request_id_and_no_store_on_health_and_capabilities ... ok
test outbox_and_audit_transaction_rolls_back_and_commits_atomically ... ok
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.12s
```

## 9 2026-12-17 第二、三批复核记录

负责人在第一批汇报后授权连续完成余下四项。基线仍为 `6644ae8`，六项前端修正见[任务清单第 7 节](../../../../openspec/changes/archive/10-web-console/tasks.md)。授权继续开发与人工代码审查分别记录。

### 规范、差异与验证

| 批次与依据 | 代码差异 | 验证结果 |
| --- | --- | --- |
| 第二批，FE-CON-03、DI09、DI17 | `admin/TasksView.vue` 在当前页面内按实际请求体保留一次待确认的创建操作，最多 24 小时。 | `tests/admin.mjs` 模拟断网、可重试 409 和成功。前 3 次使用相同键，再次新建、修改批量大小各使用新键。刷新页面后不保留该键。 |
| 第二批，FE-CON-01、DI02、DI04 | `console-http.ts` 集中处理响应和 Mock 初始化。`console-api.ts` 与 `session.ts` 合并同一会话的并发复核。`ConsoleShell.vue` 在账号变化时重建页面，`AuthView.vue` 区分公开表单和改密。 | `tests/smoke.mjs` 在管理页失去会话后核对旧数据、管理导航与内存 CSRF 已清空，并复验登录失败和匿名隐私入口。两条并发 401 复核一次。复核成功保留会话，确认失效或复核失败时清除本地会话。403 保留登录状态。 |
| 第三批，FE-CON-03、DI18、DI19 | `admin/ClaimsReviewView.vue` 定时检查证明到期时间，页面可见性变化和提交时再次检查。到期后重读详情与列表。 | `tests/admin.mjs` 快进 8 天，验证申请转为待补充。另测服务返回原过期证明时不循环刷新，审批草稿保留，提交前发生时钟跳变时审批请求数为 0。 |
| 第三批，FE-CON-02、DI18、DI32 | `personal/ClaimNewView.vue` 按错误码展示争议入口或已有申请。`mock/claims.ts` 和 `mock/core.ts` 补齐 `details.claim_id`。 | `tests/claims.mjs` 验证本人重复申请直达已有详情。另测缺失、路径字符串或数字编号回退到列表，其他冲突只显示错误，变更门户清空旧入口。 |

### 五类 AI 应用与人工审查

| 类型 | 本轮应用 | 验证边界 |
| --- | --- | --- |
| 模块与代码生成 | 新增控制台内部响应处理文件，避免请求封装与会话存储互相导入。 | 沿用共享客户端。 |
| 续写与补全 | 补全任务重试、会话复核、证明到期和 409 分支。 | 会话确认与审批权限仍以业务服务为准。 |
| 解释与依赖梳理 | 核对 05 分支 `b4ccbc3` 的认领冲突响应和 OpenAPI 的 `ErrorResponse.details`。 | 仅采用通过 UUID 检查的编号构造本模块路由。 |
| 测试生成 | 为四项修正补充 Edge 回归，并用本地 HTTP 响应模拟并发与异常。 | HTTP 模拟覆盖前端行为，真实业务联调待执行。 |
| 调试与修正 | 排查登录表单原生约束和浏览器上下文共享时钟的影响。 | 原有 403、409、审计分页等检查继续执行。 |

提示词 P-10-04 v1.2，Codex。沿用第 8 节的约束，新增指令原文如下。

```text
所有都完成然后到结束
```

AI 复核发现两处测试问题。空格用户名被 HTML 格式校验拦截，改用合法用户名并模拟登录 401。最初在同一浏览器上下文的新标签页快进 8 天，审计时间范围随之变化，20 条记录的断言超时。将到期测试移入独立上下文后，审计分页和证明到期均通过。两处修正由 AI 完成，本轮尚无人工代码审查意见和人工纠错案例。

### 实际输出节选

第二批完成后 `node src/features/console/tests/smoke.mjs` 输出 11 条 PASS。第三批修正测试后同一命令输出 13 条 PASS，退出码为 0。下面摘录本轮新增检查。生产构建使用无头 Edge 和临时本地 HTTP 响应。

```text
PASS FE-CON-02 duplicate claim opens the existing application by public ID
PASS FE-CON-03 same key on network and 409 retries, new key after success or edits
PASS FE-CON-01 401 recheck clears protected data, login and public privacy stay available
PASS FE-CON-03 expiry refreshes the selected claim and list, removes approval
PASS production: 403 keeps session, valid recheck retains access, 2 concurrent 401s cause 1 recheck
PASS production: timeout disables approval, preserves draft, no refresh loop
PASS production: submit after a clock jump sends no decision
PASS production: 6 conflict cases, valid link, safe fallback, portal change clears actions
```

FE-CON-04 的 `npm run gen:api` 在临时目录使用同一份契约、脚本和前端依赖运行，生成文件与 Git 原件一致。工作区中 `npm run type-check && npm run build` 退出码为 0。

```text
generated === HEAD: true ; normalized working === generated: true ; normalized HEAD === generated: true
> share-frontend@0.1.0 type-check
> vue-tsc --noEmit
> share-frontend@0.1.0 build
> vue-tsc --noEmit && vite build
✓ 124 modules transformed.
✓ built in 1.12s
```

真实 FE-CON-01 至 03 业务验收保持 `not_executed`。现有 ORCID 助手缺少材料版本参数，门户编辑快照和真实绑定版本仍待接口所有者补齐。

## 10 2026-12-23 至 2026-12-26 基线 3.0 演进与实测收口（DI33 / ADR09 / ADR12）

- **真实演进提交（`main`）**：
  - **三项历史底座/后端缺口全部闭合**：集成阶段（2026-12-23，`2ebbba0`、`a8d8db6`）完成 `startOrcidNavigation(claimId, evidenceVersion)` 参数升级、`GET /scholars/{scholar_id}/portal` 私有快照与 `GET /scholars/{scholar_id}/binding-status` 绑定状态接口，消除本文件第 5 节上报的全部阻塞项。
  - **产品化 6 项管理工作区重构**：`a8d8db6`、`c574b64`、`d8d7f03`、`f83c2f4`、`ef6b17b`（将零散管理页重构为 `/console/admin/{overview,collection,inbox,ai-governance,users,catalog}` 6 大活跃路由并保留 10 条旧路由重定向；在 `TasksView.vue` 上线实体联想、规模预估与真实进度/ETA，在 `ImportView.vue` 上线 AI 获奖公告抽取，在 `AdminUsersView.vue` 上线后台角色与状态管理）。
  - **AI 自主可逆治理台 v4/v5 与科研人员疑似成果建议**：`75dee5a`、`57066ef`、`6cf65b7`、`95c28a2`、`002658e`、`8914412`、`0ceb2c0`、`011d241`、`ef64a44`、`c13932e`、`fdae130`（构建 1,589 行 `AdminAiGovernanceView.vue` 3-Tab 工作台，支持署名覆盖率、策略/亚分精度日预算编辑、触发 Sweep、待判 Case 裁决、决策检索分页与事务级一键 `undo`；在 `ConsoleHomeView.vue` 对接 `/portal/suggested-contributions` 支持科研人员确认或拒绝 AI 推荐署名）。
- **现行路由与验证边界**：11 个普通控制台路由 + 6 个活跃管理台路由 + 11 条管理台重定向；通过 `npm run type-check && npm run build` 生产构建，随 `deploy.yml` 发布至 `https://share.ubaa.top`。注：`admin-workspace-api.ts` 中 9 条 AI 治理 v5 路由已同步纳管进 OpenAPI 3.0.0，后续可将手写 `requestJson` 迁回强类型 `apiClient`。公网真实 ORCID OAuth 端到端跳转保持 `not_executed`。
