# 课堂与提交文件（Baseline 3.0 / Architecture 2.0）

架构阶段文件位于 [4-architecture](4-architecture/)，构件与数据设计文件位于 [5-component](5-component/)，其中 `docx`、`pptx`、`pdf` 分别保存对应格式。维护来源见 [开发参考入口](../../dev/README.md) 与 [架构入口](../../dev/architecture/00-阅读入口.md)，阅读版见 [全部文档索引](../reading/01-全部文档阅读索引.md)，最终提交包见 [提交操作说明](../../../dist/提交操作说明.md)。

本目录只放由正文生成的 Word、PDF、PPT。修改时先改 `docs/dev/{requirements,design-input,architecture,component-design}` 中的 Markdown 与 PlantUML 源文件，再通过 `scripts/course-build/` 重新生成，不直接编辑这里的文件。

| 目录 | 内容 | 对应终稿目录 |
| --- | --- | --- |
| `1-research/` | 作业1 需求调研：调研报告、支撑材料、访谈提纲（DOCX + 配套 PDF） | `01.需求调研` |
| `shared/` | 作业1、2 共用：团队信息、AI声明、修改记录、自查清单（DOCX + PDF）及 15 页课堂评审修订版汇报 PPT | `01.需求调研` |
| `2-modeling/` | 作业2 需求建模：SRS、SPEC、模型与追踪矩阵、认领与规模验收（DOCX + 配套 PDF） | `02.需求建模` |
| `design-input/` | 统一系统设计输入（Baseline 3.0）的 Word 与 PDF 汇编 | `02.需求建模` |
| `3-analysis/` | 作业3 需求分析：分析报告、讲稿、修改记录、AI声明、自查清单（DOCX + 配套 PDF）与 2.3 课堂版 11 页汇报 PPTX/PDF | `03.分析模型` |
| `4-architecture/` | 作业4 架构设计（Architecture 2.0 / ADR01—ADR13）：`docx`、`pptx`（14 页）、`pdf` 分格式保存 | `04.架构设计` |
| `5-component/` | 作业5 构件与数据设计（Schema v2.20 / OpenAPI 3.0.0）：`docx/` 与 `pdf/` 保存数据库、UI、接口、其他构件、过程记录与 AI 声明 6 份说明书；配套 69 表 DDL/OpenAPI/OpenSearch/E-R/原型见 [`docs/dev/component-design/`](../../dev/component-design/00-阅读入口.md) | `05.数据设计` |

作业3当前课堂幻灯片保留 2.3 课堂版（11 页），对应 `3-analysis/06-需求分析汇报-01组-自定义名称8-2.3课堂版.{pptx,pdf}`；课堂图的源文件在 `docs/dev/requirements/3-analysis/models/classroom/`。2.1 版和 2.2 课堂版已移入 `docs/archive/deliverables/`。更新源码后统一运行 `scripts/course-build/` 下的跨平台脚本重生成，并运行 `python3 scripts/course-build/build_final_submission.py` 重建含 `01.需求调研`—`06.源代码` 六大目录的终稿总包。

文件名保留课程提交所需的组号和团队名。外部来源原件和模型运行记录不属于提交物，分别在 `docs/dev/evidence` 和 `docs/dev/records`。
