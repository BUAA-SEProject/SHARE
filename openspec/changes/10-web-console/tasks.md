# Implementation Tasks: `10-web-console`

- [ ] 1. 通读 `AGENTS.md`、`openspec/specs/00-foundation.md`（冻结共享路由表）、本包 `proposal.md`/`design.md` 与 `frontend/src/api/client.ts`。
- [ ] 2. 在 `frontend/src/features/console/routes.ts` 注册冻结路由（登录/注册/激活/重置、认领向导与回调页、门户维护、补录更正、管理员后台），并搭建会话 Store（启动自动调用 `get_session` 恢复 CSRF）。
- [ ] 3. 实现账号认证闭环（按 `/api/v1/capabilities` 控制显隐）与个人门户认领 7 态向导（含 `multi_portal_reason` 与 `startOrcidNavigation` 顶层跳转）。
- [ ] 4. 实现门户简介/排序维护、成果补录/更正提交、站内通知与 DI32 隐私异议提交/撤回页。
- [ ] 5. 实现管理员后台：来源登记启停、`uploadImportFile` multipart 上传与 30 分钟预览、任务控制、认领审核、复核队列、治理合并拆分、审计分页与死信重发。
- [ ] 6. 逐条对照 `specs/delta.md`（FE-CON-01~04）手测联调，运行 `cd frontend && npm run gen:api && npm run type-check && npm run build` 与 `make check-all`，并在 `docs/dev/agentic/modules/10-web-console.md` 登记 Agentic 证据。
