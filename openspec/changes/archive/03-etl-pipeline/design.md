# Technical Design: `03-etl-pipeline`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 与 `08-audit-ops` 职责与格式清晰冻结：487 条真实归档种子位于 [`normalized-records.jsonl`](../../../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl)（每行 JSON 含 `kind=paper|patent|project|award`、`source`、`source_record_id`、`source_url`、`title`、`source_fields` 等）；`08` 生成的 1 万/100 万数据集（默认输出 `data/generated/` + `dataset_manifest.json`）复用相同 JSONL 规范，`03` 统一走四类 ETL 入库。
- 实现 SP01 清洗、SP02 去重与作者消歧：覆盖 OpenAlex API（使用 `state.config.openalex_api_key`）、NSF Awards API（项目）及国内专利/获奖规范文件适配，并支持 DI07 周期性增量/重抓幂等更新（专利周更新、授奖目录月复查通过 `02` 调度计划触发 `03` 幂等 upsert）；缺申请号的 64 条待关联专利以 `achievement_id=NULL` 存入 `source_records` 并隔离，不得虚计入规范成果数。
- 单批次按 `(task_id, batch_seq)` 唯一回执同事务提交规范数据、来源映射、计数、游标与 Outbox；提交前重检租约（`lease_token`）与停止状态，完成或异常时调用 `mark_task_succeeded` / `mark_task_failed_or_retrying`。
- M2 须支撑 ≥10,000 条去重规范成果实际入库；核心清洗与消歧模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项，使用 `cargo llvm-cov -p share-mod-etl` 核验）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-etl
```
