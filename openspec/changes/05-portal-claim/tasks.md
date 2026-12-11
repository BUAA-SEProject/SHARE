# Implementation Tasks: `05-portal-claim`

- [x] 1. 核对根目录约定、冻结底座、任务包、18 个 OpenAPI 操作与 Schema v2，按接口组拆分第 3–4 项。
- [x] 2. 在独占目录内实现领域类型、严格输入校验（`#[serde(deny_unknown_fields)]`）与显式错误映射。
- [ ] 3. 实现仓储层与跨模块同事务交接（调用 `state.tx_services` 与 `share-storage` 幂等/审计/Outbox 辅助函数，统一使用 `share_domain::outbox_events` 常量）。
  - [x] 3.1 创建及回读申请，核对材料、门户可见性、未决唯一性和多门户理由（AC14、AC57）。
  - [x] 3.2 补正与撤回，按内容变化更新版本，并使旧邮箱验证码、ORCID 授权状态及控制证明失效（AC15、AC18）。
  - [ ] 3.3 发送并校验机构邮箱验证码，覆盖机构域名匹配、发送频率限制、重发后旧码作废、到期、输错次数上限及成功后一次性使用。
  - [ ] 3.4 ORCID 发起与回调，分事务抢占和回写，覆盖换码失败、旧版本与渠道关闭（AC15、AC59）。
  - [ ] 3.5 人工证明、到期与提醒，覆盖单次版本递增、读取与周期任务的到期一致性（AC16、AC42）。
  - [ ] 3.6 审批与争用，覆盖事务内通知、尝试审计、重放及重复实体回避（AC16–18、AC34、AC57）。
  - [ ] 3.7 门户编辑、主动解绑和隐私隐藏写入器，核对即时编辑权限及公开状态（AC02、AC56）。
  - [ ] 3.8 争议创建、读取、撤回及决定，核对涉事方回避、绑定版本和撤销通知（AC25）。
- [ ] 4. 挂载不含 `/api/v1` 前缀的 Axum 0.8 `{param}` 子路由（或后台 `run_*_tick` / `[[bin]]` CLI），严格对照 `docs/dev/contracts/openapi.json` 校验路径、状态码与响应结构。
  - [ ] 4.1 `create_claim`、`get_claim`、`list_claims`、`supplement_claim`、`withdraw_claim`。
  - [ ] 4.2 `request_email_challenge`、`verify_email_challenge`、`start_orcid`、`complete_orcid`。
  - [ ] 4.3 `record_manual_proof`、`decide_claim`、`edit_portal`、`release_binding`。
  - [ ] 4.4 `create_ownership_dispute`、`list_disputes`、`get_dispute`、`withdraw_ownership_dispute`、`decide_ownership_dispute`。
- [ ] 5. 编写单元测试与 `specs/delta.md` 对应集成测试（单模块测试按 `00-foundation.md` 范例注入 mock `TxServices`），运行 `cd backend && cargo test -p share-mod-claim` 与 `make check-all` 全部通过。
- [ ] 6. 在本模块专属证据文件 `docs/dev/agentic/modules/05-portal-claim.md` 登记规范-代码映射、五类 AI 应用、提示词正文与 AI→人工修正案例（主控统一汇编总表）。
