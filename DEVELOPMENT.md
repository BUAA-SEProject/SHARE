# SHARE 全栈开发、CLI 运维与演进指南

> 适用基线：**Baseline 3.0 · Architecture 2.0（ADR01—ADR13）· OpenAPI 3.0.0（138 操作 = 135 HTTP + 3 `internal_only`）· Schema v2.20（20 份迁移 / 69 张物理表）**
>
> 生产域名：**[https://share.ubaa.top](https://share.ubaa.top)**

## 0 前置工具链与操作系统要求

| 工具 | 版本要求 | 用途 |
| --- | --- | --- |
| **Rust / Cargo** | `>= 1.85`（`backend/Cargo.toml` 使用 `edition = "2024"`） | 后端编译、Clippy `-D warnings`、测试与覆盖率（可选 `cargo-llvm-cov`） |
| **Node.js / npm** | `>= 22` | 前端 `openapi-typescript` 类型生成、`vue-tsc` 检查与 Vite 6 构建 |
| **Python 3 + `uv`** | Python `>= 3.11` + `uv` | 契约 `jsonschema` 校验、OpenAPI 生成、完整性检查、RustFS/OpenSearch 初始化 |
| **Docker + Docker Compose** | v2 (`docker compose`) | 本地运行 PostgreSQL 17、OpenSearch 2.18、RustFS（S3）、Mailpit |
| **Shell** | macOS / Linux 原生终端；Windows 使用 **WSL2 或 Git Bash** | 运行 `Makefile` 与 `scripts/*.sh` |

## 1 权威基线与规范入口

1. **统一设计输入（Baseline 3.0）**：[`docs/dev/design-input/00-设计输入与阅读顺序.md`](docs/dev/design-input/00-设计输入与阅读顺序.md) 与 [`docs/dev/design-input/contracts/`](docs/dev/design-input/contracts/)（DI01—DI36、138 操作、AC01—AC71）
2. **统一 HTTP 契约（OpenAPI 3.1.0 / `info.version: 3.0.0`）**：[`docs/dev/contracts/openapi.json`](docs/dev/contracts/openapi.json) 与模块路由映射 [`docs/dev/contracts/operation-routing.json`](docs/dev/contracts/operation-routing.json)
3. **数据库物理模式（Schema v2.20）**：[`infra/postgres/migrations/`](infra/postgres/migrations/)（`0001_initial_schema.sql` 冻结基表 + `0002`—`0020` 增量迁移，共 **69 张物理表**）
4. **系统架构 2.0（ADR01—ADR13）**：[`docs/dev/architecture/00-阅读入口.md`](docs/dev/architecture/00-阅读入口.md)
5. **OpenSpec As-Built 规格**：[`openspec/specs/00-foundation.md`](openspec/specs/00-foundation.md) 与 [`openspec/specs/README.md`](openspec/specs/README.md)（历史任务包归档入口见 [`openspec/changes/README.md`](openspec/changes/README.md)）
6. **Agentic Coding 交付资产**：[`docs/dev/agentic/README.md`](docs/dev/agentic/README.md)

## 2 全栈技术栈与工程结构

### 2.1 后端：Rust Edition 2024 Cargo Workspace（`backend/`）

工作区包含 **3 个共享层 crate + 8 个业务模块 crate + 3 个守护进程 App + 8 个模块 CLI**：

- **共享层（3 个）**：
  - `crates/share-domain`：强类型 ID（小写 `public_id uuid`）、值对象与通用领域结构
  - `crates/share-core`：统一错误信封（`AppError`）、鉴权/CSRF 辅助、幂等协议与跨模块 trait
  - `crates/share-storage`：`AppConfig`、PostgreSQL 连接池、Outbox/审计/基础表写入助手、`run_housekeeping_tick`
- **业务模块 crate（8 个，对应规范模块 ID `01`—`08`）**：
  - `crates/share-mod-auth`（`01-auth-sessions`）：Cookie 会话、CSRF、注册激活、找回密码、账号与角色治理
  - `crates/share-mod-collection`（`02-collection-control`）：数据源配置、采集任务调度、离线上传预检与规模预估
  - `crates/share-mod-etl`（`03-etl-pipeline`）：四类成果 ETL、多源适配（OpenAlex / Awards / Lens / 公开文件）、标题术语补提（`keyword_extract.rs`）、AI 自主可逆消歧治理 v4/v5 与门户疑似成果建议
  - `crates/share-mod-search`（`04-search-projection`）：OpenSearch v2 双索引投影、滚动 PIT 池、精确置顶 + 加权 BM25 检索与逐页可见性核对
  - `crates/share-mod-claim`（`05-portal-claim`）：学者门户认领、邮箱挑战/ORCID/人工控制权证据、归属争议与绑定维护
  - `crates/share-mod-governance`（`06-governance-taxonomy`）：成果补录/更正/隐私异议、机构与学科词表、人工字段覆盖、合并拆分与复核工单
  - `crates/share-mod-stats`（`07-stats-coauthor`）：分区统计汇总、双模式首页概览、多维关键词洞察、Team Atlas 团队超图与合作路径查询
  - `crates/share-mod-ops`（`08-audit-ops`）：运行总览、统一审批收件箱、审计日志、站内通知、Mailpit/SMTP 异步投递与死信重试
- **服务守护进程（3 个 App）**：
  - `apps/share-api`：HTTP `/api/v1` 服务（公开 `/api/v1/health` 与 `/api/v1/capabilities`，无锁缓存 + 滚动 PIT 池，连接池与超时通过 `DB_MAX_CONNECTIONS` / `DB_STATEMENT_TIMEOUT_MS` / `API_REQUEST_TIMEOUT_SECS` 配置）
  - `apps/share-collector`：采集与治理守护进程，内置双连接池 `etl_pool(8)` + `ai_pool(32)` 与 `SIGTERM` 优雅释租；支持 `--once`（单轮采集/ETL）与 `--ai-once`（单轮 AI 治理）
  - `apps/share-projector`：异步投影守护进程，6 个并发协程（OpenSearch 投影、分区统计合并 `STATS_COALESCE_MS`、认领维护 `claim_maintenance`、通知投递、`team_atlas_worker`、`housekeeping_worker`）；支持 `--once`

### 2.2 完整 8 个模块 CLI 速查表

| 所属 Crate | 二进制名 | 常用调用方式 | 用途 |
| --- | --- | --- | --- |
| `share-mod-auth` | `set-admin-role` | `cargo run -p share-mod-auth --bin set-admin-role -- --target-account-id <uuid> --operator-id <op> --role admin\|researcher --reason <text> --idempotency-key <key>` | 授予或回收管理员角色（`internal_only` 引导与应急恢复） |
| `share-mod-auth` | `expire-pending-accounts` | `cargo run -p share-mod-auth --bin expire-pending-accounts` | 清理过期未激活账号（`internal_only`） |
| `share-mod-collection` | `enqueue-dataset` | `cargo run -p share-mod-collection --bin enqueue-dataset -- <数据集名称> [real\|simulated]` | 将 `gen-dataset` 生成的内部数据集（如 `real-seed-487-v1`、`demo-supplement-10000-v1`）入队采集调度器 |
| `share-mod-etl` | `batch-disambiguate` | `cargo run -p share-mod-etl --bin batch-disambiguate -- --backfill` 或 `--repair-governance [--apply]` | 在线补齐治理索引脏桶，或审计/修复存量误并与污染姓名键（默认预演，`--apply` 写入） |
| `share-mod-etl` | `backfill-s3-signals` | `cargo run -p share-mod-etl --bin backfill-s3-signals -- extract-local --keys-file <f> --output <out>` / `hydrate-prod --extra-signals <f> [--reset-v4-test] [--skip-opensearch]` | 从本地归档提取作者消歧信号并回填至生产/目标库（支持 `--concurrency`） |
| `share-mod-etl` | `governance-eval` | `cargo run -p share-mod-etl --bin governance-eval -- --output <report.json> [--embed-cache <p>] [--ab-limit 60] [--concurrency 4]` | 只读快照离线评估 AI 消歧策略与语义向量 A/B 效果（先释放 DB 快照再调用模型） |
| `share-mod-etl` | `backfill-keywords` | `cargo run -p share-mod-etl --bin backfill-keywords -- [--types patent,project,award,paper] [--batch-size 2000] [--force] [--dry-run] [--rebuild-stats]` | 分批为缺词成果补提标题术语并可选触发统计汇总重建 |
| `share-mod-ops` | `gen-dataset` | `cargo run -p share-mod-ops --bin gen-dataset -- --validate-seed\|--generate-seed\|--generate-demo\|--generate-cr02\|--generate-cr02-queries [path]` | 校验 487 真实种子归档，生成种子集、1 万演示集、100 万 CR02 压测集与查询集（`internal_only`） |

### 2.3 前端：Vue 3.5 + TypeScript + Vite 6（`frontend/`）

- **核心依赖栈**：`vue` 3.5、`vue-router` 4.5、`pinia` 3.0、`typescript` 5.7、`vite` 6.2、`tailwindcss` v4（`@tailwindcss/vite`）、`reka-ui`、`@vueuse/core`、`@lucide/vue`、`vue-sonner`
- **强类型 API 层**：`openapi-typescript`（生成 `src/api/generated/schema.d.ts`）+ `openapi-fetch`（`credentials: 'include'` 同源 Cookie 会话，CSRF Token 仅存模块内存态并自动通过 `X-CSRF-Token` 回传）
- **可视化与大图渲染**：`echarts` 5.6（按需 `echarts/core` 引入）、`sigma` v3.0.3 + `@sigma/node-border`（WebGL 画布）、`graphology`（`louvain`、`forceatlas2`、`noverlap`）+ WebWorker 离线程布局（`features/public/coauthor/graph-layout.worker.ts`，异常时自动降级为主线程执行）
- **路由分层**：5 个公开路由（`/`、`/works/:id`、`/scholars/:id`、`/stats`、`/coauthor`）+ 11 个工作台路由（`/console/**`）+ 6 个活跃管理台路由（`overview`、`collection`、`inbox`、`ai-governance`、`users`、`catalog`）与 11 条兼容重定向

```bash
cd frontend
npm ci                # 安装锁定依赖
npm run gen:api       # 从 ../docs/dev/contracts/openapi.json 生成 TS 类型
npm run type-check    # vue-tsc 类型检查
npm run build         # 类型检查 + Vite 生产构建
npm run dev           # 启动开发服（默认 5173，代理 /api/v1 -> http://127.0.0.1:8000）
```

## 3 本地 Docker 基础设施与数据初始化

`docker-compose.yml` 提供 4 个基础中间件（默认 Compose 项目名 `share-dev`）：

| 服务 | 镜像 | 默认端口 | 说明 |
| --- | --- | --- | --- |
| `postgres` | `postgres:17-alpine` | `5432` | 预加载 `pg_stat_statements`，`jit=off`，初始化脚本装载 `infra/postgres/migrations/0001..0020` 全部迁移至 69 张物理表 |
| `opensearch` | `opensearchproject/opensearch:2.18.0` | `9200` | 单节点本地检索（JVM `-Xms1g -Xmx1g`），通过 `make init-search` 建双索引 |
| `rustfs` | `rustfs/rustfs:latest` | `9000` / `9001` | S3 兼容私有对象存储（`share-raw-sources`、`share-claim-proofs`） |
| `mailpit` | `axllent/mailpit:latest` | `1025` / `8025` | 本地 SMTP 捕获与 Web UI，验证注册激活、密码重置与认领挑战邮件 |

常用启动与自检命令：

```bash
make env              # 从 .env.example 生成本地 .env（严禁提交 .env）
make infra-up         # 启动 PostgreSQL 17、OpenSearch 2.18、RustFS、Mailpit
make init-storage     # 初始化 RustFS 私有桶
make init-search      # 按 infra/opensearch/*.json 初始化 share_works 与 share_scholars 索引
make verify-schema    # 运行 infra/postgres/verify_schema_v2.sql 约束校验（事务内自动回滚）
make verify-search    # 运行 OpenSearch v2 精确置顶 + 加权 BM25 + PIT 翻页原型校验
```

> **全新建库与存量卷迁移提示**：`docker-compose.yml` 已整目录挂载 `./infra/postgres/migrations:/docker-entrypoint-initdb.d:ro`，全新建库会自动按序加载 `0001`—`0020` 共 **20 份迁移**；若在本地存量旧数据卷上升级，可手动按序幂等重放全部 `0002`—`0020` 迁移（与 `.github/workflows/ci.yml` 及生产 `server_apply.sh` 一致）：
>
> ```bash
> for f in infra/postgres/migrations/*.sql; do
>   [ "$(basename "$f")" = "0001_initial_schema.sql" ] && continue
>   docker compose exec -T postgres psql -U "${POSTGRES_USER:-share_dev}" -d "${POSTGRES_DB:-share}" -v ON_ERROR_STOP=1 < "$f"
> done
> ```

本地运行三个后端服务（另开终端）：

```bash
cargo run --manifest-path backend/Cargo.toml -p share-api
cargo run --manifest-path backend/Cargo.toml -p share-collector
cargo run --manifest-path backend/Cargo.toml -p share-projector
```

一键引导脚本：
- `bash scripts/bootstrap_demo.sh`：清空演示库并导入 487 真实种子 + 1 万模拟集、重建索引与私有桶、注册演示账号并排空队列。
- `bash scripts/bootstrap_haidian.sh`（支持 `--reset`）：初始化海淀真实多源环境（4 个数据源、26 个 OpenAlex L1 学科、30 所高校与域名映射）。

## 4 隔离测试库验证与常用环境变量

- **隔离测试库**：AI 治理预算与可逆事务测试支持通过 `SHARE_DISPOSABLE_TEST_DB` 指向临时数据库，避免污染日常开发库；邮件死信集成测试支持 `SHARE_OPS_MAILPIT_HOST`。
- **关键运行时调优变量**（请仅在本地 `.env` 或 `systemd` EnvironmentFile 中配置，严禁写入版本库）：
  - API 与 DB：`DB_MAX_CONNECTIONS`（默认 32，截断至 `4..128`）、`DB_STATEMENT_TIMEOUT_MS`（默认 `30000`）、`API_REQUEST_TIMEOUT_SECS`（默认 `60`）
  - 检索与投影：`SHARE_SEARCH_PIT_CACHE_SECS`（默认 `10`）、`STATS_COALESCE_MS`（默认 `30000`）、`TEAM_ATLAS_INTERVAL_SECS`（默认 `900`）、`HOUSEKEEPING_INTERVAL_SECS`（默认 `900`）、`SKIP_COAUTHOR_EDGE_EVIDENCE_WRITES`（默认 `false`）
  - 多源与模型：`LENS_API_KEY`、`AI_API_URL` / `AI_API_KEY` / `AI_API_MODEL`、`AI_THINKING_MODE`、`AI_GOVERNANCE_MAX_TOKENS`、`EMBEDDING_API_URL` / `EMBEDDING_API_KEY` / `EMBEDDING_MODEL`
- **常用测试命令**：

```bash
cd backend && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo llvm-cov -p share-mod-etl -p share-mod-search -p share-mod-stats --summary-only   # 可选覆盖率
make check-all        # 自动加载 .env，依次执行 check-docs + check-contracts + check-rust
```

## 5 增量 SQL 迁移规范

1. **严禁修改 `0001_initial_schema.sql` 或已上线历史迁移**（`0001`—`0020` 视为冻结历史）。
2. 所有模式变更一律新增 `infra/postgres/migrations/0021_<concise_topic>.sql`（按两位/四位序号严格递增）。
3. `server_apply.sh` 无外部迁移框架账本表，发布时会先停止 `share-collector` / `share-projector` 再按文件名顺序重放全部 `0002+` SQL；因此**每份增量迁移必须严格幂等**（使用 `IF NOT EXISTS`、`ADD COLUMN IF NOT EXISTS`、安全 `DO $$ ... END $$;` 守卫）。
4. 大表建索引、回填或清理须评估锁表时长与内存峰值，优先拆分并在隔离库演练后上线。

## 6 契约派生闭环（严禁手改生成物）

任何 API 路径、请求/响应字段、状态机、模块归属或 AC 场景变更，必须严格走完以下闭环：

```text
docs/dev/design-input/contracts/*.json（唯一契约源）
        │
        ▼  python3 scripts/generate_unified_openapi.py
docs/dev/contracts/openapi.json + operation-routing.json（OpenAPI 3.0.0）
        │
        ▼  cd frontend && npm run gen:api
frontend/src/api/generated/schema.d.ts（前端强类型客户端）
        │
        ▼  make check-all（check_repo_integrity.py + validate_design_input.py + cargo test）
全绿提 PR（CI 校验 schema.d.ts 零漂移）
```

禁止绕过 `scripts/generate_unified_openapi.py` 直接手工编辑 `openapi.json` 或 `schema.d.ts`。

## 7 性能压测与生产发布/回滚流程

### 7.1 压测套件（`scripts/bench/`）

详情见 [`scripts/bench/README.md`](scripts/bench/README.md)，包含：
- `bench_read_mix.py`：零依赖 Python keep-alive 并发只读压测（60/20/10/10 混合 + 合著）
- `chrome_perf_trace.mjs`：无头 Chrome CDP 前端 Core Web Vitals 与长任务采样
- `verify_p04_ab.py`：P0-4 合著边证据自连接 A/B 一致性与加速比校验
- `wave3_isolated_stress.py` / `wave3_full_suite.py`：隔离库慢邮件雪崩、认领审批锁竞争与 200/500 VU 过载恢复压测

### 7.2 生产混合拓扑与原子 CD（`https://share.ubaa.top`）

- **部署拓扑（ADR12）**：Ubuntu 宿主机 **Nginx + `systemd`** 运行原生 Rust Release 守护进程（`share-api`、`share-collector`、`share-projector`）；**Docker** 运行持久化数据中间件（PostgreSQL 17、OpenSearch 2.18、RustFS、Mailpit）。
- **自动化发布（`.github/workflows/deploy.yml`）**：推送 `main` 分支触及 `backend/`、`frontend/`、`infra/postgres/migrations/`、`scripts/deploy/` 或手动 `workflow_dispatch` 时，按变更范围增量构建 `frontend-dist.tar.gz` 与 6 个 x86_64 Release 二进制（`share-api`、`share-collector`、`share-projector`、`set-admin-role`、`batch-disambiguate`、`backfill-keywords`），上传至目标机并执行 `scripts/deploy/server_apply.sh`：
  1. 若 `APPLY_MIGRATIONS=true`，先停 `share-collector` / `share-projector` 再顺序重放 `0002+` 幂等迁移；
  2. 备份旧版至 `.rollback/`，原子替换前端 `frontend/dist` 与后端二进制；
  3. 重启 3 个 `systemd` 服务并轮询本机 `http://127.0.0.1:8000/api/v1/capabilities`（30s 超时）；
  4. 校验 3 个服务与 `nginx` 均为 `active`，写入 `.current_release`；
  5. 公网执行 `bash scripts/deploy/smoke_check.sh https://share.ubaa.top`（亦可用 `make smoke-prod` 手动复测）。
- **运维辅助与回滚**：
  - 数据库备份：`scripts/deploy/backup_db.sh`（`pg_dump | gzip -1`、`gzip -t` 校验、默认保留 7 天）
  - OpenSearch v2 无缝重索引：`scripts/deploy/reindex_opensearch_v2.sh`（`*_v2` 重建 + 98% 文档数校验 + 切换 alias）
  - 应用层快速回滚：从服务器 `.rollback/` 恢复 `frontend-dist.prev` 与上一版二进制并重启 `share-api`、`share-collector`、`share-projector`；若涉及破坏性数据变更，优先使用 `backup_db.sh` 备份恢复。
