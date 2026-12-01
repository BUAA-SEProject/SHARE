# Technical Design: `03-etl-pipeline`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 与 `08-audit-ops` 职责清晰分离：`08` 负责准备/生成三层数据集输入文件（487 真实归档种子 + 1 万课程集 + 100 万基准集），`03` 统一负责论文、专利、科研项目、科研获奖四类数据的多源适配、清洗、去重消歧与规范入库。
- 实现 SP01 清洗、SP02 去重与作者消歧：覆盖 OpenAlex API（论文）、NSF Awards API（项目）及国内专利/获奖规范文件适配，并支持 DI07 周期性增量/重抓幂等更新（专利周更新、授奖目录月复查通过 `02` 调度计划触发 `03` 幂等 upsert）；缺申请号的 64 条待关联专利以 `achievement_id=NULL` 存入 `source_records` 并隔离，不得虚计入规范成果数。
- 单批次按 `(task_id, batch_seq)` 唯一回执同事务提交规范数据、来源映射、计数、游标与 Outbox；提交前重检租约与停止状态。
- M2 须支撑 ≥10,000 条去重规范成果实际入库；核心清洗与消歧模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项，使用 `cargo llvm-cov -p share-mod-etl` 核验）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-etl
```
