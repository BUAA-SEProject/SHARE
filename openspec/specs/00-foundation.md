# As-Built Spec: `00-foundation`（已冻结验证）

- **冻结日期**：2026-12-01（全量红队与新人走查收口版）
- **基线版本**：Baseline 2.2 / Architecture 1.4 / ADR08
- **状态**：`frozen_verified`（Wave 1 并行开发已全面放行）

## 1 已冻结的共享内核与接口

1. **领域层（`backend/crates/share-domain/`）**：
   - 16 种强类型 `public_id` 包装（`AccountId`、`ScholarId`、`AchievementId`、`OrganizationId`、`ClaimId` 等），禁止跨实体 UUID 混传；
   - 核心枚举（`DataScope`、`AchievementType`、`AchievementStatus`、`ScholarStatus`、`ClaimStatus`、`ControlStatus`、`ControlChannel`、`OutboxConsumer`、`AuditResult`）；
   - **`outbox_events` 常量模块**（冻结全仓 `object_kind`、`event_type` 与优先级常量，见下文 §3.1）；
   - `ErrorResponse`（`#[serde(deny_unknown_fields)]`）与 DI17 `is_valid_idempotency_key`（16–128 可见 ASCII）。
2. **存储与基础设施层（`backend/crates/share-storage/`）**：
   - `AppConfig::from_env()`：集中加载全部运行时配置（PostgreSQL、OpenSearch 双索引名、RustFS/S3 端点/凭据/双私有桶名、SMTP、ORCID、OpenAlex、应用主密钥 `APP_SECRET`、`PUBLIC_BASE_URL`），自定义 `fmt::Debug` 对所有秘密字段脱敏为 `"[REDACTED]"`；`CapabilitiesSnapshot` 按 DI24 严格输出 5 项公开布尔值（`registration`、`claim_email`、`claim_orcid`、`claim_manual`、`maintenance`）；
   - **`derive_csrf_token(&app_secret, raw_cookie_secret)`**：基于 RFC 2104 HMAC-SHA256 确定性派生与当前 `share_session` Cookie 绑定的 CSRF Token；`sessions.csrf_token_hash` 仅存其 SHA-256，`login` 与 `get_session` 均可无状态返回同一明文 Token（浏览器刷新/多标签页不互踢，库内零明文）；
   - `connect_pg_pool`、`ensure_initial_schema`（嵌入 45 表 `0001_initial_schema.sql`）、`PgTx`；
   - `publish_outbox_in_tx`（同事务写 `outbox_events` + 扇出 3 个独立消费者）、`record_audit_in_tx`；
   - `acquire_idempotency` / `complete_idempotency_in_tx`（带严格 `rows_affected == 1` fencing，杜绝超时回收双提交）/ `release_idempotency`（DI17 24 小时作用域、原结果重放、载荷冲突 409、并发等待 ≤5s 返回 `409 OPERATION_IN_PROGRESS` 且 `retryable: true`、2 分钟孤儿 `in_progress` 自动回收）；
   - `lookup_active_session`（实时核查会话双时限与 `accounts.status = 'active'`，并原子滑动刷新 30 分钟空闲窗且受 `absolute_expires_at` 封顶）。
3. **应用内核与 7 个跨模块同事务交接（`backend/crates/share-core/`）**：
   - `AppState`（持有 `pool`、`config` 及已装配的 `tx_services: TxServices`）、`RequestContext`、`ClientIp` + `resolve_client_ip`（由 `into_make_service_with_connect_info::<SocketAddr>()` 注入真实来源 IP）、`AppError`（自动映射 400–503，429 带 `Retry-After`，`OPERATION_IN_PROGRESS` 带 `retryable: true`）；
   - `request_id_and_no_store_middleware`（注入 `X-Request-Id`、`ClientIp`、`Cache-Control: no-store`，并保证错误响应头体 `request_id` 严格一致）；
   - `authenticate_request`、`verify_csrf_header`、`extract_idempotency_key`；
   - `tx_handoffs`：冻结 **7 个**跨模块同事务 trait 与 `TxServices` 注册表，所有业务 crate 仅依赖 `share-core`，零 Cargo 循环依赖：
     1. `CollectionTaskTxWriter`（`02` → `03`：`commit_batch_progress` 含 `lease_token`/拒绝与附属计数增量、`mark_task_succeeded`、`mark_task_failed_or_retrying`）
     2. `ManualSourceTxWriter`（`02` → `06`：`ensure_manual_public_source`）
     3. `ReviewCaseTxWriter`（`06` → `03`：`open_auto_case`）
     4. `BindingTxWriter`（`05` → `06`：`revoke_for_privacy_hide`）
     5. `NotificationTxWriter`（`08` → `05`/`06`：`enqueue_in_app_and_email`）
     6. `ClassificationTxWriter`（`03` → `06`：`apply_reclassification`）
     7. `AchievementLineageTxWriter`（`03` → `06`：`merge_sources_and_relations`、`split_sources_and_relations`）
4. **运行入口、后台进程与前端底座**：
   - `backend/crates/share-mod-*/src/lib.rs` 全部导出 `pub fn router() -> Router<AppState>`（不含 `/api/v1` 前缀，路径参数采用 Axum 0.8 `{param}`）；`GET /api/v1/capabilities` 由 `share-mod-auth` 唯一注册；
   - `backend/apps/share-api` 装配全部 7 个写入器、8 个模块子路由与 `ConnectInfo<SocketAddr>`；
   - `backend/apps/share-collector` 与 `backend/apps/share-projector` 装配 `TxServices` 并独立调用各模块 `run_*_tick`（常驻模式各子项故障隔离，`--once` 单轮模式传播错误并以非零退出码失败）；
   - `frontend/package.json` 已预装 `echarts@^5.6.0`；`frontend/src/api/client.ts` 提供 `apiClient`、`uploadImportFile`（`File -> FormData`）与 `startOrcidNavigation`（ORCID 302 顶层跳转）；`frontend/src/router/index.ts` 已预挂载 `publicRoutes` 与 `consoleRoutes`。

