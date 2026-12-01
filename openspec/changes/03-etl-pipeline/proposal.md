# Change Proposal: `03-etl-pipeline` — 四类多源适配清洗、去重消歧、批次回执与实库入库

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR03, FR04, FR08, FR14`；DI：`DI08, DI09, DI10, DI13`
- **涉及验收场景**：`AC06, AC08, AC09`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-etl/`
- `docs/dev/agentic/modules/03-etl-pipeline.md`

**允许写入的数据存储对象**：
- `collection_batch_receipts`
- `source_records`
- `achievements (ingest)`
- `patent_publication_versions`
- `project_annual_fundings`
- `scholars (ingest)`
- `scholar_source_mappings`
- `contributions (ingest)`
- `achievement_organizations`
- `achievement_classifications`

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 在同一批次事务内通过 `state.tx_services.collection_task.commit_batch_progress(&mut tx, ...)` 推进游标与四类计数，并通过 `state.tx_services.review_case.open_auto_case(&mut tx, ...)` 建立自动复核案（已由 `00-foundation` 装配，零循环依赖）。
- 在 `share-mod-etl/src/lib.rs` 实现 `classification_tx_writer()`（供 `06` 存量重分类）、`achievement_lineage_tx_writer()`（供 `06` 合并/拆分同事务迁移 `source_records` 与重建 `achievement_organizations`，满足 DI14/AC21/AC22）与已预接至 `apps/share-collector` 的 `run_batch_worker_tick(state: &AppState)`（支持 `cargo run -p share-collector -- --once` 验收）。

**禁止修改清单**：
- backend/crates/share-core/
- backend/crates/share-storage/
- backend/apps/
- infra/postgres/migrations/0001_initial_schema.sql
- 其他 share-mod-* 目录

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `process_batch` | `wave1` | `internal_only` | `internal_only` | `internal` | `yes` |
| `create_scholar` | `wave1` | `http` | `POST /api/v1/admin/scholars` | `admin` | `yes` |
