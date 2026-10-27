# 课堂与提交文件

本目录只放由正文生成的 Word、PDF、PPT。修改时先改 `docs/requirements` 或 `docs/design-input` 中的 Markdown，再重新生成，不直接编辑这里的文件。

| 目录 | 内容 |
| --- | --- |
| `1-research/` | 作业1 需求调研：调研报告、支撑材料、访谈提纲 |
| `2-modeling/` | 作业2 需求建模：SRS、SPEC、模型与追踪矩阵、认领与规模验收 |
| `3-analysis/` | 作业3 需求分析：报告、讲稿、修改记录、AI声明、自查清单；课堂幻灯片导出后也放这里 |
| `shared/` | 作业1、2 共用：团队信息、AI声明、修改记录、自查清单，以及当前15页汇报PPT（课堂评审修订版） |
| `design-input/` | 系统设计输入的 Word 与 PDF 汇编 |
| `archive/` | 停用的旧版PPT：作业1/2课堂评审前版本、作业3 10月23日旧版 |

作业3课堂幻灯片为2.1版（10页），从幻灯片页面导出PPTX后保存为 `3-analysis/06-需求分析汇报-01组-自定义名称8-2.1版.pptx`，再运行 `python scripts/build_analysis_submission.py` 打入提交包。

文件名保留课程提交所需的组号和团队名。外部来源原件和模型运行记录不属于提交物，分别在 `docs/evidence` 和 `docs/records`。
