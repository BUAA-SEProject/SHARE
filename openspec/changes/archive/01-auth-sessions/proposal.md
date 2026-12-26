# Change Proposal: `01-auth-sessions` — 账号注册、激活、服务端会话与权限管理

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR01, FR09, FR15`；DI：`DI01, DI02, DI03, DI04, DI24`
- **涉及验收场景**：`AC01, AC02, AC03, AC04, AC36, AC47, AC59`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-auth/`
- `docs/dev/agentic/modules/01-auth-sessions.md`
- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）

**允许写入的数据存储对象**：
- `accounts`
- `auth_tokens`
- `sessions`
- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 调用 `share-storage` 审计与 Outbox 写入器；复用 `share_core::authenticate_request` 与 `share_storage::lookup_active_session`（已实现 30 分钟空闲滑窗与绝对时限封顶，无需重复实现 `SessionVerifier`）。
- 本模块是 `GET /api/v1/capabilities`（`get_capabilities`）的唯一路由所有者，已在 `share-mod-auth/src/lib.rs` 预注册；限流按来源 IP 计数直接读取 `Extension(ClientIp(ip))` + `share_core::resolve_client_ip`（已由 `share-api` 通过 `ConnectInfo<SocketAddr>` 注入）。

**禁止修改清单**：
- backend/crates/share-core/
- backend/crates/share-storage/
- backend/apps/
- infra/postgres/migrations/0001_initial_schema.sql
- 其他 share-mod-* 目录

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `register` | `wave1` | `http` | `POST /api/v1/auth/register` | `public` | `no` |
| `activate_account` | `wave1` | `http` | `POST /api/v1/auth/activate` | `public` | `no` |
| `resend_activation` | `wave1` | `http` | `POST /api/v1/auth/resend-activation` | `public` | `no` |
| `login` | `wave1` | `http` | `POST /api/v1/auth/login` | `public` | `no` |
| `get_session` | `wave1` | `http` | `GET /api/v1/auth/session` | `session` | `no` |
| `logout` | `wave1` | `http` | `POST /api/v1/auth/logout` | `session` | `no` |
| `change_password` | `wave1` | `http` | `POST /api/v1/auth/password/change` | `session` | `yes` |
| `request_password_reset` | `wave1` | `http` | `POST /api/v1/auth/password/reset-request` | `public` | `no` |
| `confirm_password_reset` | `wave1` | `http` | `POST /api/v1/auth/password/reset-confirm` | `public` | `no` |
| `set_account_status` | `wave1` | `http` | `POST /api/v1/admin/accounts/{account_id}/status` | `admin` | `yes` |
| `set_admin_role` | `wave1` | `internal_only` | `internal_only` | `operator` | `yes` |
| `get_capabilities` | `wave1` | `http` | `GET /api/v1/capabilities` | `public` | `no` |
| `list_accounts` | `wave1` | `http` | `GET /api/v1/admin/accounts` | `admin` | `no` |
| `expire_pending_accounts` | `wave2` | `internal_only` | `internal_only` | `internal` | `no` |
