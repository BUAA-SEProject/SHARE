# SHARE 文档入口

现行基线已统一收敛至 **Baseline 3.0**（`DI01`—`DI36`、`AC01`—`AC71`）、**Architecture 2.0**（`ADR01`—`ADR13`）、**OpenAPI 3.0.0**（OpenAPI 3.1.0，138 项逻辑操作 = 135 HTTP + 3 `internal_only`）与 **Schema v2.20**（20 份 SQL 迁移 / 69 张物理表），与生产环境 [https://share.ubaa.top](https://share.ubaa.top)（2026-12-26）保持一致。

维护来源是 Markdown、结构化 JSON 契约、PlantUML 和 SQL 迁移。团队协作涉及多种模型（GPT / Astra、Gemini Carbon / Neon / Helium、DeepSeek），模型意见须经人工核对与验证后才进入正式规范或代码。

文档按用途分为两区：**开发参考**（`dev/`）服务于持续研发、运维、复核与审计；**课程提交**（`course/`）存放课程官方要求、历史交付快照与阅读版。两区的界线是：`dev/` 中的维护来源可以按变更规范演进，`course/deliverables/` 中的 Office / PDF / PPT 只能由 `dev/` 正文通过生成脚本重建，不直接手工编辑。

## 目录总览

| 目录 | 内容 | 性质 |
| --- | --- | --- |
| [`dev/`](dev/README.md) | 开发参考总入口 | — |
| `dev/design-input/` | 统一设计输入（Baseline 3.0）：`DI01`—`DI36`、结构化契约 JSON、补充模型、实现路线图与关闭条件 | 维护来源 |
| `dev/contracts/` | 统一开发契约：`openapi.json`（OpenAPI 3.1.0 / `3.0.0`，135 HTTP + 3 `internal_only`）与 `operation-routing.json`（由脚本派生） | 生成物（源：`dev/design-input/contracts/`） |
| `dev/architecture/` | 架构调研、系统架构设计说明书（Architecture 2.0）、逻辑/部署架构图与 `ADR01`—`ADR13` | 维护来源 |
| `dev/requirements/` | 三阶段需求正文与模型：`1-research`（作业 1 快照）、`2-modeling`（SRS/SPEC 3.0 与追踪矩阵）、`3-analysis`（作业 3 快照）、`shared` | 维护来源 / 历史快照 |
| `dev/agentic/` | Agentic Coding 交付资产：规范-代码映射、提示词清单、AI→人工修正案例与覆盖率追踪 | 维护来源 / 过程资产 |
| `dev/component-design/` | 作业 5 构件设计解包快照（DDL/索引/OpenAPI 3.0.3/UI 原型与 E-R 模型），仅供课程追溯与 UI 布局参考，**不作现行开发权威** | 历史快照 |
| `dev/evidence/` | 数据源实测、外部调研报告原件与材料清单 | 证据 |
| `dev/records/` | `reviews/` 人工核对与变更记录；`ai-runs/` 模型评审提示词、原始回答和取舍 | 过程记录（只追加） |
| [`course/`](course/README.md) | 课程提交总入口 | — |
| `course/requirements/` | 课程任务书、各次作业展示与提交要求、讲义转写、页图与原件 PDF | 课程依据 |
| `course/deliverables/` | 按作业阶段保存的 Word/PDF/PPT 生成物（`1-research`、`2-modeling`、`3-analysis`、`4-architecture`、`5-component`、`design-input`、`shared`） | 生成快照 |
| `course/reading/` | 已提交 Office/PDF 文件的 Markdown 阅读版与[全部文档阅读索引](course/reading/01-全部文档阅读索引.md) | 生成物 |
| `archive/` | 停用的旧模型图与旧版课堂 PPT/PDF | 归档（只读） |

仓库根目录另设 [`openspec/`](../openspec/README.md)（As-Built 模块规格与历史任务包归档）、[`scripts/`](../scripts/README.md)（生成、校验、初始化、压测、部署与课程打包脚本）和 `dist/`（课程提交 ZIP 与校验记录，见[提交操作说明](../dist/提交操作说明.md)）。

## 课程交付终稿六大板块说明

按课程终稿归档口径，项目交付成果对应以下六大板块（仓库内映射如下）：

| 终稿板块 | 对应仓库位置 | 说明 |
| --- | --- | --- |
| `01.需求调研` | `course/deliverables/{1-research,shared}/`、`dev/requirements/1-research/`、`dev/evidence/data-source-tests/2026-10-24/` | 需求调研报告、支撑材料、访谈提纲、共用材料/调研汇报 PPT 与数据源实测报告 |
| `02.需求建模` | `course/deliverables/{2-modeling,design-input}/`、`dev/requirements/2-modeling/`、`dev/design-input/models/` | SRS、SPEC、追踪矩阵、认领与规模验收、统一设计输入说明及建模 PlantUML/PNG |
| `03.分析模型` | `course/deliverables/3-analysis/`、`dev/requirements/3-analysis/` | 需求分析报告、讲稿、2.3 课堂汇报 PPTX/PDF 与全量 25 对分析类图/时序图 |
| `04.架构设计` | `course/deliverables/4-architecture/`、`dev/architecture/` | Architecture 2.0 调研与设计说明书、`ADR01`—`ADR13`、14 页架构汇报 PPTX/PDF 与 4 对架构图 |
| `05.数据设计` | `course/deliverables/5-component/`、`dev/component-design/`、`infra/postgres/migrations/`、`infra/opensearch/`、`dev/contracts/` | 数据库/UI/接口/其他构件说明书（DOCX+PDF）、69 表物理 DDL、20 份迁移、OpenSearch v2 映射、OpenAPI 3.0.0 契约与 E-R 图 |
| `06.源代码` | `backend/`、`frontend/`、`infra/`、`scripts/`、`openspec/specs/`、`docs/dev/{agentic,contracts,design-input/contracts,evidence/data-source-tests/2026-10-24}/`、`.github/` | 完整纯净、可直接构建测试的 Rust + Vue 3 工程源码、Agentic 证据与 CI/CD |

## 推荐阅读顺序

1. [统一设计输入（Baseline 3.0）](dev/design-input/00-设计输入与阅读顺序.md)与[统一 OpenAPI 3.0.0](dev/contracts/openapi.json)：现行业务规则与接口权威。
2. [系统架构 2.0 与 ADR01—ADR13](dev/architecture/00-阅读入口.md)：全栈架构、AI 自治治理、WebGL 超图、Wave 0–3 性能与原子部署决策。
3. [OpenSpec As-Built 规格索引](../openspec/specs/README.md)与[开发与 CLI 运维指南](../DEVELOPMENT.md)：模块物理边界、CLI 工具链与增量演进闭环。
4. [三阶段需求正文索引](dev/requirements/00-材料索引与使用说明.md)与[需求审查与关闭条件](dev/design-input/10-需求审查与关闭条件.md)：历史演进与关闭状态核对。
5. [文档治理规范](00-文档治理.md)：文件状态、跨平台生成工具链与验证口径。
