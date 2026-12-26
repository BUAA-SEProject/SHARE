# Technical Design: `08-audit-ops`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 实现管理员审计分页查询（严格脱敏，排除密码/验证码/证明正文）与用户站内通知列表/已读。
- 实现 notifier 后台逻辑：对接本地 Mailpit / SMTP（使用 `state.config.smtp_*`），消费 `share_domain::outbox_events::event_type::NOTIFICATION_CREATED`，最多 5 次重试转 dead，支持按 `delivery_attempt_id` 精确重发最新死信（DI19/DI31）。
- 在本 crate 内提供独立 `[[bin]]` CLI（`cargo run -p share-mod-ops --bin gen-dataset`）产出三层数据集输入文件至 `data/generated/` 与 `dataset_manifest.json`（与 `03` 分工：`08` 产出规范 JSONL 输入，`03` ETL 负责入库）：① 复用并校验 [`normalized-records.jsonl`](../../../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl) 487 条真实归档种子（显式标注 64 条缺申请号待关联专利）；② 1 万条课程演示闭环输入集；③ 100 万条 CR02 压测基准输入集。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-ops
```
