# Agentic Coding 模块证据记录：`01-auth-sessions`

- **对应任务包（已归档）**：[01-auth-sessions](../../../../openspec/changes/archive/01-auth-sessions/proposal.md)；**As-Built 现行规格**：[`openspec/specs/01-auth-sessions.md`](../../../../openspec/specs/01-auth-sessions.md)；历史开发分支 `feat/01-auth-sessions`，初始输入版本 `0e27003`。
- **2026-12-02 / 检查点 1**：组员已确认模块认领；开发与自测由第 1 组 GPT 辅助。本轮只交付任务拆解和注册输入边界；无提交或 PR，等待人工检查。

## 1 规范—代码—测试映射

| 操作 / 验收 | 实现 | 本次核验 | 边界 |
| --- | --- | --- | --- |
| `register` / DI02 / AC01 的输入前置条件 | [RegisterRequest](../../../../backend/crates/share-mod-auth/src/registration.rs) | [7 项输入测试](../../../../backend/crates/share-mod-auth/tests/register_input.rs)：字段集合和类型、用户名、密码、显示名、邮箱匹配键、长度边界与无效邮箱、地址字面量 | 未接 HTTP、未创建账号、未发送邮件；AC01 仍为 `not_executed`。未测行覆盖率。 |
| 12 个 HTTP 操作与 2 个内部命令 | [模块任务清单](../../../../openspec/changes/archive/01-auth-sessions/tasks.md) | 对照 proposal、设计输入及 OpenAPI 引用的响应 Schema，区分鉴权和 HTTP 幂等 | 拆解不是实现；其余接口的实现与业务验收不计入本轮。 |

本次模块测试实际输出节选（不含凭据或请求内容）：

```text
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

`cargo test -p share-mod-auth`：1 项原有测试、7 项新增无数据库测试。`cargo clippy --workspace --all-targets -- -D warnings`：通过。本检查点另在基线加本轮 7 个变更文件的隔离副本运行 `make check-all`，避免校验器重写共享 `validation.json`。104 份 Markdown、423 个本地链接、契约检查通过；工作区 Rust 29 过、0 失败，无实时数据库测试跳过提示。提交前须针对届时的完整分支重新运行全部门禁。

## 2 五类 AI 应用及责任边界

| 类型 | 可核对的产出 | 边界与人工责任 |
| --- | --- | --- |
| 模块/代码生成 | 增加注册输入类型，区分收件地址与不区分大小写的唯一性匹配值 | 未生成注册处理器，不代表密码已安全入库。 |
| 续写与补全 | 在现有 crate 入口导出 `registration`，沿用已有 `/capabilities` 注册 | 没有替换路由、共享中间件或其他模块。 |
| 解释与梳理 | 将 proposal 的 14 个操作映射到分组清单，区分 2 个 HTTP 幂等写操作和 2 个内部命令 | 未把不存在的前端页面或跨模块 writer 分派给 01。 |
| 测试生成 | 用合成值覆盖 7 项注册输入测试；不输出密码，不加载真实账号 | 不代表 PostgreSQL、SMTP、浏览器或权限端到端验证。 |
| 调试与修复 | 下述 IDNA 长度反例首跑失败，修正测试构造后重跑通过 | 是 AI 自查，经测试验证；不是人工发现或人工签核。 |

## 3 实际提示词资产

**P-01-01 / v1.0 / 2026-12-02 / 第 1 组 GPT：模块接手与分段交付。** 本次效果：先拆清单、实现一项输入边界后停下人工复核。原始工程指令如下（只有接口或请求头名称，没有真实凭据）：

```text
请作为 SHARE 项目的模块开发工程师，接手 OpenSpec 任务包 `openspec/changes/01-auth-sessions/`。

硬性约束（违反任意一条均视为失败）：
1. 开始编码前，必须先完整阅读：
   - 根目录 `AGENTS.md`
   - 已冻结底座说明 `openspec/specs/00-foundation.md`
   - 本任务包全部 4 份文件：`openspec/changes/<change-id>/{proposal.md,design.md,specs/delta.md,tasks.md}`
   - `docs/dev/contracts/openapi.json` 中本模块对应的路径与 Schema 定义
