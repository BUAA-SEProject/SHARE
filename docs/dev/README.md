# 开发参考

本区是 SHARE 持续开发、运维、契约校验与审计复核的权威参考区。现行基线已统一为 **Baseline 3.0 / Architecture 2.0（ADR01—ADR13）/ OpenAPI 3.0.0（138 操作 = 135 HTTP + 3 `internal_only`）/ Schema v2.20（20 份迁移 / 69 张物理表）**，覆盖 **DI01—DI36** 与 **AC01—AC71**。

Markdown、JSON 契约、PlantUML 与 SQL 迁移是维护来源；课程提交快照见[课程提交](../course/README.md)。

| 目录 | 内容 | 入口 |
| --- | --- | --- |
| `design-input/` | 统一设计输入（Baseline 3.0）：业务范围、数据字典、发布治理（含 `DI33`）、交互、检索统计与超图/热词（含 `DI34`、`DI35`）、运行与验收（含 `DI36`）、结构化契约与实现路线图 | [设计输入与阅读顺序](design-input/00-设计输入与阅读顺序.md) |
| `contracts/` | 统一开发契约：`openapi.json`（OpenAPI 3.1.0 / `info.version: 3.0.0`，135 HTTP + 3 `internal_only`）与 `operation-routing.json`（138 项模块路由映射） | [OpenAPI 3.0.0](contracts/openapi.json) · [路由映射](contracts/operation-routing.json) |
| `architecture/` | 系统架构设计（Architecture 2.0）：调研报告、设计说明书、逻辑与部署架构图、`ADR01`—`ADR13`、迭代与修改记录 | [架构阅读入口](architecture/00-阅读入口.md) |
| `agentic/` | Agentic Coding 交付资产：规范-代码映射、提示词清单、AI→人工修正案例与覆盖率追踪 | [Agentic 资产入口](agentic/README.md) |
| `requirements/` | 三阶段需求正文：`1-research` 与 `3-analysis` 为课程阶段快照，`2-modeling` 为 SRS/SPEC 3.0 与追踪矩阵 | [材料索引与使用说明](requirements/00-材料索引与使用说明.md) |
| `component-design/` | 作业 5 构件设计解包快照（DDL/索引/OpenAPI 3.0.3/UI 原型与 E-R 图），**仅作追溯与 UI 布局参考** | [构件设计入口](component-design/00-阅读入口.md) |
| `evidence/` | 数据源实测、外部调研原件与材料清单 | [证据说明](evidence/README.md) |
| `records/reviews/` | 人工核对、基线收敛与变更记录（只追加） | [基线 2.2 收敛记录](records/reviews/2026-12-01-基线2.2与架构1.4收敛记录.md) |
| `records/` | 跨模块集成与运行验证记录 | [2026-12-23 集成验证](records/integration-verification-2026-12-23.md) |
| `records/ai-runs/` | 多模型独立评审的提示词、原始回答、比较与采纳决定（只追加，原始回答不改写） | — |

**验收口径**：`AC01`—`AC71` 共 71 项验收场景在 `design-input/contracts/acceptance.json` 中统一管理。已通过真实系统运行并留存证据的场景据实标记验证状态与证据引用；未执行的场景保持 `not_executed`。文档检查、Schema 正反例和模型渲染不等于功能、性能、恢复或权限验收。
