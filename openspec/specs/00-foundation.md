# As-Built Spec: `00-foundation` — 公共底座与共享内核

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0（ADR01–ADR13）/ OpenAPI 3.0.0（138 逻辑操作 = 135 HTTP + 3 `internal_only`）/ Schema v2.20（20 份迁移、69 张物理基表）
- **状态**：`as_built_verified`（生产环境 `https://share.ubaa.top` 已运行）
- **历史任务包**：[`openspec/changes/archive/00-foundation/`](../changes/archive/00-foundation/proposal.md)

---

## 1 模块物理边界

### 1.1 代码目录与核心组件
- **共享内核 crates**：
  - `backend/crates/share-domain/`（`src/lib.rs`）：16 种强类型 `public_id` 包装、核心业务枚举、`outbox_events` 冻结常量、`ErrorResponse`、`is_valid_idempotency_key`（零框架/零驱动依赖）。
  - `backend/crates/share-storage/`（`src/lib.rs`、`tests/housekeeping.rs`）：`AppConfig`（凭据脱敏 `Debug`）、`CapabilitiesSnapshot`、`connect_pg_pool` / `connect_pg_pool_with_timeout`（会话级 `SET jit = off` + 可选 `statement_timeout`）、`ensure_initial_schema`（嵌入全部 `0001`–`0020` 迁移）、`derive_csrf_token`（HMAC-SHA256）、`publish_outbox_in_tx` / `publish_outbox_batch_in_tx`、`record_audit_in_tx`、24 小时幂等抢占/完成/释放（含 `rows_affected == 1` fencing）、`lookup_active_session`（5 分钟节流滑动续期）、`run_housekeeping_tick`。
  - `backend/crates/share-core/`（`src/lib.rs`、`src/tx_handoffs.rs`）：`AppState`、`RequestContext`、`ClientIp` + `resolve_client_ip`、`AppError`（400–503 映射、429 `Retry-After`、409 `retryable`）、`request_id_and_no_store_middleware`、`authenticate_request`、`verify_csrf_header`、`extract_idempotency_key`、7 个跨模块同事务交接 trait 与 `TxServices`。
- **3 个后端运行进程**：
  - `backend/apps/share-api/`（`src/lib.rs`、`src/main.rs`、`tests/foundation_freeze.rs`）：装配 7 个 `TxServices`、8 个业务模块子路由、`/api/v1/health` 探针、`request_timeout_middleware`（`API_REQUEST_TIMEOUT_SECS`，默认 60s）、`request_id_and_no_store_middleware`、`ConnectInfo<SocketAddr>`、启动异步缓存预热（`/api/v1/collaboration/teams` 与 `/api/v1/collaboration/overview`）。
  - `backend/apps/share-collector/`（`src/main.rs`）：双连接池隔离架构（`etl_pool(8)` 负责 `02` 调度 + `03` ETL 批次；`ai_pool(32)` 负责 `03` AI 自主治理 v5 循环），支持 `--once`、`--ai-once` 及 `SIGTERM`/`SIGINT` 优雅停机主动释租。
  - `backend/apps/share-projector/`（`src/main.rs`）：16 连接池 + 6 个并发后台协程（`team_atlas_worker`、`housekeeping_worker`、`search_projector`、`stats_projector` 含 `STATS_COALESCE_MS` 下架抢占感知合并、`claim_maintenance`、`notifier`），支持 `--once` 单轮验收模式。
- **前端公共底座**：
  - `frontend/package.json`（Vue 3.5 + TypeScript 5.7 + Vite 6 + Tailwind CSS v4 + Pinia 3 + Reka UI + `openapi-fetch` + `openapi-typescript` + ECharts 5.6 + Sigma.js v3 + Graphology 生态）。
  - `frontend/src/api/`（`client.ts` 内存态 CSRF 捕获回传、`uploadImportFile`、`startOrcidNavigation`、`generated/schema.d.ts`）。
  - `frontend/src/router/index.ts`（`createWebHistory()`，合并 `publicRoutes` 与 `consoleRoutes`）。
  - `frontend/src/shared/`（`scope.ts` 锁死 `dataScope = 'real'` 与 `shared/ui/*` 公共组件）。

