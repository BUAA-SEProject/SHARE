# As-Built Spec: `03-etl-pipeline` — 多源清洗、去重消歧与 AI 自主可逆治理引擎

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0（ADR02、ADR09、ADR13）/ OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/03-etl-pipeline/`](../changes/archive/03-etl-pipeline/proposal.md)
- **对应需求与规则**：`FR03, FR04, FR08, FR14`；`DI08, DI09, DI10, DI13, DI33`；`AC06, AC08, AC09, AC64, AC65`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-etl/`（98 个 `src/` 文件，涵盖四类成果解析 `paper/patent/project/award`、多源适配器 `openalex/openalex_awards/nsf/lens/cie/worker_files/worker_pdf`、消歧与去重 `contributor/matching/batch/ingest`、关键词补提 `keyword_extract`、AI 自治治理引擎 `ai/{identity_engine,runner,worker,apply,budget,embedding,indexer,name_key,profiles,repair,runs,awards,batch,candidates,dismiss}` 及 HTTP 层 `ai_http.rs`/`collection_http.rs`/`scholar_http.rs`）。
- **独占/主写 PostgreSQL 表（25 张）**：
  - **核心入库（10 张）**：`collection_batch_receipts`、`source_records`、`achievements`（入库写入）、`patent_publication_versions`、`project_annual_fundings`、`scholars`（入库写入）、`scholar_source_mappings`、`contributions`（入库与 AI 归属写入）、`achievement_organizations`、`achievement_classifications`。
  - **字段归属索引（1 张，迁移 `0015`）**：`achievement_field_owners`。
  - **AI 自治消歧与可逆账本（14 张，迁移 `0005`–`0007`）**：`disambiguation_exclusions`、`ai_governance_runs`、`ai_governance_items`、`governance_decisions`、`contribution_history`、`governance_decision_effects`、`scholar_name_keys`、`scholar_org_memberships`、`governance_dirty_buckets`、`governance_cases`、`governance_case_members`、`semantic_embeddings`、`ai_governance_policy`、`ai_usage_daily`。
- **跨模块共享 trait**：
  - **导出 2 个 TxWriter**：`classification_tx_writer()`（`ClassificationTxWriter`，支持按 `mapping_public_id` 存量重分类）、`achievement_lineage_tx_writer()`（`AchievementLineageTxWriter`，成果合并/拆分同事务迁移 `source_records` 与机构关系）。
  - **调用 2 个 TxWriter**：`state.tx_services.collection_task`（向 `02` 提交批次进度/终结）、`state.tx_services.review_case`（向 `06` 写入自动复核单）。
  - **共享可逆事务实现**：通过 `#[path = "../../share-mod-governance/src/scholar_tx.rs"]` 复用 `undo_decision_tx` 与学者归并原子逻辑。
- **后台 Worker（由 `apps/share-collector` 双池托管）**：
  - `run_batch_worker_tick(state)`（运行于 `etl_pool(8)`）：拉取在线/离线采集批次，执行 SP01/SP02 清洗入库与 Outbox 扇出。
  - `run_ai_governance_worker_tick(state)`（运行于 `ai_pool(32)`）：领取 90s 租约脏桶执行自治消歧，配合 `request_ai_governance_shutdown()` 与 `release_owned_ai_governance_leases()` 支持 `SIGTERM` 优雅停机。
- **模块 CLI `[[bin]]`（4 个）**：
  - `batch-disambiguate`（`src/bin/batch_disambiguate.rs`）：离线批量学者消歧与索引回填。
  - `backfill-s3-signals`（`src/bin/backfill_s3_signals.rs`）：从 S3 原始归档回补作者与机构信号。
  - `governance-eval`（`src/bin/governance_eval.rs`）：基于真实样本块（如 40-block 快照）的消歧策略离线评测工具（支持 `EMBEDDING_API_URL` / 多 LLM 对比）。
  - `backfill-keywords`（`src/bin/backfill_keywords.rs`）：对存量无词成果批量运行 `kw-v2` 确定性标题术语补提并触发投影刷新。

---

## 2 已实现逻辑操作与 HTTP 路由全表（19 项 = 19 HTTP）

> 注：旧版 v3 批跑写路由 `create_ai_governance_run`、`cancel_ai_governance_run`、`retry_ai_governance_run` 已在代码中清退并从 OpenAPI 3.0.0 移除；3 条只读历史查询 `/admin/ai/runs*` 继续保留。后台四类成果批处理（原历史 `process_batch`）作为 `share-collector` 内部 Worker 周期（`run_batch_worker_tick`）运行，按 `(task_id, batch_seq)` 批次回执保证幂等，不计入 OpenAPI 3.0.0 外部/CLI 契约操作计数。