2. 严禁修改 `proposal.md` 白名单之外的任何共享文件（尤其是 `share-core`、`share-storage`、`0001_initial_schema.sql`、`backend/apps/*`、`frontend/src/router/index.ts` 及其他模块目录）。跨模块同事务一律通过 `state.tx_services` 调用冻结 trait 并在本 crate 导出自己的 `*_tx_writer()`；后台任务直接实现本 crate 预接的 `run_*_tick`；前端路由一律写在各自 `features/*/routes.ts`。如发现底座缺口立即停止并上报。
3. 后端所有外部输入结构体必须启用 `#[serde(deny_unknown_fields)]`，对外 ID 一律使用 `public_id` 小写 UUID，子路由不含 `/api/v1` 前缀且路径参数用 Axum 0.8 `{param}` 语法，Outbox 事件统一引用 `share_domain::outbox_events` 常量；严格按 `proposal.md` 操作表逐项执行鉴权、版本号乐观锁与幂等（仅 **HTTP** `idempotent: yes` 操作强制 `Idempotency-Key` 头并调用 `acquire_idempotency` / `complete_idempotency_in_tx` / `release_idempotency`；内部 `process_batch` 按 `(task_id, batch_seq)` 批次回执保证幂等；`idempotent: no` 如注册/登录/退出不强加幂等头），并写脱敏审计。前端严格遵守 `00-foundation.md` §3.3 共享路由表，JSON 请求使用 `frontend/src/api/client.ts` 的 `apiClient`，multipart 上传使用 `uploadImportFile`，ORCID 302 授权启动使用浏览器顶层导航 `startOrcidNavigation`。
4. 写代码前先按 `proposal.md` 接口组/页面清单将 `tasks.md` 细化为原子子项；预计超过 1 小时的任务，每完成 `tasks.md` 中 2 个子项即勾选 `- [x]` 并暂停汇报当前 diff 与测试结果，待人工确认后再继续。
5. 提交前必须运行本模块 `design.md` 中的验证命令、`cargo clippy --workspace --all-targets -- -D warnings`（或前端 `npm run type-check && npm run build`）以及 `make check-all`，并贴出真实输出；同步按模板完善 `docs/dev/agentic/modules/<change-id>.md`（规范映射、五类 AI 应用、提示词正文与版本、AI/人工审查对比及修正案例）。严禁虚报测试通过。
```

## 4 AI 自查与人工复核

- **观察与修正**：首次执行新增测试时 6 过、1 失败。原 IDNA 反例用重复汉字构造，实际编码后仍在长度上限内，不能用来证明超限拒绝。改为 14 个 `bücher` 标签和 63 字符本地部分，规范化后为 259 字符（限制 254），重跑新增测试 7/7 通过。没有放宽校验或移除断言。
- **人工复核**：本检查点尚无人工审查反馈或修正案例；组员确认模块编号不等于确认实现。待实际反馈后记录差异、决定与复测结果。

## 5 2026-12-02 / 检查点 2：恢复与凭据输入

**人工指令 P-01-02 / v1.0 原文**：`确认`。上下文是同意开展 2.2、2.3，未要求提交、未签核业务验收，也没有提出人工修正。其余范围与 P-01-01 相同。

| 子项 / 操作 | 规范与实现 | 本轮验证及边界 |
| --- | --- | --- |
| 2.2 `activate_account`、`resend_activation`、`request_password_reset` | DI02 / DI03；[请求类型](../../../../backend/crates/share-mod-auth/src/auth_inputs.rs)；后两者复用同一个邮箱请求类型与注册的规范化函数 | 测试邮箱大小写、IDNA、加号和点号；激活与重置令牌字段不可互换，值不被改写。不表示已发送邮件或验证令牌有效期。 |
| 2.3 `login`、`change_password`、`confirm_password_reset` | DI02 / DI03；[共用字段与 JSON 对象校验](../../../../backend/crates/share-mod-auth/src/input_fields.rs)；改密/重置须与服务端取得的用户名比对 | 验证新密码与登录密码的 12–128 Unicode 字符边界；旧密码是原样交给核验器的字符串，不套用新密码长度规则。未连接账号核验、会话或数据库写入。 |

**AI 产出与复核**：抽出注册与恢复共用的输入规则，生成[本轮 8 项测试](../../../../backend/crates/share-mod-auth/tests/auth_inputs.rs)。补测了上轮未覆盖的 JSON 位置数组、重复键和未知键，不先转为会吞掉重复键的键值表；有效 JSON 的字段错误不回显输入。本轮检验的是反序列化错误类别，**不是已挂载 HTTP 的 400/422 响应**。此项属于 AI 自查，不记作人工修正。

模块实际输出：`running 1 test`、`running 8 tests`、`running 7 tests`，三组均 `0 failed`；全工作区 Clippy 在 `-D warnings` 下通过。业务 AC 和行覆盖率状态不变。

隔离副本（基线加全部 10 个变更文件）执行 `make check-all`：`MAKE_CHECK_ALL_EXIT=0 RUST_PASSED=37 RUST_FAILED=0 LIVE_DB_SKIP_MESSAGES=0`；104 份 Markdown、426 个本地链接，无坏链。

## 6 2026-12-02 / 检查点 3：管理端输入与注册事务

- **授权与提示词**：组员在检查点 2 后恢复了既有任务，沿用 P-01-01 v1.0 的完整指令和上轮提出的 `2.4`、`3.1` 范围；没有新增人类评审意见、签核或修正案例。
- **2.4 / `list_accounts`、`set_account_status` / DI01、DI03、DI17**：[输入与后台列表游标](../../../../backend/crates/share-mod-auth/src/admin_inputs.rs)；[4 项输入测试](../../../../backend/crates/share-mod-auth/tests/admin_inputs.rs)。默认每页 20、合法范围 1–50；列表可筛 pending，管理写操作仅接受 active/disabled。已有对象版本 ≥1；目标 ID 必须是小写标准 UUID；损坏游标与其他参数错误分开。查询、权限和更新时的版本比较仍未实现。
- **3.1 / `register` / DI02、AC01 的仓储前置条件**：[准备和事务写入](../../../../backend/crates/share-mod-auth/src/registration/pending.rs)；[注册仓储测试](../../../../backend/crates/share-mod-auth/tests/register_store.rs)。成功在调用方事务内写入 pending 账号、30 分钟激活令牌摘要和脱敏审计；24 小时保留期自账号创建计算，实际到期清理由 3.13 承担。并发重复时不写第二个账号或令牌，允许调用方仅提交失败审计。未开放注册 HTTP 路由或发送邮件。
- **密码存储决策**：Argon2id v19，19 MiB、2 轮、并行度 1、16 字节独立随机盐、32 字节输出；PHC 自描述格式。哈希不占用数据库事务，阻塞工作线程最多并行 4 个。参数升级应在未来的登录核验旧 PHC 成功之后重新生成盐和新 PHC，不能二次哈希存量 PHC；升级及性能尚未实测。激活值来自 32 字节系统随机数，数据库仅存 SHA-256 摘要；公开响应与投递材料分离。
- **AI 开发、续写与自查**：沿用上轮 DTO 和冻结审计接口，补全仓储、错误分支与测试。测试分别覆盖真实提交的跨连接可见性、显式回滚、审计写失败、并发冲突、大小写与 IDNA 唯一性。实际在 3 个 SQLx 隔离库加载冻结迁移；另有 1 项不依赖数据库的关闭渠道测试。未对 HTTP、SMTP、自动清理、恢复或完整 AC 作通过判断。
- **验证节选**：`cargo test -p share-mod-auth` 五组分别为 1、4、8、7、4 项，24 过、0 失败；`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo fmt -p share-mod-auth -- --check` 通过。尚未提交，仍须在最后提交前重跑全部命令。
- **全仓门禁**：基线加全部 14 个变更文件的隔离副本运行 `make check-all`：`MAKE_CHECK_ALL_EXIT=0 RUST_PASSED=45 RUST_FAILED=0 LIVE_DB_SKIP_MESSAGES=0`；104 份 Markdown、430 个本地链接，无坏链。60 个业务验收场景保持 `not_executed`。

## 7 2026-12-07 / 检查点 4（阶段 1：`3.2–3.13` 全部仓储与事务）

- **授权与协作模式**：组员选择“阶段 1 连跑 `3.2–3.13` 后暂停汇报”（选项 B），由主控智能体按每 2 项一轮（R1–R6）拆解并指挥本地 Codex CLI（`gpt-6.2-astra` / `xhigh`）定向编码，每轮结束后由主控在 WSL2 离线环境独立执行白名单审计、`cargo fmt`、`cargo test -p share-mod-auth --offline` 与 `cargo clippy --workspace --all-targets --offline -- -D warnings`。尚未提交或推送，所有 7 个业务验收场景（`AC01, AC02, AC03, AC04, AC36, AC47, AC59`）仍保持 `not_executed`。

| 轮次 / 子项 | 规范与实现 | 本轮验证及边界 |
| --- | --- | --- |
| R1 / `3.2`–`3.3` | DI02 / DI03 / `00-foundation.md` §3.3；[限流](../../../../backend/crates/share-mod-auth/src/rate_limit.rs)、[邮件与事务编排](../../../../backend/crates/share-mod-auth/src/mail.rs) | [mail_rate.rs](../../../../backend/crates/share-mod-auth/tests/mail_rate.rs)（5 项）与 [account_mail.rs](../../../../backend/crates/share-mod-auth/tests/account_mail.rs)（5 项）：IP 20/h、邮箱 5/h、60s 重发间隔、跨连接池重启保持、并发序列化、冻结控制台链接、本地 TCP Mock SMTP 成功/拒收/断线回滚与零明文审计。 |
| R2 / `3.4`–`3.5` | DI02；[激活与重发](../../../../backend/crates/share-mod-auth/src/activation.rs)、[登录核验与锁定](../../../../backend/crates/share-mod-auth/src/login.rs)、[密码共用](../../../../backend/crates/share-mod-auth/src/password.rs) | [activation_and_login.rs](../../../../backend/crates/share-mod-auth/tests/activation_and_login.rs)（7 项）：激活一次消费与并发防双消费、重发统一应答与 SMTP 失败保旧令牌、未知用户/错密同 401、5 次失败 15 分钟锁定、每 IP 每分钟 20 次限流与弱 PHC 登录升级。 |
| R3 / `3.6`–`3.7` | DI02 / DI04；[会话管理](../../../../backend/crates/share-mod-auth/src/sessions.rs) | [sessions.rs](../../../../backend/crates/share-mod-auth/tests/sessions.rs)（8 项）：双时限（30m/12h）、6 次与 8 并发登录淘汰最早会话、复用 `lookup_active_session` 滑窗与 `derive_csrf_token` 确定性派生、实时读取 `ownership_bindings`、退出仅撤当前会话。 |
| R4 / `3.8`–`3.9` | DI02 / DI03 / DI17；[密码重置与改密](../../../../backend/crates/share-mod-auth/src/password_ops.rs) | [password_ops.rs](../../../../backend/crates/share-mod-auth/tests/password_ops.rs)（8 项）：重置统一应答、15 分钟一次性与并发单胜者、禁用账号不恢复、撤销全部旧会话；`change_password` DI17 幂等重放/冲突/失败释放，零明文凭据持久化。 |
| R5 / `3.10`–`3.11` | DI01 / DI03 / DI04 / DI17；[后台账号查询与状态](../../../../backend/crates/share-mod-auth/src/admin.rs) | [admin_accounts.rs](../../../../backend/crates/share-mod-auth/tests/admin_accounts.rs)（9 项）+ `admin::status::tests`（2 项）：实时核权、通配符转义搜索、同时间戳 keyset 分页、非本人邮箱脱敏、自禁/末位管理员/双管理员并发互禁防护、禁用撤会话且保留绑定、DI17 幂等。 |
| R6 / `3.12`–`3.13` | DI01 / DI02 / AC04 / AC47；[维护与到期清理](../../../../backend/crates/share-mod-auth/src/maintenance.rs) | [maintenance.rs](../../../../backend/crates/share-mod-auth/tests/maintenance.rs)（13 项）：`set_admin_role` 与 `set_account_status` 共用全局管理员护栏锁、操作者 DI17 幂等、不开放 HTTP；`expire_pending_accounts` 逐条清理满 24h 无关联 pending 并释放唯一性，异常有效会话或外键关联跳过告警并留最小审计。 |

- **本轮真实修正与架构纠偏案例**：
  1. **R1-fix（离线构建依赖修正）**：R1 初版引入了 `lettre` 与 `mailparse`，主控在 WSL2 独立验收时发现构建环境无外网访问导致依赖拉取失败。主控指令 Codex 定向返工，移除这两个外部 crate，改为仅复用 `backend/Cargo.lock` 已缓存的 `tokio`、`rustls`、`rustls-pki-types`、`webpki-roots` 实现标准 RFC 5321 SMTP 客户端（支持明文 Mailpit、STARTTLS 与 `AUTH PLAIN`）及纯 Rust 测试解析器；返工后离线编译与 34/34 测试一次通过。
  2. **R6 边界冲突纠偏（无降级闭环）**：主控初版 R6 提示词要求 `operator_id` 1..=128 字符且 `actor_key` 拼为 `operator:{operator_id}`，Codex 编码前对照 `0001_initial_schema.sql` 发现 `idempotency_records.actor_key` 为 `varchar(128)`（`9 + 128 = 137 > 128`），按规程主动停止并上报。主控核对后将 `actor_key` 调整为固定 80 字符的 `operator:sha256:{sha256_hex(operator_id)}`，既零修改冻结迁移，又完整保留 1..=128 字符维护者 ID 上限，重跑 R6 一次性通过全部 13 项测试。
- **阶段 1 真实验证输出摘要**：
  - `cargo test -p share-mod-auth --offline`：**81 passed; 0 failed; 0 ignored**（12 个测试目标：`lib` 3、`account_mail` 5、`activation_and_login` 7、`admin_accounts` 9、`admin_inputs` 4、`auth_inputs` 8、`mail_rate` 5、`maintenance` 13、`password_ops` 8、`register_input` 7、`register_store` 4、`sessions` 8）。
  - `cargo clippy --workspace --all-targets --offline -- -D warnings`：通过（0 告警）。
  - `cargo fmt -p share-mod-auth -- --check`：通过。
  - **未验证边界**：阶段 2（`4.1–4.7` HTTP 路由挂载、契约响应头/Cookie 属性测试及 `set-admin-role` / `expire-pending-accounts` CLI `[[bin]]` 入口）与阶段 3（`5.1–5.5` AC 场景联调、`make check-all` 全仓门禁与最终证据完善）尚未执行。

## 8 2026-12-08 / 检查点 5（阶段 2–3 完工：`4.1–4.7`、`5.1–5.5`、`6.1`）

- **授权与协作模式**：组员授权连续直达完工（R7–R11）；由主控按轮次编排并指挥本地 Codex CLI（`gpt-6.2-astra` / `xhigh`）编码，每轮由主控在 WSL2 独立运行 `cargo fmt`、`cargo test -p share-mod-auth --offline` 与 `cargo clippy --workspace --all-targets --offline -- -D warnings`，最后运行全仓 `make check-all` 并核验白名单。全部 7 个业务验收场景（`AC01, AC02, AC03, AC04, AC36, AC47, AC59`）在系统文档中仍保持 `not_executed`，跨模块端到端段留待 M1 合入后在 `backend/apps/share-api/tests/` 联调验证。

### 8.1 规范—代码—测试映射（阶段 2–3）

| 轮次 / 子项 | 规范与实现 | 自动化测试与真实边界 |
| --- | --- | --- |
| R7 / `4.1`–`4.2` | `proposal.md` 操作表 / DI02 / DI04；[HTTP 路由与 StrictJson](../../../../backend/crates/share-mod-auth/src/http.rs)、[模块路由导出](../../../../backend/crates/share-mod-auth/src/lib.rs) | [http_auth_session.rs](../../../../backend/crates/share-mod-auth/tests/http_auth_session.rs)（5 项）：挂载 `register`（201）、`activate_account`、`resend_activation`、`login`、`get_session`、`logout`（均无强制幂等头）；覆盖损坏 JSON 400、字段错 422（不回显）、超 64 KiB 413、Cookie（`HttpOnly`/`SameSite=Lax`/`Path=/`/`Max-Age=43200`/按环境 `Secure`）、CSRF 头体一致与退出 CSRF 校验及清 Cookie。 |
| R8 / `4.3`–`4.4` | `proposal.md` 操作表 / DI01 / DI03 / DI17；[http.rs](../../../../backend/crates/share-mod-auth/src/http.rs)、[lib.rs](../../../../backend/crates/share-mod-auth/src/lib.rs) | [http_password_and_admin.rs](../../../../backend/crates/share-mod-auth/tests/http_password_and_admin.rs)（4 项）：挂载 `request_password_reset`、`confirm_password_reset`、`change_password`（强制 CSRF + `Idempotency-Key`）、`list_accounts`、`set_account_status`（`{account_id}`，强制 CSRF + `Idempotency-Key`）；静态核对全部 12 个 HTTP 路由与 `proposal.md` / `openapi.json` 一一对应。 |
| R9 / `4.5`–`4.7` | DI01 / DI02 / DI24 / AC59；[set-admin-role CLI](../../../../backend/crates/share-mod-auth/src/bin/set_admin_role.rs)、[expire-pending-accounts CLI](../../../../backend/crates/share-mod-auth/src/bin/expire_pending_accounts.rs)、[CLI 参数解析](../../../../backend/crates/share-mod-auth/src/maintenance/cli.rs) | [capabilities_and_cli.rs](../../../../backend/crates/share-mod-auth/tests/capabilities_and_cli.rs)（6 项）：核验预注册唯一 `/capabilities` 5 布尔字段与 8 种配置组合（零配置泄露）；子进程实测两个 `[[bin]]` 入口的合法执行、参数/业务拒绝非零退出、幂等重放与清理报告；明确 `expire-pending-accounts` 仅单次执行、不冒充已部署调度器。 |
| R10 / `5.1`–`5.4` | `delta.md`（AC01–AC04, AC36, AC47, AC59） | [acceptance_auth.rs](../../../../backend/crates/share-mod-auth/tests/acceptance_auth.rs)（7 项）：按 `00-foundation.md` §4 使用模块 Router + SQLx 隔离库 + 本地 TCP Mock SMTP + 真实 CLI 子进程覆盖本模块全部 7 个 AC 的模块内职责，并在测试注释显式标明 M1 跨模块联调边界（AC59 `start_orcid`、AC02 `edit_portal`/公开读、AC36 隔离恢复/独立撤销审计重放/冻结编辑）。 |

### 8.2 五类 AI 应用总结（全模块 R1–R10）

| 类型 | 实际产出与工具角色 | 人工/主控验证与边界 |
| --- | --- | --- |
| 模块/代码生成 | Codex 按主控拆分的 10 轮提示词生成限流、离线 SMTP、激活、登录、会话、密码重置/改密、管理查询/状态、维护清理、12 个 HTTP 路由与 2 个 CLI。 | 主控逐轮执行白名单 Diff 审计与 WSL2 真机测试；不轻信模型自述。 |
| 续写与补全 | 在既有 `registration`、`auth_inputs`、`admin_inputs` 与预注册 `/capabilities` 基础上增量扩展。 | 保持既有 `stage_in_tx` 等测试与共享冻结底座零破坏。 |
| 解释与梳理 | 核对 14 个操作（12 HTTP + 2 CLI）、仅 2 个 HTTP 幂等写操作、外键 `RESTRICT/CASCADE` 清理边界及跨模块 M1 边界。 | 明确标记 60 个系统 AC 保持 `not_executed`，不将单模块测试冒充全系统签核。 |
| 测试生成 | 从基线 24 项扩展至 **103 项**自动化测试（含真实 PostgreSQL `#[sqlx::test]`、本地 TCP Mock SMTP、并发 `pg_locks` 竞态及真实 CLI 子进程测试）。 | 全部 103 项均由主控在 WSL2 真实执行通过；未测行覆盖率。 |
| 调试与修复 | 完整记录 3 例真实跨轮修正（R1-fix 离线 SMTP 去外网依赖、R6 `actor_key` 128 字符冲突零降级闭环、R10 `hash_password` 并发槽位 503 修复）。 | 全部经复测回归 103/103 全绿与 Clippy 0 告警确认；待人工最终评审与签核。 |

