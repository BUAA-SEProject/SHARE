# As-Built Spec: `05-portal-claim` — 学者门户维护、7 态认领闭环与归属争议

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/05-portal-claim/`](../changes/archive/05-portal-claim/proposal.md)
- **对应需求与规则**：`FR09, FR10, FR11, FR15, FR16`；`DI12, DI14, DI18, DI19, DI32`；`AC02, AC14–AC18, AC25, AC34, AC42, AC56, AC57, AC59`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-claim/`（11 个 `src/` 文件：`lib.rs`、`http.rs`、`input.rs`、`claims.rs`、`claims/{decision,email,portal}.rs`、`orcid.rs`、`disputes.rs`、`handoffs.rs`；测试：`tests/input_contract.rs`、`tests/claim_transactions.rs`、`tests/cases/email.rs`）。
- **独占 PostgreSQL 表（6 张）**：`claim_applications`、`claim_email_challenges`、`orcid_oauth_states`、`control_proofs`、`ownership_bindings`、`ownership_disputes`；另负责更新 `scholars` 的门户展示字段（`biography`、`display_topic_ids`、`ordered_achievement_ids` 与 `portal_version`）。
- **对象存储**：私有桶 `S3_BUCKET_CLAIM_PROOFS`（默认 `share-claim-proofs`）。
- **跨模块共享 trait**：
  - **导出 1 个 TxWriter**：`binding_tx_writer() -> Arc<dyn BindingTxWriter>`（`revoke_for_privacy_hide`），供 `06-governance-taxonomy` 在批准 DI32 `hide_portal` 时同事务撤销该学者的 `active` 归属绑定。
  - **调用 1 个 TxWriter**：`state.tx_services.notification`（向 `08-audit-ops` 同事务写入认领结果、争议结果与解绑通知）。
- **后台 Worker**：`run_claim_maintenance_tick(state: &AppState)` 由 `apps/share-projector` 独立协程每 30 秒调用，负责过期控制证明与超期验证状态自动清理收敛。
- **模块 CLI `[[bin]]`**：无。

---

## 2 已实现逻辑操作与 HTTP 路由全表（20 项 = 20 HTTP）

