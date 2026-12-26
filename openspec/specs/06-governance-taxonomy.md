# As-Built Spec: `06-governance-taxonomy` — 补录更正、实体治理、分类体系与隐私异议

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/06-governance-taxonomy/`](../changes/archive/06-governance-taxonomy/proposal.md)
- **对应需求与规则**：`FR03–FR08, FR11, FR12, FR14–FR16`；`DI04, DI06, DI10–DI15, DI18, DI20–DI22, DI30, DI32`；`AC09–AC10, AC12, AC19–AC24, AC37–AC38, AC41, AC44–AC45, AC48–AC50, AC53, AC55, AC57–AC58, AC60`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-governance/`（15 个 `src/` 文件：`lib.rs`、`common.rs`、`contexts.rs`、`organizations.rs`、`taxonomy.rs`、`change_requests.rs`、`review_cases.rs`、`review_cases/corrections.rs`、`publications.rs`、`lineage.rs`、`field_decisions.rs`、`privacy.rs`、`scholar_tx.rs`、`scholar_undo.rs`、`specifications.rs`；集成测试：`tests/{wave1,wave2a,wave2b}_governance.rs`）。
- **独占/主写 PostgreSQL 表（12 张）**：
  - 机构与分类（7 张）：`organizations`、`organization_email_domains`、`organization_source_mappings`、`organization_relations`（迁移 `0007`）、`topics`、`classification_mappings`、`reclassification_tasks`。
  - 变更与治理（5 张）：`submissions`、`corrections`、`review_cases`、`field_decisions`、`privacy_requests`。
  - 跨模块协同更新列：`achievements` / `scholars` / `contributions` 的发布状态、合并/拆分指向、人工关联与字段覆盖值。
- **跨模块共享 trait**：
  - **导出 1 个 TxWriter**：`review_case_tx_writer() -> Arc<dyn ReviewCaseTxWriter>`（`open_auto_case`），供 `03-etl-pipeline` 在隔离/冲突时自动建复核单。
  - **调用 5 个 TxWriter**：`state.tx_services.manual_source`（补录批准建 `manual_public` 来源）、`state.tx_services.binding`（隐私隐藏门户撤销绑定）、`state.tx_services.notification`（审核/异议结果站内与邮件通知）、`state.tx_services.classification`（存量重分类）、`state.tx_services.achievement_lineage`（成果合并/拆分迁移来源与机构关系）。
  - **异步邮件注入**：通过 `Extension(Arc<dyn VerifiedContactMailer>)` 接收 `share-api` 注入的异步隐私异议撤回码发信闭包（`tokio::spawn` 隔离 15s SMTP 阻塞）。
  - **共享可逆事务**：`scholar_tx.rs` 与 `scholar_undo.rs` 同时被 `03-etl-pipeline` 复用，确保人工学者归并/拆分与 AI 治理决定共享同一事务账本与撤销语义。
- **后台 Worker / CLI `[[bin]]`**：无独立 Worker 或 CLI；存量重分类任务同步/事务内推进并发布 Outbox。

---

## 2 已实现逻辑操作与 HTTP 路由全表（44 项 = 44 HTTP）

