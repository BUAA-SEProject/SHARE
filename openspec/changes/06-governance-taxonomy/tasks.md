# Implementation Tasks: `06-governance-taxonomy`

- [ ] 1. 通读根目录 `AGENTS.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块同事务 trait。
- [ ] 2. 在独占目录内实现领域类型、严格输入校验（拒绝未知字段）与显式错误映射。
- [ ] 3. 实现仓储层 / 客户端调用，确保双键 UUID、版本号乐观锁、跨模块同事务交接与审计/outbox 写入合规。
- [ ] 4. 挂载路由或入口命令，严格对照 `docs/dev/contracts/openapi.json` 校验路径、状态码与响应结构。
- [ ] 5. 编写单元测试与 `specs/delta.md` 对应集成测试，运行 `cd backend && cargo test -p share-mod-governance` 全部通过。
- [ ] 6. 在本模块专属证据文件 `docs/dev/agentic/modules/06-governance-taxonomy.md` 登记规范-代码映射、提示词记录与 AI→人工修正案例（主控统一汇编总表）。
