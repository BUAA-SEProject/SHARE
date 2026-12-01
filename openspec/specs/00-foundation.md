# As-Built Spec: `00-foundation`（已冻结验证）

- **冻结日期**：2026-12-01（定向收口复核版）
- **基线版本**：Baseline 2.2 / Architecture 1.4 / ADR08
- **状态**：`frozen_verified`（Wave 1 并行开发已解除阻塞）

## 1 已冻结的共享内核与接口

1. **领域层（`backend/crates/share-domain/`）**：
   - 16 种强类型 `public_id` 包装（`AccountId`、`ScholarId`、`AchievementId`、`OrganizationId`、`ClaimId` 等），禁止跨实体 UUID 混传；
   - 核心枚举（`DataScope`、`AchievementType`、`AchievementStatus`、`ScholarStatus`、`ClaimStatus`、`ControlStatus`、`ControlChannel`、`OutboxConsumer`、`AuditResult`）；
   - `ErrorResponse`（`#[serde(deny_unknown_fields)]`）与 DI17 `is_valid_idempotency_key`（16–128 可见 ASCII）。
2. **存储与基础设施层（`backend/crates/share-storage/`）**：
   - `AppConfig::from_env()` 与公开能力 DTO `CapabilitiesSnapshot`（按 DI24 校验邮箱 `SMTP_HOST/PORT/FROM/PUBLIC_BASE_URL`、非本地环境的 TLS/秘密引用及 ORCID `CLIENT_ID/SECRET/REDIRECT_URI/ENV`，严格输出 `responses.json#Capabilities` 5 项布尔值：`registration`、`claim_email`、`claim_orcid`、`claim_manual`、`maintenance`，不回显任何凭据或内部密钥状态）；
   - `connect_pg_pool`、`ensure_initial_schema`（嵌入 `infra/postgres/migrations/0001_initial_schema.sql`，45 张表）、`PgTx`；
   - `publish_outbox_in_tx`（同事务写 `outbox_events` + 扇出 3 个独立消费者）、`record_audit_in_tx`；
   - `acquire_idempotency` / `complete_idempotency_in_tx` / `release_idempotency`（DI17 24 小时作用域、原结果重放、载荷冲突 409、并发等待 ≤5s 返回 `409 OPERATION_IN_PROGRESS` 且 `retryable: true`、支持业务回滚显式释放与 2 分钟过期孤儿 `in_progress` 自动回收）；
   - `lookup_active_session`（按 `share_session` Cookie SHA-256 实时核查 PostgreSQL 会话双时限与 `accounts.status = 'active'`，并在有效活动时原子刷新 `last_seen_at` 与 30 分钟空闲滑窗，且严格不超过 `absolute_expires_at`）。
3. **应用内核与跨模块同事务交接（`backend/crates/share-core/`）**：
   - `AppState`（持有 `pool`、`config` 及已装配的 `tx_services: TxServices`）、`RequestContext`、`ClientIp` + `resolve_client_ip`（由正式入口 `into_make_service_with_connect_info::<SocketAddr>()` 注入真实来源 IP 供 DI02 限流计数）、`AppError`（自动映射 400/401/403/404/409/410/413/422/429/503，429 自动附带 `Retry-After` 响应头，`OPERATION_IN_PROGRESS` 返回 `retryable: true`）；
   - `request_id_and_no_store_middleware`（自动注入 `X-Request-Id`、`ClientIp` 与 `Cache-Control: no-store`，并把真实 `request_id` 同步写入 `AppError` JSON 正文保证头体一致，脱敏日志）；
   - `authenticate_request`、`verify_csrf_header`、`extract_idempotency_key`；
   - `tx_handoffs`：冻结 7 个跨模块同事务 trait 与 `TxServices` 注册表（`CollectionTaskTxWriter`、`ManualSourceTxWriter`、`ReviewCaseTxWriter`、`BindingTxWriter`、`NotificationTxWriter`、`ClassificationTxWriter`、`AchievementLineageTxWriter`），所有业务 crate 仅依赖 `share-core`，零 Cargo 循环依赖。
4. **运行入口、后台进程与前端底座**：
   - `backend/crates/share-mod-*/src/lib.rs` 全部导出 `pub fn router() -> Router<AppState>`；其中 `GET /api/v1/capabilities` 由 `share-mod-auth` 唯一注册（宿主不重复挂载）；
   - `backend/apps/share-api` 通过 `build_app_state` 一次性装配全部 7 个模块写入器与 8 个模块子路由，并通过 `into_make_service_with_connect_info::<SocketAddr>()` 注入来源 IP；
   - `backend/apps/share-collector` 与 `backend/apps/share-projector` 已装配 `TxServices` 并轮询调用对应模块 tick（`--once` 单轮模式传播错误并以非零退出码失败，常驻模式记录日志并支持优雅停机）；
   - `frontend/package.json` 已预装 `echarts@^5.6.0` 并锁定 `package-lock.json`；
   - `frontend/src/api/client.ts` 已封装强类型 `apiClient`（`credentials: 'include'` + 自动捕获/附带 `X-CSRF-Token` + `generateIdempotencyKey()`）、`uploadImportFile`（真实 `File` → `FormData` multipart 上传）及 `startOrcidNavigation`（ORCID 302 浏览器顶层导航）；
   - `frontend/src/router/index.ts` 已预挂载 `publicRoutes` 与 `consoleRoutes`。

## 2 冻结验证证据

- PostgreSQL 17 真机空库迁移（45 表）+ `verify_schema_v2.sql` 约束正反例通过；
- `backend/apps/share-api/tests/foundation_freeze.rs` 全部 5 项集成测试真机通过：
  1. `/api/v1/health` 与 `share-mod-auth` 独占的 `/api/v1/capabilities` 精确 5 布尔字段及头检查；
  2. `AppError` 错误响应头体 `request_id` 严格一致与 `429 Retry-After` 响应头；
  3. Outbox + `audit_logs` 同事务回滚（双表 0 残留）与提交（3 消费者投递 + 1 审计入库）；
  4. 24 小时幂等重放、载荷冲突 409 与业务回滚释放 `release_idempotency` 后重试成功；
  5. `lookup_active_session` 有效活动滑动刷新 30 分钟空闲窗且受绝对期限封顶；
- `cargo run -p share-collector -- --once` 与 `cargo run -p share-projector -- --once` 真机单轮启动退出码 0；
- OpenSearch 2.18 真机 `verify-search-v2.py` 全部场景（含英文句点/连字符切词及 ORCID 压过精确姓名/别名同查询排序）通过；
- `cargo clippy --workspace --all-targets -- -D warnings` 0 告警通过；
- `frontend` `npm run gen:api && npm run type-check && npm run build` 0 报错且无类型漂移；
- CI 门禁 [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) 已配置。
