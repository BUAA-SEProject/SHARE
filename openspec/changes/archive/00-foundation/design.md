# Technical Design: `00-foundation`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 实现统一 ErrorResponse、X-Request-Id、Cache-Control: no-store、CSRF 校验（X-CSRF-Token 头）与脱敏日志中间件（DI04/DI27）。
- 实现 24 小时幂等组件（16–128 可见 ASCII，操作者+操作+目标ID+键，并发等待≤5s 返 409 OPERATION_IN_PROGRESS，DI17）。
- 实现 PostgreSQL 连接池、事务 + Outbox 写入封装与上述 5 个跨模块同事务 trait 接口；在 `frontend/src/router/index.ts` 预留 `publicRoutes` 与 `consoleRoutes` 挂载点。
- 波次 0 冻结验收：1 条经公共中间件的健康/样例路由 + 1 笔可回滚 Outbox 事务测试 + `09`/`10` 各自导出子路由挂载通过。

## 3 提交前自检命令

```bash
cd backend && cargo test --workspace
```
