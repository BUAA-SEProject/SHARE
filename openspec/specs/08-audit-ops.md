# As-Built Spec: `08-audit-ops` — 审计查询、站内通知、邮件死信重发与分层数据生成器

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/08-audit-ops/`](../changes/archive/08-audit-ops/proposal.md)
- **对应需求与规则**：`FR09, FR10, FR11, FR15, FR16`；`DI19, DI27, DI36`；`AC30, AC31, AC39, AC71`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-ops/`（15 个 `src/` 文件：`lib.rs`、`audit.rs`、`notifications.rs`、`notification_writer.rs`、`notifier.rs`、`dead_letters.rs`、`retry.rs`、`overview.rs`、`inbox.rs`、`http_support.rs`、`bin/gen-dataset.rs` 及子模块 `bin/gen-dataset/{cr02_queries,dataset,seed,simulated}.rs`；集成测试：`tests/{dead_letters,notification_writer}.rs`）。另由 `backend/apps/share-api/src/lib.rs` 挂载 `GET /api/v1/health` 探针并归口本模块契约。
- **独占 PostgreSQL 表（2 张）**：`notifications`、`notification_delivery_attempts`；另消费 `outbox_consumer_deliveries (consumer_name = 'notifier')`，并对 `audit_logs` 保持**严格只读查询**（禁删改历史审计）。
- **跨模块共享 trait**：
  - **导出 1 个 TxWriter**：`notification_tx_writer() -> Arc<dyn NotificationTxWriter>`（`enqueue_in_app_and_email`），供 `05-portal-claim` 与 `06-governance-taxonomy` 在业务事务内同步落盘站内通知、邮件待办及 `NOTIFICATION_CREATED` Outbox 事件。
  - **导出辅助函数**：`send_withdraw_token(&AppConfig, ...)` 供 `share-api` 注入 `06-governance-taxonomy` 执行异步隐私异议撤回码发信。
- **后台 Worker**：`run_notifier_tick(state: &AppState)` 由 `apps/share-projector` 独立协程循环调用，消费 `notifier` Outbox 并经 SMTP/Mailpit 投递邮件，按退避策略重试直至成功或进入死信队列。
- **模块 CLI `[[bin]]`（1 个）**：
  - `gen-dataset`（`src/bin/gen-dataset.rs`）：分层基准数据集与查询集生成器，支持输出 487 真实归档种子转换、1 万演示集与 100 万压测集（论文 ≥95 万、专利 ≥3 万、项目 ≥1.5 万、获奖 ≥0.5 万 + 1,000 条 CR02 标准查询集）及 `dataset_manifest.json`（含 SHA-256 校验和）。

---

## 2 已实现逻辑操作与 HTTP 路由全表（10 项 = 9 HTTP + 1 `internal_only`）

| Operation ID | 暴露方式 | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | HTTP 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| `get_health` | `http` | `GET /api/v1/health` | `public` | 否 | 否 | 探测数据库 `SELECT 1` 连通性并返回 `status`、`database` 与 5 项 `capabilities`（挂载于 `share-api`） |
| `list_notifications` | `http` | `GET /api/v1/notifications` | `session` | 否 | 否 | 分页查询当前登录账号的站内通知及未读计数 |
| `read_notification` | `http` | `POST /api/v1/notifications/{notification_id}/read` | `session` | 是 | 是 | 将单条站内通知标记为已读（仅限本人） |
| `query_audit` | `http` | `GET /api/v1/admin/audit-logs` | `admin` | 否 | 否 | 多条件筛选分页查询脱敏审计日志 |
| `get_audit_log` | `http` | `GET /api/v1/admin/audit-logs/{audit_id}` | `admin` | 否 | 否 | 查询单条审计日志完整脱敏明细 |
| `list_dead_letters` | `http` | `GET /api/v1/admin/delivery-dead-letters` | `admin` | 否 | 否 | 分页查询投递耗尽进入死信队列的邮件尝试记录 |
| `retry_dead_letter` | `http` | `POST /api/v1/admin/delivery-dead-letters/{delivery_attempt_id}/retry` | `admin` | 是 | 是 | 管理员手动触发单条邮件死信重新投递并记审计 |
| `get_admin_overview` | `http` | `GET /api/v1/admin/overview` | `admin` | 否 | 否 | 管理台运行总览（待审批队列计数、数据规模概览与近期采集任务快照） |
| `list_admin_inbox` | `http` | `GET /api/v1/admin/inbox` | `admin` | 否 | 否 | 统一审批收件箱：聚合 5 类待办（认领、补录、更正、隐私异议、归属争议，依托迁移 `0018` 部分索引） |
| `generate_benchmark_dataset` | `internal_only` | CLI `gen-dataset` | `operator` | — | 确定性种子幂等 | 生成 487 真实种子/1 万演示集/100 万压测集 JSONL、CR02 1,000 查询集与 SHA-256 清单 |

---

## 3 集成后新增核心演进能力

1. **统一审批收件箱与运行总览（`inbox.rs` / `overview.rs`）**：新增 `GET /api/v1/admin/inbox` 与 `GET /api/v1/admin/overview`，结合迁移 `0018_wave3_round2_perf.sql` 为 5 张待审批表建立的部分索引，让管理员可在单一抽屉界面高效处理跨模块待办。
2. **审计单条详情与健康探针契约化**：新增 `get_audit_log` 支持审计抽屉逐条下钻，并将 `share-api` 入口的 `GET /api/v1/health` 正式纳入 OpenAPI 3.0.0（数据库不可达返回 503 `DATABASE_UNAVAILABLE`）。
3. **隐私撤回码异步直发能力（`send_withdraw_token`）**：独立于普通通知重试队列，支持免登隐私异议快速下发一次性撤回码且不阻塞 API 线程。
4. **模块化 CR02 压测数据与查询生成器**：`gen-dataset` 重构为 `seed`、`simulated`、`dataset`、`cr02_queries` 四子模块，支撑 `bootstrap_demo.sh` 1 万演示集与百万压测集可复现生成。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - `audit_logs` 为严格追加式日志，任何 API 均不得删除或篡改既有审计记录；所有返回载荷严禁包含密码、令牌、Cookie 或外部 API Key；
  - 邮件投递采用“站内先落盘 + 异步重试 + 死信人工重发”模型，SMTP 故障永不回滚主业务事务；
  - `read_notification` 严格校验 `recipient_account_id == current_account_id`，禁止跨账号越权已读；
  - `get_health` 公开端点仅暴露 5 项布尔能力，绝不回显任何配置密钥或内部连接串。
- **实测测试与覆盖率依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-ops`：**12 passed, 0 failed, 0 ignored**（`lib` 单测 2、`bin/gen-dataset` 5、`tests/dead_letters.rs` 4、`tests/notification_writer.rs` 1；注：未设置 `SHARE_OPS_MAILPIT_HOST` 时跳过真实 SMTP 投递分支）。
  - `cargo llvm-cov` 实测行覆盖率（默认无 live Mailpit 环境）：**56.12%**（807/1,438），其中 `dead_letters.rs` **100.00%**、`http_support.rs` **92.73%**、`notifications.rs` **92.38%**、`lib.rs` **88.57%**、`gen-dataset/simulated.rs` **87.50%**、`gen-dataset/cr02_queries.rs` **80.95%**、`gen-dataset/seed.rs` **80.28%**；`notifier.rs`、`retry.rs` 与 `overview.rs` 在无 live Mailpit 联调时未触发。
  - `share-projector --once` 冒烟退出码 0；`cargo clippy --workspace --all-targets -- -D warnings` 0 告警。
