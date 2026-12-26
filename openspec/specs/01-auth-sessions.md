# As-Built Spec: `01-auth-sessions` — 账号注册、激活、服务端会话与权限管理

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/01-auth-sessions/`](../changes/archive/01-auth-sessions/proposal.md)
- **对应需求与规则**：`FR01, FR09, FR15`；`DI01, DI02, DI03, DI04, DI24`；`AC01–AC04, AC36, AC47, AC59, AC62`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-auth/`（26 个 `src/` 文件 + 18 个 `tests/` 文件；核心子模块含 `registration`、`activation`、`login`、`sessions`、`password`、`password_ops`、`mail`、`rate_limit`、`admin`、`maintenance`、`http`）。
- **独占 PostgreSQL 表（3 张）**：`accounts`、`auth_tokens`、`sessions`。共享基础表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）经 `share-storage` 写入。
- **跨模块共享 trait 与底座对接**：
  - 复用 `share_core::authenticate_request`、`verify_csrf_header`、`resolve_client_ip` 与 `share_storage::{derive_csrf_token, lookup_active_session}`；
  - 本模块是 `GET /api/v1/capabilities`（`get_capabilities`）的唯一路由所有者。
- **后台 Worker**：无常驻 Worker 协程；待激活超时清理经独立运维 CLI `expire-pending-accounts` 执行。
- **模块 CLI `[[bin]]`（2 个）**：
  - `set-admin-role`（`src/bin/set_admin_role.rs`）：运维命令行授予/撤销管理员角色，执行末位管理员保护与审计留痕。
  - `expire-pending-accounts`（`src/bin/expire_pending_accounts.rs`）：批量清理超过 24 小时未激活的 `pending_activation` 账号并释放邮箱占位。

---

## 2 已实现逻辑操作与 HTTP 路由全表（15 项 = 13 HTTP + 2 `internal_only`）

| Operation ID | 暴露方式 | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | HTTP 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| `register` | `http` | `POST /api/v1/auth/register` | `public` | 否 | 否 | 邮箱注册并签发 24h 激活令牌与激活邮件 |
| `activate_account` | `http` | `POST /api/v1/auth/activate` | `public` | 否 | 否 | 核销一次性激活令牌并激活账号 |
| `resend_activation` | `http` | `POST /api/v1/auth/resend-activation` | `public` | 否 | 否 | 限流重发激活邮件并作废旧令牌 |
| `login` | `http` | `POST /api/v1/auth/login` | `public` | 否 | 否 | Argon2id 验密、签发 HttpOnly Cookie 与派生 CSRF Token |
| `get_session` | `http` | `GET /api/v1/auth/session` | `session` | 否 | 否 | 返回当前账号快照、双时限与无状态重算 CSRF Token |
| `logout` | `http` | `POST /api/v1/auth/logout` | `session` | 是 | 否 | 撤销当前服务端会话并清 Cookie |
| `change_password` | `http` | `POST /api/v1/auth/password/change` | `session` | 是 | 是 | 校验旧密、更新密码哈希并淘汰其他活跃会话 |
| `request_password_reset` | `http` | `POST /api/v1/auth/password/reset-request` | `public` | 否 | 否 | 限流发送密码重置邮件（不暴露邮箱存在性） |
| `confirm_password_reset` | `http` | `POST /api/v1/auth/password/reset-confirm` | `public` | 否 | 否 | 核销重置令牌、更新密码并撤销全部已有会话 |
| `get_capabilities` | `http` | `GET /api/v1/capabilities` | `public` | 否 | 否 | 输出 DI24 5 项布尔渠道能力快照（零密钥回显） |
| `list_accounts` | `http` | `GET /api/v1/admin/accounts` | `admin` | 否 | 否 | 管理员分页/筛选查询账号列表 |
| `set_account_status` | `http` | `POST /api/v1/admin/accounts/{account_id}/status` | `admin` | 是 | 是 | 启用/禁用账号（禁用即刻失效全部会话，禁止自禁用） |
| `set_account_role` | `http` | `POST /api/v1/admin/accounts/{account_id}/role` | `admin` | 是 | 是 | 管理员后台授予/撤销管理员角色（乐观锁 + 防自降权 + 末位保护） |
| `set_admin_role` | `internal_only` | CLI `set-admin-role` | `operator` | — | 内部幂等 | 运维命令行初始化首个管理员或离线调整角色 |
| `expire_pending_accounts` | `internal_only` | CLI `expire-pending-accounts` | `internal` | — | 否 | 过期未激活账号批量回收 |

---

## 3 集成后新增核心演进能力

1. **双轨管理员角色管理（Baseline 3.0 / DI01 演进，AC62）**：在保留 CLI `set-admin-role` 用于冷启动首个管理员的同时，上线 HTTP 端点 `POST /api/v1/admin/accounts/{account_id}/role`（`set_account_role`）对接前端 `AdminUsersView.vue`，内置 `account_version` 乐观锁、禁止管理员自我降权及全库至少保留 1 名活跃管理员的末位保护。
2. **SMTP 异步健壮化与用户名分离（Wave 3）**：支持 `SMTP_USERNAME` 独立配置（兼容 Resend/SES 等用户名与发件地址分离的网关），并严格区分开发/测试与生产环境的 TLS/密钥配置校验。
3. **登录防雪崩与 5 分钟节流会话滑动续期**：配合 `share-storage::lookup_active_session` 的 5 分钟零写锁节流窗口与 `accounts` 索引，支持 32 并发登录与高频轮询下无 `sessions` 行锁热点。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 邮箱统一小写规范化唯一；密码使用 Argon2id 加盐哈希存储，会话密钥与激活/重置令牌库内仅存 SHA-256；
  - 单账号最多保留 **5 个活跃会话**，登录时按账号行锁串行淘汰最旧会话；空闲 30 分钟滑窗受 7 天绝对时限封顶；
  - 登录失败按邮箱与真实来源 IP（`ClientIp`）双维度限流，触发后返回 `429` + `Retry-After`；
  - 维护模式（`MAINTENANCE_MODE=true`）下冻结公开注册、改密与重置，并由 `/capabilities` 如实反映 `maintenance: true`；
  - 禁用或密码重置后即刻撤销目标账号全部未注销会话。
- **实测测试依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-auth` 全套 **106 passed, 0 failed, 0 ignored**，覆盖 15 个独立测试套件：`lib` 单测（5）、`acceptance_auth`（7）、`account_mail`（5）、`activation_and_login`（7）、`admin_accounts`（9）、`admin_inputs`（4）、`auth_inputs`（8）、`capabilities_and_cli`（6）、`http_auth_session`（5）、`http_password_and_admin`（5）、`mail_rate`（5）、`maintenance`（13）、`password_ops`（8）、`register_input`（7）、`register_store`（4）、`sessions`（8）。
  - `cargo clippy --workspace --all-targets -- -D warnings` 0 告警通过。
