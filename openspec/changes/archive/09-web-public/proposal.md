# Change Proposal: `09-web-public` — Vue 3 公开站点（检索、成果详情、学者门户、统计仪表盘与合作网络图）

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`公共底座/前端`；DI：`公共底座/前端`
- **涉及验收场景**：`底座/前端集成验收`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `frontend/src/features/public/`
- `docs/dev/agentic/modules/09-web-public.md`

**允许写入的数据存储对象**：
- `无（仅通过 OpenAPI 3.1 客户端调用 /api/v1）`

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 导出 `publicRoutes` 数组供 `00-foundation` 维护的 `frontend/src/router/index.ts` 挂载。

**禁止修改清单**：
- backend/
- frontend/src/api/generated/（仅由脚本自动生成）
- frontend/src/router/index.ts
- frontend/package.json

## 2 负责的逻辑操作清单

本任务包为公共底座或前端消费端，不独占后端业务操作，详见 `design.md`。
