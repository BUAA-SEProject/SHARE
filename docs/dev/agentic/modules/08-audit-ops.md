# Agentic Coding 模块证据记录：`08-audit-ops`

- **对应任务包（已归档）**：[`openspec/changes/archive/08-audit-ops/`](../../../../openspec/changes/archive/08-audit-ops/proposal.md)；**As-Built 现行规格**：[`openspec/specs/08-audit-ops.md`](../../../../openspec/specs/08-audit-ops.md)
- **负责人**：模块 08（本分支提交者）
- **开发分支**：`feat/08-audit-ops`

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | 行覆盖率（`cargo llvm-cov` / 前端构建） | 状态 |
| --- | --- | --- | --- | --- |
| DI19 同事务通知入队（AC30/39 前置） | `backend/crates/share-mod-ops/src/notification_writer.rs` → `enqueue_in_app_and_email` | `backend/crates/share-mod-ops/tests/notification_writer.rs` | 待实测 | PostgreSQL 测试验证通知、首个邮件待办及 Outbox 同事务提交和回滚 |
| 00-foundation §3.2 归档种子校验 | `backend/crates/share-mod-ops/src/bin/gen-dataset.rs` → `validate_seed` | 同文件单元测试，另运行 `gen-dataset --validate-seed` | 待实测 | 487 条归档校验通过，报告 65 条缺来源链接、422 条缺来源字段对象、64 条专利待关联 |

| `list_dead_letters`（AC30 前置） | `src/dead_letters.rs` → `list_dead_letters` | `tests/dead_letters.rs` | 待实测 | 真实 PostgreSQL 测试通过，覆盖权限、分页、过期尝试和错误码脱敏 |
| CR02 百万模拟记录生成 | `src/bin/gen-dataset/simulated.rs` → `generate_cr02` | 同文件的确定性与结构测试，另运行整集计数和 SHA-256 校验 | 待实测 | 百万条 JSONL 已实跑，四类数量与清单 SHA-256 一致。 `03` ETL 入库与压测待联调 |
| M1 487 条真实种子输入与 M2 模拟补充 | `src/bin/gen-dataset/seed.rs`、`simulated.rs`、`dataset.rs` | 归档保真测试及两份 JSONL 实跑验收 | 待实测 | 487 条真实输入含 64 条待关联专利，另生成 10,000 条模拟输入。两份清单哈希复核通过，`03` 入库待联调 |

| `list_notifications`、`read_notification` | `src/notifications.rs` | `tests/dead_letters.rs` 中通知和审计集成测试 | 待实测 | 真实 PostgreSQL 验证本人隔离、未读数、标读和幂等重放 |
| AC31 `query_audit` | `src/audit.rs` | 同上 | 待实测 | 验证管理员查询、普通账号 403、版本保留和敏感文本排除 |
| AC30、AC39 邮件退避及重发 | `src/notifier.rs`、`src/retry.rs` | `smtp_retries_and_manual_retry_target_only_the_failed_recipient` | 待实测 | PostgreSQL + Mailpit 覆盖过期领取、五档退避、死信、保留绑定、并发幂等及指定收件人重发 |

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | `src/bin/gen-dataset.rs` 归档校验入口 | 校验记录种类与去重键，输出字段缺失统计 | 归档转换规则需与 `03` 确认 |
| 代码续写与补全 | `src/lib.rs` 预留写入器工厂 | 接入 `NotificationTxWriter` 实现并复用共享 Outbox 写入函数 | 后台入口及 5 个 HTTP 操作已接入 |
| 代码解释与依赖梳理 | `00-foundation`、OpenAPI 与数据库迁移对照 | 查明审计字段可空性及通知响应缺口 | 已上报共享契约问题 |
| 单元测试与集成测试生成 | `gen-dataset.rs`、`tests/notification_writer.rs` | 验证归档统计、重复来源键、通知去重、Outbox 扇出及回滚 | 模块自动化覆盖 AC30/31/39，整链路集成待执行 |
| 调试与缺陷修复 | 管理员列表与审计分页语义复核 | 按 DI17 统一时间降序与 ID 升序，补齐分页和旧尝试回归测试 | 跨模块测试需集成构建 |

## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-08-01 | 在既有分工与审批约定下继续第 8 项开发 | v1.0 | Codex | 完成通知入队与归档校验两项，保留共享契约问题供组长确认 |
| P-08-02 | 按组长授权补齐其余模块功能 | v1.0 | Codex | 5 个 HTTP 操作及真实 PostgreSQL、Mailpit 验证 |

### 提示词正文摘录（脱敏）

