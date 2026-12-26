# SHARE OpenSpec 使用指南（仓内原生规范驱动开发 · As-Built 维护态）

本仓库采用 **OpenSpec 仓内原生目录协议（Repo-Native Spec-Driven）**：**无需安装任何 OpenSpec CLI 插件**，无论使用何种 AI 编码智能体，直接读取本目录即可掌握系统现行 As-Built 边界与后续增量立项规范。

> **当前基线状态（2026-12-26 / `main @ fdae130`）**：**Baseline 3.0 / Architecture 2.0（ADR01–ADR13）/ OpenAPI 3.0.0（138 逻辑操作 = 135 HTTP + 3 `internal_only`）/ Schema v2.20（20 份迁移、69 张物理基表）**。首批 11 个模块（`00-foundation` 至 `10-web-console`）已全部实现、验证并正式归档至 [`changes/archive/`](changes/README.md)，全套现行规格已落盘至 [`specs/`](specs/README.md)。

## 1 目录结构与角色

| 路径 | 角色 | 维护规则 |
| --- | --- | --- |
| [`specs/`](specs/README.md) | **现行 As-Built 规格权威区**（`00-foundation.md` 至 `10-web-console.md`，共 11 份） | 修改既有模块前必读；增量特性验收合并后同步更新对应规格 |
| [`changes/`](changes/README.md) | **活跃增量变更立项区**（当前无未决包，附归档总索引） | 后续新特性按 `changes/<new-change-id>/{proposal,design,tasks}.md` + `specs/delta.md` 立项 |
| `changes/archive/` | **已归档历史任务包**（`00-foundation` 至 `10-web-console` 完整历史记录） | 只读留档，不再继续修改 |
| [`DISPATCH.md`](DISPATCH.md) | 首轮 10 人并行开发派发与里程碑历史档案 | 归档留痕，链接指向 `changes/archive/` 与 `specs/` |
| [`config.yaml`](config.yaml) | 全局基线版本、技术栈、权威来源与模块元数据 | 随基线演进统一更新 |

## 2 As-Built 维护态开发铁律

1. **修改前先读现行规范**：改动任何后端 crate（`share-mod-*`）或前端目录（`features/{public,console}`）前，必读对应的 [`openspec/specs/<00..10>.md`](specs/README.md) 与权威基线 [`docs/dev/design-input/`](../docs/dev/design-input/00-设计输入与阅读顺序.md)。
2. **增量变更立项条件**：涉及新增表/迁移、新增或变更 HTTP 路由、跨模块 `TxServices` 交接或架构决策调整的需求，须先在 `openspec/changes/<new-change-id>/` 建立 4 份标准文档再编码。
3. **契约与迁移防漂移**：
   - 数据库结构演进仅允许新增幂等迁移 `infra/postgres/migrations/0021_*.sql`（并同步 `share-storage::ensure_initial_schema`），严禁篡改已冻结的 `0001_initial_schema.sql`；
   - HTTP 契约变更先改 `docs/dev/design-input/contracts/*.json`，经 `scripts/generate_unified_openapi.py` 自动重生成 `openapi.json` / `operation-routing.json` 与 `frontend` `npm run gen:api`，严禁手改生成物。
4. **验证与归档闭环**：提交前必须通过对应模块测试、`cargo clippy --workspace --all-targets -- -D warnings`、`cd frontend && npm run type-check && npm run build` 与 `make check-all`；验收合并后更新 `openspec/specs/` 并将变更包迁入 `changes/archive/`（同步补齐相对路径深度确保 0 断链）。
