# Implementation Tasks: `04-search-projection`

> 细化说明（2026-12-17）：在无 Docker / 无 OpenSearch 真机的前提下，**P0** 先完成纯逻辑、输入校验、游标、排序与路由骨架；**P1** 再接 PostgreSQL 权威核对与 OpenSearch 投影/检索。每完成约 2 个原子子项勾选并暂停汇报。
>
> 2026-12-18：按人工指示一次性完成全部 P0 子项并测试。
>
> 2026-12-18：完成 **阶段 A**（无 Docker）：3.5 边界、PG/OS 客户端骨架与 `service` 接线、`InMemorySearchBackend` mock、AC09/11/13/46 自动化、agentic 登记。
>
> 2026-12-18：完成 **阶段 B**：本机中间件就绪后实现 3.2–3.4 / 4.7；`verify-search-v2.py` 通过；`share-projector --once` 消费 1 条 Outbox 成功。本地 Postgres 映射端口为 **5433**（避开本机已占用的 5432 OpenGauss）。

- [x] 1. 通读根目录 `AGENTS.md`、`openspec/specs/00-foundation.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块 `state.tx_services`；先按本模块接口组将下方第 3–4 项细化为原子子项。
- [x] 2. 在独占目录内实现领域类型、严格输入校验（`#[serde(deny_unknown_fields)]`）与显式错误映射。
  - [x] 2.1–2.7（见阶段 A / P0）
- [x] 3. 实现仓储层与跨模块同事务交接（调用 `state.tx_services` 与 `share-storage` 幂等/审计/Outbox 辅助函数，统一使用 `share_domain::outbox_events` 常量）。
  - [x] 3.1（P0）定义 `SearchIndex` / `AuthorityStore` trait（可 mock）
  - [x] 3.2（P1）`PgAuthorityStore`：批量状态、详情与 merged/split 重定向
  - [x] 3.3（P1）`OpenSearchIndex`：PIT + `search_after`；`total` 为查询时刻命中数
  - [x] 3.4（P1）`run_projector_tick` 消费 `search_projector`；事件常量用 `share_domain::outbox_events`；审计经 `record_audit_in_tx`（投递行 poll/complete 因底座无辅助函数而在本模块实现，已记入 agentic）
  - [x] 3.5 HTTP 边界（阶段 A）
- [x] 4. 挂载 Axum 子路由。
  - [x] 4.1–4.6（P0）
  - [x] 4.7 `run_projector_tick` 真消费；`cargo run -p share-projector -- --once` 处理 ≥1 条
- [x] 5. 测试与门禁。
  - [x] 5.1–5.4（P0 + 阶段 A mock；阶段 B 保留 mock 回归）
  - [x] 5.5a `python3 infra/opensearch/verify-search-v2.py` 真机通过
  - [x] 5.5b `make check-all` 全仓门禁通过（docs/contracts/workspace tests）
  - [x] 5.5c `cargo llvm-cov -p share-mod-search --summary-only`：**Lines 91.87%**（≥80%；wiremock + PG live 测补齐适配器）
- [x] 6. `docs/dev/agentic/modules/04-search-projection.md` 已更新（覆盖率收口）。
