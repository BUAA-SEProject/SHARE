# Change Proposal: `08-audit-ops` — 审计查询、站内通知、邮件死信重发与分层数据生成器

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR09, FR10, FR11, FR15, FR16`；DI：`DI19`
- **涉及验收场景**：`AC30, AC31, AC39`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-ops/`
- `docs/dev/agentic/modules/08-audit-ops.md`
- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）

**允许写入的数据存储对象**：
- `notifications`
- `notification_delivery_attempts`
- `outbox_consumer_deliveries (notifier)`
- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 在 `share-mod-ops/src/lib.rs` 实现 `notification_tx_writer()`（`NotificationTxWriter::enqueue_in_app_and_email`）供 `05`/`06` 通过 `state.tx_services.notification` 同事务写站内通知与邮件待办。
- 实现已预接至 `apps/share-projector` 的 `run_notifier_tick(state: &AppState)`（支持 `cargo run -p share-projector -- --once` 验收）。

**禁止修改清单**：
- audit_logs 仅只读查询，禁止删改历史审计
- backend/crates/share-core/
- backend/apps/

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `list_notifications` | `wave1` | `http` | `GET /api/v1/notifications` | `session` | `no` |
| `read_notification` | `wave1` | `http` | `POST /api/v1/notifications/{notification_id}/read` | `session` | `yes` |
| `retry_dead_letter` | `wave2` | `http` | `POST /api/v1/admin/delivery-dead-letters/{delivery_attempt_id}/retry` | `admin` | `yes` |
| `query_audit` | `wave1` | `http` | `GET /api/v1/admin/audit-logs` | `admin` | `no` |
| `list_dead_letters` | `wave2` | `http` | `GET /api/v1/admin/delivery-dead-letters` | `admin` | `no` |
