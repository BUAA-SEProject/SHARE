# 课程提交

本区存放课程官方要求和提交快照。`deliverables/` 与 `reading/` 均为生成物或冻结快照，**不直接手工编辑**；若需更新内容，请先修改[开发参考](../dev/README.md)中的维护来源，再运行 `scripts/course-build/` 中的跨平台生成和打包脚本。课程提交 ZIP 位于仓库根目录 `dist/`，见[提交操作说明](../../dist/提交操作说明.md)。

> 注：课程提交快照记录的是各阶段作业交付时刻的基线状态；现行系统开发与生产运维以 **Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0（138 操作）/ Schema v2.20（69 张物理表）** 为准（详见[开发参考](../dev/README.md)与[全栈开发指南](../../DEVELOPMENT.md)）。

| 目录 | 内容 | 入口 |
| --- | --- | --- |
| `requirements/` | 课程任务书、各次作业的展示与提交要求、架构讲义转写、页图与原件 PDF | [课程依据](requirements/README.md) |
| `deliverables/` | 按作业分目录保存的 Word、PDF、PPT 快照：`1-research`、`2-modeling`、`3-analysis`、`4-architecture`、`5-component`、`design-input`、`shared` | [课堂与提交文件](deliverables/README.md) |
| `reading/` | 已提交 Office/PDF 文件的 Markdown 阅读版 | [全部文档阅读索引](reading/01-全部文档阅读索引.md) |

对应终稿六大板块（`01.需求调研` .. `06.源代码`）的仓库位置映射见[docs 文档入口](../README.md)。停用的旧版课堂材料保存在 `docs/archive/deliverables/`，不能冒充当前基线。
