# Technical Design: `05-portal-claim`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 保留 [`04-认领认证接口与规模验收.md`](../../../../docs/dev/requirements/2-modeling/04-认领认证接口与规模验收.md) 既定 12 条路由；允许 1—5 条公开 HTTPS 材料，禁止私有附件；`create_claim` 已支持可选 `multi_portal_reason`（首次认领可省略，账号已有 ≥1 个有效绑定时必填，缺失返 422 满足 AC57）；统一渠道枚举 `email/orcid/manual`。
- ORCID `start_orcid` 与 `complete_orcid` 均返回 302 `Location` 重定向，使用 `state.config.orcid_*` 配置执行事务外换码，完成回调跳至冻结同源结果页 `PUBLIC_BASE_URL + /console/claims/{claim_id}?orcid=completed`（不含 `code/state`）。
- 批准事务锁定门户行 + 校验非自审/双版本/7 天有效证明 + `ux_ownership_bindings_one_active`；冲突使用 SAVEPOINT 回滚并记录 409 + 冲突尝试审计（AC17）。
- 支持主动解除绑定（DI32 `release_binding`）与绑定争议撤销：撤销 `ownership_bindings` 使旧门户持有人编辑门户立即返回 403，不自动转移权限，也不修改 `01` 拥有的 `sessions` 登录表（账号仍保持登录）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-claim
```
