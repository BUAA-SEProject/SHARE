# Implementation Tasks: `06-governance-taxonomy`

- [ ] 1. 通读根目录 `AGENTS.md`、`openspec/specs/00-foundation.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块 `state.tx_services`；先按本模块接口组将下方第 3–4 项细化为原子子项。
- [ ] 2. 在独占目录内实现领域类型、严格输入校验（`#[serde(deny_unknown_fields)]`）与显式错误映射。
- [ ] 3. 实现仓储层与跨模块同事务交接（调用 `state.tx_services` 与 `share-storage` 幂等/审计/Outbox 辅助函数，统一使用 `share_domain::outbox_events` 常量）。
- [ ] 4. 挂载不含 `/api/v1` 前缀的 Axum 0.8 `{param}` 子路由（或后台 `run_*_tick` / `[[bin]]` CLI），严格对照 `docs/dev/contracts/openapi.json` 校验路径、状态码与响应结构。
- [ ] 5. 编写单元测试与 `specs/delta.md` 对应集成测试（单模块测试按 `00-foundation.md` 范例注入 mock `TxServices`），运行 `cd backend && cargo test -p share-mod-governance` 与 `make check-all` 全部通过。
- [ ] 6. 在本模块专属证据文件 `docs/dev/agentic/modules/06-governance-taxonomy.md` 登记规范-代码映射、五类 AI 应用、提示词正文与 AI→人工修正案例（主控统一汇编总表）。
