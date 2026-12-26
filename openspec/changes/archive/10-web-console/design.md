# Technical Design: `10-web-console`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 遵守冻结共享路由表（详见 `openspec/specs/00-foundation.md` §3）：`/console/login`、`/console/register`、`/console/activate`（接收激活链接）、`/console/reset-password`（接收重置链接）、`/console/claims/new`、`/console/claims/:claim_id`（接收 ORCID 302 回调 `?orcid=completed`）、`/console/portal`、`/console/submissions`、`/console/admin/*`（来源/导入/任务/认领审核/复核/治理/审计与死信）。
- 个人侧：注册/激活/登录/改密（`apiClient` 自动捕获并回传 `X-CSRF-Token`，幂等写操作附带 `generateIdempotencyKey()`）、7 态门户认领向导（1—5 公开 HTTPS 链接、多门户时传 `multi_portal_reason`）、ORCID 授权启动必须使用 `startOrcidNavigation(claimId)` 触发浏览器顶层 302 导航、门户简介与排序维护、补录/更正与隐私异议。
- 管理侧：来源登记启停、multipart 文件上传必须使用 `uploadImportFile({ file, declaredFormat })`（发送真实 `FormData`）与 30 分钟预览、采集任务进度/停止/恢复、认领审核（展示 `multi_portal_reason`、冲突标记与自审提示）、复核队列、治理合并拆分、审计与死信重发。
- 采用原生 CSS / Vue `<style scoped>`，不引入额外 UI 库；界面隐藏按钮绝不替代服务端鉴权；后端未就绪前支持 `VITE_USE_MOCK=true` 本地联调。

## 3 提交前自检命令

```bash
cd frontend && npm run type-check && npm run build
```
