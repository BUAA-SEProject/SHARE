# SHARE 学术成果分享平台

需求基线已收敛至 **2.2 版**（2026 年 12 月 1 日，97 项逻辑操作、60 项 AC）；架构设计为 **1.4 版**（ADR01—ADR08，锁定 Rust Cargo Workspace + Vue 3 + TypeScript）；仓库已完成 Schema v2 迁移、统一 OpenAPI 3.1.0、OpenSpec 11 个并行模块任务包与本地基础设施准备，可直接开展多智能体并行开发。第 1 组使用 GPT，第 2 组使用 DeepSeek；两组针对同一任务和材料提出意见，人工核对后整合。

## 目录总览

| 位置 | 用途 | 入口 |
| --- | --- | --- |
| `openspec/` | OpenSpec 规范驱动开发工作区：11 个零写冲突并行模块任务包与已归档能力索引 | [模块任务包总表](openspec/changes/README.md) |
| `backend/` | Rust Cargo Workspace 后端骨架（共享内核 + 8 个业务模块 crate + 3 个运行入口） | [开发启动指南](DEVELOPMENT.md) |
| `frontend/` | Vue 3 + TypeScript + Vite 前端骨架（公开站与工作台分离，OpenAPI 自动生成类型） | [开发启动指南](DEVELOPMENT.md) |
| `docs/dev/` | 开发参考：需求正文、设计输入与契约、统一 OpenAPI 3.1、架构 1.4、Agentic 资产、证据和过程记录 | [开发参考入口](docs/dev/README.md) |
| `docs/course/` | 课程提交：课程要求原件、生成的 Word/PDF/PPT、提交文件阅读版 | [课程提交入口](docs/course/README.md) |
| `docs/archive/` | 停用的旧模型和旧版课堂材料，仅供追溯 | — |
| `dist/` | 各次作业的提交 ZIP、校验记录和提交说明 | [提交操作说明](dist/提交操作说明.md) |
| `infra/` | 本地基础设施配置：PostgreSQL Schema v2 迁移与校验、OpenSearch v2 双索引映射与原型校验 | [开发启动指南](DEVELOPMENT.md) |
| `scripts/` | 仓库校验、OpenAPI 生成、生产部署（`deploy/`）、性能基准（`bench/`）与课程构建归档（`course-build/`） | [脚本说明](scripts/README.md) |
| `.github/workflows/` | GitHub Actions 自动化门禁（`ci.yml`）与 `main` 分支原子生产发布流水线（`deploy.yml`） | [部署与压测说明](scripts/README.md) |

总入口和文件状态规则见[docs 文档入口](docs/README.md)与[文档治理](docs/00-文档治理.md)。

## 常用入口

- **开始开发**：[全员任务派发单（直接转发认领）](openspec/DISPATCH.md)、[开发启动指南](DEVELOPMENT.md)、[OpenSpec 并行任务包](openspec/changes/README.md)、[已冻结底座说明](openspec/specs/00-foundation.md)
- **设计与需求基线**：[统一设计输入](docs/dev/design-input/00-设计输入与阅读顺序.md)、[实现路线图](docs/dev/design-input/09-实现路线图.md)、[架构 1.4 与 ADR](docs/dev/architecture/00-阅读入口.md)、[三阶段需求正文](docs/dev/requirements/00-材料索引与使用说明.md)
- **证据与 Agentic 资产**：[Agentic Coding 交付目录](docs/dev/agentic/README.md)、[实际数据源调查及测试](docs/dev/evidence/data-source-tests/2026-10-24/README.md)、[基线 2.2 收敛记录](docs/dev/records/reviews/2026-12-01-基线2.2与架构1.4收敛记录.md)
- **课程提交**：[课堂与提交文件](docs/course/deliverables/README.md)、[构件设计快照](docs/dev/component-design/00-阅读入口.md)、[架构设计成果包](dist/01组-自定义名称8-架构设计成果.zip)、[提交操作说明](dist/提交操作说明.md)

Markdown、结构化契约、OpenAPI 3.1 与 SQL 迁移是后续代码迭代的唯一维护来源；Word、PDF、PPT 及作业 5 提交包只作为课程提交快照。60 个功能验收场景（AC01—AC60）尚未执行，系统实现、外部配置、容量性能及恢复演练将在各模块开发阶段依次完成并留存证据。