### 1.2 独占基础设施表与 69 表全局 Schema v2.20
- **底座托管 4 张共享基础表**（所有模块均须经 `share-storage` 辅助函数写入）：`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`。
- **PostgreSQL 17 全部 20 份迁移（`infra/postgres/migrations/0001`–`0020`，共 69 张物理基表、247 个索引）**：

| 迁移文件 | 新增表数 | 关键结构演进摘要 |
| --- | ---: | --- |
| [`0001_initial_schema.sql`](../../infra/postgres/migrations/0001_initial_schema.sql) | 45 | 初始 Schema v2 全域基表（账号/采集/ETL/认领/治理/统计/通知/基础表） |
| [`0002_scale_and_governance_indexes.sql`](../../infra/postgres/migrations/0002_scale_and_governance_indexes.sql) | 0 | 来源记录、复核单、年度经费、署名机构、学者映射、奖项与 Outbox 查询索引 |
| [`0003_perf_scale_indexes.sql`](../../infra/postgres/migrations/0003_perf_scale_indexes.sql) | 0 | Outbox 未成功投递状态与可用时间部分索引 |
| [`0004_coauthor_edge_indexes.sql`](../../infra/postgres/migrations/0004_coauthor_edge_indexes.sql) | 0 | 合著边两端点按 `data_scope` 查询索引 |
| [`0005_disambiguation_and_cleanup.sql`](../../infra/postgres/migrations/0005_disambiguation_and_cleanup.sql) | 1 | `disambiguation_exclusions`、姓名召回索引与历史无效复核单清理 |
| [`0006_ai_governance.sql`](../../infra/postgres/migrations/0006_ai_governance.sql) | 2 | `ai_governance_runs`、`ai_governance_items` 及拉丁姓名倒置召回函数 `share_sorted_latin_tokens` |
| [`0007_ai_governance_v4.sql`](../../infra/postgres/migrations/0007_ai_governance_v4.sql) | 13 | `governance_decisions`、`contribution_history`、`governance_decision_effects`、`scholar_name_keys`、`scholar_org_memberships`、`governance_dirty_buckets`、`governance_cases`、`governance_case_members`、`semantic_embeddings`、`ai_governance_policy`、`ai_usage_daily`、`coauthor_large_paper_authors`、`organization_relations` |
| [`0008_ai_cost_precision.sql`](../../infra/postgres/migrations/0008_ai_cost_precision.sql) | 0 | `ai_usage_daily.cost_nano_cny bigint`（`10⁻⁸` 元亚分计费精度） |
| [`0009_ai_governance_v5.sql`](../../infra/postgres/migrations/0009_ai_governance_v5.sql) | 0 | 规范姓名键、脏桶优先级/重试列、按 `data_scope` 隔离 ORCID 唯一性 |
| [`0010_collection_estimated_total.sql`](../../infra/postgres/migrations/0010_collection_estimated_total.sql) | 0 | `collection_tasks.estimated_total` 非负预估记录数列与回填 |
| [`0011_coauthor_overview_perf_indexes.sql`](../../infra/postgres/migrations/0011_coauthor_overview_perf_indexes.sql) | 0 | 可见性收紧事件与已确认署名合作概览索引 |
| [`0012_coauthor_team_atlas.sql`](../../infra/postgres/migrations/0012_coauthor_team_atlas.sql) | 2 | `coauthor_team_atlas`、`coauthor_team_members` 离线团队星图与成员反查表 |
| [`0013_perf_boost_indexes.sql`](../../infra/postgres/migrations/0013_perf_boost_indexes.sql) | 0 | 学者映射、姓名匹配、脏桶领取/租约与案件成员索引 |
| [`0014_wave0_autovacuum_and_housekeeping.sql`](../../infra/postgres/migrations/0014_wave0_autovacuum_and_housekeeping.sql) | 0 | 高频更新表激进 autovacuum 与幂等/Outbox/统计元数据自洁索引 |
| [`0015_wave1_perf_core.sql`](../../infra/postgres/migrations/0015_wave1_perf_core.sql) | 3 | `pg_trgm`、硬下架索引、`coauthor_teams`、`stat_yearly_totals`、`achievement_field_owners`、`core_payload` |
| [`0016_wave2_scale_and_cleanup.sql`](../../infra/postgres/migrations/0016_wave2_scale_and_cleanup.sql) | 0 | 清理 5 个冗余二级索引，增补排除/争议/治理决定过滤索引 |
| [`0017_wave3_perf_polish.sql`](../../infra/postgres/migrations/0017_wave3_perf_polish.sql) | 0 | 已发布成果范围/类型/年份分区索引与公开真实学者集合索引 |
| [`0018_wave3_round2_perf.sql`](../../infra/postgres/migrations/0018_wave3_round2_perf.sql) | 0 | `coauthor_team_atlas.overview_seeds` 与 5 类审批待办部分索引 |
| [`0019_wave3_r3_perf.sql`](../../infra/postgres/migrations/0019_wave3_r3_perf.sql) | 0 | AI/规则自动决定当日计数部分索引 |
| [`0020_keyword_insights_and_org_topic_stats.sql`](../../infra/postgres/migrations/0020_keyword_insights_and_org_topic_stats.sql) | 3 | `stat_keyword_org_yearly`、`stat_keyword_topic_yearly`、`stat_keyword_dimension_totals` 及 `coauthor_team_atlas.total_edges` |