| Operation ID | 暴露方式 | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | HTTP 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| `create_scholar` | `http` | `POST /api/v1/admin/scholars` | `admin` | 是 | 是 | 管理员手工创建规范学者档案 |
| `lookup_collection_entities` | `http` | `GET /api/v1/admin/collection/lookup` | `admin` | 否 | 否 | 采集任务表单机构/学者/主题实体实时联想 |
| `estimate_collection_scope` | `http` | `POST /api/v1/admin/collection/estimate` | `admin` | 是 | 否 | 预估指定采集范围与来源的记录规模 |
| `ai_extract_awards` | `http` | `POST /api/v1/admin/ai/extract-awards` | `admin` | 是 | 否 | LLM 辅助从获奖公告/PDF 文本抽取结构化获奖记录 |
| `ai_list_scholar_candidates` | `http` | `GET /api/v1/admin/ai/scholar-candidates` | `admin` | 否 | 否 | 查询待消歧学者候选对/分组（兼容接口） |
| `ai_disambiguate_scholars` | `http` | `POST /api/v1/admin/ai/disambiguate-scholars` | `admin` | 是 | 否 | 触发指定候选对 AI 消歧判定（兼容接口） |
| `ai_dismiss_candidate` | `http` | `POST /api/v1/admin/ai/dismiss-candidate` | `admin` | 是 | 否 | 排除误报消歧候选并写入 `disambiguation_exclusions` |
| `list_ai_governance_runs` | `http` | `GET /api/v1/admin/ai/runs` | `admin` | 否 | 否 | 只读分页查询历史及每日系统治理运行记录 |
| `get_ai_governance_run` | `http` | `GET /api/v1/admin/ai/runs/{run_id}` | `admin` | 否 | 否 | 只读查询单次治理运行详情与进度统计 |
| `list_ai_governance_run_items` | `http` | `GET /api/v1/admin/ai/runs/{run_id}/items` | `admin` | 否 | 否 | 只读按 `status`/`item_kind` 分页查询治理运行明细 |
| `get_ai_governance_overview` | `http` | `GET /api/v1/admin/ai/governance/overview` | `admin` | 否 | 否 | AI 治理 v4/v5 总览（案件计数、今日 Token/亚分费用、四类署名覆盖率、模型/向量与策略配置） |
| `update_ai_governance_policy` | `http` | `PUT /api/v1/admin/ai/governance/policy` | `admin` | 是 | 否 | 更新自治开关、归属/合并置信阈值、日 Token/费用上限与并发度（`1..48`） |
| `trigger_ai_governance_sweep` | `http` | `POST /api/v1/admin/ai/governance/sweep` | `admin` | 是 | 否 | 返回 `202 Accepted`，重置脏桶并触发全库异步自治巡检 |
| `list_ai_governance_cases` | `http` | `GET /api/v1/admin/ai/governance/cases` | `admin` | 否 | 否 | 分页筛选待判/待补充/已解决治理案件（含成果与候选学者证据包） |
| `decide_ai_governance_case` | `http` | `POST /api/v1/admin/ai/governance/cases/{case_id}/decide` | `admin` | 是 | 否 | 人工裁决案件（`link` / `merge` / `keep_separate` / `defer`）并写决定账本 |
| `list_ai_governance_decisions` | `http` | `GET /api/v1/admin/ai/governance/decisions` | `admin` | 否 | 否 | 分页检索决策流水（支持 `confidence_asc` / `newest`、按决策来源/撤销态过滤及投影同步状态） |
| `undo_ai_governance_decision` | `http` | `POST /api/v1/admin/ai/governance/decisions/{decision_id}/undo` | `admin` | 是 | 否 | 事务级一键撤销历史归属/合并决定（可选 `add_exclusion` 写入排除表，冲突返回 409 `UNDO_CONFLICT`） |
| `list_suggested_contributions` | `http` | `GET /api/v1/portal/suggested-contributions` | `session` | 否 | 否 | 为已绑定门户的科研人员列出最多 100 条 AI 疑似本人署名成果建议 |
| `respond_suggested_contribution` | `http` | `POST /api/v1/portal/suggested-contributions/{case_id}/respond` | `session` | 是 | 否 | 学者本人一键确认（`confirm`→`link`）或拒绝（`reject`）疑似成果建议 |

