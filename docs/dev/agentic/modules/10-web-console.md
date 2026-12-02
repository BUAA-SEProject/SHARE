# Agentic Coding 模块证据记录：`10-web-console`

- **对应任务包**：[`openspec/changes/10-web-console/`](../../../../openspec/changes/10-web-console/proposal.md)
- **负责人**：孔祥超凡
- **实现分支**：`feat/10-web-console`，基于 `main` 的 `0e27003`
- **验证日期**：2026-12-02

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| 场景与规则 | 实现入口 | 自动化验证 | 前端验证结果 | 真实系统验收 |
| --- | --- | --- | --- | --- |
| FE-CON-01，DI02/03/17/24，AC01/03/04 | [会话 Store](../../../../frontend/src/features/console/session.ts)、[账号页面](../../../../frontend/src/features/console/AuthView.vue)、[路由](../../../../frontend/src/features/console/routes.ts) | [浏览器测试入口](../../../../frontend/src/features/console/tests/smoke.mjs) | Mock 通过，覆盖注册、激活、登录、管理员路由、刷新恢复、改密、重置和退出 | `not_executed` |
| FE-CON-02，DI12/17/18/24/32，AC14–17/57 | [发起认领](../../../../frontend/src/features/console/personal/ClaimNewView.vue)、[认领详情](../../../../frontend/src/features/console/personal/ClaimDetailView.vue)、[绑定争议](../../../../frontend/src/features/console/personal/OwnershipDisputeForm.vue)、[个人门户](../../../../frontend/src/features/console/personal/PortalView.vue) | [认领与门户测试](../../../../frontend/src/features/console/tests/claims.mjs) | Mock 通过，覆盖七态显示、公开 HTTPS 材料、ORCID 回调、邮箱验证、绑定争议提交、版本和排序保存 | `not_executed` |
| FE-CON-03，来源与任务、认领审核、复核、治理、审计和 DI31 | [后台路由](../../../../frontend/src/features/console/admin/routes.ts)、[导入](../../../../frontend/src/features/console/admin/ImportView.vue)、[治理](../../../../frontend/src/features/console/admin/GovernanceView.vue) | [后台测试](../../../../frontend/src/features/console/tests/admin.mjs) | Mock 通过，覆盖来源登记启用、真实 multipart 请求体、30 分钟预览、任务启停恢复、审核复核、合并拆分、审计分页、死信重发及 403、409、422 的错误消息和请求编号 | `not_executed` |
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

- [技术设计](../../../../openspec/changes/10-web-console/design.md)
- [FE-CON-02 验收要求](../../../../openspec/changes/10-web-console/specs/delta.md#fe-con-02-门户认领-7-态向导orcid-302-跳转与门户维护)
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
