# Change Proposal: `03-etl-pipeline` — 多源适配清洗、去重消歧、批次回执与真实连通种子导入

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
- 在同一批次事务内调用 `02` 导出的 `CollectionTaskTxWriter::commit_batch_progress` 推进游标与四类计数，并调用 `06` 导出的 `ReviewCaseTxWriter::open_auto_case` 建立自动复核案。
- 导出 `ClassificationTxWriter::apply_reclassification(&mut tx, ...)` 供 `06` 执行存量重分类。

**禁止修改清单**：
- backend/crates/share-core/
- infra/postgres/migrations/0001_initial_schema.sql
- 其他 share-mod-* 目录

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `process_batch` | `wave1` | `internal_only` | `internal_only` | `internal` | `yes` |
| `create_scholar` | `wave1` | `http` | `POST /api/v1/admin/scholars` | `admin` | `yes` |
