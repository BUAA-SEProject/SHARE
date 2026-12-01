# SHARE 开发准备与启动指南（Baseline 2.2 / Architecture 1.4）

本指南面向 10 名团队成员及其 AI 智能体，说明环境前置要求、权威基线、OpenSpec 并行领任务方式、本地基础设施启动与提 PR 门禁。

## 0 前置工具链与操作系统要求

| 工具 | 最低版本 | 用途 |
| --- | --- | --- |
| **Rust / Cargo** | `>= 1.85`（`backend/Cargo.toml` 使用 `edition = "2024"`） | 后端编译、Clippy、测试与覆盖率（建议另装 `cargo-llvm-cov`） |
| **Node.js / npm** | `>= 22` | 前端 `openapi-typescript` 类型生成、Vue 3 类型检查与构建 |
| **Python 3 + `uv`** | Python `>= 3.11` + `uv` | 契约 `jsonschema` 校验、完整性脚本与 RustFS/OpenSearch 初始化 |
| **Docker + Docker Compose** | v2 (`docker compose`) | 一键启动 PostgreSQL 17、OpenSearch 2.18、RustFS（S3）、Mailpit |
| **Shell（Windows 用户必读）** | macOS / Linux 原生终端；**Windows 必须使用 WSL2 或 Git Bash** | 运行 `Makefile` 与 `.sh` 脚本（不要在原生 PowerShell 中运行 `make`） |

## 1 唯一权威输入与阅读顺序

1. **业务基线与结构化契约**：[`docs/dev/design-input/00-设计输入与阅读顺序.md`](docs/dev/design-input/00-设计输入与阅读顺序.md) 与 [`docs/dev/design-input/contracts/`](docs/dev/design-input/contracts/)（DI01—DI32、97 操作、60 AC）
2. **统一 HTTP 契约（OpenAPI 3.1.0）**：[`docs/dev/contracts/openapi.json`](docs/dev/contracts/openapi.json) 与操作路由总表 [`docs/dev/contracts/operation-routing.json`](docs/dev/contracts/operation-routing.json)
3. **数据库物理迁移基线（Schema v2）**：[`infra/postgres/migrations/0001_initial_schema.sql`](infra/postgres/migrations/0001_initial_schema.sql)（45 张表，双键 `bigint` + `public_id uuid`）
4. **已冻结底座与跨模块契约**：[`openspec/specs/00-foundation.md`](openspec/specs/00-foundation.md)（7 个同事务 trait、Outbox 字典、`08`→`03` 数据格式、前后端共享路由、单模块测试范例）
5. **OpenSpec 用法与全员派发单**：[`openspec/README.md`](openspec/README.md) 与 [`openspec/DISPATCH.md`](openspec/DISPATCH.md)（10 个并行模块任务包，无需安装外部 CLI）
6. **Agentic Coding 交付追踪**：[`docs/dev/agentic/README.md`](docs/dev/agentic/README.md)

> 注：[`docs/dev/component-design/`](docs/dev/component-design/00-阅读入口.md) 与 `dist/01组-自定义名称8-构件设计成果.zip` 仅作作业 5 课程快照与 UI 布局参考，不作为正式建表与接口实现依据。

## 2 技术栈与工程结构（ADR08）

- **后端（`backend/`）**：Rust Cargo Workspace（`Axum` + `SQLx` + `Serde` + `Tokio`），包含：
  - 共享层：`crates/share-domain`、`crates/share-core`、`crates/share-storage`（由 `00-foundation` 维护，模块开发者只读）
  - 8 个独占模块 crate：`crates/share-mod-{auth,collection,etl,search,claim,governance,stats,ops}`
  - 3 个运行入口二进制：`apps/share-api`、`apps/share-collector`、`apps/share-projector`（各模块的 `internal_only` CLI 统一作为本 crate 内 `[[bin]]`）
- **前端（`frontend/`）**：Vue 3 + TypeScript + Vite + `echarts`，使用 `npm run gen:api` 从 `docs/dev/contracts/openapi.json` 生成强类型客户端，拆分为 `src/features/public/`（`09-web-public`）与 `src/features/console/`（`10-web-console`）。

## 3 全员带 Agent 并行开发与 PR 协作步骤

1. **群内认领防撞车**：先在团队群声明模块编号并在 [`openspec/DISPATCH.md`](openspec/DISPATCH.md) 登记姓名，切出独立分支：`git checkout -b feat/<change-id>`。
2. **喂标准提示词**：直接复制 [`openspec/DISPATCH.md`](openspec/DISPATCH.md) 第三节的“一键启动 Agent 提示词”（同步收录于 `PROMPT-01 v1.1`），把 `<change-id>` 替换为认领模块，粘贴给任意 AI 工具（Antigravity / Codex / Claude Code / Cursor）。
3. **遵守白名单与分段汇报**：严禁修改 `proposal.md` 白名单外的共享文件；后端路由不含 `/api/v1` 前缀且用 Axum 0.8 `{param}` 语法；每完成 `tasks.md` 2 个子项勾选 `- [x]` 并向人工汇报。
4. **本地首个管理员引导**：`01-auth-sessions` 合入后，在本地注册并激活账号，再执行 `cargo run -p share-mod-auth --bin set-admin-role -- --account-id <uuid> --admin true` 提升首个管理员（此前单模块调试管理端接口可按 `00-foundation.md` §4 在单测事务内临时写入测试管理员并回滚）。
5. **提 PR 必过 CI 门禁**：推送 PR 前确认全部通过：① 本模块验证命令；② 后端 `cargo clippy --workspace --all-targets -- -D warnings` 或前端 `npm run gen:api && git diff --exit-code src/api/generated/schema.d.ts && npm run type-check && npm run build`；③ `make check-all`；④ 已据实更新 `docs/dev/agentic/modules/<change-id>.md`。

## 4 本地基础设施快速启动

```bash
make env              # 复制 .env.example -> .env（禁止提交 .env）
make infra-up         # 启动 PostgreSQL 17（自动加载 Schema v2）、OpenSearch 2.18、RustFS（S3）、Mailpit
make init-storage     # 初始化 RustFS 私有桶（share-raw-sources 与 share-claim-proofs）
make verify-schema    # 在 PostgreSQL 上执行 Schema v2 约束反例校验（自动回滚）
make init-search      # 初始化 share_works 与 share_scholars 索引
make verify-search    # 在 OpenSearch 2.18 上运行精确置顶 + 加权 BM25 + PIT 翻页原型校验
make check-all        # 自动加载 .env 并运行文档链接、契约 Schema、OpenAPI 映射与 Rust 全量测试
```

前端开发：
```bash
cd frontend
npm install
npm run gen:api       # 从 docs/dev/contracts/openapi.json 生成 TypeScript 类型
npm run dev           # 启动 Vite 开发服务器（同源代理 /api/v1 -> 127.0.0.1:8000）
```
