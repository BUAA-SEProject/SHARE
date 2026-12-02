# Implementation Tasks: `10-web-console`

本次依据现有代码和验证记录补录进度。FE-CON-01 至 03 的真实系统验收仍待执行。开发期间未完成每两项暂停提交 diff 和测试输出并等待人工确认的流程。本轮的范围和证据确认见[模块记录](../../../docs/dev/agentic/modules/10-web-console.md#6-人工复核)。

## 1 阅读规范和接口

- [x] 阅读 `AGENTS.md` 和 `openspec/specs/00-foundation.md`，核对写入范围及冻结路由。
- [x] 阅读本任务包的 `proposal.md`、`design.md`、`specs/delta.md`、`tasks.md`。
- [x] 核对 `docs/dev/contracts/openapi.json` 中本模块使用的路径、Schema，以及 `frontend/src/api/client.ts` 的接口。

## 2 路由和会话

- [x] 导出 `consoleRoutes`，注册冻结的账号、认领、门户、业务办理和管理员路由。
- [x] 启动时调用 `get_session` 恢复会话和 CSRF。在 Mock 浏览器测试中验证刷新恢复和管理员路由准入。

## 3 账号认证和门户认领

- [x] 实现注册、激活、登录、退出、重置和改密，并验证 Mock 认证流程及接口对应的幂等头。
- [x] 按 `/api/v1/capabilities` 接入渠道显隐，限制 1 至 5 条材料。Mock 浏览器测试验证七态展示、HTTPS 校验、多门户理由、邮箱验证码、补充材料和撤回。
- [x] 在本地 HTTP 响应中验证 ORCID 顶层导航携带 `evidence_version`，跟随 302 并在回调页读取状态。
- [ ] 请底座负责人为 `startOrcidNavigation` 补齐必填的 `evidence_version`。底座接口可用后，由工作台直接调用该助手并复测。
- [ ] 补齐门户已绑定时的所有权争议入口，并确认争议请求所需的当前绑定版本来源（DI18）。

## 4 门户和个人业务

- [x] 在有完整编辑快照时提供简介、展示主题和成果排序编辑，并验证 Mock 保存和重新读取。
- [ ] 联调真实门户编辑。读取接口需提供 `portal_version`、当前展示主题和完整的 `ordered_achievement_ids`，再验证保存与版本冲突。
- [x] 实现成果补录与更正，并验证 Mock 补录保存、送审和撤回，以及更正保存和送审。
- [x] 实现站内通知与 DI32 隐私异议。在 Mock 中验证通知标记已读、异议提交、查询和撤回。

## 5 管理员后台

- [x] 实现来源登记与启停。在 Mock 中验证登记和启用来源。
- [x] 实现采集任务控制。在 Mock 中验证创建、进度读取、停止和恢复。
- [x] 通过 `uploadImportFile` 上传文件。在 Mock 中验证 JSONL multipart 请求体、30 分钟预览和无效 PDF 错误。
- [x] 实现认领审核及多门户原因展示、复核队列、补录更正与隐私异议决定，并验证主要 Mock 操作。
- [x] 实现治理合并拆分、审计分页和死信重发，并验证主要 Mock 操作。

## 6 验证和人工复核

- [x] 运行 FE-CON-04 的 API 生成、类型检查和构建，核对 `schema.d.ts` 无内容漂移。
- [x] 运行 `make check-all`，验证文档、契约及 Rust 工作区测试。
- [x] 运行浏览器 Mock 测试并记录 FE-CON-01 至 03 覆盖结果。已核验 422 响应的错误消息和请求编号。
- [x] 在浏览器 Mock 中验证本人隐私异议自审返回 403、来源状态更新使用旧版本时返回 409，页面显示对应错误消息和请求编号。
- [ ] 使用真实后端逐项验收 FE-CON-01 至 03，复验 403 自审拒绝和 409 旧版本冲突的错误消息和请求编号，留存脱敏输出。当前状态为 `not_executed`。
- [x] 在[模块证据记录](../../../docs/dev/agentic/modules/10-web-console.md)登记规范映射、AI 应用、实际提示词及验证状态。
- [x] 孔祥超凡根据本轮核对确认分支改动范围、白名单和任务勾选准确。
- [x] 孔祥超凡根据本轮核对确认验证输出和待联调记录准确。依赖模块及复验条件已记录，跨模块接手人待团队确认。
