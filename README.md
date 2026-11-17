# SHARE 学术成果分享平台

需求基线为 2.0 版（2026 年 10 月 24 日），2026 年 11 月 17 日修订 DI21、新增 DI32（SRS/SPEC 2.1）；架构阶段材料为 1.3 版。第 1 组使用 GPT，第 2 组使用 DeepSeek；两组针对同一任务和材料提出意见，人工核对后整合。

## 目录总览

| 位置 | 用途 | 入口 |
| --- | --- | --- |
| `docs/dev/` | 开发参考：需求正文、设计输入与契约、架构设计、证据和过程记录（Markdown/JSON/PlantUML 维护来源） | [开发参考入口](docs/dev/README.md) |
| `docs/course/` | 课程提交：课程要求原件、生成的 Word/PDF/PPT、提交文件阅读版 | [课程提交入口](docs/course/README.md) |
| `docs/archive/` | 停用的旧模型和旧版课堂材料，仅供追溯 | — |
| `dist/` | 各次作业的提交 ZIP、校验记录和提交说明 | [提交操作说明](dist/提交操作说明.md) |
| `scripts/` | 生成、打包和校验脚本 | [脚本说明](scripts/README.md) |

总入口和文件状态规则见[docs 文档入口](docs/README.md)与[文档治理](docs/00-文档治理.md)。

## 常用入口

- 开发：[统一设计输入](docs/dev/design-input/00-设计输入与阅读顺序.md)、[实现路线图](docs/dev/design-input/09-实现路线图.md)、[架构调研与设计](docs/dev/architecture/00-阅读入口.md)、[三阶段需求正文](docs/dev/requirements/00-材料索引与使用说明.md)
- 证据：[外部来源与历史证据](docs/dev/evidence/README.md)、[实际数据源调查及测试](docs/dev/evidence/data-source-tests/2026-10-24/README.md)、[模型复核与采纳记录](docs/dev/records/ai-runs/2026-10-24-design-readiness/README.md)
- 课程：[课堂与提交文件](docs/course/deliverables/README.md)、[设计输入 Word](docs/course/deliverables/design-input/SHARE-系统设计输入说明.docx)与[PDF](docs/course/deliverables/design-input/SHARE-系统设计输入说明.pdf)、[架构设计成果包](dist/01组-自定义名称8-架构设计成果.zip)、[提交操作说明](dist/提交操作说明.md)

Markdown 是后续设计和代码迭代的维护来源；Word、PDF、PPT 只作为课堂展示或课程提交快照。59 个功能验收场景（AC01—AC59）尚未执行，系统实现、外部配置、容量性能及恢复演练仍需后续完成。