| 分组 | Operation ID | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| **机构与主题字典** | `list_topics` | `GET /api/v1/topics` | `public` | 否 | 否 | 公开查询学科主题目录 |
| | `save_topic` | `POST /api/v1/admin/topics` | `admin` | 是 | 是 | 创建或更新学科主题 |
| | `search_organizations` | `GET /api/v1/organizations` | `public` | 否 | 否 | 公开检索机构字典 |
| | `get_admin_organization` | `GET /api/v1/admin/organizations/{org_id}` | `admin` | 否 | 否 | 查询单个机构详情、邮箱域名与映射 |
| | `save_organization` | `POST /api/v1/admin/organizations` | `admin` | 是 | 是 | 创建或更新机构及其邮箱域名/层级关系 |
| | `merge_organizations` | `POST /api/v1/admin/organizations/merge` | `admin` | 是 | 是 | 合并重复机构并迁移关联关系 |
| **分类映射与重分类** | `list_mappings` | `GET /api/v1/admin/classification-mappings` | `admin` | 否 | 否 | 查询分类映射规则列表 |
| | `save_classification_mapping` | `POST /api/v1/admin/classification-mappings` | `admin` | 是 | 是 | 保存来源分类到规范主题的映射草稿 |
| | `approve_classification_mapping` | `POST /api/v1/admin/classification-mappings/{mapping_id}/approve` | `admin` | 是 | 是 | 批准分类映射生效 |
| | `retire_classification_mapping` | `POST /api/v1/admin/classification-mappings/{mapping_id}/retire` | `admin` | 是 | 是 | 停用既有分类映射 |
| | `reclassify_records` | `POST /api/v1/admin/reclassification-tasks` | `admin` | 是 | 是 | 按批准映射版本触发存量成果重分类任务 |
| | `get_reclassification_task` | `GET /api/v1/admin/reclassification-tasks/{task_id}` | `admin` | 否 | 否 | 查询存量重分类任务执行进度 |
| **成果补录与更正** | `save_submission` | `POST /api/v1/submissions` | `owner` | 是 | 是 | 保存成果补录草稿 |
| | `submit_submission` | `POST /api/v1/submissions/{submission_id}/submit` | `owner` | 是 | 是 | 提交成果补录进入审核队列 |
| | `withdraw_submission` | `POST /api/v1/submissions/{submission_id}/withdraw` | `owner` | 是 | 是 | 撤回未裁决的成果补录 |
| | `decide_submission` | `POST /api/v1/admin/submissions/{submission_id}/decision` | `admin` | 是 | 是 | 管理员审批补录（批准同事务建来源/成果并写 Outbox） |
| | `get_correction_target` | `GET /api/v1/correction-targets/{target_type}/{target_id}` | `session` | 否 | 否 | 获取待更正成果/学者的当前字段快照与版本号 |
| | `save_correction` | `POST /api/v1/corrections` | `owner` | 是 | 是 | 保存信息更正草稿 |
| | `submit_correction` | `POST /api/v1/corrections/{correction_id}/submit` | `owner` | 是 | 是 | 提交信息更正进入审核队列 |
| | `withdraw_correction` | `POST /api/v1/corrections/{correction_id}/withdraw` | `owner` | 是 | 是 | 撤回未裁决的信息更正 |
| | `decide_correction` | `POST /api/v1/admin/corrections/{correction_id}/decision` | `admin` | 是 | 是 | 管理员审批信息更正并应用字段变更 |
| | `list_submissions_and_corrections` | `GET /api/v1/change-requests` | `session` | 否 | 否 | 统一分页查询补录与更正变更申请列表 |
| | `get_submission_or_correction` | `GET /api/v1/change-requests/{record_type}/{record_id}` | `session` | 否 | 否 | 查询单条补录或更正详情 |
| **复核队列与实体治理** | `list_review_cases` | `GET /api/v1/admin/review-cases` | `admin` | 否 | 否 | 管理员分页筛选自动/人工复核单队列 |
| | `get_review_case` | `GET /api/v1/review-cases/{case_id}` | `session` | 否 | 否 | 查询单条复核单详情与候选证据 |
| | `resolve_review_case` | `POST /api/v1/admin/review-cases/{case_id}/resolve` | `admin` | 是 | 是 | 裁决并关闭复核单 |
| | `submit_governance_issue` | `POST /api/v1/governance-issues` | `owner` | 是 | 是 | 门户持有者上报数据质量/重复/拆分治理问题 |
| | `get_admin_entity_context` | `GET /api/v1/admin/entities/{entity_type}/{entity_id}` | `admin` | 否 | 否 | 聚合查询目标成果/学者/机构的全部来源、署名与字段决定上下文 |
| | `set_publication` | `POST /api/v1/admin/publications/status` | `admin` | 是 | 是 | 发布或下架成果/学者（下架发 `priority = 1` Outbox） |
| | `reject_candidate` | `POST /api/v1/admin/candidates/reject` | `admin` | 是 | 是 | 拒绝候选成果或候选学者入库 |
| | `link_contributor` | `POST /api/v1/admin/contributions/{contribution_id}/link` | `admin` | 是 | 是 | 单条署名手工归属至规范学者 |
| | `batch_link_contributions` | `POST /api/v1/admin/contributions/batch-link` | `admin` | 是 | 是 | 批量将多条待归属署名一次性绑定到目标学者 |
| | `set_contribution_status` | `POST /api/v1/admin/contributions/{contribution_id}/status` | `admin` | 是 | 是 | 更新单条署名确认/排除状态 |
| | `merge_achievements` | `POST /api/v1/admin/achievements/merge` | `admin` | 是 | 是 | 合并重复成果（调 `03` 迁移来源并发布 `ACHIEVEMENT_MERGED`） |
| | `split_achievement` | `POST /api/v1/admin/achievements/{achievement_id}/split` | `admin` | 是 | 是 | 按来源分组拆分成果（调 `03` 迁移来源并发布 `ACHIEVEMENT_SPLIT`） |
| | `merge_scholars` | `POST /api/v1/admin/scholars/merge` | `admin` | 是 | 是 | 合并重复学者（同事务迁移署名、写决策账本并发布 `SCHOLAR_MERGED`） |
| | `split_scholar` | `POST /api/v1/admin/scholars/{scholar_id}/split` | `admin` | 是 | 是 | 将误归并署名从学者拆分为新学者档案 |
| **字段决定覆盖** | `set_manual_override` | `POST /api/v1/admin/field-decisions/manual` | `admin` | 是 | 是 | 为指定实体字段设置人工权威覆盖值 |
| | `clear_manual_override` | `POST /api/v1/admin/field-decisions/clear` | `admin` | 是 | 是 | 清除字段人工覆盖并按指定来源版本回退自动决策 |
| **DI32 隐私异议** | `submit_privacy_request` | `POST /api/v1/privacy-requests` | `public` | 登录时是 | 是 | 免登或登录提交个人信息/门户隐藏异议（免登按 IP 限流并异步发撤回码） |
| | `get_privacy_request` | `GET /api/v1/privacy-requests/{privacy_request_id}` | `session` | 否 | 否 | 查询本人或管理员权限下的隐私异议详情 |
| | `list_admin_privacy_requests` | `GET /api/v1/admin/privacy-requests` | `admin` | 否 | 否 | 管理员分页查询隐私异议待办列表 |
| | `withdraw_privacy_request` | `POST /api/v1/privacy-requests/{privacy_request_id}/withdraw` | `public_or_session` | 登录时是 | 是 | 登录本人或凭邮件撤回码匿名撤回隐私异议 |
| | `decide_privacy_request` | `POST /api/v1/admin/privacy-requests/{privacy_request_id}/decision` | `admin` | 是 | 是 | 审批隐私异议（禁自审；批准隐藏门户时同事务调 `05` 撤绑定并发高优 Outbox） |

