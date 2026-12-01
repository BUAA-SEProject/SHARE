# Technical Design: `10-web-console`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 个人侧：注册/激活/登录/改密（从 `login`/`get_session` 同步取得 `csrf_token` 并在写请求附加 `X-CSRF-Token` 与 `Idempotency-Key`）、7 态门户认领向导（1—5 公开 HTTPS 链接）、ORCID 302 回调结果页、门户简介与排序维护、补录/更正与隐私异议。
- 管理侧：来源登记启停、multipart 文件上传与 30 分钟预览、采集任务进度/停止/恢复、认领审核（含冲突标记与自审提示）、复核队列、治理合并拆分、审计与死信重发。
- 界面隐藏按钮绝不替代服务端鉴权。

## 3 提交前自检命令

```bash
cd frontend && npm run type-check && npm run build
```
