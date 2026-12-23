# 脚本说明

| 位置 | 内容 |
| --- | --- |
| `scripts/` | 核心开发与校验入口：`check_repo_integrity.py`、`validate_design_input.py`、`generate_unified_openapi.py`、`bootstrap_demo.sh`、`bootstrap_haidian.sh` |
| `scripts/deploy/` | 生产发布与冒烟脚本：`server_apply.sh`（原子替换前端与 Rust 二进制 + 执行增量 SQL 迁移）、`smoke_check.sh`（发布后公网健康探针），由 `.github/workflows/deploy.yml` 自动调用 |
| `scripts/bench/` | 性能基准与压测脚本（9.3 万真实数据只读压测与百万级压测准备） |
| `scripts/data-sources/` | 数据源实测工具：探测、客户端测试、汇总和报告，可复现 `docs/dev/evidence/data-source-tests` |
| `scripts/course-build/` | 课程阶段（需求/架构/契约/打包）Word、PPT、PDF 生成与打包脚本 |
| `scripts/archive/` | 已停用的一次性生成器，保留供追溯，不要运行 |

## 常用开发与发布校验

```bash
# 全仓文档、契约与敏感信息门禁
make check-docs
make check-contracts

# 公网生产环境冒烟检查
bash scripts/deploy/smoke_check.sh https://share.ubaa.top
```

## CI/CD 自动化说明

- **CI（`.github/workflows/ci.yml`）**：每次推送或 PR 到 `main` 时自动执行文档与契约校验、PostgreSQL 17 全量迁移与 Rust Workspace Clippy/测试、Vue 3 OpenAPI 类型零漂移与生产构建。
- **CD（`.github/workflows/deploy.yml`）**：每次推送到 `main`（改动 `backend/`、`frontend/`、`infra/postgres/migrations/` 或 `scripts/deploy/`）时自动按改动范围增量构建，在 GitHub Actions `ubuntu-24.04` 构建产物并通过独立部署密钥原子发布至 `https://share.ubaa.top` 并完成公网冒烟检查；亦支持在 GitHub Actions 界面手动 `workflow_dispatch` 触发。
