# Change Proposal: `05-portal-claim` — 学者门户展示维护、7 态认领闭环、100 并发审批与绑定争议

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR09, FR10, FR11, FR15, FR16`；DI：`DI12, DI14, DI18, DI19, DI32`
- **涉及验收场景**：`AC02, AC14, AC15, AC16, AC17, AC18, AC25, AC34, AC42, AC56, AC57, AC59`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-claim/`
- `docs/dev/agentic/modules/05-portal-claim.md`
- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）

**允许写入的数据存储对象**：
- `claim_applications`
- `claim_email_challenges`
- `orcid_oauth_states`
- `control_proofs`
- `ownership_bindings`
- `ownership_disputes`
- `scholars (portal display fields: biography/display_topic_ids/ordered_achievement_ids)`
- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 批准/驳回/撤销事务内通过 `state.tx_services.notification.enqueue_in_app_and_email(&mut tx, ...)` 写站内通知与异步邮件待办（已由 `00-foundation` 装配）。
- 在 `share-mod-claim/src/lib.rs` 实现 `binding_tx_writer()`（`BindingTxWriter::revoke_for_privacy_hide`）供 `06` 批准 `hide_portal` 时同事务撤销 active 绑定。
- 只读查询 `06` 拥有的 `organization_email_domains`（status=active）核验机构邮箱域名。

**禁止修改清单**：
- backend/crates/share-core/
- backend/crates/share-storage/
- backend/apps/
- infra/postgres/migrations/0001_initial_schema.sql
- 其他 share-mod-* 目录

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `edit_portal` | `wave1` | `http` | `PATCH /api/v1/scholars/{scholar_id}/portal` | `owner` | `yes` |
| `create_claim` | `wave1` | `http` | `POST /api/v1/claims` | `session` | `yes` |
| `get_claim` | `wave1` | `http` | `GET /api/v1/claims/{claim_id}` | `session` | `no` |
| `list_claims` | `wave1` | `http` | `GET /api/v1/claims` | `session` | `no` |
| `request_email_challenge` | `wave1` | `http` | `POST /api/v1/claims/{claim_id}/email-challenges` | `session` | `yes` |
| `verify_email_challenge` | `wave1` | `http` | `POST /api/v1/claims/{claim_id}/email-verifications` | `session` | `yes` |
| `start_orcid` | `wave1` | `http` | `GET /api/v1/claims/{claim_id}/orcid/start` | `session` | `no` |
| `complete_orcid` | `wave1` | `http` | `GET /api/v1/identity/orcid/callback` | `session` | `no` |
| `record_manual_proof` | `wave1` | `http` | `POST /api/v1/claims/{claim_id}/manual-control-evidence` | `admin` | `yes` |
| `supplement_claim` | `wave1` | `http` | `POST /api/v1/claims/{claim_id}/evidence` | `session` | `yes` |
| `withdraw_claim` | `wave1` | `http` | `POST /api/v1/claims/{claim_id}/withdraw` | `session` | `yes` |
| `decide_claim` | `wave1` | `http` | `POST /api/v1/claims/{claim_id}/decision` | `admin` | `yes` |
| `create_ownership_dispute` | `wave2` | `http` | `POST /api/v1/ownership-disputes` | `session` | `yes` |
| `withdraw_ownership_dispute` | `wave2` | `http` | `POST /api/v1/ownership-disputes/{dispute_id}/withdraw` | `session` | `yes` |
| `decide_ownership_dispute` | `wave2` | `http` | `POST /api/v1/admin/ownership-disputes/{dispute_id}/decision` | `admin` | `yes` |
| `list_disputes` | `wave2` | `http` | `GET /api/v1/ownership-disputes` | `session` | `no` |
| `get_dispute` | `wave2` | `http` | `GET /api/v1/ownership-disputes/{dispute_id}` | `session` | `no` |
| `release_binding` | `wave1` | `http` | `POST /api/v1/scholars/{scholar_id}/binding/release` | `owner` | `yes` |
