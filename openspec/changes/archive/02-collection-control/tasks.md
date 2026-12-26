# Implementation Tasks: `02-collection-control`

- [x] 1. 通读根目录 `AGENTS.md`、`openspec/specs/00-foundation.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块 `state.tx_services`；先按本模块接口组将下方第 3–4 项细化为原子子项。
- [x] 2. 在独占目录内实现领域类型、严格输入校验（`#[serde(deny_unknown_fields)]`）与显式错误映射。
- [x] 3. 实现仓储层与跨模块同事务交接（调用 `state.tx_services` 与 `share-storage` 幂等/审计/Outbox 辅助函数，统一使用 `share_domain::outbox_events` 常量）。
- [x] 4. 挂载不含 `/api/v1` 前缀的 Axum 0.8 `{param}` 子路由（或后台 `run_*_tick` / `[[bin]]` CLI），严格对照 `docs/dev/contracts/openapi.json` 校验路径、状态码与响应结构。
- [x] 5. 编写单元测试与 `specs/delta.md` 对应集成测试（单模块测试按 `00-foundation.md` 范例注入 mock `TxServices`），运行 `cd backend && cargo test -p share-mod-collection` 与 `make check-all` 全部通过。
- [x] 6. 在本模块专属证据文件 `docs/dev/agentic/modules/02-collection-control.md` 登记规范-代码映射、五类 AI 应用、提示词正文与 AI→人工修正案例（主控统一汇编总表）。

---

> **历史任务包收口注记（2026-12-26 / 收口基准 `main @ fdae130`，Baseline 3.0）**：本任务包全部 12 项 HTTP 操作、2 个跨模块同事务写入器（`collection_task_tx_writer`、`manual_source_tx_writer`）、`run_scheduler_tick` 调度循环、`enqueue-dataset` CLI 及迁移 `0010_collection_estimated_total.sql` 均已实现并合入 `main`（`share-mod-collection` 默认单测 12 passed / 4 DB-ignored，`cargo clippy -D warnings` 通过）。本包已归档至 `openspec/changes/archive/02-collection-control/`，现行规格以 [`openspec/specs/02-collection-control.md`](../../../specs/02-collection-control.md) 为准。
