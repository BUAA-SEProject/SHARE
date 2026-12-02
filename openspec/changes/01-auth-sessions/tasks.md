# Implementation Tasks: `01-auth-sessions`

基线 `0e27003`（Baseline 2.2 / Architecture 1.4）。按叶子项计数，每两项暂停人工复核；勾选只代表本项，不更改任何 AC 的 `not_executed` 状态。仅本后端模块，无前端页面所有权。

## 1 接手与接口边界
- [x] 1.1 读完 `AGENTS.md`、冻结底座、本包四文件及 OpenAPI 中 12 个 HTTP 操作的参数、请求、响应与引用 Schema；按接口组拆分本清单，另列 2 个内部命令。

## 2 领域输入（业务错误 422；损坏 JSON 400；不回显字段值）
- [x] 2.1 `register`：严格四字段 DTO 与 DI02 用户名、密码、显示名、邮箱/IDNA 校验；用无数据库单测覆盖边界、规范化与未知字段。
- [x] 2.2 `activate_account`、`resend_activation`、`request_password_reset`：激活令牌/邮箱请求 DTO 与校验测试；同邮箱规范化口径。
- [x] 2.3 `login`、`change_password`、`confirm_password_reset`：凭据相关请求 DTO 与校验测试；不改写密码，不回显输入。
- [x] 2.4 `list_accounts`、`set_account_status`：严格分页/状态查询与管理写入 DTO、路径小写 UUID、已有对象版本 ≥1、理由边界测试。

## 3 仓储与事务（仅独占三表；共享写入走冻结辅助函数）
- [x] 3.1 `register`：专用密码哈希与升级参数，创建 pending、唯一保留 24 小时、签发仅存摘要的 30 分钟激活令牌。
- [ ] 3.2 `register` / `resend_activation` / `request_password_reset`：来源 IP 与邮箱限额、重发间隔、重启保持、并发边界；审计仅存脱敏信息。
- [ ] 3.3 激活/重置邮件：按 `public_base_url` 生成冻结的两条控制台链接；实测 SMTP 未配置/失败不留半成品或可误用令牌。
- [ ] 3.4 `activate_account` / `resend_activation`：一次消费与账户状态变更原子提交；重发替换旧令牌，统一应答。
- [ ] 3.5 `login`：密码核验、失败计数与锁定、IP 限流；区分核验后的账号状态，未知用户和错误密码不区分。
- [ ] 3.6 `login`：串行限制 5 个有效会话；双时限、Cookie 与 CSRF 摘要、最早会话撤销，测试并发登录。
- [ ] 3.7 `get_session` / `logout`：复用共享鉴权与滑窗；实时读取有效绑定，刷新返回同一 CSRF；退出只撤当前会话。
- [ ] 3.8 `request_password_reset` / `confirm_password_reset`：统一应答、15 分钟一次性、并发消费、撤销令牌与全部旧会话、禁用账号不恢复。
- [ ] 3.9 `change_password`：会话 + CSRF、验证旧密码、撤销全部会话；按 DI17 获取键、事务完成或失败释放，不持久化明文凭据。
- [ ] 3.10 `list_accounts`：限管理员，过滤、游标、首屏总数，非本人邮箱脱敏，不返回凭据摘要。
- [ ] 3.11 `set_account_status`：管理员 + CSRF + DI17；期望版本、自禁/末位管理员防护、禁用撤会话、保留绑定，脱敏成功/失败审计。
- [ ] 3.12 `set_admin_role`：校验维护者及理由；并发保护最后一个有效管理员，审计拒绝与成功，不开放 HTTP。
- [ ] 3.13 `expire_pending_accounts`：只清理满 24 小时且无有效会话/业务关联的 pending，释放唯一性，异常关联告警与最小审计。

## 4 路由、命令入口与契约测试
- [ ] 4.1 挂载 `register`、`activate_account`、`resend_activation`；测试 201/200 与错误契约，无强制幂等头。
- [ ] 4.2 挂载 `login`、`get_session`、`logout`；校验 Cookie 属性、CSRF 响应头与正文一致、退出需 CSRF，无幂等头。
- [ ] 4.3 挂载三个密码操作；区分公开重置与会话改密，只有 `change_password` 强制 HTTP 幂等键。
- [ ] 4.4 挂载 `list_accounts` 和 `set_account_status`（`{account_id}`）；仅后者强制 HTTP 幂等键。校验权限、版本与输出字段。
- [ ] 4.5 核验预注册 `get_capabilities` 的 5 个布尔字段及配置缺失行为；不重复注册、不返回配置。
- [ ] 4.6 `set-admin-role` 受限 CLI：显式目标、操作者和理由，校验失败返回非零。
- [ ] 4.7 `expire-pending-accounts` 内部 CLI：验证清理入口与周期运行交接，不冒充已部署调度器。

## 5 验证与证据
- [ ] 5.1 AC01 / AC59：模块 Router + PostgreSQL + SMTP 测试替身覆盖注册完整链及关闭渠道；ORCID 跨模块段留给 M1。
- [ ] 5.2 AC02 / AC04：覆盖禁用、旧会话、恢复及最后管理员并发保护；门户跨模块段留给 M1。
- [ ] 5.3 AC03 / AC47：验证令牌重放、旧会话失效、到期清理及同名重新注册。
- [ ] 5.4 AC36：验证本模块对撤销后会话的拒绝；隔离恢复、撤销重放与冻结编辑须列出跨模块联调边界。
- [ ] 5.5 提交前运行 `cargo test -p share-mod-auth`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `make check-all`，保留脱敏输出，核验 diff 白名单。
- [ ] 6.1 完成本模块证据的规范映射、五类 AI 应用、提示词正文与版本；按实际反馈记录人工修正、复测与待验事项，不代签。
