# SHARE 已实现规格索引（As-Built Specs）

本目录仅记录**已完成编码、通过自动化测试与人工复核并归档**的能力增量。

- 已归档规格：
  - [`00-foundation.md`](00-foundation.md) — 公共底座、7 个跨模块同事务 trait、Outbox 字典、共享前端路由与冻结验证证据（`frozen_verified`）
- 需求与业务规则唯一权威来源：[`docs/dev/design-input/`](../../docs/dev/design-input/00-设计输入与阅读顺序.md)
- 统一 HTTP 接口契约：[`docs/dev/contracts/openapi.json`](../../docs/dev/contracts/openapi.json)
- 活跃开发任务包：[`openspec/changes/`](../changes/README.md)

当前业务模块（`01`—`10`）均处于已解除底座阻塞、可并行开发状态（`AC01—AC60` 保持 `not_executed`），待各模块验收合入后逐步归档入本目录。
