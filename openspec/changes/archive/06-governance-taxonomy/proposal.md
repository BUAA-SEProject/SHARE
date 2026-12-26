# Change Proposal: `06-governance-taxonomy` — 补录更正、合并拆分、复核队列、字段决定、分类版本与隐私异议

- **所属波次**：`wave2`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR03, FR04, FR05, FR06, FR07, FR08, FR11, FR12, FR14, FR15, FR16`；DI：`DI04, DI06, DI10, DI11, DI12, DI13, DI14, DI15, DI18, DI20, DI21, DI22, DI30, DI32`
- **涉及验收场景**：`AC09, AC10, AC12, AC19, AC20, AC21, AC22, AC23, AC24, AC37, AC38, AC41, AC44, AC45, AC48, AC49, AC50, AC53, AC55, AC57, AC58, AC60`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-governance/`
- `docs/dev/agentic/modules/06-governance-taxonomy.md`
- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）

**允许写入的数据存储对象**：
- `organizations`
- `organization_email_domains`
- `organization_source_mappings`
- `topics`
- `classification_mappings`
- `reclassification_tasks`
- `submissions`
- `corrections`
- `review_cases`
- `field_decisions`
- `privacy_requests`
- `achievements (governance)`
- `scholars (governance)`
- `contributions (governance)`
- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 在 `share-mod-governance/src/lib.rs` 实现 `review_case_tx_writer()`（`ReviewCaseTxWriter::open_auto_case`）供 `03` 建自动复核案。
- 批准 `hide_portal` 时同事务调用 `state.tx_services.binding.revoke_for_privacy_hide`；批准补录调用 `state.tx_services.manual_source`；治理决定调用 `state.tx_services.notification`；重分类调用 `state.tx_services.classification`；成果合并/拆分调用 `state.tx_services.achievement_lineage.{merge_sources_and_relations, split_sources_and_relations}`（均已预装配至 `AppState`，无需直写 `03` 表）。

**禁止修改清单**：
- backend/crates/share-core/
- backend/crates/share-storage/
- backend/apps/
- infra/postgres/migrations/0001_initial_schema.sql
- 其他 share-mod-* 目录

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `list_review_cases` | `wave1` | `http` | `GET /api/v1/admin/review-cases` | `admin` | `no` |
| `resolve_review_case` | `wave1` | `http` | `POST /api/v1/admin/review-cases/{case_id}/resolve` | `admin` | `yes` |
| `link_contributor` | `wave1` | `http` | `POST /api/v1/admin/contributions/{contribution_id}/link` | `admin` | `yes` |
| `save_topic` | `wave2` | `http` | `POST /api/v1/admin/topics` | `admin` | `yes` |
| `save_classification_mapping` | `wave2` | `http` | `POST /api/v1/admin/classification-mappings` | `admin` | `yes` |
| `approve_classification_mapping` | `wave2` | `http` | `POST /api/v1/admin/classification-mappings/{mapping_id}/approve` | `admin` | `yes` |
| `reclassify_records` | `wave2` | `http` | `POST /api/v1/admin/reclassification-tasks` | `admin` | `yes` |
| `save_submission` | `wave2` | `http` | `POST /api/v1/submissions` | `owner` | `yes` |
| `submit_submission` | `wave2` | `http` | `POST /api/v1/submissions/{submission_id}/submit` | `owner` | `yes` |
| `withdraw_submission` | `wave2` | `http` | `POST /api/v1/submissions/{submission_id}/withdraw` | `owner` | `yes` |
| `decide_submission` | `wave2` | `http` | `POST /api/v1/admin/submissions/{submission_id}/decision` | `admin` | `yes` |
| `save_correction` | `wave2` | `http` | `POST /api/v1/corrections` | `owner` | `yes` |
| `submit_correction` | `wave2` | `http` | `POST /api/v1/corrections/{correction_id}/submit` | `owner` | `yes` |
| `withdraw_correction` | `wave2` | `http` | `POST /api/v1/corrections/{correction_id}/withdraw` | `owner` | `yes` |
| `decide_correction` | `wave2` | `http` | `POST /api/v1/admin/corrections/{correction_id}/decision` | `admin` | `yes` |
| `get_submission_or_correction` | `wave2` | `http` | `GET /api/v1/change-requests/{record_type}/{record_id}` | `session` | `no` |
| `list_submissions_and_corrections` | `wave2` | `http` | `GET /api/v1/change-requests` | `session` | `no` |
| `set_publication` | `wave1` | `http` | `POST /api/v1/admin/publications/status` | `admin` | `yes` |
| `merge_achievements` | `wave2` | `http` | `POST /api/v1/admin/achievements/merge` | `admin` | `yes` |
| `split_achievement` | `wave2` | `http` | `POST /api/v1/admin/achievements/{achievement_id}/split` | `admin` | `yes` |
| `merge_scholars` | `wave2` | `http` | `POST /api/v1/admin/scholars/merge` | `admin` | `yes` |
| `split_scholar` | `wave2` | `http` | `POST /api/v1/admin/scholars/{scholar_id}/split` | `admin` | `yes` |
| `clear_manual_override` | `wave2` | `http` | `POST /api/v1/admin/field-decisions/clear` | `admin` | `yes` |
| `list_topics` | `wave1` | `http` | `GET /api/v1/topics` | `public` | `no` |
| `search_organizations` | `wave1` | `http` | `GET /api/v1/organizations` | `public` | `no` |
| `get_review_case` | `wave1` | `http` | `GET /api/v1/review-cases/{case_id}` | `session` | `no` |
| `list_mappings` | `wave2` | `http` | `GET /api/v1/admin/classification-mappings` | `admin` | `no` |
| `get_reclassification_task` | `wave2` | `http` | `GET /api/v1/admin/reclassification-tasks/{task_id}` | `admin` | `no` |
| `set_manual_override` | `wave2` | `http` | `POST /api/v1/admin/field-decisions/manual` | `admin` | `yes` |
| `reject_candidate` | `wave1` | `http` | `POST /api/v1/admin/candidates/reject` | `admin` | `yes` |
| `set_contribution_status` | `wave2` | `http` | `POST /api/v1/admin/contributions/{contribution_id}/status` | `admin` | `yes` |
| `retire_classification_mapping` | `wave2` | `http` | `POST /api/v1/admin/classification-mappings/{mapping_id}/retire` | `admin` | `yes` |
| `submit_governance_issue` | `wave2` | `http` | `POST /api/v1/governance-issues` | `owner` | `yes` |
| `save_organization` | `wave2` | `http` | `POST /api/v1/admin/organizations` | `admin` | `yes` |
| `merge_organizations` | `wave2` | `http` | `POST /api/v1/admin/organizations/merge` | `admin` | `yes` |
| `submit_privacy_request` | `wave2` | `http` | `POST /api/v1/privacy-requests` | `public` | `yes` |
| `decide_privacy_request` | `wave2` | `http` | `POST /api/v1/admin/privacy-requests/{privacy_request_id}/decision` | `admin` | `yes` |
| `withdraw_privacy_request` | `wave2` | `http` | `POST /api/v1/privacy-requests/{privacy_request_id}/withdraw` | `public_or_session` | `yes` |
| `get_privacy_request` | `wave2` | `http` | `GET /api/v1/privacy-requests/{privacy_request_id}` | `session` | `no` |
