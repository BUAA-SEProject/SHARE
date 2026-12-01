# As-Built Spec: `00-foundation`（已冻结验证）

- **冻结日期**：2026-12-01
- **基线版本**：Baseline 2.2 / Architecture 1.4 / ADR08
- **状态**：`frozen_verified`（Wave 1 并行开发已解除阻塞）

## 1 已冻结的共享内核与接口

1. **领域层（`backend/crates/share-domain/`）**：
   - 16 种强类型 `public_id` 包装（`AccountId`、`ScholarId`、`AchievementId`、`OrganizationId`、`ClaimId` 等），禁止跨实体 UUID 混传；
   - 核心枚举（`DataScope`、`AchievementType`、`AchievementStatus`、`ScholarStatus`、`ClaimStatus`、`ControlStatus`、`ControlChannel`、`OutboxConsumer`、`AuditResult`）；
   - `ErrorResponse`（`#[serde(deny_unknown_fields)]`）与 DI17 `is_valid_idempotency_key`（16–128 可见 ASCII）。
2. **存储与基础设施层（`backend/crates/share-storage/`）**：
   - `AppConfig::from_env()` 与 `CapabilitiesSnapshot`（不回显任何凭据，满足 DI24）；
   - `connect_pg_pool`、`ensure_initial_schema`（嵌入 `infra/postgres/migrations/0001_initial_schema.sql`，45 张表）、`PgTx`；
   - `publish_outbox_in_tx`（同事务写 `outbox_events` + 扇出 3 个独立消费者）、`record_audit_in_tx`；
   - `acquire_idempotency` / `complete_idempotency_in_tx`（DI17 24 小时作用域、原结果重放、载荷冲突 409、并发等待 ≤5s）；
   - `lookup_active_session`（按 `share_session` Cookie SHA-256 实时核查 PostgreSQL 会话双时限与 `accounts.status = 'active'`）。
3. **应用内核与跨模块同事务交接（`backend/crates/share-core/`）**：
   - `AppState`、`RequestContext`、`AppError`（自动映射 400/401/403/404/409/410/413/422/429/503）；
   - `request_id_and_no_store_middleware`（自动注入 `X-Request-Id` 与 `Cache-Control: no-store`，脱敏日志）；
   - `authenticate_request`、`verify_csrf_header`、`extract_idempotency_key`；
   - `tx_handoffs`：冻结 5 组跨模块同事务 trait（`CollectionTaskTxWriter` + `ManualSourceTxWriter`、`ReviewCaseTxWriter`、`BindingTxWriter`、`NotificationTxWriter`、`ClassificationTxWriter`）。
4. **运行入口与路由挂载点**：
   - `backend/crates/share-mod-*/src/lib.rs` 全部导出 `pub fn router() -> Router<AppState>`；
   - `backend/apps/share-api` 预挂载 `/api/v1/health`、`/api/v1/capabilities` 及全部 8 个模块子路由；
   - `backend/apps/share-collector` 与 `backend/apps/share-projector` 已完成异步启动与数据库连接骨架；
   - `frontend/src/api/client.ts` 已封装强类型 `openapi-fetch` 客户端（`credentials: 'include'` + 自动捕获/附带 `X-CSRF-Token` + `generateIdempotencyKey()`）；
   - `frontend/src/router/index.ts` 已预挂载 `publicRoutes` 与 `consoleRoutes`。

## 2 冻结验证证据

- PostgreSQL 17 真机空库迁移（45 表）+ `verify_schema_v2.sql` 约束正反例通过；
- `backend/apps/share-api/tests/foundation_freeze.rs` 真机通过：中间件头注入、可回滚/可提交 Outbox+审计事务、24 小时幂等重放与冲突检测；
- OpenSearch 2.18 真机 `verify-search-v2.py` 5 项场景通过；
- `cargo clippy --workspace --all-targets -- -D warnings` 0 告警通过；
- `frontend` `npm run gen:api && npm run type-check && npm run build` 0 报错通过；
- CI 门禁 [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) 已配置。