### 8.3 提示词资产索引（阶段 1–3）

- **P-01-03 / v1.0 / 2026-12-07 / 人工指令**：`选B`（授权阶段 1 连跑 `3.2–3.13` 后暂停汇报）及后续 `继续`、`我希望我挂一晚上直接完工`（授权连续完成 `4.1–6.1`）。
- **P-01-R1..R10 / v1.0 / 2026-12-07–08 / 主控编排指令（下发给 Codex `gpt-6.2-astra`）**：每轮均以结构化提示词限定 2–4 个原子子项、必读规范清单、严格白名单、零明文凭据禁令与离线依赖约束，依次驱动 R1（`3.2+3.3`）、R1-fix（离线 SMTP）、R2（`3.4+3.5`）、R3（`3.6+3.7`）、R4（`3.8+3.9`）、R5（`3.10+3.11`）、R6（`3.12+3.13` 含 `actor_key` 修订）、R7（`4.1+4.2`）、R8（`4.3+4.4`）、R9（`4.5–4.7`）、R10（`5.1–5.4`）。提示词均不含真实密码、Cookie、令牌或 `.env` 内容。

### 8.4 R10 真实调试与修复案例

- **现象**：R10 新增的 7 项并行 AC 测试首跑 `6 passed; 1 failed`，`ac47_expire_pending_releases_uniqueness_and_invalidates_old_token` 收到 `503` 而非 `201`。
- **根因定位**：主控核查 [password.rs](../../../../backend/crates/share-mod-auth/src/password.rs) 发现 `verify_password` 使用 `HASH_SLOTS.acquire().await` 排队等待，而 `hash_password` 使用了 `HASH_SLOTS.try_acquire()` 零等待；当 7 个并行测试同时占满 4 个 Argon2id 槽位时，`hash_password` 立即返回 `503 HASH_CAPACITY`（在生产高并发登录+注册场景下同样会误杀请求）。
- **修复与复测**：主控将 `hash_password` 改为 `tokio::time::timeout(Duration::from_secs(5), HASH_SLOTS.acquire()).await`，既保留 4 槽位背压保护与超载时的 `503 HASH_CAPACITY`（`retryable: true`），又消除瞬时并发误杀；复测 `acceptance_auth.rs` 7/7 通过、全模块 **103/103 通过**。

