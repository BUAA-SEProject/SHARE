# SHARE 文档入口

架构阶段材料见[架构调研与设计](requirements/4-architecture/00-阅读入口.md)。所有保留的Word、PPT、PDF阅读版见[全部文档索引](01-全部文档阅读索引.md)。

当前需求基线为 2.0 版（需求分析报告与完整模型 2.1 版，课堂幻灯片与讲稿 2.3 版），维护来源是 Markdown 和结构化契约。第 1 组使用 GPT，第 2 组使用 DeepSeek；模型意见经过人工核对后才进入正式需求。

## 目录

| 目录 | 内容 | 性质 |
| --- | --- | --- |
| [`requirements/`](requirements/00-材料索引与使用说明.md) | 三个阶段的正文和模型：`1-research` 需求调研（作业1）、`2-modeling` 需求建模（作业2）、`3-analysis` 需求分析（作业3）、`shared` 团队与通用记录 | 维护来源 |
| [`design-input/`](design-input/00-设计输入与阅读顺序.md) | 统一设计输入：规则、契约 JSON、补充模型、实现路线图 | 维护来源 |
| [`deliverables/`](deliverables/README.md) | 由正文生成的 Word、PDF、PPT，按阶段分目录；`archive` 放停用的旧版 | 生成物 |
| [`course/`](course/README.md) | 课程官方要求的转写和原件 PDF | 课程依据 |
| [`records/`](records/reviews/) | `reviews` 人工核对与变更记录；`ai-runs` 双组模型的提示词、原始回答和取舍 | 过程记录 |
| [`evidence/`](evidence/README.md) | 数据源实测、外部调研报告原件、当前材料清单 | 证据 |
| `archive/` | 停用的旧模型图等，仅供追溯 | 归档 |

仓库根目录另有 `scripts/`（生成与校验脚本）和 `dist/`（课程提交包）。

## 先读什么

1. [三阶段材料入口](requirements/00-材料索引与使用说明.md)：调研、建模、分析和设计输入的关系。
2. [需求分析阅读入口](requirements/3-analysis/00-阅读入口.md)：作业3的报告、模型、讲稿和附录。
3. [统一设计输入](design-input/00-设计输入与阅读顺序.md)与[实现路线图](design-input/09-实现路线图.md)：后续系统设计和编码的依据。
4. [需求审查与关闭条件](design-input/10-需求审查与关闭条件.md)：哪些事项可以进入实现，哪些仍需关闭。
5. [最近的修订记录](records/reviews/2026-10-27-目录重排记录.md)：本次目录调整的新旧路径对照。

详细状态、生成规则、命名和检查要求见[文档治理](00-文档治理.md)。