## 2 冻结验证证据

- PostgreSQL 17 空库迁移（45 表）+ `verify_schema_v2.sql` 约束正反例通过；
- RustFS（`rustfs/rustfs:latest`）真机容器启动 + `make init-storage`（`infra/rustfs/init-buckets.py` AWS SigV4 创建双私有桶 `share-raw-sources`/`share-claim-proofs`）通过；
- `backend/apps/share-api/tests/foundation_freeze.rs` 全部 7 项测试真机通过（自动加载 `.env`）：`AppConfig` 密钥脱敏与 `derive_csrf_token` 确定性、`/health` 与 `/capabilities` 5 布尔字段、错误头体 `request_id` 与 429/409 `retryable`、真实 TCP `ConnectInfo` 客户端 IP、Outbox+审计同事务回滚与提交、24 小时幂等重放/回滚释放/超时回收 fencing 防双提交、`lookup_active_session` 滑动续期；
- `share-collector` / `share-projector` 故障隔离单测与 `--once` 真机退出码 0；
- OpenSearch 2.18 真机 `verify-search-v2.py` 全部场景通过；
- `cargo clippy --workspace --all-targets -- -D warnings` 0 告警，`frontend` `npm run gen:api && npm run type-check && npm run build` 0 报错且零漂移。

## 3 冻结的跨模块对接契约（防 M1 联调撞车）

### 3.1 Outbox 事件字典（统一引用 `share_domain::outbox_events`）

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

### 3.2 `08-audit-ops` → `03-etl-pipeline` 三层数据集交换契约

- **真实 487 条归档种子路径**：[`docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl`](../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl)（共 487 行：`award` 287、`patent` 125 含 64 条缺申请号待关联专利、`project` 40、`paper` 35）。
- **统一 JSONL 单行信封**：每行必须是合法 JSON 对象，至少包含 `kind`（`paper | patent | project | award`）、`source`、`source_record_id`、`source_url`、`title`、`source_fields`（对象），可选 `data_scope`（默认 `real`；模拟集显式标注 `simulated`）、`authors` / `persons`、`organizations_raw`、`application_number_raw`、`project_code`、`award_year` 等。
- **1 万 / 100 万生成目录与清单**：`cargo run -p share-mod-ops --bin gen-dataset` 默认输出至 `data/generated/<dataset-name>/records.jsonl` 与同目录 `dataset_manifest.json`（含 `dataset_name`、`data_scope`、`counts_by_kind`、`sha256`、`generated_at`），`03` 统一通过 ETL 管道读取入库。

### 3.3 前后端共享路由表（后端邮件/302 跳转与 `09`/`10` 路由唯一口径）

| 路由路径 | 所属模块 | 用途（跨模块跳转约定） |
| --- | --- | --- |
| `/` | `09-web-public` | 公开首页与成果/学者双模式检索 |
| `/works/:id` | `09-web-public` | 四类成果详情页（含 `merged`/`split` 重定向提示） |
| `/scholars/:id` | `09-web-public` | 学者门户页（“认领此门户”跳 `/console/claims/new?scholar_id=:id`） |
| `/stats` | `09-web-public` | ECharts 机构排名 / 领域分布 / 热词趋势仪表盘 |
| `/coauthor` | `09-web-public` | 交互式合作网络与最短路径 + 逐边论文证据 |
| `/console/login` | `10-web-console` | 登录页 |
| `/console/register` | `10-web-console` | 注册页 |
| `/console/activate` | `10-web-console` | 接收 `01` 激活邮件链接（`?token=...`） |
| `/console/reset-password` | `10-web-console` | 接收 `01` 找回密码邮件链接（`?token=...`） |
| `/console/claims/new` | `10-web-console` | 发起门户认领（支持 `?scholar_id=...` 预填） |
| `/console/claims/:claim_id` | `10-web-console` | 认领详情与 `05` ORCID 302 回调结果页（`?orcid=completed`） |
| `/console/portal` | `10-web-console` | 个人已绑定门户维护 |
| `/console/submissions` | `10-web-console` | 个人补录/更正/通知与隐私异议 |
| `/console/admin/*` | `10-web-console` | 管理员来源、导入、任务、认领审核、复核、治理、审计与死信后台 |

## 4 单模块集成测试标准写法（避免触发 `TxServices::unimplemented()`）

在单个 `share-mod-*` crate 的 `tests/` 中，不可依赖 `share-api`（防循环依赖），统一按以下最小模板构造本地测试 Router 与 mock `TxServices`：

```rust
let mut tx_services = share_core::tx_handoffs::TxServices::unimplemented();
tx_services.notification = Arc::new(MockNotificationWriter::default()); // 按需替换被调用的跨模块 writer
let state = share_core::AppState::with_tx_services(pool, test_cfg, tx_services);
let app = axum::Router::new()
    .nest("/api/v1", router())
    .layer(axum::middleware::from_fn(share_core::request_id_and_no_store_middleware))
    .with_state(state);
```

- **跨模块 AC 分工**：单模块测试通过 SQL seed 前置行 + mock `TxWriter` 断言调用参数；端到端跨模块 AC（如 `AC02`、`AC57`、`AC59`）在 M1 合入后由 `backend/apps/share-api/tests/` 统一补齐联调集成测试。
