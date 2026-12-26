# Implementation Tasks: `06-governance-taxonomy`

- [x] 1. 通读根目录 `AGENTS.md`、`openspec/specs/00-foundation.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块 `state.tx_services`；先按本模块接口组将下方第 3–4 项细化为原子子项。
- [x] 2. 在独占目录内实现领域类型、严格输入校验（`#[serde(deny_unknown_fields)]`）与共享鉴权/CSRF/幂等/回避/分页胶水（`src/common.rs`）。
- [x] 3. 切片 1（波次 1 最小集 + 机构治理 + `ReviewCaseTxWriter`）：
  - [x] 3.1 实现 `ReviewCaseTxWriter`（`open_auto_case`）并导出 `review_case_tx_writer()`；实现 `list_topics`。
  - [x] 3.2 实现 `search_organizations`、`save_organization`（含 `organization_email_domains` 与 `organization_source_mappings`）、`merge_organizations`（AC58）。
  - [x] 3.3 实现 `list_review_cases`、`get_review_case`（DI31 提交者脱敏裁剪 vs 合格管理员完整视图与回避）、`resolve_review_case`（6 类决定与治理提案 `correct` / `retain_separate`，AC37/AC49/AC50）。
  - [x] 3.4 实现 `link_contributor`、`set_contribution_status`、`set_publication`、`reject_candidate`（AC09/AC12/AC41/AC49/DI31），并挂载子路由与编写切片 1 集成测试。
- [x] 4. 切片 2（分类版本 + 字段级人工决定 + 补录/更正）：
  - [x] 4.1 实现 `save_topic`、`list_mappings`、`save_classification_mapping`、`approve_classification_mapping`（同事务退役旧映射）、`retire_classification_mapping`、`reclassify_records`（调用 `state.tx_services.classification`）、`get_reclassification_task`（AC10/AC45）。
  - [x] 4.2 实现 `set_manual_override`、`clear_manual_override`（DI13/DI30 白名单 `FieldPatch` 与指定来源版本回退，AC20/AC38）。
  - [x] 4.3 实现 `save_submission`、`submit_submission`、`withdraw_submission`、`decide_submission`（调用 `manual_source` 与 `notification`，AC19）、`save_correction`、`submit_correction`、`withdraw_correction`、`decide_correction`（AC20/AC48）、`get_submission_or_correction`、`list_submissions_and_corrections`，并编写切片 2 集成测试。
- [x] 5. 切片 3（合并拆分 + 治理异议 + DI32 隐私异议）：
  - [x] 5.1 实现 `merge_achievements`、`split_achievement`（调用 `state.tx_services.achievement_lineage`，AC21/AC22/AC53）与 `merge_scholars`、`split_scholar`（绑定/未决申请/争议校验与回避，AC23/AC24/AC44/AC57）。
  - [x] 5.2 实现 `submit_governance_issue`（AC49/AC50/DI31）。
  - [x] 5.3 实现 `submit_privacy_request`（201 + 访客一次性 `withdraw_token`）、`get_privacy_request`、`withdraw_privacy_request`、`decide_privacy_request`（`hide_portal` 调用 `state.tx_services.binding.revoke_for_privacy_hide`，`correct_profile` 校验结构化 `patch` 并写 DI13 人工值，AC55/AC60），并编写切片 3 集成测试。
- [x] 6. 独立反过度防御审查、裁剪冗余代码，在宿主机运行 `cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p share-mod-governance`（真实 PostgreSQL 17）与 `make check-all` 全部通过。
- [x] 7. 在本模块专属证据文件 `docs/dev/agentic/modules/06-governance-taxonomy.md` 登记规范-代码映射、五类 AI 应用、提示词正文与 AI→人工修正案例。