---

## 3 集成后新增核心演进能力

1. **治理上下文聚合与批量署名接口**：新增 `get_admin_entity_context`、`get_admin_organization`、`get_correction_target`、`list_admin_privacy_requests` 与 `batch_link_contributions`，大幅降低管理台和工作台前端的往返请求次数。
2. **与 AI 自治治理引擎共享事务账本（`scholar_tx.rs` + `scholar_undo.rs`）**：学者合并与署名调整复用统一事务写入与 `governance_decisions`/`contribution_history`/`governance_decision_effects` 记录结构，确保人工治理与 AI 治理在同一可追溯、可回滚模型下协同。
3. **机构层级关系支持（`organization_relations`）**：机构维护与字段决策联动层级关系表，支持母高校与院系/实验室的多级归属展示。
4. **隐私异议匿名防刷与异步发信（Wave 3）**：匿名提交隐私异议经过来源 IP 限流（20 并发压测触发 429）且撤回码邮件通过 `tokio::spawn` 异步投递，避免慢 SMTP 拖垮 API 连接池。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 所有变更型治理操作严格校验实体乐观锁版本号，并在同一数据库事务内落盘 `audit_logs`、Outbox 与必要的跨模块 `TxServices`；
  - 严禁管理员自审本人提交的补录、更正或隐私异议（返回 403）；
  - 下架、合并、拆分与隐私隐藏一律发布 `priority = 1` Outbox 事件，确保检索与统计投影优先收敛；
  - 批准 DI32 `hide_portal` 时必同事务调用 `BindingTxWriter::revoke_for_privacy_hide` 撤销活跃绑定，杜绝隐藏门户仍被绑定维护。
- **实测测试与覆盖率依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-governance`：**52 passed, 0 failed, 3 ignored**（`lib` 单测 31 passed、`wave1_governance` 6 passed、`wave2a_governance` 5 passed、`wave2b_governance` 10 passed / 3 ignored）。
  - `cargo llvm-cov` 实测行覆盖率：**76.24%**（4,071/5,340），其中 `lib.rs` **100.00%**、`change_requests.rs` **97.80%**、`field_decisions.rs` **96.27%**、`taxonomy.rs` **95.95%**、`common.rs` **92.16%**、`organizations.rs` **89.86%**、`scholar_tx.rs` **88.95%**、`privacy.rs` **86.45%**、`publications.rs` **85.65%**、`lineage.rs` **85.28%**。
  - `cargo clippy --workspace --all-targets -- -D warnings` 0 告警通过。
