# SHARE 学术成果分享平台

> **Baseline 3.0 · Architecture 2.0（ADR01—ADR13）· OpenAPI 3.0.0（138 操作 = 135 HTTP + 3 `internal_only`）· Schema v2.20（20 份迁移 / 69 张物理表）**
>
> 在线生产环境：**[https://share.ubaa.top](https://share.ubaa.top)**（已上线运行，汇聚约 9.3 万条真实学术成果）

SHARE 是一个面向高校与科研机构的跨源学术成果汇聚、治理、发现与合作分析平台，覆盖**论文、专利、科研项目、获奖**四类成果，以及**成果检索、学者门户认领、信息补录与更正、AI 自主可逆消歧、统计洞察与大规模合作网络分析**全链路。

系统采用 **Rust Cargo Workspace（Edition 2024，`Axum` + `SQLx` + `Tokio`）+ Vue 3.5 / TypeScript + PostgreSQL 17 + OpenSearch 2.18 + RustFS（S3 兼容）+ Mailpit** 架构，并通过 GitHub Actions 实现按需增量构建与宿主机 `systemd` 原子发布。

## 核心能力

| 能力域 | 关键实现与工程特性 |
| --- | --- |
| **多源采集与四类成果 ETL** | 接入 OpenAlex（论文）、OpenAlex Awards（科研项目）、The Lens Patents（专利）、官方公开文件（`haidian_public_files`）、487 条真实归档种子、管理员离线上传及 1 万/100 万基准集；支持断点续跑、规模预估（`estimated_total`）、批次回执与受控标题术语补提（`backfill-keywords`）。 |
| **AI 自主可逆消歧治理 v4/v5** | 内置 `ai_pool(32)` 独立并发池、90s 脏桶租约与 `SIGTERM` 优雅释租；采用分层规则快路径 + 语义向量/LLM 判定与日预算护栏（亚分精度记账）；每笔自动/人工裁决写入可逆决策账本（`governance_decisions` + `contribution_history` + `governance_decision_effects`），支持事务级一键 `undo` 回滚与门户疑似成果建议（`/portal/suggested-contributions`）。 |
| **OpenSearch v2 双索引检索** | 维护 `share_works` 与 `share_scholars` 双分片瘦身索引（支持 `reindex_opensearch_v2.sh` 无缝重建）；实现精确标识置顶、加权 BM25 排序、滚动 PIT 深翻页池与逐页可见性核对。 |
| **Sigma.js v3 WebGL 合作网络超图** | 后端周期构建离线团队超图星图（`coauthor_team_atlas`）并支持三档实时聚类与跨团边证据下钻；前端采用 `Graphology` + Louvain + `WebWorker`（ForceAtlas2 / Noverlap 离线程布局）+ `Sigma.js v3` WebGL 渲染，支持骨干网筛选、直连路径查询与零闪烁悬停检查。 |
| **双模式发现首页与关键词洞察** | 首页提供导览与分面检索双模式（`GET /public/home-overview`），统计页提供多维关键词归并、年度补零、同比趋势与 Sparkline 下钻（`POST /statistics/keyword-insights`），依托 `stat_keyword_{org,topic}_yearly` 预聚合表加速查询。 |
| **Wave 0–3 高并发性能工程** | 实现 `takedown_ver` 可见性版本分离、进程内无锁 `Bytes` 超图星图缓存、600s 版本化统计缓存、OpenSearch 滚动 PIT 池、分区增量统计重建、`STATS_COALESCE_MS` 下架抢占合并、大论文作者隔离表、PG JIT 关闭与周期自洁（`housekeeping_worker`）。 |
| **GitHub Actions 原子发布** | `ci.yml` 执行文档/契约校验、PG17 全量迁移 + Rust Clippy/测试、Vue 3 OpenAPI 类型零漂移与构建；`deploy.yml` 按变更范围增量构建 6 个 Release 二进制与前端 `dist`，通过 `server_apply.sh` 停 worker 防 DDL 死锁、重放 `0002+` 幂等迁移、`.rollback/` 备份并原子切换，最后执行公网冒烟检查。 |

## 全仓目录导航

| 目录 / 文件 | 用途 | 入口 |
| --- | --- | --- |
| `backend/` | Rust Edition 2024 Workspace：3 个共享 crate + 8 个业务模块 crate + 3 个服务入口 + 8 个模块 CLI | [开发与运维指南](DEVELOPMENT.md) |
| `frontend/` | Vue 3.5 + TypeScript + Vite 6 + Tailwind v4 + Pinia + Reka UI + ECharts + Sigma.js v3 | [开发与运维指南](DEVELOPMENT.md) |
| `infra/` | PostgreSQL 17 迁移（`0001`—`0020`）与校验脚本、OpenSearch v2 双索引映射、RustFS 初始化脚本 | [开发与运维指南](DEVELOPMENT.md) |
| `openspec/` | OpenSpec 规范驱动工作区：As-Built 规格索引与历史任务包归档入口 | [OpenSpec 入口](openspec/README.md) · [现行规格](openspec/specs/README.md) · [变更与归档索引](openspec/changes/README.md) |
| `docs/dev/` | 开发参考：设计输入（DI01—DI36）、统一 OpenAPI 3.0.0、架构 2.0（ADR01—ADR13）、Agentic 资产、证据与记录 | [开发参考入口](docs/dev/README.md) |
| `docs/course/` | 课程提交：官方任务书、各阶段 Office/PDF/PPT 提交快照与 Markdown 阅读版 | [课程提交入口](docs/course/README.md) |
| `docs/archive/` | 停用的旧模型和旧版课堂材料（只读追溯） | — |
| `dist/` | 各次课程作业提交 ZIP 与校验记录（历史冻结快照） | [提交操作说明](dist/提交操作说明.md) |
| `scripts/` | 契约生成与仓库校验、初始化脚本、生产发布（`deploy/`）、压测套件（`bench/`）、数据源探测与课程构建（`course-build/`） | [脚本说明](scripts/README.md) · [压测说明](scripts/bench/README.md) |
| `.github/workflows/` | 自动化 CI 门禁（`ci.yml`）与 `https://share.ubaa.top` 生产 CD（`deploy.yml`） | [脚本说明](scripts/README.md) |

## 快速启动

详细依赖要求、8 个模块 CLI 速查表、隔离测试库与生产发布流程见 **[DEVELOPMENT.md](DEVELOPMENT.md)**。

```bash
# 1. 生成本地环境配置（禁止提交 .env 或写入真实密钥）
make env

# 2. 启动本地基础服务（PostgreSQL 17 / OpenSearch 2.18 / RustFS / Mailpit）
make infra-up

# 3A. 方式一：一键初始化演示实库（487 真实种子 + 1 万模拟集 + 示例账号与索引）
bash scripts/bootstrap_demo.sh

# 3B. 方式二：初始化海淀真实多源环境（4 个数据源 + 26 个 OpenAlex L1 学科 + 30 所重点机构）
bash scripts/bootstrap_haidian.sh

# 4. 运行全仓门禁（文档链接、契约 Schema、OpenAPI 映射与 Rust Workspace 测试）
make check-all

# 5. 公网生产环境冒烟检查
make smoke-prod
```

## 常用入口

- **开发与协作**：[全栈开发与 CLI 运维指南](DEVELOPMENT.md)、[智能体工作约定](AGENTS.md)、[As-Built 底座规格](openspec/specs/00-foundation.md)、[OpenSpec 归档与变更索引](openspec/changes/README.md)
- **权威设计与契约**：[统一设计输入（Baseline 3.0）](docs/dev/design-input/00-设计输入与阅读顺序.md)、[系统架构 2.0 与 ADR01—ADR13](docs/dev/architecture/00-阅读入口.md)、[统一 OpenAPI 3.0.0](docs/dev/contracts/openapi.json)、[三阶段需求正文](docs/dev/requirements/00-材料索引与使用说明.md)
- **证据与工程资产**：[Agentic Coding 交付目录](docs/dev/agentic/README.md)、[证据目录说明](docs/dev/evidence/README.md)、[2026-12-23 集成验证记录](docs/dev/records/integration-verification-2026-12-23.md)、[性能基准与压测套件](scripts/bench/README.md)
- **课程文档与归档**：[docs 文档入口](docs/README.md)、[文档治理规范](docs/00-文档治理.md)、[课程交付文件](docs/course/deliverables/README.md)、[提交操作说明](dist/提交操作说明.md)

Markdown、结构化 JSON 契约、统一 OpenAPI 3.0.0 与 SQL 迁移是现行代码迭代的唯一维护来源；`docs/course/deliverables/` 与 `dist/` 中的 Word、PDF、PPT 和 ZIP 仅作为课程提交历史快照。验收场景（`AC01`—`AC71`）以实际运行并留存证据为准；未执行的场景保持 `not_executed`。
