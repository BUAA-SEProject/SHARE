# SHARE 文档入口

当前需求基线为 2.0 版（需求分析报告与完整模型 2.1 版，课堂幻灯片与讲稿 2.3 版），架构阶段材料为 1.3 版；2026 年 11 月 17 日按[全流程复核报告](dev/records/reviews/2026-11-17-全流程复核报告.md)修订。维护来源是 Markdown、结构化契约和 PlantUML。第 1 组使用 GPT，第 2 组使用 DeepSeek；模型意见经过人工核对后才进入正式需求。

文档按用途分为两区：**开发参考**（`dev/`）供后续设计、编码和复核使用；**课程提交**（`course/`）存放课程要求和交给老师的文件。两区的界线是：`dev/` 中的文件可以修改并需记录影响编号，`course/deliverables/` 中的文件只能由 `dev/` 的正文重新生成。

## 目录

| 目录 | 内容 | 性质 |
| --- | --- | --- |
| [`dev/`](dev/README.md) | 开发参考 | — |
| `dev/requirements/` | 三个阶段的正文和模型：`1-research` 需求调研（作业1）、`2-modeling` 需求建模（作业2）、`3-analysis` 需求分析（作业3）、`shared` 团队与通用记录 | 维护来源 |
| `dev/design-input/` | 统一设计输入：规则、契约 JSON、补充模型、实现路线图 | 维护来源 |
| `dev/architecture/` | 架构调研、架构设计说明书、逻辑/部署架构图、ADR 及架构阶段过程文档（作业4） | 维护来源 |
| `dev/component-design/` | 构件设计机器可读成果：PostgreSQL DDL、OpenSearch 映射与样例、OpenAPI 3.0.3、UI 原型与 E-R 模型（作业5） | 开发引用 |
| `dev/evidence/` | 数据源实测、外部调研报告原件、当前材料清单 | 证据 |
| `dev/records/` | `reviews` 人工核对与变更记录；`ai-runs` 双组模型的提示词、原始回答和取舍 | 过程记录 |
| [`course/`](course/README.md) | 课程提交 | — |
| `course/requirements/` | 课程官方要求的转写、页图和原件 PDF | 课程依据 |
| `course/deliverables/` | 由正文生成的 Word、PDF、PPT，按作业阶段分目录 | 生成物 |
| `course/reading/` | 已提交 Word、PPT、PDF 的 Markdown 阅读版和[全部文档阅读索引](course/reading/01-全部文档阅读索引.md) | 生成物 |
| `archive/` | `3-analysis-old-display-models` 停用的旧模型图；`deliverables` 停用的旧版 PPT/PDF | 归档 |

仓库根目录另有 `scripts/`（生成与校验脚本）和 `dist/`（课程提交 ZIP）。

## 先读什么

1. [三阶段材料入口](dev/requirements/00-材料索引与使用说明.md)：调研、建模、分析和设计输入的关系。
2. [统一设计输入](dev/design-input/00-设计输入与阅读顺序.md)与[实现路线图](dev/design-input/09-实现路线图.md)：后续系统设计和编码的依据。
3. [架构调研与设计](dev/architecture/00-阅读入口.md)：作业4的架构成果。
4. [需求审查与关闭条件](dev/design-input/10-需求审查与关闭条件.md)：哪些事项可以进入实现，哪些仍需关闭。
5. [目录两区重组记录](dev/records/reviews/2026-11-17-目录两区重组记录.md)：本次目录调整的新旧路径对照。

详细状态、生成规则、命名和检查要求见[文档治理](00-文档治理.md)。