---

## 3 集成后新增核心演进能力

1. **AI 自主可逆消歧治理引擎 v4/v5（ADR09 / DI33 / AC64–AC65）**：
   - **脏桶租约与并发治理**：通过 `governance_dirty_buckets`（90s 租约、`priority_tier`、失败阈值 `attempts >= 5` 隔离）驱动并发扫描，在 `ai_pool(32)` 上最高支持 48 路并发且无连接饥饿；
   - **分层决策与成本护栏**：Layer 0 零 Token 确定性规则快路径（含中英双语确认汉字名优先提升、污染 ORCID 自动回退与隔离）+ 懒加载 80 作语义向量召回（`semantic_embeddings`）+ 前缀缓存 `N-choose-1` LLM 判定（兼容 `AI_API_URL`/`LLM_API_BASE`、`AI_THINKING_MODE` 及 `AI_GOVERNANCE_MAX_TOKENS` 场景分级）；`ai_usage_daily.cost_nano_cny` 以 `10⁻⁸` 元亚分精度硬拦截日 Token/费用预算超限；
   - **全可逆决策账本**：每次自动或人工归属/合并均落盘 `governance_decisions`、`contribution_history` 与 `governance_decision_effects`；`undo_decision_tx` 可在单事务内无损恢复历史署名、学者状态与排除规则，冲突时返回结构化 `409 UNDO_CONFLICT`；
   - **科研人员门户自确认闭环**：通过 `/portal/suggested-contributions` 将高疑似未决署名推送给已绑定门户的本人确认或拒绝，降低管理员人工复核压力。
2. **海淀多源真实数据供给扩展（DI07 演进）**：新增 `openalex_awards.rs`（OpenAlex 科研项目 API）、`lens.rs`（The Lens 专利 API，支持 `LENS_API_KEY`）、`cie.rs` / `worker_files.rs` / `worker_pdf.rs`（官方公告文件与 PDF 解析）及 OpenAlex 26 个一级学科自动映射，支撑生产库 ~9.3 万条真实学术成果持续供给。
3. **缺词成果标题术语受控补提（ADR13 / DI08 / `kw-v2`）**：`keyword_extract.rs` 与 `backfill-keywords` CLI 对来源未提供关键词的专利、项目、获奖及无词中文论文按确定性术语词典补提高质量主题词，为 `07` 关键词洞察引擎提供结构化输入（来源原生关键词始终优先）。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 批次回执按 `(task_id, batch_seq)` 唯一约束保证重放幂等，禁止同一批次重复生成规范成果或复核单；
  - 外部来源隔离：`source_records` 与规范成果分离存储，所有可见性变更与合并/拆分同事务发布 Outbox 事件；
  - ORCID 唯一约束按 `data_scope` 隔离（迁移 `0009`），模拟集永不污染真实学者档案；
  - 凡写入 `disambiguation_exclusions` 的排除对在后续自动规则或 AI 巡检中永久跳过；
  - `undo_ai_governance_decision` 检测到目标已被后续链路修改时必须回滚并返回 409 `UNDO_CONFLICT`，禁止静默覆盖。
- **实测测试与覆盖率依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-etl`：**216 passed, 0 failed, 141 ignored**（141 项 `#[ignore]` 需 `SHARE_DISPOSABLE_TEST_DB` 临时库或外部 LLM/S3 网关）。
  - `cargo llvm-cov` 实测（默认非忽略测试路径）：核心解析与输入模块已达高覆盖率——`normalize.rs` **100.00%**、`paper.rs` **98.47%**、`worker_pdf.rs` **98.11%**、`scholar_input.rs` **97.83%**、`project.rs` **96.98%**、`registration.rs` **95.06%**、`nsf.rs` **93.62%**、`patent.rs` **92.17%**、`source.rs` **89.83%**、`worker_files.rs` **83.59%**、`worker_api.rs` **81.72%**、`openalex_awards.rs` **80.94%**；含大量 `#[ignore]` DB/AI 用例未运行时的 crate 局部可见文件合计行覆盖率为 59.50%（3,190/5,361），在启用 `SHARE_DISPOSABLE_TEST_DB` 执行完整 DB 测试后可覆盖 `worker`/`ai` 路径。
  - `share-collector --once` 冒烟退出码 0；`cargo clippy --workspace --all-targets -- -D warnings` 0 告警。