### 1.3 冻结的 7 个跨模块同事务 trait（`share_core::tx_handoffs::TxServices`）

| 序号 | Trait 名称 | 方法签名要点 | 表所有者 | 调用方 |
| ---: | --- | --- | --- | --- |
| 1 | `CollectionTaskTxWriter` | `commit_batch_progress`、`mark_task_succeeded`、`mark_task_failed_or_retrying` | `02-collection-control` | `03-etl-pipeline` |
| 2 | `ManualSourceTxWriter` | `ensure_manual_public_source` | `02-collection-control` | `06-governance-taxonomy` |
| 3 | `ReviewCaseTxWriter` | `open_auto_case` | `06-governance-taxonomy` | `03-etl-pipeline` |
| 4 | `BindingTxWriter` | `revoke_for_privacy_hide` | `05-portal-claim` | `06-governance-taxonomy` |
| 5 | `NotificationTxWriter` | `enqueue_in_app_and_email` | `08-audit-ops` | `05-portal-claim`、`06-governance-taxonomy` |
| 6 | `ClassificationTxWriter` | `apply_reclassification`、`apply_reclassification_for_mapping` | `03-etl-pipeline` | `06-governance-taxonomy` |
| 7 | `AchievementLineageTxWriter` | `merge_sources_and_relations`、`split_sources_and_relations` | `03-etl-pipeline` | `06-governance-taxonomy` |

---

## 2 跨模块共享契约与操作归属总览

本模块不独占业务操作；全局 **138 项逻辑操作（135 HTTP + 3 `internal_only`）** 按模块归属如下（`GET /api/v1/health` 挂载在 `share-api` 入口并归口 `08-audit-ops`；`GET /api/v1/capabilities` 由 `01-auth-sessions` 唯一注册）：
- `01-auth-sessions`：15（13 HTTP + 2 `internal_only`：`set_admin_role`、`expire_pending_accounts`）
- `02-collection-control`：12（12 HTTP）
- `03-etl-pipeline`：19（19 HTTP；后台批处理由 `share-collector` 调用 `run_batch_worker_tick` 执行）
- `04-search-projection`：5（5 HTTP）
- `05-portal-claim`：20（20 HTTP）
- `06-governance-taxonomy`：44（44 HTTP）
- `07-stats-coauthor`：13（13 HTTP）
- `08-audit-ops`：10（9 HTTP + 1 `internal_only`：`generate_benchmark_dataset`）

