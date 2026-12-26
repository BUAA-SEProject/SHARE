# Technical Design: `06-governance-taxonomy`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 波次 1 优先交付最小必需子集：`list_topics`、`search_organizations`、`list/get/resolve_review_case`、`link_contributor`、`set_publication`、`reject_candidate`。
- 波次 2 补齐补录/更正、成果/学者/机构合并拆分（含 `organization_email_domains` 核验登记）、字段决定、分类退役与 DI32 隐私异议完整闭环（`submit/get/withdraw/decide_privacy_request`，含访客一次性 `withdraw_token` 与 `correct_profile` 结构化 `patch`）。
- 所有治理动作强制 `expected_version` / `expected_versions` 校验、回避检查与前后版本审计。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-governance
```
