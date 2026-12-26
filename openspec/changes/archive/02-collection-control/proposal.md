# Change Proposal: `02-collection-control` — 来源登记、文件上传预览与采集任务调度控制

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR02, FR03, FR14`；DI：`DI07, DI09`
- **涉及验收场景**：`AC05, AC07, AC32, AC35, AC40, AC54`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-collection/`
- `docs/dev/agentic/modules/02-collection-control.md`
- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）

**允许写入的数据存储对象**：
- `data_sources`
- `stored_import_files`
- `import_previews`
- `collection_tasks`
- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 在 `share-mod-collection/src/lib.rs` 实现并替换 `collection_task_tx_writer()`（`CollectionTaskTxWriter`：含 `commit_batch_progress`、`mark_task_succeeded`、`mark_task_failed_or_retrying` 及 `lease_token`/拒绝与附属计数更新）与 `manual_source_tx_writer()`（`ManualSourceTxWriter`）；已由 `00-foundation` 自动注入 `AppState.tx_services`。
- 实现已预接至 `apps/share-collector` 的 `run_scheduler_tick(state: &AppState)`（可通过 `cargo run -p share-collector -- --once` 联调）。

**禁止修改清单**：
- backend/crates/share-core/
- backend/crates/share-storage/
- backend/apps/
- infra/postgres/migrations/0001_initial_schema.sql
- 其他 share-mod-* 目录

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `list_sources` | `wave1` | `http` | `GET /api/v1/admin/sources` | `admin` | `no` |
| `save_source` | `wave1` | `http` | `POST /api/v1/admin/sources` | `admin` | `yes` |
| `set_source_status` | `wave1` | `http` | `POST /api/v1/admin/sources/{source_id}/status` | `admin` | `yes` |
| `preview_import` | `wave1` | `http` | `POST /api/v1/admin/import-previews` | `admin` | `yes` |
| `create_collection_task` | `wave1` | `http` | `POST /api/v1/admin/collection-tasks` | `admin` | `yes` |
| `get_collection_task` | `wave1` | `http` | `GET /api/v1/admin/collection-tasks/{task_id}` | `admin` | `no` |
| `stop_collection_task` | `wave1` | `http` | `POST /api/v1/admin/collection-tasks/{task_id}/stop` | `admin` | `yes` |
| `resume_collection_task` | `wave1` | `http` | `POST /api/v1/admin/collection-tasks/{task_id}/resume` | `admin` | `yes` |
| `list_collection_tasks` | `wave1` | `http` | `GET /api/v1/admin/collection-tasks` | `admin` | `no` |
| `upload_import_file` | `wave1` | `http` | `POST /api/v1/admin/import-files` | `admin` | `yes` |
