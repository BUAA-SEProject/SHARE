# Agentic Coding 模块证据记录：`01-auth-sessions`

- **对应任务包**：[01-auth-sessions](../../../../openspec/changes/01-auth-sessions/proposal.md)；分支 `feat/01-auth-sessions`，输入版本 `0e27003`。
- **2026-12-02 / 检查点 1**：组员已确认模块认领；开发与自测由第 1 组 GPT 辅助。本轮只交付任务拆解和注册输入边界；无提交或 PR，等待人工检查。

## 1 规范—代码—测试映射

| 操作 / 验收 | 实现 | 本次核验 | 边界 |
| --- | --- | --- | --- |
| `register` / DI02 / AC01 的输入前置条件 | [RegisterRequest](../../../../backend/crates/share-mod-auth/src/registration.rs) | [7 项输入测试](../../../../backend/crates/share-mod-auth/tests/register_input.rs)：字段集合和类型、用户名、密码、显示名、邮箱匹配键、长度边界与无效邮箱、地址字面量 | 未接 HTTP、未创建账号、未发送邮件；AC01 仍为 `not_executed`。未测行覆盖率。 |
| 12 个 HTTP 操作与 2 个内部命令 | [模块任务清单](../../../../openspec/changes/01-auth-sessions/tasks.md) | 对照 proposal、设计输入及 OpenAPI 引用的响应 Schema，区分鉴权和 HTTP 幂等 | 拆解不是实现；其余接口的实现与业务验收不计入本轮。 |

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