```text
继续，帮我完成项目吧
组长评价这些问题都不重要，你自己把握即可，完成剩下的工作
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **AI 审查发现项**：历史归档中部分记录缺少交换契约字段。通知入队通过共享辅助函数发布 Outbox 事件，后台消费状态更新仍缺少共享辅助函数。
- **人工评审状态**：组长反馈允许模块自行处理共享契约缺口。独立代码审阅由 PR 评审补记。
- **关键 AI→人工修正案例**：用户反馈组长授权第 8 项自行取舍。代码按现有字段类型输出，后台在投递尝试表管理状态，补跑模块测试、Clippy 与全仓门禁。

## 5 实施决策与联调边界

- 现行 OpenAPI 的必填字符串及 UUID 类型保持不变。缺失的目标或操作者 ID 以零 UUID 表示，无目标类型或原因用空字符串。通知徽标使用 `unread_only=true` 的首屏 `total`。
- notifier 从共享 Outbox 找到邮件事件，使用独占的 `notification_delivery_attempts` 表记录领取租约、退避和终态。共享消费者表未提供更新辅助函数，后台不直接写它。查看邮件处理结果以投递尝试表为准。
- 管理员重发记录安全原因码及新尝试 ID，操作员提交的自由文本只用于计算幂等载荷摘要。SMTP 的远端确认与 PostgreSQL 提交之间仍有极短的重发窗口，单个重发周期使用稳定 Message-ID。
- 本模块测试用已提交的认领绑定和同事件两名收件人验证 AC30/39，未替代合并 `05` 后的完整认领链路。M1/M2 的 ETL 实际入库，仍归集成验收。CR02 可运行 `gen-dataset --generate-cr02-queries` 生成固定的 1,000 条请求模板。详情由实际入库的来源键解析 UUID，门户由合并后的学者目录解析 UUID；实际压测需部署整合环境。
- 实发验证需要 `SHARE_OPS_MAILPIT_HOST`。在 Compose 网络内使用 `mailpit`，宿主机使用 `127.0.0.1`。本次在 Compose 网络中运行测试。

### 验证结果

- `cargo test -p share-mod-ops` 通过 10 项测试，其中 SMTP 场景使用真实 Mailpit。
- `cargo clippy --workspace --all-targets -- -D warnings` 退出码 0。
- `make check-all` 退出码 0，文档、契约和 31 项工作区 Rust 测试通过。
- `cargo run -p share-projector -- --once` 退出码 0，空队列单轮报告 `processed_items=0`。实际发信和重发由模块集成测试覆盖。
- CR02 查询模板实跑输出 1,000 行，SHA-256 为 `e5676ca71dacafefa44c9860a64961603e6162ed8f2774f9d76f2b50589812b2`。

## 6 2026-12-23 至 2026-12-26 基线 3.0 演进与实测收口（DI36 / ADR11 / ADR12）

- **真实演进提交（`main`）**：
  - `2ebbba0` / `d8d7f03`（2026-12-23–24）：新增管理台总览 `GET /api/v1/admin/overview`（`get_admin_overview`）、统一审批收件箱 `GET /api/v1/admin/inbox`（`list_admin_inbox`）与单条审计详情 `GET /api/v1/admin/audit-logs/{audit_id}`（`get_audit_log`）。
  - `78bc54d` / `a0dbc8e`（2026-12-24）：支持 `SMTP_USERNAME` 并升级邮件通知为品牌化 Multipart HTML 模板。
  - `af12e28` / `ef64a44`（2026-12-25–26）：Wave 2–3 邮件投递与收件箱两阶段分页优化（`inbox.rs` / `notifier.rs`），以及 `share-api` 健康探针 `GET /api/v1/health`（`get_health`）正式纳管至 OpenAPI 3.0.0 归属 `08-audit-ops`（修正原 `08-ops-audit-notify` 拼写分裂）。
- **现行模块 CLI 与底座自洁**：模块 CLI `gen-dataset`（`src/bin/gen-dataset.rs`）；`share-projector` 新增 `housekeeping_worker` 周期自洁（`HOUSEKEEPING_INTERVAL_SECS`）配合迁移 `0014_wave0_autovacuum_and_housekeeping.sql` 与 `share-storage/tests/housekeeping.rs` 回归测试。
- **2026-12-26 隔离库实测结果（`05-real-test-and-coverage.txt` / `05b-per-crate-coverage.txt`）**：
  - `cargo test --workspace` 中 `share-mod-ops` 默认测试 **12 passed / 0 failed / 0 ignored**（`lib` 2 + `gen-dataset` 5 + `dead_letters` 4 + `notification_writer` 1）。
  - `cargo llvm-cov` 默认测试实测行覆盖率：**56.12%**（807 / 1,438 行，其中 `dead_letters.rs` **100.00%**、`http_support.rs` **92.73%**、`notifications.rs` **92.38%**、`lib.rs` **88.57%**、`simulated.rs` **87.50%**、`cr02_queries.rs` **80.95%**、`seed.rs` **80.28%**；`notifier.rs`/`retry.rs` 因依赖真实 Mailpit 未在默认纯库覆盖中计入）。

## 7 2026-12-29 线上管理台总览与 AI 治理缓存/索引优化

- **问题现象**：线上（`share.ubaa.top`）`GET /api/v1/admin/overview` 无缓存稳定耗时 `396–942 ms`（`scholars` 计数 `385 ms`）；`GET /api/v1/admin/ai/governance/overview` 重启冷启耗时 `9.96–19.2 s`；`GET /api/v1/admin/ai/governance/decisions` 因默认 `confidence ASC NULLS LAST, id DESC` 缺索引全表扫描 29 万行，P95 达 `2.64 s`（峰值 `6.66 s`）。
- **修复内容**：
  - [overview.rs](../../../../backend/crates/share-mod-ops/src/overview.rs) 与 [ai_http.rs](../../../../backend/crates/share-mod-etl/src/ai_http.rs)：增加 `20s TTL + 300s SWR + singleflight` 进程内缓存，并在 [main.rs](../../../../backend/apps/share-api/src/main.rs) 启动异步预热，消除重启冷启毛刺；
  - [ai_http.rs](../../../../backend/crates/share-mod-etl/src/ai_http.rs) 与迁移 [0023_ai_governance_and_overview_perf.sql](../../../../infra/postgres/migrations/0023_ai_governance_and_overview_perf.sql)：将 `decisions` 过滤展开为显式 SQL 条件（`undone_by_decision_id IS NULL`），新增 `(confidence ASC NULLS LAST, id DESC)` 部分与复合索引，并对无搜索词的 `count(*)` 增加 15s 缓存（写操作自动失效）。
