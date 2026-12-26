# Change Proposal: `00-foundation` — 公共底座与共享内核（波次 0 冻结门槛）

- **所属波次**：`wave0`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`公共底座/前端`；DI：`公共底座/前端`
- **涉及验收场景**：`底座/前端集成验收`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/Cargo.toml`
- `backend/crates/share-domain/`
- `backend/crates/share-core/`
- `backend/crates/share-storage/`
- `backend/apps/share-api/`
- `backend/apps/share-collector/`
- `backend/apps/share-projector/`
- `frontend/package.json`
- `frontend/src/api/`
- `frontend/src/router/index.ts`
- `frontend/src/shared/`
- `infra/postgres/migrations/0001_initial_schema.sql`

**允许写入的数据存储对象**：
- `idempotency_records`
- `audit_logs`
- `outbox_events`
- `outbox_consumer_deliveries`

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 在 `share-core` 定义 7 个跨模块同事务写入 trait（均接收 `&mut PgTransaction`）并装配为 `TxServices`，确保表所有权仍归单一模块且多表变更严格原子：
- 1. `CollectionTaskTxWriter::commit_batch_progress`（表所有者 `02`，调用方 `03`）
- 2. `ManualSourceTxWriter::ensure_manual_public_source`（表所有者 `02`，调用方 `06`）
- 3. `ReviewCaseTxWriter::open_auto_case`（表所有者 `06`，调用方 `03`）
- 4. `BindingTxWriter::revoke_for_privacy_hide`（表所有者 `05`，调用方 `06`）
- 5. `NotificationTxWriter::enqueue_in_app_and_email`（表所有者 `08`，调用方 `05`/`06`）
- 6. `ClassificationTxWriter::apply_reclassification`（表所有者 `03`，调用方 `06`）
- 7. `AchievementLineageTxWriter::{merge_sources_and_relations, split_sources_and_relations}`（表所有者 `03`，调用方 `06`，满足 DI14 / AC21 / AC22）

**禁止修改清单**：
- 禁止在波次 0 未通过“Axum 中间件样例路由 + 可回滚 Outbox 事务 + Vue 双子路由挂载”验证前放行波次 1 并行编码

## 2 负责的逻辑操作清单

本任务包为公共底座或前端消费端，不独占后端业务操作，详见 `design.md`。
