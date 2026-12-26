# Technical Design: `01-auth-sessions`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 严格按 DI01—DI03 实现：注册建 pending + 30 分钟一次性激活令牌；邮件激活/重置链接统一使用 `state.config.public_base_url` + `/console/activate` 或 `/console/reset-password`；SMTP 缺失返回 503 不留半成品账号。
- 第 6 次登录按账号串行锁定并淘汰最早建立的有效会话；空闲 30 分钟 / 绝对 12 小时双时限（活跃请求自动滑动续期且不超过绝对上限）。
- CSRF 严格采用 `share_storage::derive_csrf_token(&state.config.app_secret, raw_cookie_secret)` 确定性派生：数据库 `sessions.csrf_token_hash` 仅存 `sha256_hex(csrf_token)`，`login` 与 `get_session` 均可无状态返回相同明文 `X-CSRF-Token` 与 `SessionView.csrf_token`（支持刷新与多标签页不互踢）。
- 严格按 `proposal.md` 操作表决定是否强制 `Idempotency-Key`（如 `register`/`login`/`logout` 为 `idempotent: no`）；路由注册不含 `/api/v1` 前缀且路径参数用 Axum 0.8 `{param}` 语法。
- 受限维护命令 `set_admin_role` / `expire_pending_accounts`（`internal_only`）在本 crate 内提供 `[[bin]]` 入口（如 `cargo run -p share-mod-auth --bin set-admin-role`），禁止收回最后一个有效管理员。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-auth
```