| Operation ID | 暴露方式 | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | HTTP 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| `get_scholar_portal` | `http` | `GET /api/v1/scholars/{scholar_id}/portal` | `owner` | 否 | 否 | 读取已绑定学者门户完整编辑快照（含 `portal_version`、展示主题与成果排序） |
| `edit_portal` | `http` | `PATCH /api/v1/scholars/{scholar_id}/portal` | `owner` | 是 | 是 | 修改门户简介、展示主题与置顶成果顺序（乐观锁 + Outbox） |
| `get_scholar_binding_status` | `http` | `GET /api/v1/scholars/{scholar_id}/binding-status` | `session` | 否 | 否 | 查询目标学者当前绑定状态与 `binding_version`（支撑争议表单） |
| `release_binding` | `http` | `POST /api/v1/scholars/{scholar_id}/binding/release` | `owner` | 是 | 是 | 门户持有者主动解除绑定并写审计与通知 |
| `list_claims` | `http` | `GET /api/v1/claims` | `session` | 否 | 否 | 分页查询本人或管理员视角的门户认领申请列表 |
| `create_claim` | `http` | `POST /api/v1/claims` | `session` | 是 | 是 | 发起门户认领（1–5 条 HTTPS 材料；多门户认领强制 `multi_portal_reason`） |
| `get_claim` | `http` | `GET /api/v1/claims/{claim_id}` | `session` | 否 | 否 | 查询单个认领申请详情、7 态状态、控制验证证据与版本号 |
| `request_email_challenge` | `http` | `POST /api/v1/claims/{claim_id}/email-challenges` | `session` | 是 | 是 | 向命中 `organization_email_domains` 的机构邮箱发送一次性验证码 |
| `verify_email_challenge` | `http` | `POST /api/v1/claims/{claim_id}/email-verifications` | `session` | 是 | 是 | 核验机构邮箱验证码并生成 `control_proofs`（有效窗保护） |
| `start_orcid` | `http` | `GET /api/v1/claims/{claim_id}/orcid/start` | `session` | 否 | 否 | 校验 `evidence_version`、写入 `orcid_oauth_states` 并 302 跳转 ORCID OAuth |
| `complete_orcid` | `http` | `GET /api/v1/identity/orcid/callback` | `session` | 否 | 否 | 校验 OAuth `state`、拉取 ORCID iD、落盘 `control_proofs` 并 302 回 `/console/claims/{claim_id}?orcid=completed` |
| `record_manual_proof` | `http` | `POST /api/v1/claims/{claim_id}/manual-control-evidence` | `admin` | 是 | 是 | 管理员登记线下/人工核验控制证明（禁止自核验，首次核验可转 `pending_review`） |
| `supplement_claim` | `http` | `POST /api/v1/claims/{claim_id}/evidence` | `session` | 是 | 是 | 申请人补充认领材料并递增 `evidence_version` |
| `withdraw_claim` | `http` | `POST /api/v1/claims/{claim_id}/withdraw` | `session` | 是 | 是 | 申请人撤回未终结认领申请 |
| `decide_claim` | `http` | `POST /api/v1/claims/{claim_id}/decision` | `admin` | 是 | 是 | 管理员审批认领（`approve`/`reject`/`request_supplement`；强校验有效控制证明、禁自审、100 并发串行唯一绑定） |
| `list_disputes` | `http` | `GET /api/v1/ownership-disputes` | `session` | 否 | 否 | 分页查询归属争议列表 |
| `create_ownership_dispute` | `http` | `POST /api/v1/ownership-disputes` | `session` | 是 | 是 | 对已绑定门户按当前 `binding_version` 提交归属争议（受理期间原绑定仍有效） |
| `get_dispute` | `http` | `GET /api/v1/ownership-disputes/{dispute_id}` | `session` | 否 | 否 | 查询单条归属争议详情 |
| `withdraw_ownership_dispute` | `http` | `POST /api/v1/ownership-disputes/{dispute_id}/withdraw` | `session` | 是 | 是 | 争议发起人撤回未裁决争议 |
| `decide_ownership_dispute` | `http` | `POST /api/v1/admin/ownership-disputes/{dispute_id}/decision` | `admin` | 是 | 是 | 管理员裁决归属争议（支持维持原绑定或撤销/移交绑定并通知双方） |

---

## 3 集成后新增核心演进能力

1. **门户编辑快照与绑定状态读取接口补齐**：新增 `get_scholar_portal` 与 `get_scholar_binding_status`，使前端 `PortalView.vue` 与 `OwnershipDisputeForm.vue` 可准确获取 `portal_version`、`ordered_achievement_ids` 与 `binding_version`，消除盲写冲突。
2. **后台定时认领维护协程（`run_claim_maintenance_tick`）**：接入 `share-projector` 每 30 秒独立协程，自动收敛超期未核销的控制证明与验证状态，与请求时实时校验形成双保险。
3. **100 并发认领审批锁竞争验证（Wave 3）**：在 PostgreSQL 唯一部分索引 + 学者行锁保护下，通过 `scripts/bench/wave3_full_suite.py` 验证 100 并发审批同一门户时严格仅 1 条成功、其余返回明确冲突码，无死锁与双绑定。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 严格 7 态认领状态机（`submitted` / `verifying` / `needs_supplement` / `pending_review` / `approved` / `rejected` / `withdrawn`）与独立 5 态控制证明状态（`unverified` / `verified` / `expired` / `failed` / `manual_verified`）；
  - 同一活跃学者门户在任意时刻最多存在 1 条 `status = 'active'` 的 `ownership_bindings`；
  - 审批通过时强制校验：存在未过期且绑定当前 `evidence_version` 的有效控制证明、审批人与申请人不是同一账号（禁止自审）、多门户绑定须具备 `multi_portal_reason`；
  - 渠道能力遵循 DI24：邮件/ORCID 未配置或维护模式下对应接口按契约拒绝，不泄漏任何凭据或回调密钥。
- **实测测试依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-claim`：**12 passed, 0 failed, 23 ignored**（`lib` 单测 5 passed / 3 ignored、`tests/input_contract.rs` 7 passed、`tests/claim_transactions.rs` 20 个全栈 PG 事务与 100 并发竞争测试标记 `#[ignore]`）。
  - `share-projector --once`（含 `claim_maintenance`）退出码 0；`cargo clippy --workspace --all-targets -- -D warnings` 0 告警。
