# Implementation Tasks: `07-stats-coauthor`

- [x] 1. 通读根目录 `AGENTS.md`、`openspec/specs/00-foundation.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块 `state.tx_services`；先按本模块接口组将下方第 3–4 项细化为原子子项。
- [x] 2. 在独占目录内实现领域类型、严格输入校验（`#[serde(deny_unknown_fields)]`）与显式错误映射。
- [x] 3. 实现仓储层与跨模块同事务交接（调用 `state.tx_services` 与 `share-storage` 幂等/审计/Outbox 辅助函数，统一使用 `share_domain::outbox_events` 常量）。
  - [x] 构造有界的无向诱导子图，按学者 UUID 升序执行无权 BFS，返回完整路径（DI23、AC28、AC29）。
  - [x] 查询过滤范围内的合作学者及合著边，逐篇核对论文公开状态。
  - [x] 按同一数据版本查询单条边的论文证据，去重并分页。
  - [x] 查询机构年度排名、领域分布及年度热词，实现相应的去重、并列排名及覆盖率口径。
  - [x] 根据统计 Outbox 投递刷新自有投影表，在同一事务记录处理结果与数据版本。
  - [x] 在投影刷新事务内确认 `stats_projector` 的投递状态，并补确认已有本地回执的投递。
  - [x] 合作图过滤包含子领域和合并前后的机构；重建前刷新数据库统计信息；下架超过 60 秒未重建时记录告警（AC33、AC58）。
- [x] 4. 挂载不含 `/api/v1` 前缀的 Axum 0.8 `{param}` 子路由（或后台 `run_*_tick` / `[[bin]]` CLI），严格对照 `docs/dev/contracts/openapi.json` 校验路径、状态码与响应结构。
  - [x] 挂载最短路径接口，按 DI23 组装展示图、完整路径和逐边证据数量。
  - [x] 挂载独立的合作子图查询接口。
  - [x] 挂载边证据接口，返回公开论文和分页信息。
  - [x] 挂载统计查询接口，对受影响且未重建的分片返回 `503 VIEW_REBUILDING`。
  - [x] 合作图和最短路径的边受未投影事件影响时返回 `503 VIEW_REBUILDING`。
  - [x] 将统计投影接入已装配的 `run_projector_tick`。
- [x] 5. 编写单元测试与 `specs/delta.md` 对应集成测试（单模块测试按 `00-foundation.md` 范例注入 mock `TxServices`），运行 `cd backend && cargo test -p share-mod-stats` 与 `make check-all` 全部通过。
- [x] 6. 在本模块专属证据文件 `docs/dev/agentic/modules/07-stats-coauthor.md` 登记规范-代码映射、五类 AI 应用、提示词正文与 AI→人工修正案例（主控统一汇编总表）。

## 2026-12-25 统计刷新（DI21、AC33）

- [x] 单轮按优先级领取至多 5000 条投递，提供待处理下架查询。