### 8.5 提交前最终门禁记录（`5.5`）

- `cargo test -p share-mod-auth --offline`：**103 passed; 0 failed; 0 ignored**（`lib` 3、`acceptance_auth` 7、`account_mail` 5、`activation_and_login` 7、`admin_accounts` 9、`admin_inputs` 4、`auth_inputs` 8、`capabilities_and_cli` 6、`http_auth_session` 5、`http_password_and_admin` 4、`mail_rate` 5、`maintenance` 13、`password_ops` 8、`register_input` 7、`register_store` 4、`sessions` 8）。
- `cargo clippy --workspace --all-targets --offline -- -D warnings`：**0 告警通过**。
- `cargo fmt -p share-mod-auth -- --check`：**通过**。
- `make check-all`（WSL2 离线模式 `UV_OFFLINE=1 CARGO_NET_OFFLINE=true make check-all`，退出码 `0`）：
  - `check-docs`：104 份 Markdown、458 个本地链接（0 坏链）、182 个文件扫描（0 敏感信息泄露）、97 个操作双射一致、60 个验收场景保持 `not_executed`。
  - `check-contracts`：`status: passed`（97 操作、116 字段、32 规则、40 Schema、31 示例）。
  - `check-rust`：`cargo test --workspace` 全工作区通过（含 `share-api` `foundation_freeze` 7 项、`share-mod-auth` 103 项及全部其余 crate，0 失败）。

