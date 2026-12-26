# Technical Design: `07-stats-coauthor`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 前置至波次 1 交付！确保真实连通种子导入后即可演示“A→B→C 最短合作路径 + 逐边论文证据 + 下架后路径消失”。
- 严格遵循 DI21/AC33/ADR05：受下架影响汇总未刷新前返回 `503 VIEW_REBUILDING`，其余照常；对跨维度组合过滤（如按领域筛选机构排名）由权威已发布表按成果 ID 去重兜底。
- 严格遵循 DI23：仅已发布论文 confirmed 作者连无向边，超 5000 节点或 200000 边返回 422 `RANGE_TOO_LARGE`，Rust 内存确定性 BFS（按学者 UUID 升序）亚毫秒完成。
- 核心统计与图计算模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项，使用 `cargo llvm-cov -p share-mod-stats` 核验）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-stats
```
