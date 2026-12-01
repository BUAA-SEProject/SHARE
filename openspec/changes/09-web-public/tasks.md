# Implementation Tasks: `09-web-public`

- [ ] 1. 通读 `AGENTS.md`、`openspec/specs/00-foundation.md`（冻结共享路由表）、本包 `proposal.md`/`design.md` 与 `frontend/src/api/client.ts`。
- [ ] 2. 在 `frontend/src/features/public/routes.ts` 注册冻结路由（`/`、`/works/:id`、`/scholars/:id`、`/stats`、`/coauthor`），并搭建可选 `VITE_USE_MOCK=true` 本地模拟开关。
- [ ] 3. 实现公开成果/学者双模式检索页（分面筛选、排序解释、`data_scope` 标识、下架短页提示与 PIT 翻页）。
- [ ] 4. 实现四类成果详情页（含 `merged`/`split` 重定向卡片）与学者门户页（含“认领此门户”跳 `/console/claims/new` 入口）。
- [ ] 5. 使用预装 `echarts` 实现统计仪表盘（机构排名/领域分布/热词趋势/`503 VIEW_REBUILDING` 提示）与合作网络最短路径图及逐边论文证据抽屉。
- [ ] 6. 逐条对照 `specs/delta.md`（FE-PUB-01~04）手测联调，运行 `cd frontend && npm run gen:api && npm run type-check && npm run build` 与 `make check-all`，并在 `docs/dev/agentic/modules/09-web-public.md` 登记 Agentic 证据。
