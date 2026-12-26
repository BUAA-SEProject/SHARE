# Implementation Tasks: `00-foundation`

- [x] 1. 通读根目录 `AGENTS.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块同事务 trait。
- [x] 2. 在 `share-domain` 与 `share-core` 实现领域强类型、严格错误映射、`X-Request-Id`/`Cache-Control: no-store` 中间件、CSRF/幂等校验与 5 组跨模块同事务 trait。
- [x] 3. 在 `share-storage` 实现配置检查（DI24）、PostgreSQL 连接池与迁移、Outbox 扇出、审计写入、24 小时幂等与服务端会话核验。
- [x] 4. 在 8 个业务模块 crate 导出 `router()` 并预挂载至 `share-api`，装配 `share-collector`/`share-projector` 入口，完成 Vue 3 `openapi-fetch` 客户端与双子路由挂载点。
- [x] 5. 在真实 PostgreSQL 17 与 OpenSearch 2.18 上跑通 `foundation_freeze` 集成测试、`verify_schema_v2.sql`、`verify-search-v2.py`、`cargo clippy` 与前端 `type-check + build`。
- [x] 6. 归档冻结至 `openspec/specs/00-foundation.md`，配置 `.github/workflows/ci.yml` 与全员派发清单 `openspec/DISPATCH.md`。

## 2026-12-25 批量投递与常驻进程

- [x] 合并同一观察的 Outbox 事件与消费队列写入，保留冲突优先级和首次载荷。
- [x] 仅在常驻统计进程合并普通更新，测试下架、查询失败和禁用条件。
