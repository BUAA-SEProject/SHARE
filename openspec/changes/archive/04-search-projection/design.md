# Technical Design: `04-search-projection`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 按基线 2.2 / ADR07 实现精确规范 DOI（切词前识别，等级 3）与完整题名（等级 2）置顶 + 字段加权 BM25（`title^5/keywords^3/author_names^2/venue^1`）+ 年份/UUID 决胜。
- 查询按空白与标点拆词，允许跨字段组合命中；使用 PIT + `search_after` 10 分钟不透明游标（400/409/410）；`total` 为查询时刻索引命中总数（ADR04）。
- 每页返回前批量查询 PostgreSQL 权威发布状态，移除已下架/隐藏对象不补位，返回 `visibility_adjusted` 与 `removed_in_page`。
- 核心排序与查询构造测试行覆盖率目标 ≥80%（课程 NFR09 必查项）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-search
```
