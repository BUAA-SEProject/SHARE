# Technical Design: `03-etl-pipeline`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 实现 SP01 清洗、SP02 去重与作者消歧；缺申请号专利以 `achievement_id=NULL` 存入 `source_records`。
- 单批次按 `(task_id, batch_seq)` 唯一回执同事务提交规范数据、来源映射、计数、游标与 Outbox；提交前重检租约与停止状态。
- 优先实现 OpenAlex（CC0 免费 Key，带稳定作者 ID/机构/关键词）+ 归档 487 条真实四类种子离线导入 + NSF Awards API 适配器。
- 核心清洗与消歧模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-etl
```
