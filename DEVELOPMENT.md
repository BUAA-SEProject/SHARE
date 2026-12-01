# SHARE 开发准备与启动指南（Baseline 2.2 / Architecture 1.4）

本指南面向 10 名团队成员及其 AI 智能体，说明权威基线、OpenSpec 并行领任务方式、本地基础设施启动与验收门禁。

## 1 唯一权威输入与阅读顺序

1. **业务基线与结构化契约**：[`docs/dev/design-input/00-设计输入与阅读顺序.md`](docs/dev/design-input/00-设计输入与阅读顺序.md) 与 [`docs/dev/design-input/contracts/`](docs/dev/design-input/contracts/)（DI01—DI32、97 操作、60 AC）
2. **统一 HTTP 契约（OpenAPI 3.1.0）**：[`docs/dev/contracts/openapi.json`](docs/dev/contracts/openapi.json) 与操作路由总表 [`docs/dev/contracts/operation-routing.json`](docs/dev/contracts/operation-routing.json)
3. **数据库物理迁移基线（Schema v2）**：[`infra/postgres/migrations/0001_initial_schema.sql`](infra/postgres/migrations/0001_initial_schema.sql)（45 张表，双键 `bigint` + `public_id uuid`）
4. **系统架构 1.4 与 ADR01—ADR08**：[`docs/dev/architecture/02-系统架构设计说明书.md`](docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](docs/dev/architecture/05-架构决策记录ADR.md)
5. **OpenSpec 并行任务包**：[`openspec/changes/README.md`](openspec/changes/README.md)（11 个零写冲突模块包）
6. **Agentic Coding 交付追踪**：[`docs/dev/agentic/README.md`](docs/dev/agentic/README.md)

> 注：[`docs/dev/component-design/`](docs/dev/component-design/00-阅读入口.md) 与 `dist/01组-自定义名称8-构件设计成果.zip` 仅作作业 5 课程快照与 UI 布局参考，不作为正式建表与接口实现依据。

## 2 技术栈与工程结构（ADR08）

- **后端（`backend/`）**：Rust Cargo Workspace（`Axum` + `SQLx` + `Serde` + `Tokio`），包含：
  - 共享层：`crates/share-domain`、`crates/share-core`、`crates/share-storage`（由 `00-foundation` 维护，模块开发者只读）
  - 8 个独占模块 crate：`crates/share-mod-{auth,collection,etl,search,claim,governance,stats,ops}`
  - 3 个运行入口二进制：`apps/share-api`、`apps/share-collector`、`apps/share-projector`
- **前端（`frontend/`）**：Vue 3 + TypeScript + Vite，使用 `npm run gen:api` 从 `docs/dev/contracts/openapi.json` 生成强类型客户端，拆分为 `src/features/public/`（`09-web-public`）与 `src/features/console/`（`10-web-console`）。

## 3 全员带 Agent 并行开发标准步骤

1. 认领一个 OpenSpec 模块任务包（例如 `openspec/changes/05-portal-claim/`），切出独立 Git 分支。
2. 复制 [`docs/dev/agentic/02-提示词资产清单.md`](docs/dev/agentic/02-提示词资产清单.md) 中的 `PROMPT-01` 模板给你的 Agent（Antigravity / Codex / Claude Code / Cursor 均可）。
3. 严禁修改 `proposal.md` 白名单之外的共享文件与他模块表；完成后跑通模块测试与 `make check-all` 再提 PR。

## 4 本地基础设施快速启动

```bash
make env              # 复制 .env.example -> .env（禁止提交 .env）
make infra-up         # 启动 PostgreSQL 17（自动加载 Schema v2）、OpenSearch 2.18、MinIO、Mailpit
make verify-schema    # 在 PostgreSQL 上执行 Schema v2 约束反例校验（自动回滚）
make init-search      # 初始化 share_works 与 share_scholars 索引
make verify-search    # 在 OpenSearch 2.18 上运行精确置顶 + 加权 BM25 + PIT 翻页原型校验
make check-all        # 运行文档链接、契约 Schema、OpenAPI 映射与 Rust Workspace 测试
```

前端开发：
```bash
cd frontend
npm install
npm run gen:api       # 从 docs/dev/contracts/openapi.json 生成 TypeScript 类型
npm run dev           # 启动 Vite 开发服务器（同源代理 /api/v1 -> 127.0.0.1:8000）
```