### 2.1 Outbox 事件字典（`share_domain::outbox_events`）

| `object_kind` | `event_type` | `priority` | 消费者 | 最小 `payload` 字段 |
| --- | --- | ---: | --- | --- |
| `achievement` | `ACHIEVEMENT_UPSERTED` | `10` | `search_projector`, `stats_projector` | `{"data_scope","achievement_type","statistical_year"}` |
| `achievement` | `ACHIEVEMENT_HIDDEN` | `1` | `search_projector`, `stats_projector` | `{"data_scope","affected_years","affected_org_ids","affected_topic_ids"}` |
| `achievement` | `ACHIEVEMENT_MERGED` | `1` | `search_projector`, `stats_projector` | `{"survivor_id","absorbed_ids"}` |
| `achievement` | `ACHIEVEMENT_SPLIT` | `1` | `search_projector`, `stats_projector` | `{"original_id","replacement_ids"}` |
| `scholar` | `SCHOLAR_UPSERTED` | `10` | `search_projector`, `stats_projector` | `{"data_scope","claim_state"}` |
| `scholar` | `SCHOLAR_HIDDEN` | `1` | `search_projector`, `stats_projector` | `{"data_scope"}` |
| `scholar` | `SCHOLAR_MERGED` | `1` | `search_projector`, `stats_projector` | `{"survivor_id","absorbed_ids"}` |
| `notification` | `NOTIFICATION_CREATED` | `10` | `notifier` | `{"notification_id","delivery_attempt_id","template_code"}` |

### 2.2 `08-audit-ops` → `03-etl-pipeline` 分层数据集交换契约
- **真实 487 条归档种子**：[`docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl`](../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl)（`award` 287、`patent` 125 含 64 条待关联、`project` 40、`paper` 35）。
- **1 万 / 100 万基准集生成**：`cargo run -p share-mod-ops --bin gen-dataset` 输出 `data/generated/<dataset-name>/{records.jsonl,dataset_manifest.json}`，通过 `share-mod-collection --bin enqueue-dataset` 入队并由 `03` ETL 管道入库。

### 2.3 前后端共享路由表（后端邮件/302 跳转与 `09`/`10` 路由唯一口径）

| 路由路径 | 所属模块 | 用途 |
| --- | --- | --- |
| `/`、`/works/:id`、`/scholars/:id`、`/stats`、`/coauthor` | `09-web-public` | 公开站首页/检索、成果详情、学者门户、统计与热词洞察、合作网络工作台 |
| `/console`、`/console/{login,register,activate,reset-password,change-password}` | `10-web-console` | 工作台首页与认证全流程（含 `01` 激活/重置链接回调） |
| `/console/claims`、`/console/claims/new`、`/console/claims/:claim_id`、`/console/portal`、`/console/submissions` | `10-web-console` | 门户认领（含 `05` ORCID 302 回调）、个人门户维护、补录/更正/通知/免登隐私异议 |
| `/console/admin/{overview,collection,inbox,ai-governance,users,catalog}` | `10-web-console` | 重构后的 6 个管理员工作区（另保留 11 条向后兼容重定向路由） |

---

## 3 集成后新增核心演进能力

