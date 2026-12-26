# Technical Design: `09-web-public`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 使用 `frontend/src/api/client.ts` 中的强类型 `apiClient`（基于 `docs/dev/contracts/openapi.json` 生成的 `schema.d.ts`）；采用原生 CSS / Vue `<style scoped>`，不引入额外第三方 UI 组件库。
- 遵守冻结共享路由表（详见 `openspec/specs/00-foundation.md` §3）：`/`（首页与公开检索）、`/works/:id`（四类成果详情，按 `kind: "detail" | "merged" | "split"` 渲染重定向提示）、`/scholars/:id`（学者门户，含跳转 `/console/claims/new?scholar_id=:id` 的认领按钮）、`/stats`（ECharts 统计仪表盘）、`/coauthor`（交互式合作网络与最短路径）。
- `echarts@^5.6.0` 已由 `00-foundation` 预装在 `frontend/package.json`：使用 ECharts 展示机构排名/领域分布/热词趋势，以及最多 200 节点的交互式合作网络力导向图、最短路径高亮与逐边论文证据抽屉。
- 后端未就绪前，可在 `frontend/src/features/public/mocks/` 提供本地开关（`VITE_USE_MOCK=true`）进行页面联调；提交前须通过 `npm run gen:api && npm run type-check && npm run build`。

## 3 提交前自检命令

```bash
cd frontend && npm run type-check && npm run build
```
