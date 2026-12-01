# Technical Design: `01-auth-sessions`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 严格按 DI01—DI03 实现：注册建 pending + 30 分钟一次性激活令牌；SMTP 缺失返回 503 不留半成品账号。
- 第 6 次登录按账号串行锁定并淘汰最早建立的有效会话；空闲 30 分钟 / 绝对 12 小时双时限（活跃请求自动滑动续期且不超过绝对上限）。
- login 与 get_session 同时返回 `X-CSRF-Token` 响应头与 `SessionView.csrf_token`；`session_id` 为 `public_id`，绝不等于 Cookie 凭据。
- 严格按 `proposal.md` 操作表决定是否强制 `Idempotency-Key`（如 `register`/`login`/`logout` 为 `idempotent: no`）。
- set_admin_role 为受限维护命令（internal_only），禁止收回最后一个有效管理员。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-auth
```