1. **`ensure_initial_schema` 咨询锁全增量自愈（0001–0020）**：在 `pg_advisory_lock(7391002)` 内对空库按序应用全部 20 份迁移，对存量库按表/列/索引特征幂等补齐 `0008`–`0020`，并配合 `SET jit = off` 消除多分支统计 SQL 的 LLVM 编译冷毛刺。
2. **`run_housekeeping_tick` 周期无界表自洁（Wave 0 / DI36）**：每 `HOUSEKEEPING_INTERVAL_SECS`（默认 900s、首次延迟 60s）按 `5,000` 行/批滚动清理过期 `sessions`、`auth_tokens`、`orcid_oauth_states`、`claim_email_challenges`、`idempotency_records`、3 天前成功投递的 `outbox_consumer_deliveries`、7 天前非高优已完成的 `outbox_events` 与 `stats:event:*` 元数据；**永不删除 `priority = 1` 下架事件**以保障 `visibility_version` 单调不回退。
3. **`share-collector` 双连接池与 `SIGTERM` 优雅释租（ADR09 / DI33）**：采集与 ETL 独占 `etl_pool(8)`，AI 治理独占 `ai_pool(32)`（最高 48 逻辑并发），彻底杜绝连接互相饿死；收到 `SIGTERM`/`SIGINT` 后调用 `request_ai_governance_shutdown()`，等待 3s 收尾并调用 `release_owned_ai_governance_leases()` 立即归还脏桶租约，消除重启冷等。
4. **`share-projector` 6 协程并发与下架抢占感知合并（ADR10 / ADR11）**：独立调度 `team_atlas_worker`（`TEAM_ATLAS_INTERVAL_SECS=900`）、`housekeeping_worker`、`search_projector`、`stats_projector`（支持 `STATS_COALESCE_MS=30000` 批合并，期间每秒轮询 `has_urgent_takedown_pending` 遇下架事件立即打断等待）、`claim_maintenance`（每 30s）与 `notifier`。
5. **`share-api` 稳定性与读链路优化（ADR11）**：`DB_MAX_CONNECTIONS`（默认 32，范围 `4..128`）、`DB_STATEMENT_TIMEOUT_MS`（默认 30,000ms）、`API_REQUEST_TIMEOUT_SECS`（默认 60s，超时返回 503 `REQUEST_TIMEOUT`）、`lookup_active_session` 5 分钟节流零写锁滑动续期、`VerifiedContactMailer` 异步 `tokio::spawn` 发送隐私撤回邮件防 SMTP 拖垮线程池、启动 200ms 后异步预热 `/collaboration/teams` 与 `/collaboration/overview`。
6. **生产混合部署架构（ADR12 / DI36）**：生产节点 `https://share.ubaa.top` 采用宿主机 Nginx + `systemd` 托管 3 个原生 Rust Release 守护进程 + Docker 运行 PG 17 / OpenSearch 2.18 / RustFS / Mailpit，由 `.github/workflows/deploy.yml` 与 `scripts/deploy/server_apply.sh` 执行停 worker 幂等迁移与 `.rollback/` 原子切换。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 所有外部请求结构体强制 `#[serde(deny_unknown_fields)]`；对外标识一律小写 `public_id uuid`；
  - `AppConfig::Debug` 严格脱敏所有密钥/连接串为 `"[REDACTED]"`；`sessions.csrf_token_hash` 仅存 SHA-256，不存明文；
  - 24 小时幂等记录以 `complete_idempotency_in_tx` 的 `rows_affected == 1` fencing 杜绝超时回收双提交；
  - `run_housekeeping_tick` 永不删除 `priority = 1` 下架事件。
- **实测验证依据（2026-12-26，`main @ fdae130`）**：
  - 新空库全量执行 `0001`–`0020`（69 表）+ `verify_schema_v2.sql`：**PASSED**；
  - `cargo clippy --workspace --all-targets -- -D warnings`：**PASSED（0 告警）**；
  - 底座测试套件全部通过（0 failed / 0 ignored）：
    - `share-domain`：`3 passed`
    - `share-core`：`2 passed`
    - `share-storage`：`2 passed`（含 `tests/housekeeping.rs`）；`cargo llvm-cov` 实测行覆盖率 **91.36%**（867/949）
    - `share-api`：`7 passed`（`tests/foundation_freeze.rs`）
    - `share-collector`：`1 passed` + `share-collector --once` 退出码 0
    - `share-projector`：`2 passed` + `share-projector --once` 退出码 0
  - 全工作区基线测试总计：**586 passed, 0 failed, 171 ignored**（`ignored` 均为需独立 DB/外部网关环境的标注用例），默认非忽略路径工作区整体行覆盖率 **57.39%**（28,730/50,065）。
