# Implementation Tasks: `03-etl-pipeline`

- [x] 准备。阅读 AGENTS、冻结底座、任务包四份文件和本模块 OpenAPI 路径及引用 Schema，确认写表和目录边界。以下按 proposal 操作及交接拆分，每完成两个实施子项暂停汇报 diff 和实测结果，等待人工确认。

## `create_scholar`（HTTP）

- [x] H1 定义严格的请求、学者规格和证据输入类型，拒绝未知字段及缺失的必填字段。
- [x] H2 实现来源作者键字符上限及截断，覆盖 ASCII、Unicode、空值和超契约上限。
- [x] H3 校验 OpenAPI 长度、数量、UUID、ORCID 和 HTTPS 约束，映射统一错误。
- [x] H4 注册 `POST /admin/scholars`，校验管理员、CSRF 和幂等头。
- [x] H5 按 DI17 对类型化完整请求（两层证据、截断前作者键）计算摘要。以管理员、操作、空目标、键抢占，验证同键重放、异载荷冲突、事务完成及失败释放。
- [x] H6 按 DI10 核对两层证据、来源当前版本和领域，验证候选建立、映射冲突与发布条件。管理员在任一层提交公开机构页面并附理由即确认。H7 接入审计及 Outbox 前，HTTP 新建事务须回滚。
- [ ] H7 写入脱敏审计与学者 Outbox，组装 201 `Resp_Scholar`。
- [ ] H8 验证管理员权限、非法输入、幂等重放和载荷冲突，验证 AC09 中本模块负责的学者创建场景。

## `process_batch`（内部）

- [ ] B1 校验来源信封，支持真实归档和生成 JSONL 的四类记录。
- [ ] B2 实现 OpenAlex 分页适配和无作者论文清洗。
- [ ] B3 实现 NSF 项目适配、项目去重和逐年拨款处理。
- [ ] B4 实现国内专利适配、公布版本和缺申请号待关联。
- [ ] B5 实现国内奖项适配、合并单元格处理及人员单位与完成单位隔离。
- [ ] B6 保存原始来源引用、内容版本和隔离原因，验证同来源增量重抓。
- [ ] B7 实现规范成果身份匹配、去重及已治理状态保护。
- [ ] B8 处理强来源作者映射、未消歧贡献、机构关系及分类。
- [ ] B9 同事务提交唯一批次回执、脱敏审计、Outbox 与自动复核案。
- [ ] B10 通过 `state.tx_services.collection_task` 核对租约与执行版本，推进游标、计数并终结任务。
- [ ] B11 实现预接的 `run_batch_worker_tick`，按来源选择输入和续跑游标。
- [ ] B12 验证 AC06 的实库规模、重放和回滚，并验证 AC08 三个清洗边界。

## 同事务写入器

- [ ] T1 实现 `classification_tx_writer()` 并验证重分类。
- [ ] T2 实现 `achievement_lineage_tx_writer()` 并验证合并、拆分的来源迁移和关系重建。

## 验证及证据

- [ ] V1 运行 `cargo test -p share-mod-etl`、`cargo llvm-cov -p share-mod-etl` 和 collector 单轮验收，记录实际覆盖率与执行边界。
- [ ] V2 运行 workspace Clippy 和 `make check-all`，保留真实结果。
- [ ] V3 完成模块证据记录，包含规范映射、五类应用、提示词及版本、AI/人工审查对比与实际修正案例。
