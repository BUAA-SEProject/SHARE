# Technical Design: `08-audit-ops`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 实现管理员审计分页查询（严格脱敏，排除密码/验证码/证明正文）与用户站内通知列表/已读。
- 实现 notifier 后台进程：对接本地 Mailpit / SMTP，最多 5 次重试转 dead，支持按 `delivery_attempt_id` 精确重发最新死信（DI19/DI31）。
- 提供三层数据集 CLI 工具：离线导入 487 条真实归档种子、生成 1 万条课程演示闭环集、生成 100 万条 CR02 压测基准集（输出 `dataset_manifest` 校验和）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-ops
```
