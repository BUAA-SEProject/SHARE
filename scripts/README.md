# 脚本说明

本目录汇总 SHARE 的契约生成与仓库门禁、本地环境引导、生产发布运维、性能压测、数据源探测与课程跨平台构建打包脚本。所有脚本按 **Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0（138 操作）/ Schema v2.20（20 份迁移 / 69 张物理表）** 口径维护。

## 目录与全量清单

### 1. 根目录核心脚本（`scripts/`）

| 脚本 | 用途 |
| --- | --- |
| `generate_unified_openapi.py` | 从 `docs/dev/design-input/contracts/*.json` 派生统一 `docs/dev/contracts/openapi.json`（OpenAPI 3.1.0 / `3.0.0`）与 `operation-routing.json`（138 项操作双射源头） |
| `validate_design_input.py` | 使用 `jsonschema` 校验结构化契约正反例、`DI01`—`DI36`、138 操作与 `AC01`—`AC71` 引用一致性 |
| `check_repo_integrity.py` | 校验相对 Markdown 链接、JSON 解析、OpenAPI 三方双射、PlantUML/PNG 配对、Office ZIP 完整性与密钥模式扫描 |
| `bootstrap_demo.sh` | 本地演示实库一键初始化：清库建表（与 `infra/postgres/migrations/0001..0020` 全迁移对齐）、重建 OpenSearch 索引与 RustFS 桶、注册示例账号并灌入 487 种子 + 1 万模拟集 |
| `bootstrap_haidian.sh` | 海淀真实多源环境初始化（支持 `--reset`）：配置 4 个数据源（`openalex`、`openalex_awards`、`lens_patents`、`haidian_public_files`）、26 个 OpenAlex L1 学科与 30 所重点机构/域名映射 |

> 注：`docker-compose.yml` 与 `bootstrap_*.sh` 均已统一按文件名顺序加载 `infra/postgres/migrations/*.sql`（`0001`—`0020` 全部 20 份迁移），与 `.github/workflows/ci.yml` 及 `scripts/deploy/server_apply.sh` 行为一致；如在本地旧数据卷上升级，只需重放 `0002`—`0020` 幂等迁移。

### 2. 生产部署与运维脚本（`scripts/deploy/`）

| 脚本 | 用途 |
| --- | --- |
| `server_apply.sh` | 生产原子发布脚本（由 `deploy.yml` 调用）：停 `share-collector` / `share-projector` 后顺序重放 `0002+` 幂等迁移、备份 `.rollback/`、原子替换 `frontend/dist` 与 6 个 Rust Release 二进制、重启 `systemd` 服务并验证 `capabilities` 与 `nginx` |
| `smoke_check.sh` | 公网冒烟检查（默认 `https://share.ubaa.top`）：校验 `GET /api/v1/capabilities`、`POST /api/v1/search/achievements` 与核心前端路由 HTTP 200 |
| `backup_db.sh` | PostgreSQL 压缩备份（`pg_dump --no-owner --no-privileges \| gzip -1` + `gzip -t` 校验），按 `SHARE_BACKUP_RETENTION_DAYS`（默认 7 天）自动清理 |
| `reindex_opensearch_v2.sh` | OpenSearch v2 双分片瘦身索引无缝重建（`*_v2` 重建、≥98% 文档数校验、删旧索引切 alias） |

### 3. 性能基准与压测套件（`scripts/bench/`）

包含 `bench_read_mix.py`、`chrome_perf_trace.mjs`、`verify_p04_ab.py`、`wave3_isolated_stress.py`、`wave3_full_suite.py`，详细用法与 DI06 门槛见 **[scripts/bench/README.md](bench/README.md)**。

### 4. 数据源探测脚本（`scripts/data-sources/`）

`catalog_research_collectors.py`、`probe_local_publications.py`、`probe_research_sources.py`、`test_research_clients.py`、`summarize_source_tests.py`、`write_source_test_report.py`、`package_source_tests.py`：用于复现 `docs/dev/evidence/data-source-tests/` 中的真实探测与汇总报告。

### 5. 课程构建与跨平台打包（`scripts/course-build/`）

已完成 **macOS / Linux / Windows 跨平台适配**（依赖 `python3` + `uv` + `soffice` + `plantuml`）：

| 脚本 | 跨平台说明 / 用途 |
| --- | --- |
| `render_plantuml_all.py` | 跨平台并发调用 `plantuml -tpng -charset UTF-8` 渲染并校验 `docs/dev/{requirements,design-input,architecture,component-design}` 下全部 `.puml` ↔ `.png` 配对 |
| `export_architecture_pdf.py` | 跨平台 LibreOffice headless Word/PPT → PDF 导出器（macOS 自动生成临时 fontconfig 扫描系统字体，替代 Windows COM `.ps1`） |
| `build_architecture_delivery.py` / `architecture_slides.py` / `package_architecture.py` / `validate_architecture.py` | 架构阶段 Office/PPT 构建、校验与终稿打包脚本 |
| `build_analysis_submission.py` / `build_analysis_slides.mjs` / `render_rewritten_report.py` | 需求分析阶段报告与幻灯片构建、打包脚本 |
| `render_three_stage_docs.py` / `inspect_three_stage_render.py` / `package_three_stages.py` / `archive_reading_versions.py` / `build_material_manifest.py` | 三阶段文档渲染、渲染检查、哈希校验打包、阅读版归档与材料清单生成 |
| `build_design_contracts.py` / `complete_design_payloads.py` / `revise_design_contracts.py` / `revise_design_contracts_v22.py` / `generate_openspec_packages.py` | 历史阶段设计契约与 OpenSpec 初始任务包生成脚本 |
| `render_architecture.ps1` / `render_three_stage_office.ps1` / `run_deepseek_review.ps1` | 历史 Windows 专用 PowerShell 辅助脚本（仅追溯保留，跨平台优先使用上述 `.py` 脚本） |

### 6. 停用归档（`scripts/archive/`）

已停用的一次性生成器，仅保留追溯，**不要运行**。

## 常用命令

```bash
# 契约派生与全仓门禁
python3 scripts/generate_unified_openapi.py
make check-docs
make check-contracts
make check-all

# 跨平台 PlantUML 批量渲染与架构 PDF 导出
python3 scripts/course-build/render_plantuml_all.py
python3 scripts/course-build/export_architecture_pdf.py

# 公网生产环境冒烟检查
bash scripts/deploy/smoke_check.sh https://share.ubaa.top
```

## CI/CD 自动化流水线

- **CI（`.github/workflows/ci.yml`）**：推送或 PR 到 `main` 时执行 3 个 job：① 文档与契约校验（`validate_design_input.py` + `check_repo_integrity.py`）；② PG17 全量 `0001..0020` 迁移 + `verify_schema_v2.sql` + Rust Clippy `-D warnings` / 测试 / `--once` 冒烟；③ Node 22 前端 `npm run gen:api` 零漂移校验、`type-check` 与 `build`。
- **CD（`.github/workflows/deploy.yml`）**：推送到 `main`（改动 `backend/`、`frontend/`、`infra/postgres/migrations/`、`scripts/deploy/`）或手动 `workflow_dispatch` 时，按 diff 增量构建前端 `dist` 与 6 个 x86_64 Rust Release 二进制，通过 SSH 部署密钥上传并调用 `server_apply.sh` 原子发布至 `https://share.ubaa.top`，随后执行公网 `smoke_check.sh`。
