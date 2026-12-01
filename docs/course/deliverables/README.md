# 课堂与提交文件

架构阶段文件位于[4-architecture](4-architecture/)，其中docx、pptx、pdf分别保存对应格式。维护来源见[架构入口](../../dev/architecture/00-阅读入口.md)，阅读版见[全部文档索引](../reading/01-全部文档阅读索引.md)。

本目录只放由正文生成的 Word、PDF、PPT。修改时先改 `docs/dev/requirements` 或 `docs/dev/design-input` 中的 Markdown，再重新生成，不直接编辑这里的文件。

| 目录 | 内容 |
| --- | --- |
| `1-research/` | 作业1 需求调研：调研报告、支撑材料、访谈提纲 |
| `2-modeling/` | 作业2 需求建模：SRS、SPEC、模型与追踪矩阵、认领与规模验收 |
| `3-analysis/` | 作业3 需求分析：报告、讲稿、修改记录、AI声明、自查清单；课堂幻灯片导出后也放这里 |
| `shared/` | 作业1、2 共用：团队信息、AI声明、修改记录、自查清单，以及当前15页汇报PPT（课堂评审修订版） |
| `design-input/` | 系统设计输入的 Word 与 PDF 汇编 |
| `4-architecture/` | 作业4 架构设计：`docx`、`pptx`、`pdf` 分格式保存 |
| `5-component/` | 作业5 构件设计：`docx/` 保存数据库、UI、接口、其他构件、过程记录与 AI 声明 6 份 Word 说明书；配套 DDL/OpenAPI/索引映射/原型见 [`docs/dev/component-design/`](../../dev/component-design/00-阅读入口.md) |

作业3当前课堂幻灯片为2.3课堂版（11页），在幻灯片页面维护，导出为 `3-analysis/06-需求分析汇报-01组-自定义名称8-2.3课堂版.pptx`，同名PDF（字体已嵌入）用于备用播放。课堂图的源文件在 `docs/dev/requirements/3-analysis/models/classroom/`。2.1版和2.2课堂版已移入 `docs/archive/deliverables/`（停用旧版PPT：作业1/2课堂评审前版本，作业3的10月23日旧版、2.1版和2.2课堂版）。更新后运行 `python scripts/build_analysis_submission.py` 重新打包。

文件名保留课程提交所需的组号和团队名。外部来源原件和模型运行记录不属于提交物，分别在 `docs/dev/evidence` 和 `docs/dev/records`。
