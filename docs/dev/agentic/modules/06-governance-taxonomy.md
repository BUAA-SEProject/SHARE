# Agentic Coding 模块证据记录：`06-governance-taxonomy`

- **对应任务包（已归档）**：[`openspec/changes/archive/06-governance-taxonomy/`](../../../../openspec/changes/archive/06-governance-taxonomy/proposal.md)；**As-Built 现行规格**：[`openspec/specs/06-governance-taxonomy.md`](../../../../openspec/specs/06-governance-taxonomy.md)
- **负责人**：主控（Antigravity）指挥本地 Codex CLI（`gpt-6.3-astra`）分切片实现并完成宿主机真实 PostgreSQL 17 验收与审查
- **分支 / 提交状态**：`feat/06-governance-taxonomy`（待人工确认后提交与提 PR）

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

> 说明：本表记录单模块（`share-mod-governance`）在真实 PostgreSQL 17 独立 Schema + mock `TxServices` 下的自动化集成测试结果；全仓 `docs/dev/design-input/contracts/acceptance.json` 中的跨模块端到端验收场景仍按仓库约定保持 `not_executed`，待 M1/M2 全模块合入联调后更新。本机未安装 `cargo-llvm-cov`，行覆盖率标记为待总控环境统一采集。

| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | 行覆盖率 | 单模块测试状态 |
| --- | --- | --- | --- | --- |
| `ReviewCaseTxWriter` / `list_review_cases` / `get_review_case` / `resolve_review_case`（AC37/AC49/AC50） | [`review_cases.rs`](../../../../backend/crates/share-mod-governance/src/review_cases.rs)、[`corrections.rs`](../../../../backend/crates/share-mod-governance/src/review_cases/corrections.rs) | [`wave1_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave1_governance.rs)、[`wave2b_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2b_governance.rs) | 待实测（本机无 `cargo-llvm-cov`） | 模块级 PG17 集成通过 |
| `search_organizations` / `save_organization` / `merge_organizations`（AC58） | [`organizations.rs`](../../../../backend/crates/share-mod-governance/src/organizations.rs) | [`wave1_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave1_governance.rs) | 待实测 | 模块级 PG17 集成通过 |
| `link_contributor` / `set_contribution_status` / `set_publication` / `reject_candidate`（AC09/AC12/AC41/AC49） | [`publications.rs`](../../../../backend/crates/share-mod-governance/src/publications.rs)、[`specifications.rs`](../../../../backend/crates/share-mod-governance/src/specifications.rs) | [`wave1_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave1_governance.rs) | 待实测 | 模块级 PG17 集成通过 |
| `list_topics` / `save_topic` / `list_mappings` / `save_classification_mapping` / `approve_classification_mapping` / `retire_classification_mapping` / `reclassify_records` / `get_reclassification_task`（AC10/AC45） | [`taxonomy.rs`](../../../../backend/crates/share-mod-governance/src/taxonomy.rs) | [`wave1_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave1_governance.rs)、[`wave2a_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2a_governance.rs) | 待实测 | 模块级 PG17 集成通过 |
| `set_manual_override` / `clear_manual_override`（AC20/AC38） | [`field_decisions.rs`](../../../../backend/crates/share-mod-governance/src/field_decisions.rs) | [`wave2a_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2a_governance.rs) | 待实测 | 模块级 PG17 集成通过 |
| `save/submit/withdraw/decide_submission` / `save/submit/withdraw/decide_correction` / `get_submission_or_correction` / `list_submissions_and_corrections`（AC19/AC20/AC48） | [`change_requests.rs`](../../../../backend/crates/share-mod-governance/src/change_requests.rs) | [`wave2a_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2a_governance.rs) | 待实测 | 模块级 PG17 集成通过 |
| `merge_achievements` / `split_achievement` / `merge_scholars` / `split_scholar`（AC21/AC22/AC23/AC24/AC44/AC53/AC57） | [`lineage.rs`](../../../../backend/crates/share-mod-governance/src/lineage.rs) | [`wave2b_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2b_governance.rs) | 待实测 | 模块级 PG17 集成通过 |
| `submit_governance_issue`（AC49/AC50） | [`review_cases.rs`](../../../../backend/crates/share-mod-governance/src/review_cases.rs) | [`wave2b_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2b_governance.rs) | 待实测 | 模块级 PG17 集成通过 |
| `submit_privacy_request` / `get_privacy_request` / `withdraw_privacy_request` / `decide_privacy_request`（AC55/AC60） | [`privacy.rs`](../../../../backend/crates/share-mod-governance/src/privacy.rs) | [`wave2b_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2b_governance.rs) | 待实测 | 模块级 PG17 集成通过 |

- **路由核对结果**：`proposal.md` 声明的 39 个 HTTP 操作与 `ReviewCaseTxWriter` 已全部在 [`lib.rs`](../../../../backend/crates/share-mod-governance/src/lib.rs) 注册并导出。
- **宿主机最终验证输出摘要**：
  - `cargo fmt --check -p share-mod-governance`：通过（退出码 0）。
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 告警）。
  - `cargo test -p share-mod-governance`（真实 PostgreSQL 17）：单元测试 **23/23 通过**，`wave1_governance` **6/6 通过**，`wave2a_governance` **5/5 通过**，`wave2b_governance` **10/10 通过**（合计 **44/44 通过**）。
  - `make check-all`：`check-docs`、`check-contracts` 与 `cargo test --workspace`（含 `share-api` 冻结验收测试）全部通过。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（具体文件） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | 分三轮垂直切片生成 [`common.rs`](../../../../backend/crates/share-mod-governance/src/common.rs)、[`organizations.rs`](../../../../backend/crates/share-mod-governance/src/organizations.rs)、[`publications.rs`](../../../../backend/crates/share-mod-governance/src/publications.rs)、[`review_cases.rs`](../../../../backend/crates/share-mod-governance/src/review_cases.rs)、[`taxonomy.rs`](../../../../backend/crates/share-mod-governance/src/taxonomy.rs)、[`field_decisions.rs`](../../../../backend/crates/share-mod-governance/src/field_decisions.rs)、[`change_requests.rs`](../../../../backend/crates/share-mod-governance/src/change_requests.rs)、[`lineage.rs`](../../../../backend/crates/share-mod-governance/src/lineage.rs)、[`privacy.rs`](../../../../backend/crates/share-mod-governance/src/privacy.rs) | 严格遵守白名单与 `#[serde(deny_unknown_fields)]`，直接复用 `share-core`/`share-storage` 鉴权、CSRF、幂等与 Outbox 辅助函数，且未引入任何新外部依赖 | 遇到底座未装配的扩展（如 `scholar_source_mappings` 无独立 `public_id` 列）时倾向于引入自定义 `Extension` 并硬拒绝缺失扩展，需要主控补齐确定性回退逻辑 |
| 代码续写与补全 | 切片 2/3 基于切片 1 的 `common.rs`、`specifications.rs`、`review_cases/corrections.rs` 续写剩余 28 个操作 | 复用既有 `AccountWrite`、`FieldPatch`、`Correction` 与 `specifications::validate_achievement`，跨文件接口保持一致 | 需要在提示词中明确禁止重复造轮子并指定复用锚点文件 |
| 代码解释与依赖梳理 | 启动前解析 [`openapi.json`](../../../../docs/dev/contracts/openapi.json)、[`operations.json`](../../../../docs/dev/design-input/contracts/operations.json) 与 [`0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql) 梳理 39 个操作与 5 个跨模块 `TxWriter` 边界 | 准确识别 `set_contribution_status` 仅允许修改已有署名、`list_topics` 必填 `system`/`system_version` 等契约细节 | 跨文件契约冲突（如 `get_privacy_request` 403 vs 404）需要人工对照权威 `operations.json` 最终裁决 |
| 单元测试与集成测试生成 | 生成 23 项纯单元测试与 [`wave1_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave1_governance.rs)、[`wave2a_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2a_governance.rs)、[`wave2b_governance.rs`](../../../../backend/crates/share-mod-governance/tests/wave2b_governance.rs) 共 21 项 PostgreSQL 17 集成测试 | 使用独立随机 Schema 隔离并发测试，覆盖状态机、乐观锁、回避、幂等重放、通知失败回滚与 Outbox 载荷 | 沙箱内无 PostgreSQL 连接导致测试桩多表 `UPDATE` 的列名歧义无法在沙箱内暴露，必须由宿主机真库执行兜底 |
| 调试与缺陷修复 | 宿主机真库执行暴露 `tests/support/mod.rs` 绑定撤销测试桩 SQL 列歧义、Rust 1.100 Clippy `chunks_exact` 提示及合约差异修复 | 快速定位根因并以最小 diff 修复，全量复测一次性通过 | 沙箱离线验证不能替代宿主机真实数据库运行与人工 diff 复核 |

## 3 实际提示词资产（第三章⑥，脱敏）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-06-01 | 切片 1：公共胶水 + 波次 1 核心 11 操作 + `ReviewCaseTxWriter` + 机构治理 | v1.0 | `codex exec` (`gpt-6.3-astra`, `reasoning_effort=high`, `sandbox=workspace-write`) | 12 项单测与 6 项真库集成测试一次通过，零告警 |
| P-06-02 | 切片 2：分类与重分类 + 字段决定 + 补录/更正共 19 操作 | v1.0 | `codex exec` (`gpt-6.3-astra`, `reasoning_effort=high`, `sandbox=workspace-write`) | 良好复用切片 1 公共层，5 项新增真库集成测试一次通过 |
| P-06-03 | 切片 3：合并拆分 + 治理异议 + DI32 隐私异议共 9 操作（收齐 39/39） | v1.0 | `codex exec` (`gpt-6.3-astra`, `reasoning_effort=high`, `sandbox=workspace-write`) | 完成全部 39 路由；经宿主机真库测试与主控审查修正 4 处边界后 44/44 全绿 |

### 提示词正文摘录（脱敏）

```text
[P-06-01 ~ P-06-03 统一指挥结构]
1. Anchor Files & Reuse Mandate:
   - 先读取 openspec/specs/00-foundation.md、openspec/changes/06-governance-taxonomy/{proposal,design,specs/delta}.md、
     docs/dev/contracts/openapi.json、docs/dev/design-input/{03,08} 及 contracts/{operations,payload-schemas,responses,states}.json、
     infra/postgres/migrations/0001_initial_schema.sql、share-core/src/{lib,tx_handoffs}.rs、share-storage/src/lib.rs。
   - 必须直接复用 share_core（authenticate_request / verify_csrf_header / extract_idempotency_key）与
     share_storage（acquire_idempotency / complete_idempotency_in_tx / release_idempotency / publish_outbox_in_tx / record_audit_in_tx / sha256_hex），
     以及 share_domain::outbox_events 常量与 state.tx_services 冻结 trait。
2. Strict Negative List:
   - 仅允许修改 backend/crates/share-mod-governance/；严禁触碰 share-core、share-storage、backend/apps/*、其他 share-mod-*、迁移文件或 .env。
   - 仅使用 backend/Cargo.toml [workspace.dependencies] 既有依赖，不新增第三方 crate。
   - 严禁在沙箱内执行 git commit/push 或连接宿主机数据库/外网。
3. Focused Vertical Closure:
   - 切片 1：common / organizations / publications / review_cases / specifications / taxonomy(list_topics) + ReviewCaseTxWriter（11 操作）。
   - 切片 2：taxonomy(6 写/任务操作) / field_decisions(2) / change_requests(10)（共 19 项新增能力）。
   - 切片 3：lineage(4 合并拆分) / submit_governance_issue(1) / privacy(4 DI32 异议)（9 操作，合计 39/39）。
4. Sandbox Verification:
   - 仅运行 share-mod-governance 范围的 cargo fmt --check、cargo clippy --all-targets -- -D warnings、--lib 单元测试与 --tests --no-run 编译检查。
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **AI（Codex）自查与报告发现项**：
  - 严格对齐 OpenAPI 发现 `set_contribution_status` 仅接受 `unresolved`/`rejected`、`list_topics` 必填 `system`/`system_version`、`merge_organizations` 请求字段为 `organization_ids` 而响应为 `absorbed_ids`、`TopicSpec` 不接受 `level`；
  - 主动提示 `get_privacy_request` 对非申请人的普通账号返回码与 `operations.json`（404）存在不一致。
- **主控/人工独立审查额外发现项（AI 漏检或需架构裁决）**：
  1. `tests/support/mod.rs` 的 `BindingTxWriter` 测试桩 `UPDATE ownership_bindings b ... FROM scholars s ... SET version=version+1` 在真实 PostgreSQL 17 上触发 `42702 column reference "version" is ambiguous`（沙箱无法连库未暴露）；
  2. `lineage.rs` 的 `split_scholar` 依赖未在 `share-api` 装配的 `Extension<SourcePersonMappingIds>`，若学者存在 `scholar_source_mappings` 行则在真实 `share-api` 中会恒返 422；
  3. `field_decisions.rs` 中 `jsonb_object_agg(...)` 在无活跃行时会返回 SQL `NULL`，缺少 `COALESCE(..., '{}'::jsonb)` 兜底；
  4. `privacy.rs` 的 `get_privacy_request` 需按权威 `operations.json` 区分“无权普通用户返回 404（避免泄露异议存在性）”与“涉事管理员返回 403（回避校验）”。
- **关键 AI→人工修正案例**：
  - **案例 1（真实 PG17 测试桩 SQL 歧义）**：`ac55_privacy_hide_revokes_binding_but_preserves_public_work` 失败 → 宿主机运行 `cargo test -p share-mod-governance` 暴露 `42702` → 人工将 `version=version+1` 修正为 `version=b.version+1` → 复测 `wave2b_governance` 10/10 通过。
  - **案例 2（`split_scholar` 消除对未装配 `Extension` 的强依赖）**：人工审查 `lineage.rs` 发现 `share-api` 冻结底座未挂载 `SourcePersonMappingIds` → 新增基于 `sha256_hex` 的确定性 `source_person_mapping_id(source_public_id, external_author_key)` 回退（同时兼容显式 `Extension` 注入），并通过 Clippy `as_chunks::<2>()` 检查 → 复测 `cargo clippy --workspace --all-targets -- -D warnings` 0 告警、`cargo test -p share-mod-governance` 44/44 通过。
  - **案例 3（`get_privacy_request` 404/403 契约对齐）**：对比 `operations.json` 后修正非申请人普通账号返回 `AppError::NotFound`（404），涉事绑定所有者管理员继续返回 `AppError::Forbidden`（403），并在 `ac60_session_recusal_manual_patch_and_withdrawal` 补齐 404 断言 → 复测 `make check-all` 全绿。

## 5 2026-12-23 至 2026-12-26 基线 3.0 演进与实测收口（DI33 / ADR09）

- **真实演进提交（`main`）**：
  - `2ebbba0`（2026-12-23）：暴露管理实体上下文 `GET /api/v1/admin/entities/{entity_type}/{entity_id}`、机构详情 `GET /api/v1/admin/organizations/{org_id}` 及更正目标读取 `GET /api/v1/correction-targets/{target_type}/{target_id}`，支持零版本号编辑与抽屉式治理。
  - `31425d1` / `d8d7f03` / `75dee5a` / `6cf65b7` / `002658e` / `8302248`（2026-12-24–25）：新增 `POST /api/v1/admin/contributions/batch-link`（`batch_link_contributions`）、支持跨源学者事务合并/撤销基础库（`scholar_tx.rs` / `scholar_undo.rs`）、接入中英双语确认汉字名优先提升及可逆排除表 `disambiguation_exclusions`。
  - `c6155ca` / `af12e28` / `0824987`（2026-12-25–26）：Wave 1–3 性能与安全加固（批量机构合并、匿名隐私异议限流加固、批量审计写入）。
- **2026-12-26 隔离库实测结果（`05-real-test-and-coverage.txt` / `05b-per-crate-coverage.txt`）**：
  - `cargo test --workspace` 中 `share-mod-governance` 默认测试 **52 passed / 0 failed / 3 ignored**（`lib` 31 + `wave1` 6 + `wave2a` 5 + `wave2b` 10 passed / 3 ignored）。
  - `cargo llvm-cov` 默认测试实测行覆盖率：**76.24%**（4,071 / 5,340 行，区域覆盖率 74.20%，函数覆盖率 81.98%；其中 `lib.rs` **100.00%**、`change_requests.rs` **97.80%**、`field_decisions.rs` **96.27%**、`taxonomy.rs` **95.95%**、`common.rs` **92.16%**、`organizations.rs` **89.86%**、`scholar_tx.rs` **88.95%**、`privacy.rs` **86.45%**、`publications.rs` **85.65%**、`lineage.rs` **85.28%**）。

## 2026-12-26 · 学者姓名富化可逆撤销扩展（DI33 / ADR09）

- **改动范围**：[`scholar_undo.rs`](../../../../backend/crates/share-mod-governance/src/scholar_undo.rs)、迁移 [`0021_scholar_name_enrichment.sql`](../../../../infra/postgres/migrations/0021_scholar_name_enrichment.sql)、[`payload-schemas.json`](../../../../docs/dev/design-input/contracts/payload-schemas.json) 与派生 OpenAPI / 前端类型对齐（[`AdminAiGovernanceView.vue`](../../../../frontend/src/features/console/admin/AdminAiGovernanceView.vue)、[`admin-workspace-api.ts`](../../../../frontend/src/features/console/admin/admin-workspace-api.ts)）。
- **核心改进**：`undo_decision_tx` 新增对 `decision_kind = "enrich_name"` 的同事务撤销支持，按 `governance_decision_effects` 快照精确恢复学者原 `name`/`normalized_name`/`aliases`、重算 `scholar_name_keys` 并写 `SCHOLAR_UPSERTED` Outbox 刷新检索。
- **验证结果**：`cargo test -p share-mod-governance --lib` **32 passed / 0 failed**；线上 9 条早期边界倒序提升已基于决策快照完成事务回退并由修复后规则重新提升验证通过。

## 2026-12-29 · 机构查询索引与分类字典缓存头优化（Wave 4 / ADR11）

- **改动范围**：[`organizations.rs`](../../../../backend/crates/share-mod-governance/src/organizations.rs)、[`taxonomy.rs`](../../../../backend/crates/share-mod-governance/src/taxonomy.rs)、[`0024_public_perf_indexes.sql`](../../../../infra/postgres/migrations/0024_public_perf_indexes.sql)、[`lib.rs`](../../../../backend/crates/share-core/src/lib.rs)。
- **核心改进**：新增 `ix_org_source_mappings_confirmed_org` 反查索引与活跃机构 `pg_trgm` GIN 索引；`GET /organizations` 空关键词跳过别名正则展开，关键词查询采用转义 `ILIKE` 命中索引；中间件改为 `or_insert("no-store")` 保底，`GET /topics` 启用 `public, max-age=300, stale-while-revalidate=60`。
- **验证结果**：`wave1_governance` 与 `foundation_freeze`（含缓存头断言）全绿；线上 `GET /api/v1/topics` 返回预期缓存头。
