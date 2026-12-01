# 开发参考

本区是后续系统设计、编码和复核的依据。Markdown、JSON 契约和 PlantUML 是维护来源；修改业务规则时同步检查 SRS、SPEC、设计输入、契约、模型和验收场景，并记录影响编号。课程提交文件由本区正文生成，见[课程提交](../course/README.md)。

| 目录 | 内容 | 入口 |
| --- | --- | --- |
| `design-input/` | 统一设计输入：业务范围、数据字典、发布治理、交互、检索统计、运行验收、结构化契约和实现路线图 | [设计输入与阅读顺序](design-input/00-设计输入与阅读顺序.md) |
| `architecture/` | 架构调研、系统架构设计说明书（1.4）、逻辑与部署架构图、ADR01—ADR08、迭代与修改记录 | [架构阅读入口](architecture/00-阅读入口.md) |
| `contracts/` | 统一开发契约：OpenAPI 3.1.0（94 HTTP 路由）与 97 项操作路由模块总表 | [OpenAPI 3.1](contracts/openapi.json) |
| `agentic/` | 课程第三章 Agentic Coding 交付资产：SDD 映射、提示词清单、AI→人工修正案例与覆盖率追踪 | [Agentic 资产入口](agentic/README.md) |
| `component-design/` | 作业 5 构件设计解包快照（DDL/索引/OpenAPI/UI 原型与 E-R 图），仅供追溯与 UI 布局参考 | [构件设计入口](component-design/00-阅读入口.md) |
| `requirements/` | 需求调研、需求建模（SRS、SPEC、模型与追踪矩阵）、需求分析报告和模型 | [材料索引与使用说明](requirements/00-材料索引与使用说明.md) |
| `evidence/` | 数据源实测、外部调研原件、当前材料清单 | [证据说明](evidence/README.md) |
| `records/reviews/` | 人工核对、变更与验证记录，按日期命名，只追加 | — |
| `records/ai-runs/` | 双组模型的提示词、原始回答、比较和采纳决定，只追加，原始回答不改写 | — |

59 个功能验收场景在 `design-input/contracts/acceptance.json` 中保持 `not_executed`，直到真实系统运行并留存证据。文档检查、Schema 正反例和模型渲染不等于功能、性能、恢复或权限验收。
