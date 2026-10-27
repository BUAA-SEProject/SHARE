# 课堂与提交文件

本目录只放用于课堂展示、课程提交或材料归档的二进制文件。系统迭代以 `docs/submission-materials`、`docs/design-input` 和 `docs/course-references` 中的 Markdown 为准；Word、PDF、PPT 是由这些正文生成的展示快照，修改正文后再重新生成并核对。

## 目录

| 类型 | 目录 | 用途 |
| --- | --- | --- |
| Word | [`docx/`](docx/) | 课程提交版报告、通用附录、设计输入汇编和外部来源报告 |
| PDF | [`pdf/`](pdf/) | 设计输入、课程官方资料和原始数据源的版式或来源快照 |
| PowerPoint | [`pptx/`](pptx/) | 课堂展示版和评审修订版幻灯片 |

文件名保留课程提交所需的组号和团队名。带“课堂评审修订版”的 PPT 是当前展示快照；未带该标记的同名文件是历史快照，不能当作当前 Markdown 的自动生成结果。

作业3需求分析：`pptx/requirements-analysis/06-需求分析汇报-01组-自定义名称8.pptx` 是10月23日课前旧版，已停用。当前课堂幻灯片为2.1版（10页，讲稿见 `submission-materials/requirements-analysis/10-课堂讲稿.md`），从幻灯片页面导出PPTX后保存为同目录 `06-需求分析汇报-01组-自定义名称8-2.1版.pptx`，再运行 `scripts/build_analysis_submission.py` 打入作业3提交包。

外部来源原件与机器运行记录不属于提交物，分别放在 `docs/evidence` 和 `docs/ai-runs`。这些目录用于追溯，不作为系统设计的规范来源。