## 9 2026-12-24 至 2026-12-26 基线 3.0 演进与实测收口

- **真实演进提交（`main`）**：
  - `78bc54d`（2026-12-24）：支持 `SMTP_USERNAME` 认证配置。
  - `a0dbc8e`（2026-12-24）：注册激活与密码重置邮件升级为品牌化 Multipart HTML 模板。
  - `d8d7f03`（2026-12-24）：上线后台角色管理接口 `POST /api/v1/admin/accounts/{account_id}/role`（`set_account_role`，支持防自降权与末位管理员保护，对齐 `DI01` / `AC62`），支撑 `AdminUsersView.vue`；原 CLI 仅授角色规则在 Baseline 3.0 调整为“CLI + 后台双轨”。
  - `c6155ca`（2026-12-25）：Wave 1 性能与连接池/认证加固（`share-mod-auth` 同步优化）。
- **现行接口与模块 CLI**：13 个 HTTP 操作 + 2 个内部 CLI 二进制（`set-admin-role`、`expire-pending-accounts`），独占表覆盖 `accounts`、`sessions`、`auth_tokens`（Schema v2.20）。
- **2026-12-26 隔离库实测结果（`05-real-test-and-coverage.txt` / `05b-per-crate-coverage.txt`）**：
  - 20 份 SQL 迁移（`0001`–`0020`）全量重放 + `verify_schema_v2.sql` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 0 告警。
  - `cargo test --workspace` 中 `share-mod-auth` 默认测试 **106 passed / 0 failed / 0 ignored**（含 `lib` 5 项及 15 个集成测试套件）。
  - `cargo llvm-cov` 默认测试实测行覆盖率：**91.24%**（2,927 / 3,208 行，区域覆盖率 82.82%，函数覆盖率 85.37%，**达标 ≥80% 且超过 90%**）。
