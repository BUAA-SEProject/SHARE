# SHARE docs 文档整理与需求分析完整性独立评审

## 0. 总体判断与核验边界

**总体判断**：当前材料的内容覆盖较广，编号体系、证据边界和“未执行事项不写成已通过”的意识较强；但**文档分层维护尚未成立**，SRS、SPEC、设计输入、模型、契约之间仍存在会影响编码的数据模型和状态缺口；AI 合作说明虽然披露了局限，却把运行器、会话、退出码等工具细节写进了正式文档，不符合本轮“只说明合作过程与取舍”的要求。

**已核验的正面事实**：

- 90 个逻辑操作 ID 唯一，且全部被 `coverage.json` 映射到 FR/UC。
- 54 个 AC 编号唯一，16 个 FR 均至少有一个 AC；全部 AC 标记为 `not_executed`。
- `final-material-manifest.json` 中 127 个条目的 SHA-256 与当前文件逐项一致。
- `normalized-records.jsonl` 实际为 487 行，与文档所述 487 条来源级记录一致。
- 当前 SRS、SPEC、分析报告、设计输入及顶层索引的 Markdown 相对链接未发现断链；历史快照中存在 48 处项目内断链。
- Word 抽样 5 份、PPT 3 份、PDF 2 份，版本抬头与页数大体对应；但未逐字比对全部 Word/PDF/PPT 内容。

**未验证事项**：

- 未逐字比对全部 Word/PDF/PPT 与 Markdown 的正文。
- 未执行系统功能、接口联调、SMTP/ORCID、压测、恢复演练或覆盖率测试。
- 未读取凭据、完整会话日志或提交 ZIP 的内部文件清单。
- 未把 `validation.json` 的 Schema 检查结果等同于需求覆盖或状态引用检查。

---

## 1. 文档分层、目录与链接

### F01 缺少 docs 级治理文件与“唯一维护源”声明

- **问题**：当前只有一份材料索引，没有 docs 级整理方案；未定义“正文源、生成物、课堂快照、提交物、历史证据”五类对象的编辑权限、冻结时点和责任人。`00-材料索引与使用说明.md` 同时承担导航、版本说明、证据说明和提交规则，职责过重。
- **文件或需求编号**：`docs/submission-materials/00-材料索引与使用说明.md`；`README.md`；docs 根目录（无 `README.md`/治理文件）。
- **依据**：`00` 第 14 行写“各阶段主文档保留同名前缀 Word；Markdown 是可检索源稿”，但没有说明 Word 是否由 Markdown 生成、谁可以改 Word；第 25、27 行又把“旧版材料及 AI 原稿作为历史证据”与“当前规则”混在同一段。第 14 行还出现裸路径 `contracts/operations.json`，该路径在 `submission-materials` 下并不存在，实际文件在 `design-input/contracts/`。
- **建议**：新增 `docs/README.md` 与 `docs/00-文档治理.md`，固定五类对象及状态值（`source / generated / frozen / snapshot / evidence / archive`），规定“只改 source，不改 generated”；每份当前文档标注 owner、reviewed_at、source_path、status。把 `00` 拆成“导航”和“治理规则”两份，裸路径改为可解析链接。
- **验收场景**：让一名未参与整理的新成员只读 `docs/README.md`，能在 5 分钟内指出 SRS、SPEC、分析报告、设计输入、课程依据各自的唯一源与冻结件；全库扫描不存在未标注状态的“当前”文档；`00` 中所有路径均可解析。

### F02 Markdown 正文与 Word/PDF/PPT 混放在同一目录

- **问题**：正文源与展示/提交件没有物理分层。`requirements-modeling/` 同时有 4 份 Markdown 和 4 份 Word；`requirements-analysis/` 同时有 8 份 Markdown、4 份 Word 和 1 份 PPT；`design-input/` 同时有 10 份 Markdown、1 份 Word 和 1 份 PDF。修改时无法判断应改哪一份，Word 与 Markdown 的漂移风险不可控。
- **文件或需求编号**：`docs/submission-materials/requirements-modeling/`、`requirements-analysis/`、`requirements-research/`、`shared/`、`slides/`、`docs/design-input/`；涉及全部 FR/DI。
- **依据**：目录统计显示 `submission-materials` 共 99 个文件，其中 24 个 Markdown、15 个 Word、3 个 PPT、3 个 JSON、54 个图片/模型等；`design-input` 共 28 个文件，其中 10 个 Markdown、1 个 Word、1 个 PDF、8 个 JSON、8 个模型文件。`00` 第 14 行把 Word 称为“主文档”、Markdown 称为“源稿”，两者关系没有落地为生成链。
- **建议**：采用“内容源 / 提交物 / 快照 / 证据 / 归档”五层目录；Word/PDF/PPT 只出现在提交物或快照层，且每份文件带 `source_path + source_sha256 + build_id`。建议目录与迁移表见本节末。
- **验收场景**：`10-content` 下不存在 `.docx/.pdf/.pptx`；每份提交物都能追溯到唯一 Markdown 源；重新生成 Word/PDF/PPT 后哈希变化可解释；修改提交物不会被视为修改正文。

#### F02 建议目录

```text
docs/
├─ README.md                         # 唯一入口与阅读路径
├─ 00-文档治理.md                    # 五类对象、状态、owner、冻结规则
├─ 10-content/                       # 只放可编辑正文源
│  ├─ requirements-research/         # 01/02/03.md
│  ├─ requirements-modeling/         # 01-SRS/02-SPEC/03/04.md
│  │  ├─ models/*.puml
│  │  └─ acceptance/*.md,*.json
│  ├─ requirements-analysis/01-需求分析报告.md
│  ├─ design-input/00-09.md
│  │  ├─ contracts/*.json
│  │  └─ models/*.puml
│  └─ shared/01-04.md
├─ 20-course/                        # 课程官方依据
│  ├─ README.md                      # 来源、页码、是否逐字转写
│  ├─ 2026-作业1-2-要求.md
│  ├─ 2026-作业3-要求.md
│  └─ source/                        # 保留的官方 PDF 原件/哈希
├─ 30-deliverables/                  # 冻结提交物
│  ├─ 2026-10-20-作业1-2/
│  ├─ 2026-10-24-设计输入/
│  └─ 2026-11-03-作业3/
├─ 40-snapshots/                     # 课堂展示快照
│  ├─ 2026-10-14-作业1-2/
│  └─ 2026-10-28-作业3/
├─ 50-evidence/                      # 只增不改的证据
│  ├─ data-source-tests/
│  ├─ ai-runs/
│  ├─ reviews/
│  └─ research-sources/
├─ 60-archive/                       # 旧稿、旧包、失效链接说明
│  ├─ 2026-10-19-ai-iteration/
│  ├─ 2026-10-23-report-rewrite/
│  └─ old-packages/
└─ 90-build/                         # 生成、校验、清单脚本与模板
```

#### F02 迁移表（关键文件）

| 当前路径 | 目标路径 | 处理方式与唯一源 |
|---|---|---|
| `submission-materials/00-材料索引与使用说明.md` | `docs/README.md` + `docs/00-文档治理.md` | 拆分导航与治理；旧文件进 `60-archive`，不再作当前依据 |
| `requirements-modeling/01-SRS.md` | `10-content/requirements-modeling/01-SRS.md` | 唯一正文源 S1；Word 移到提交物层 |
| `requirements-modeling/01-SRS-...docx` | `30-deliverables/2026-10-24-设计输入/` | 冻结生成物，不直接编辑 |
| `requirements-modeling/02-SPEC.md` | `10-content/requirements-modeling/02-SPEC.md` | 唯一正文源 S2 |
| `requirements-modeling/03-需求模型与追踪矩阵.md` | `10-content/requirements-modeling/03-...md` | 唯一正文源 S3 |
| `requirements-modeling/04-认领认证接口与规模验收.md` | `10-content/requirements-modeling/04-...md` | 唯一正文源 S4 |
| `requirements-modeling/models/*.puml` | `10-content/requirements-modeling/models/` | 唯一图源；PNG 为生成物 |
| `requirements-modeling/models/*.png` | `30-deliverables/.../models/` 或 `90-build/artifacts/` | 生成物，不手工改 |
| `requirements-modeling/acceptance/*` | `10-content/requirements-modeling/acceptance/` | 验收源；如课程要求再复制到提交物 |
| `requirements-analysis/01-需求分析报告.md` | `10-content/requirements-analysis/01-...md` | 唯一正文源 S5 |
| `requirements-analysis/01-...docx` | `30-deliverables/2026-10-24-设计输入/` | 冻结生成物 |
| `requirements-analysis/06-...pptx` | `40-snapshots/2026-10-28-作业3/` | 课堂快照，不是正文 |
| `requirements-analysis/07/08/09-*.md/.docx` | `60-archive/2026-10-23-需求分析课堂版/` | 与 shared/03、02、04 重复；只保留历史 |
| `shared/02-AI使用声明与双组对比记录.md` | `10-content/shared/02-...md` | 唯一 AI 声明源 S10 |
| `shared/03-修改说明与版本记录表.md` | `10-content/shared/03-...md` | 唯一修改记录源 |
| `shared/04-提交材料自查清单.md` | `10-content/shared/04-...md` | 唯一自查源 |
| `design-input/00-09.md` | `10-content/design-input/` | 唯一设计输入源 S7 |
| `design-input/contracts/*.json` | `10-content/design-input/contracts/` | 机器契约源 S8，不手工复制到正文 |
| `design-input/models/*.puml` | `10-content/design-input/models/` | 唯一图源 S9；PNG 生成 |
| `design-input/SHARE-系统设计输入说明.docx/pdf` | `30-deliverables/2026-10-24-设计输入/` | 冻结生成物 |
| `slides/*.pptx` | `40-snapshots/2026-10-14-作业1-2/` | 原版与修订版分名保存，均冻结 |
| `slides/02-课堂讲稿.md`、`requirements-analysis/10-课堂讲稿.md` | `40-snapshots/.../讲稿.md` | 快照，不随正文维护 |
| `course-references/*.md` | `20-course/` | 校对后作为转写版，标注“非逐字原文”或“逐字转写” |
| `course-references/*.pdf` | `20-course/source/` | 保留官方原件与哈希；不要只留转写而丢失证据 |
| `research-sources/*.docx` | `50-evidence/research-sources/` | 原始证据，不进入正文层 |
| `data-source-tests/` | `50-evidence/data-source-tests/` | 只增不改，保留原始响应 |
| `ai-runs/` | `50-evidence/ai-runs/` | 分 `raw/` 与 `public/`；raw 不进提交包 |
| `reviews/` | `50-evidence/reviews/` | 历史检查记录，标注适用版本 |
| `dist/*.zip` | `30-deliverables/packages/` + `60-archive/old-packages/` | 只保留一个 current 包，其余标 superseded |

#### 建议的唯一维护源（Single Source of Truth）

| 编号 | 唯一维护源 | 允许的派生/冻结件 |
|---|---|---|
| S1 | `10-content/requirements-modeling/01-SRS.md` | 同名 Word/PDF |
| S2 | `10-content/requirements-modeling/02-SPEC.md` | 同名 Word |
| S3 | `10-content/requirements-modeling/03-需求模型与追踪矩阵.md` | Word、图说明 |
| S4 | `10-content/requirements-modeling/04-认领认证接口与规模验收.md` | Word、验收附录 |
| S5 | `10-content/requirements-analysis/01-需求分析报告.md` | Word、报告用图 |
| S6 | `10-content/requirements-research/01/02/03.md` | Word |
| S7 | `10-content/design-input/00-09.md` | 设计输入 Word/PDF |
| S8 | `10-content/design-input/contracts/*.json` | 不允许 Markdown 复制同一规则；正文只引用 |
| S9 | `10-content/**/models/*.puml` | PNG、展示变体 |
| S10 | `10-content/shared/01-04.md` | Word |
| S11 | `20-course/README.md` 与两份转写 | 官方 PDF 作为来源证据 |
| S12 | `50-evidence/**` | 不允许生成“新正文”；只读引用 |

**分工原则**：SRS 负责范围、角色、目标与验收；SPEC 负责算法与处理规则；DI 负责细节业务规则；contracts 负责机器可检查的字段、状态、操作和 AC；其他文档只引用，不重复定义。当前“7 天有效期”“409 冲突”“100 万容量”等规则在 SRS、SPEC、DI、04、AT 多处重复，应各保留一个规范位置。

### F03 课堂快照没有独立层，原版与修订版混放

- **问题**：两份 15 页汇报 PPT 和一份 10 页分析 PPT 分散在 `slides/` 与 `requirements-analysis/`；原版与“课堂评审修订版”同目录，讲稿又分别放在两个当前正文目录，无法判断哪份是课堂实际使用版。
- **文件或需求编号**：`docs/submission-materials/slides/01-...课堂评审修订版.pptx`、`01-....pptx`、`requirements-analysis/06-...pptx`、`requirements-analysis/10-课堂讲稿.md`、`slides/02-课堂讲稿-...md`；`00` 第 27 行。
- **依据**：三个 PPT 实际页数分别为 15、15、10；`00` 称“保留为原课堂展示快照”，但目录中没有日期、场次、版本或哈希；`10-课堂讲稿` 第 4 行自述“课前版”。
- **建议**：建立 `40-snapshots/2026-10-14-作业1-2/` 与 `40-snapshots/2026-10-28-作业3/`，每个快照带 README（日期、课程要求版本、原版/修订版、页数、哈希、使用场次）；讲稿、PPT、 handout 全部移入快照，正文不再保留讲稿。
- **验收场景**：快照目录内每份 PPT 有日期和“原版/修订版”标识；正文目录不再有 `课堂讲稿`；顶层索引只把快照标为“历史展示”，不把它作为设计依据；任一 PPT 可追溯到对应正文版本。

### F04 重复文档、模型变体和版本号漂移

- **问题**：同一材料存在多份“当前”副本，且版本号不一致。`requirements-analysis/07/08/09` 与 `shared/03/02/04` 内容高度重叠；`models` 下同一类图/时序图有 full、display、report 三套变体；`requirements-analysis/00-阅读入口` 说报告“重写为 1.1 版”，而报告正文写“版本 2.0”，AI 声明又写“课前评审版 1.0”。
- **文件或需求编号**：`requirements-analysis/07-修改说明与版本记录表.md`、`08-AI使用声明.md`、`09-提交材料自查清单.md`；`shared/03/02/04`；`requirements-analysis/models/`、`models/display/`、`models/report/`；`requirements-analysis/00-阅读入口.md` 第 11 行；`requirements-analysis/01-需求分析报告.md` 第 5 行；`requirements-analysis/08-AI使用声明.md` 第 7 行。
- **依据**：`07` 与 `shared/03` 都含“修改说明与版本记录表”，但前者的表格是作业 3 课前记录，后者是三阶段总记录；`08` 与 `shared/02` 都含 AI 声明；`09` 与 `shared/04` 都含自查清单。模型目录中存在 9+5+7 组 puml/png，`requirements-analysis/models/01-系统用例衔接图` 与 `requirements-modeling/models/01-系统用例图` 的 puml/png 哈希完全相同。`00-阅读入口` 的 1.1 与报告 2.0 直接冲突。
- **建议**：每类材料只保留一个当前源，其余进 `60-archive`；版本体系拆成“基线版本（2.0）”和“文档修订号（如 2.0-r3）”，禁止同一文档出现 1.0/1.1/2.0 三种“当前版本”。模型只保留一份规范 puml，display/report 变体由同一源生成或在图说明中标注“派生视图，不单独维护”。
- **验收场景**：全库只能检索到一个“当前”修改记录、一个 AI 声明、一个自查清单；模型矩阵中每个模型只有一个规范源；任一文档的版本号与版本记录表一致；重复标题/重复哈希只出现在 archive 中。

### F05 缺少构建清单与“当前提交包”标记

- **问题**：`dist/` 有 5 个 ZIP（作业 1、作业 2、作业 1+2 合并、作业 3、设计输入完整包），没有总索引说明哪个是当前、哪个是历史。`final-material-manifest.json` 只覆盖 127 个文件，不能证明提交包内所有文件都被核对。
- **文件或需求编号**：`dist/*.zip`（5 个）、`docs/ai-runs/2026-10-24-design-readiness/final-material-manifest.json`、`00` 第 27 行、`README.md` 第 10 行。
- **依据**：`dist` 文件时间从 10 月 19 日到 10 月 24 日，名称含“需求调研成果”“需求建模成果”“需求调研与建模成果”“需求分析成果”“系统设计前完整材料”，但没有 current 标记。manifest 的 127 个条目与当前文件哈希全部一致，这是正面证据；但 manifest 不包含 `course-references`、`reviews`、`data-source-tests`、`ai-runs`、`README.md`、`AGENTS.md` 和 `dist` 包本身。
- **建议**：建立 `30-deliverables/README.md`，逐包记录 package_id、日期、覆盖阶段、源哈希、生成命令的抽象描述、校验结果、上传回执、状态（current/superseded）；每次构建生成“源文件→产物”清单，清单至少覆盖包内全部文件。
- **验收场景**：`30-deliverables` 中只有一个 `current` 包；每个旧包有 `superseded_by`；任取包内一个文件可追到源 Markdown 或原始证据；manifest 覆盖包内 100% 文件；重新构建产生可解释的哈希差异。

### F06 历史快照存在大量断链，历史链接检查结论没有范围

- **问题**：历史 AI/改写目录中的 Markdown 被移动后没有更新相对链接，存在 48 处项目内断链；另有 4 处是第三方 README 的上游相对链接。当前正文链接正常，但历史证据不可按原链接复核。
- **文件或需求编号**：`docs/ai-runs/2026-10-23-requirements-analysis/previous-material-index.md`（22 处）、`docs/ai-runs/2026-10-23-report-rewrite/rewrite-draft.md`（12 处）、`docs/ai-runs/2026-10-23-report-rewrite/before/01-需求分析报告.md`（13 处）、`docs/reviews/2026-10-19-新增文档对比.md`（1 处）。
- **依据**：本次只读链接检查对 docs 下全部 Markdown 运行；当前 SRS/SPEC/分析报告/设计输入/顶层索引未发现断链；上述 4 个文件合计 48 处路径不存在。`reviews/2026-10-24-需求分析报告重写记录.md` 第 9 行称“94 处相对链接检查通过”，但没有说明是包内还是全库；在当前目录状态下不能据此认为历史链接可用。
- **建议**：为 archive 目录增加 README，明确“历史快照，链接不保证可用”；能修的改成 archive 相对路径，不能修的列出已知断链；把链接检查限定在当前内容，并在结果中写明扫描范围和排除项。
- **验收场景**：当前内容链接检查 0 断链；archive README 列出已知断链或全部可解析；CI/检查脚本的输出包含扫描根目录、文件数、排除项；不再出现无范围的“全部链接通过”结论。

### F07 课程依据存在版本与工具政策冲突，作业 3 PDF 未转写

- **问题**：课程依据没有统一索引；作业 3 的官方 PDF 明确要求使用 CodeArts Modeling，而项目依据的作业 1/2 Markdown 是“已修订为工具自主选型版”，SRS NFR10、模型说明和评审记录据此写“不强制 CodeArts”。同时，作业 3 PDF 没有对应 Markdown，若按“课程资料只保留 Markdown”执行会丢失这份要求。
- **文件或需求编号**：`docs/course-references/《...课堂展示与提交要求（需求调研与建模成果）.md` 第 3—5、25 行；同目录 `《...（需求分析)(1).pdf` 第 1、3、4、6、8 页；`SRS` NFR10 第 239 行；`requirements-modeling/models/使用说明.md` 第 7 行；`reviews/2026-10-19-提交要求核查.md` 第 11 行；`shared/01` 第 35 行。
- **依据**：作业 3 PDF 第 1 页写“分别采用不同的建模工具、大模型、提示词及技术路线开展分析”；第 3 页写“推荐使用华为 CodeArts Modeling 绘制”；第 4 页写“禁止以手绘或截图拼贴代替 CodeArts Modeling 建模成果”；第 8 页评分表把“建模图使用 CodeArts Modeling 绘制”列为评分点。作业 1/2 的 Markdown 第 4 行自述“已修订为工具与平台自主选型版本，并非原文逐字转写”，第 25 行又说“可采用相同或不同的工具组合”。`reviews/2026-10-19-提交要求核查` 写“不强制 CodeArts……原 PDF 不在工作区”，但当前目录中确实存在作业 3 的 PDF（它不是作业 1/2 的同一份文件，读者会混淆）。
- **建议**：建立 `20-course/README.md`，分别登记作业 1/2 与作业 3 的来源、页码、哈希、是“逐字转写”还是“项目整理版”；把作业 3 PDF 逐字转写为 Markdown；若教师确实允许工具自主选择，保存教师确认记录作为“附录”，不要把修改写进“官方原文”。保留官方 PDF 原件或至少保留其哈希与页码证据。
- **验收场景**：SRS/SPEC/报告中的每条课程依据都能定位到具体文件、页码和“原文/转写/项目解释”标签；作业 3 的 CodeArts 要求与项目工具选择有明确冲突说明或教师确认；不存在“官方要求”与保留 PDF 直接矛盾却无说明的情况；只保留 Markdown 时，作业 3 的要求仍完整可读。

---

## 2. SRS、SPEC、需求分析报告、设计输入、模型与契约的一致性

### F08 专利“公开版本”没有可持久化的数据模型

- **问题**：SRS 要求专利区分申请实体与多个公开版本，并保存公开版本、文献种类、申请/公开/授权日期；但 `PatentDetails` 只有 `publication_numbers: string[]` 和一个 `granted_on`，没有每个公开版本的 `kind_code`、`published_on`、`is_grant`，也没有独立的 `PatentPublicationVersion` 实体。FR04、FR07、AT04 中“同一申请多个公开版本只形成一项成果”无法被数据模型和契约完整表达。
- **文件或需求编号**：`SRS` FR07、§6 第 179 行；`DI06` Patent 行；`SPEC` SP01 第 32 行；`payload-schemas.json` 的 `PatentDetails`；`AT04`。
- **依据**：SRS §6 明确要求“专利的国家／地区、申请号、公开版本与文献种类、申请／公开／授权日期”；`DI06` 写“公开号和种类代码属于公开版本”；但 `PatentDetails` 的公开号是字符串数组，`patent_kind` 表示发明/实用新型/外观，不是公开文献种类代码（A/B/U）。数据源测试报告还记录“2 条公告号缺种类代码”，说明该字段在真实数据中必须可空、可复核。
- **建议**：增加 `PatentPublicationVersion`：`publication_number`、`office`、`kind_code`、`published_on`、`source_record_id`、`is_grant`、`version`；唯一键至少覆盖 `(office, publication_number, kind_code)`；专利成果唯一键为 `(office, application_number)`；只有存在可核验授权事件时才发布并计数。
- **验收场景**：导入同一申请的申请公布 A 与授权公告 B，详情显示两个版本、成果数仍为 1；缺种类代码的记录进入隔离/待复核而不是被猜成 A；重复导入同一公开版本不新增成果；契约 Schema 能校验上述结构。

### F09 获奖缺少颁奖机构、公告日期和发布状态；官方编号要求与 DI08 冲突

- **问题**：SRS 要求获奖保存奖项体系、颁奖机构、奖种、年度、等级、项目编号、公告日期、发布状态；`AwardDetails` 只有 `award_system`、`award_year`、`category`、`grade`、`official_entry_id`、`announcement_url`，没有颁奖机构、公告日期、发布状态。并且 `official_entry_id` 是必填，而 DI08 允许缺官方编号时用“奖种、等级、局部序号”作来源定位，模型无法表达“官方编号/局部序号”的区别。
- **文件或需求编号**：`SRS` FR07、§6 第 179 行、BR06；`DI06` Award；`DI08` 第 66 行；`payload-schemas.json` 的 `AwardDetails`；`AT12`。
- **依据**：SRS 和 DI06 明确要求区分提名、受理、公示、正式授奖；BR06 规定只有正式授奖计入获奖；AT12 要求“公示奖项不计为正式授奖”。`AwardDetails` 没有 `release_status`，也没有 `announcement_date`；`official_entry_id` 必填使 DI08 的局部序号路径不可实现。
- **建议**：增加 `issuer`、`announcement_date`、`release_status`（nominated/accepted/publicized/official/unknown）、`identifier_type`（official/local）、`local_sequence`；`official_entry_id` 允许为空；唯一键包含奖项体系、年度、奖种、等级命名空间和官方/局部标识。
- **验收场景**：导入一条“公示但未正式授奖”的记录，详情显示发布状态但不进入获奖计数；正式授奖记录计数；缺官方编号的记录用局部序号并标记 `identifier_type=local`，不会与另一奖种同序号合并；FR07 能显示公告日期与发布状态。

### F10 人工核实从“验证中”到“待审核”的迁移缺失，24 小时请求时点没有对象

- **问题**：DI31 允许管理员对“已提交、验证中或待补充”的申请直接登记人工证明并进入待审核，但 `states.json`、认领状态图和 SPEC 状态表只有“已提交→待审核”和“待补充→待审核”，没有“验证中→待审核”的人工路径。DI31 还要求“距提交核实请求不得超过 24 小时”，但系统中没有“核实请求”对象或时间字段。
- **文件或需求编号**：`DI18` 第 39 行；`DI31` 第 39 行；`SPEC` §5.2 状态表第 140—151 行；`contracts/states.json` 的 `claim`；`models/04-认领申请状态图.puml` 第 22—30 行；FR09/FR10/AT09/AC42。
- **依据**：`DI31` 原文“人工核实允许材料齐全的已提交、验证中或待补充申请直接进入待审核”；`states.json` 只有 `已提交 → manual_verified_complete → 待审核` 和 `待补充 → ... → 待审核`，没有 `验证中` 入口；模型 04 同样只有 `Submitted` 和 `Supplement` 的人工分支。`checked_at` 字段只限制“不能在未来的 24 小时内”，但没有“请求提交时间”字段来比较。
- **建议**：增加 `验证中 --manual_verified_complete--> 待审核`；新增 `ManualVerificationRequest`（或 `manual_requested_at`、`requested_by`）并定义申请人/管理员谁发起、何时失效；在 SPEC 状态表、states.json、puml、AC42 中同步。
- **验收场景**：从“验证中”由非申请人管理员登记人工证明，申请进入待审核，`version` 只加 1、`evidence_version` 不变；超过 24 小时的请求返回 409 并保留原状态；已通过/已驳回/已撤回拒绝补登记；状态机测试覆盖 7 个状态。

### F11 下架详情返回 404 还是“受控说明”不一致

- **问题**：DI11 规定 hidden 对公众返回 404 且不暴露题名；需求分析报告 UC05 和 SPEC 4.3 又说“下架显示受控说明”。实现者会纠结是返回 404 还是 200 的说明页，且可能泄露题名。
- **文件或需求编号**：`DI11` 第 25 行；`03-需求模型与追踪矩阵.md` UC05 第 92 行；`SPEC` 4.3 第 112 行；`AT12`/`AC12`；`NFR07`。
- **依据**：DI11 原文“published 详情返回 200，hidden 对公众返回 404 且不暴露题名”；UC05 备选写“下架显示受控说明”；SPEC 4.3 写“被治理下架的记录返回受控说明”；AC12 又要求“详情 404”。三者对状态码和正文的规定不一致。
- **建议**：明确 hidden 统一 404，响应体只含通用 `NOT_FOUND`、`request_id`，不含题名、来源或下架原因；如需帮助页，用独立的通用错误页，不针对具体记录。merged/split 只有替代对象公开时才返回 200 说明，否则 404。
- **验收场景**：下架成果的详情响应为 404，正文不含题名/作者/来源；旧搜索游标 410；统计和关系请求 503；公开替代对象的 merged 详情 200；hidden 的 merged 详情 404。

### F12 幂等键作用域在 SPEC、DI、接口附录中不一致

- **问题**：SPEC 和 04 说幂等作用域是“操作者 + 接口 + 幂等键”；DI17 说是“操作者 + 操作类型 + 目标 ID（创建时为空）+ 幂等键”。同一键用于同一接口的不同目标时，两种规则会给出不同结果。DI17 还定义了 `OPERATION_IN_PROGRESS`，但各操作的异常列表没有这个错误。
- **文件或需求编号**：`SPEC` §5.3 第 156 行；`DI17` 第 27 行；`04-认领认证接口与规模验收.md` §3 第 52 行；`contracts/operations.json` 各写操作 `exceptions`；FR10/FR16。
- **依据**：SPEC/04 的“接口”粒度会把同一 `decide_claim` 对不同申请的相同键视为同一请求；DI17 的“操作类型+目标”会视为不同请求。`DI17` 规定并发同键等待最多 5 秒后返回 409 `OPERATION_IN_PROGRESS`，但 `decide_claim`、`create_claim`、`create_collection_task` 等异常列表没有该码。
- **建议**：选定一种作用域并同步所有文本；建议采用“操作者 + 操作类型 + 目标 ID + 键”，创建操作目标为空；补充 `Idempotency-Key` 头、规范请求体、24 小时存储、响应重放、并发错误码；将 `OPERATION_IN_PROGRESS` 加入所有写操作契约。
- **验收场景**：同键同目标同体重放返回首次结果且无新增审计/绑定/通知；同键同目标不同体 409；同键不同目标按选定规则允许或拒绝；并发同键仅一个执行者，其他返回 409；撤权后重放先返回 401/403。

### F13 复核队列缺少严重度/类型字段，隔离原因和辅助实体计数不可核对

- **问题**：DI15 要求复核队列按“严重度、创建时间、ID”排序、按问题类型筛选，但 `ReviewCase` 没有 `severity`，`list_review_cases` 只有自由字符串 `case_type`，没有类型枚举或严重度筛选。SRS FR03 要求任务返回“行数、有效成果数、辅助实体数”，`BatchResult`/`CollectionTask` 只有新增/更新/重复/隔离四类计数，没有作者、机构、关系边等辅助实体数，也没有隔离原因分布。
- **文件或需求编号**：`DI15` 第 61—65 行；`contracts/responses.json` 的 `ReviewCase`、`list_review_cases`；`SRS` FR03 第 57 行；`contracts/responses.json` 的 `CollectionTask`/`BatchResult`；`AT03`/`AT14`。
- **依据**：DI15 原文“默认按严重度、创建时间、ID 排序”“按问题类型筛选：字段缺失、身份不明、可靠标识冲突、疑似重复、分类未映射和来源格式变化”；`ReviewCase` 字段只有 `type`，没有 `severity`；`list_review_cases` 输入只有 `case_type`，没有排序/严重度过滤。FR03 原文“接口返回行数、有效成果数和辅助实体数分别记录”；`BatchResult` 没有这些字段。
- **建议**：增加 `severity`（S1/S2/S3 或 1—3）、`case_type` 枚举、`source_record_ids`、`quarantine_reason`；增加 `raw_row_count`、`valid_achievement_count`、`auxiliary_entity_counts{authors,organizations,relations}`、`quarantine_reasons[]`；定义 `processed = new + updated + duplicate + quarantined` 和“辅助实体不凑成果数”的规则。
- **验收场景**：构造 S1/S2/S3 三个复核单，列表按严重度排序；按类型筛选只返回对应类型；未知类型 422；处理 1 篇论文 + 2 作者 + 1 机构，返回 1 个有效成果、2 个作者、1 个机构；隔离原因可查看；重放不改变计数。

### F14 机构是核心对象，却没有写入、合并、映射治理接口

- **问题**：机构用于检索过滤、统计排名和成果关系，但 `operations.json` 只有 `search_organizations` 读接口，没有 `save_organization`、`merge_organizations`、`set_organization_mapping` 等写接口。DI06 说 Organization 有“来源机构映射”，但没有独立的映射实体或治理流程。真实数据中的“北航/北京航空航天大学”等同机构异名无法通过系统治理。
- **文件或需求编号**：`DI06` Organization 第 23 行；`DI22` 第 29—34 行；`contracts/operations.json`；FR04/FR12/AT12。
- **依据**：`operations.json` 90 个操作中只有 `search_organizations` 涉及机构；`DI06` 写“来源机构映射”但没有 `OrganizationSourceMapping` 实体；`DI22` 统计按机构 ID 聚合，若没有合并/映射，排名会出现重复机构行。`AchievementOrganization` 只记录成果—机构关系，不解决机构主数据。
- **建议**：增加机构主数据治理：创建/更新、来源映射、合并、拆分/重定向；定义规范名、别名、国家/地区、来源映射和版本；合并时迁移成果关系并保留旧 ID 重定向；统计随合并更新。
- **验收场景**：将“北航”与“北京航空航天大学”合并后，旧 ID 访问返回重定向；成果关系不丢失；机构排名只出现一个规范机构；来源映射可追溯；未授权用户不能合并。

### F15 已选来源表遗漏南京水科院 64 条记录，DataSource 缺少“最近复核日期”

- **问题**：DI07 的已选来源表没有南京水科院专利名单，但 DI08、数据源测试报告和 487 条记录都把它作为一个来源（64 条缺申请号记录）。按 FR02“来源登记包含许可依据、字段映射、最近复核日期”的要求，这 64 条记录无法合法进入受控采集/导入流程。`DataSource` 响应也没有 `last_reviewed_at` 和 `allowed_hosts`。
- **文件或需求编号**：`DI07` 来源表第 46—56 行；`DI08` 第 64 行；`data-source-tests/2026-10-24/README.md` 第 9、19 行；`SRS` FR02 第 51 行；`contracts/responses.json` 的 `DataSource`。
- **依据**：README 明确“共整理 487 条：论文 35、专利 125、项目 40、获奖 287；南京水科院 64 条缺申请号，只进入待关联记录”；125 = 59（大连化物所）+ 64（水科院）+ 2（Google Patents 详情）。DI07 只有大连化物所、南京大学/安徽工程大学、科技部、电子学会等，没有水科院。SRS FR02 要求来源登记含“最近复核日期”；`DataSource` 响应只有 `last_success_at`、`next_due_at`、`stale`。
- **建议**：把水科院登记为 `disabled` 或 `candidate` 来源，注明“仅补充线索、缺申请号、不自动发布”；或者明确将其排除出 487 条受控来源并单独归档。补 `last_reviewed_at`、`allowed_hosts`、`review_note`；建立“来源目录 ↔ 487 条记录 ↔ 任务”对账表。
- **验收场景**：来源目录总数与 487 条记录的分组一致；未登记来源创建任务返回 422；水科院 64 条以 `quarantined/out_of_scope` 状态保存并显示原因；`DataSource` 返回最近复核日期和允许域名。

### F16 部分日期和年度资助事件无法表达

- **问题**：SRS/DI05 要求只有年份时记录 `precision=year`，不得伪造月日；但 `PatentDetails.applied_on/granted_on` 和 `ProjectDetails.start_on/end_on` 都是完整 `date`，没有精度字段。DI06 还要求“年度资助事件独立保存”，但没有 `FundingEvent` 实体，NIH/NSF 的多年资助无法表达。
- **文件或需求编号**：`SRS` §6 第 183 行；`DI05` 第 5 行；`payload-schemas.json` 的 `PatentDetails`、`ProjectDetails`；`DI06` Project 第 20 行；`DI07` NSF/NIH 第 56 行；FR07/AT07。
- **依据**：SRS 原文“只有年份时记录精度为 year，不能伪造月日”；`ProjectDetails.start_on/end_on` 为 `format: date`，`PatentDetails.applied_on/granted_on` 为 `format: date`；`DI06` 写“年度资助事件独立保存”，但数据字典没有该实体。真实数据中项目常常只有立项年份。
- **建议**：为所有类型日期引入 `PartialDate {year, month?, day?, precision}` 或独立 `*_precision` 字段；增加 `FundingEvent`（项目 ID、年度、金额、币种、来源、资助机构），项目实体只保留主记录；统计年继续取项目立项年，不取资助事件年。
- **验收场景**：导入只有“2024 年”立项的项目，存储为 `precision=year`，不出现 2024-01-01；导入 NIH 一个 core project 的 3 个年度资助，得到 1 个项目 + 3 个资助事件，项目计数不增加；按年份过滤使用统计年而非伪造日期。

### F17 字段级人工决定和门户自定义排序没有持久化模型

- **问题**：DI13 要求每个规范字段保存“来源/人工、依据、决定人、版本”，但 `DI06` 数据字典没有 `FieldDecision` 实体，只有设计模型 03 里有一个类；DI12 允许保存门户成果排序 `ordered_achievement_ids`，但 `Scholar`/`PublicScholar`/`ScholarSpec` 都没有该字段，也没有 `PortalDisplay` 实体，保存后无法回读。
- **文件或需求编号**：`DI13` 第 41 行；`DI12` 第 29 行；`DI06`；`design-input/models/03-业务对象补充关系.puml`；`contracts/responses.json` 的 `Scholar`、`PublicScholar`、`AdminAchievementOrScholar`；`edit_portal`。
- **依据**：DI13 原文“每个规范字段保存当前值、source/manual 来源、依据记录、决定人和版本”；`DI06` 表没有 FieldDecision 行；模型 03 有 `字段决定` 类但未进入数据字典/契约。`edit_portal` 输入有 `ordered_achievement_ids`，但 `Scholar` 和 `PublicScholar` 没有排序字段，`list_scholar_achievements` 也未说明如何使用该顺序。
- **建议**：增加 `FieldDecision`（target_type/target_id/field_name/value/source_type/source_record_version/decided_by/version/evidence）和 `PortalDisplay`（scholar_id/ordered_achievement_ids/version）；在 `Scholar` 返回排序（至少对所有者），公开列表按该顺序；`clear_manual_override` 必须指定来源版本。
- **验收场景**：管理员手工改题名后，新来源更新同成果不覆盖题名；清除人工值必须带来源版本；保存门户顺序 [A,B] 后 GET 返回该顺序，列表先 A 后 B，未列出的 C 按年份/ID 接后；版本冲突 409。

### F18 模型覆盖与状态图同正文不一致

- **问题**：当前需求分析类图没有覆盖后来新增的 Submission/Correction/ReviewCase/Notification；设计输入模型 03 有 Submission/Correction/Notification，但没有 ReviewCase，且 Correction/Decision 只连到 Achievement，没有连到 Scholar。认领状态图缺“验证中→待审核（人工核实）”；采集任务 puml 缺“重试→失败”“待执行→失败”，而 `states.json` 有“重试→失败”。模型与文字/契约不能一一对应。
- **文件或需求编号**：`requirements-analysis/models/02-核心业务类图.puml`、`02b-认领治理类图.puml`、`02d-来源采集类图.puml`；`design-input/models/03-业务对象补充关系.puml`；`models/04-认领申请状态图.puml`；`models/03-数据采集任务状态图.puml`；`contracts/states.json`；FR11/FR16/DI13/DI14。
- **依据**：在 `02/02b/02d` 中检索不到 `Submission`、`Correction`、`ReviewCase`、`Notification`；`03-业务对象补充关系` 有这些类（除 ReviewCase），但 `Correction "0..*" -- "1" Achievement`、`Achievement "1" -- "0..*" Decision`，没有 Scholar 目标；模型 04 的人工分支只在 `Submitted`/`Supplement`；模型 03 采集任务没有 `Retry -> Failed`，而 states.json 有 `重试 -> budget_exhausted -> 失败`。
- **建议**：增加“模型覆盖矩阵”（SRS §6 实体 → 类图/状态图/契约/文字）；补齐 ReviewCase、Correction→Scholar、Decision→Scholar；修正认领和采集状态图；要求 puml 与 states.json 双向核对，或从状态 JSON 生成图。
- **验收场景**：SRS §6 的每个实体至少出现在一个模型或“仅设计输入扩展”清单中；`states.json` 的每条迁移在 puml 中可见或明确标注为派生；状态机测试覆盖人工核实、重试失败、待执行失败；模型评审不再以“图太多”代替一致性检查。

### F19 混合数据范围的“数量构成”和快照元数据在检索/关系中缺失

- **问题**：SRS FR06 要求模拟/混合演示时检索、门户成果列表与分析显示“用途和数量构成”；SP05 要求合作网络明显标注真实/模拟数量。`AchievementSearchResult` 和 `ScholarSearchResult` 只有 `data_scope`，没有 `real_count`/`simulated_count`；`GraphResult`/`PathResult` 没有数量构成、`generated_at`/`cutoff_at`；`AchievementPage`（边证据）没有 `data_scope`/`data_version`。
- **文件或需求编号**：`SRS` FR06 第 75 行；`SP05` 第 168 行；`DI20` 第 7 行；`contracts/responses.json` 的 `AchievementSearchResult`、`ScholarSearchResult`、`GraphResult`、`PathResult`、`AchievementPage`；FR12/FR13/AT12/AT13。
- **依据**：`StatisticsResult` 有 `real_count`、`simulated_count`、`generated_at`、`cutoff_at`，但检索和关系响应没有；`GraphResult` 只有 `nodes/edges/total_nodes/total_edges/display_truncated/data_version/public_visibility_version/filters/data_scope`；`AchievementSearchResult` 只有 `data_scope`，没有计数。
- **建议**：定义统一的页面/结果信封，包含 `data_scope`、`real_count`、`simulated_count`、`snapshot_id`、`expires_at`、`data_version`、`generated_at`、`cutoff_at`；检索、门户列表、图、路径、边证据共用；混合范围必须显示构成。
- **验收场景**：混合范围返回 70 真实 + 30 模拟，页面显示 70/30；`data_scope=real` 请求不返回模拟项；统计和检索的总数可对账；图和路径显示快照时间/截止时间；旧版本请求返回 410。

### F20 校验报告只覆盖 Schema，却宣称覆盖/状态也已检查；DI→AC 追踪缺失

- **问题**：`validation.json` 的 `checks` 只有 31 条 JSON Schema 正反例检查，但 `00-材料索引` 说它检查“需求覆盖、状态引用、JSON Schema 及正反例”；`07-覆盖与决策记录` 进一步说“当前没有尚待开发者自行决定的已知阻断业务问题”。实际上 31 条 DI 中只有 21 条被 `operations.json` 的 `rules` 引用，DI05/06/16/17/25—29/31 没有机器追踪；`acceptance.json` 只挂 FR，没有 NFR；没有 DI→AC 矩阵。
- **文件或需求编号**：`00` 第 21 行；`design-input/validation.json`；`07` 第 92 行；`contracts/coverage.json`；`contracts/acceptance.json`；`contracts/operations.json`；FR01—FR16、NFR01—NFR10、DI01—DI31、AC01—AC54。
- **依据**：`validation.json` 的 `checks` 全部是 `schema/kind/passed`，没有 coverage/state 检查项；`validation.json` 只有总数（90 ops、103 fields、31 rules、16 FR、12 UC、54 AC、35 schemas），没有逐项结果；`coverage.json` 只把操作映射到 FR/UC；`acceptance.json` 的 `requirements` 只有 FR 编号；`operations.rules` 只引用 21 个 DI，DI31 这种操作性规则未被任何操作引用。
- **建议**：把校验拆成 `schema`、`coverage`、`state`、`link`、`artifact` 五类报告，每类记录输入哈希、工具版本、检查数、失败数和失败明细；增加 DI→AC/operation 矩阵和 NFR 验收套件；删除“无已知阻断”的绝对结论，改为“在本报告覆盖范围内未发现 X 类问题，Y 类仍未验证”。
- **验收场景**：删除一个操作或一条状态迁移，coverage/state 检查必须失败并指出位置；每个 DI 至少有一个 AC 或“仅设计决策”标记；NFR01—NFR10 都有验收项或明确的“不适用”理由；报告不再出现无范围、无输入的“passed/无阻断”。

---

## 3. 工程实现缺口

### F21 90 个逻辑操作只有 12 条具体路径，缺少接口/权限映射；审计追溯接口也不足

- **问题**：`04` 只给出认领/争议的 12 条拟定路径，其余 78 个操作没有方法、路径、认证方式、请求/响应映射；`deployment_operator`、`source_worker`、`maintenance_worker` 等内部角色没有认证/授权定义。管理员无法直接读取 SourceRecord、ChangeRecord、OwnershipBinding 历史，追溯只能依赖审计或复核单。
- **文件或需求编号**：`04` §3 第 33—50 行；`contracts/operations.json` 90 个操作；`DI29`；FR02/FR03/FR15/FR16。
- **依据**：12 条路径集中在 claim/dispute；`operations.json` 的 actor 包含 `deployment_operator`、`source_worker`、`maintenance_worker`，但没有定义这些身份如何认证、是否暴露 HTTP；没有 `get_source_record`、`list_change_records`、`get_binding`/`list_bindings` 操作。
- **建议**：增加“操作→接口”映射表，至少覆盖方法、路径、认证、权限、请求/响应 schema、错误码、幂等；内部操作标记 `internal_only` 并说明不可从公网调用；补 SourceRecord/ChangeRecord/Binding 的只读审计接口，或不提供时明确“通过审计查询间接追溯”的边界。
- **验收场景**：90 个操作全部有路由或 `internal_only` 标记；OpenAPI/等价契约能验证 401/403/404/409/410/422/429/503；普通用户无法访问内部操作；管理员能从成果追溯到来源记录和变更历史；审计查询返回 task_id/request_id。

### F22 逻辑数据字典没有物理约束、唯一键、外键和索引设计

- **问题**：DI06 给出实体和必要字段，但没有主键/外键、唯一约束、检查约束、空值规则、索引和删除/合并行为。很多唯一性只写在正文（如“每学者最多一个 active 绑定”“同来源稳定键唯一”），没有落到可实现、可测试的约束层。1M 数据、检索过滤、统计、合作图也没有索引/查询计划依据。
- **文件或需求编号**：`DI05`、`DI06`；`contracts/fields.json`；FR02/FR03/FR10/FR12/FR13；NFR01/NFR02/NFR04。
- **依据**：`DI06` 表只有字段/关系描述；`fields.json` 只定义输入字段的类型/长度，不是数据库 schema；没有 DDL、索引、唯一键或 FK 行为；`NFR01/NFR02` 只给目标和数据量，没有索引/存储估算。
- **建议**：增加“逻辑约束矩阵”：PK、FK、唯一键（账号用户名/邮箱大小写不敏感、active 绑定、source_record 稳定键、notification(event,recipient)、幂等键作用域等）、检查约束（版本≥1、年份范围、起止日期、金额/币种成对）、空值/空串规则、删除/合并保留策略；为检索、统计、图查询列出候选索引和查询计划验收。
- **验收场景**：数据库拒绝重复 active 绑定、重复来源记录、重复幂等键；FK 删除/合并行为符合 DI14；年份/日期/金额检查拒绝非法值；Top 10 查询有可接受执行计划；1M 数据集下索引大小和写入放大有测量记录。

### F23 发布/索引/统计管线的事务与 outbox 语义没有闭合

- **问题**：文档规定了批次数据、来源映射、计数、游标、索引 outbox 同事务，也规定了认领批准与通知 outbox 同事务；但没有定义 outbox 消费、索引发布、统计/图视图重建、可见性版本递增的完整状态机、重试、死信、对账和失败降级。模型 06 的“发布索引”没有失败分支，任务可能已成功但数据不可检索。
- **文件或需求编号**：`SPEC` SP01 第 56 行；`SPEC` SP04 第 60 行；`DI09` 第 76 行；`DI21` 第 21 行；`DI27` 第 37 行；`models/06-采集入库活动图.puml` 第 42—54 行；NFR07。
- **依据**：SPEC 只说“索引待发布事件随事务保存”；DI21 只规定下架后 410/503 和目标 60 秒；没有 outbox 表、消费者幂等键、重试次数、死信处理、索引版本切换、统计滞后检测。模型 06 在 `Publish` 后直接判断下一批，没有“发布失败/重试”分支。
- **建议**：定义“权威数据提交 → outbox → 索引构建 → 快照发布 → 可见性版本切换”的管线状态机；outbox 至少一次投递、消费者幂等、失败重试/死信/人工重放；索引重建期间读旧版本/503 的规则；统计/图滞后指标与 stale 标记；对账任务比较 DB/索引 ID 集合。
- **验收场景**：在“数据已提交、索引未发布”时杀进程，重启后只发布一次；索引失败不把任务标成功，或标记“已保存未发布”；60 秒内可检索、24 小时内统计更新；下架后旧游标 410、统计 503；DB/索引 ID 集合对账一致。

### F24 可观测性、部署与安全只有原则，没有指标/告警/运行手册

- **问题**：DI27 列出了后台应展示的指标类别，但没有指标名、单位、标签、阈值、告警级别和处置手册；没有跨 API/worker/索引的 trace 传播规则；没有敏感材料读取审计；没有密钥轮换、迁移回滚、调度器高可用、对象存储/代理/时区/容量规划等部署细节。NFR03/NFR08 的控制点也没有形成威胁模型。
- **文件或需求编号**：`DI24`、`DI26`、`DI27`；`NFR03`、`NFR05`、`NFR08`；FR15；DI19。
- **依据**：DI27 只写“后台至少展示来源最近成功时间、任务计数与失败原因、待复核数、索引/统计滞后、通知死信数、认证失败与权限拒绝计数”；没有 metric schema/阈值；DI19 审计只覆盖变更和失败尝试，没有“谁查看了认领证明”的读取审计；DI24 配置表没有密钥轮换；DI26 有 RPO/RTO 但没有恢复演练记录格式。
- **建议**：增加指标目录（名称、类型、标签、SLO、告警阈值、runbook）、trace_id/request_id 传播、结构化日志与脱敏矩阵、敏感材料读取审计、密钥轮换、迁移/回滚、调度器选主、代理/出站 allowlist、备份恢复演练脚本的抽象步骤；用 STRIDE/OWASP 类清单覆盖 IDOR、CSRF、XSS、SSRF、会话固定、枚举、限流。
- **验收场景**：注入来源 500、索引不可用、outbox 满、DB 延迟，能看到对应告警并定位到 request_id/trace_id；管理员查看认领证明产生读取审计；日志/响应不含密钥、验证码、token；密钥轮换后旧会话/旧凭据失效；从备份恢复到 RPO/RTO 目标；越权/IDOR/XSS/SSRF 测试通过。

### F25 54 个 AC 不可直接执行，NFR 没有验收套件，性能只有目标没有容量模型

- **问题**：`acceptance.json` 的 54 个场景只有 given/when/then 和 `not_executed`，没有 fixture、精确请求体、期望响应体/状态码、DB 副作用、清理步骤、自动化映射；很多 `then` 合并多个断言。NFR01—NFR10 没有进入 `acceptance.json`，只有文字映射。性能目标缺少 1M 数据集分布、索引大小、图构建时间、查询成本/瓶颈假设。
- **文件或需求编号**：`contracts/acceptance.json`；`acceptance/验收执行模板.md`；`04` §5—§7；NFR01—NFR10；DI25/DI28。
- **依据**：AC 的字段是 `given/when/then/status`，没有 setup/teardown/fixtures/expected_payload；`validation.json` 明确 `scenario_execution: not_executed`；`07` 把 NFR 映射到 DI，但 `acceptance.json` 没有 NFR 编号；`load-test-plan.json` 只有负载参数，没有数据分布/索引估算。
- **建议**：为每个 AC 增加前置数据（fixture ID）、精确请求、期望状态码/响应字段、DB 前后状态、清理、自动化用例 ID、优先级；把复合断言拆成可独立判定的子项；增加 NFR 验收套件（NFR01—NFR10）与 1M 数据容量模型；明确测试时钟、隔离环境和失败保留证据。
- **验收场景**：AC01—AC54 在隔离环境逐条执行，均有 pass/fail 和证据链接；任一 AC 失败能定位到请求/响应/DB 状态；NFR01 的 200 VU、P95/P99、失败分母、有效 RPS 有原始日志；1M 数据集有生成/清洗哈希、索引大小、图构建时间；阈值修改有版本记录，不能反向改到“恰好通过”。

---

## 4. AI 合作口径

### F26 正式 AI 文档和讲稿写入了工具运行细节

- **问题**：正式 AI 声明、设计输入阅读顺序、课堂讲稿和 AI 运行 README 写入了运行器名称/版本、headless/read-only 模式、provider/model 标识、会话 ID、起止时间、退出码、`turn_end`、`run.json`/`events.jsonl` 等工具细节。这些属于内部证据，不是“合作过程与取舍”的提交内容；也容易让读者把“工具成功完成”误当成“内容正确/团队验证”。
- **文件或需求编号**：`shared/02-AI使用声明与双组对比记录.md` 第 5、21—27 行；`requirements-analysis/08-AI使用声明.md` 第 13 行；`design-input/00-设计输入与阅读顺序.md` 第 38 行；`requirements-analysis/10-课堂讲稿.md` 第 4、28 行；`ai-runs/2026-10-24-design-readiness/README.md` 第 3—5 行；NFR10/课程 AI 使用要求。
- **依据**：`shared/02` 写“dsh 0.2.1-rc.2、2 次退出码 0、直接核对持久化 Session 的请求头模型字段”“第一轮 237.905 秒”；`08-AI` 写会话 ID、北京时间、`turn_end`、`final`、权限插件；讲稿写“实际 AI 调用由 Codex 和 dsh 执行”“工具实际由 Codex 调度”。这些都不是课程要求的“AI 使用环节、生成内容、人工验证”。
- **建议**：分两层：正式 `AI使用声明` 只写“第1组（GPT）/第2组（DeepSeek）各自承担什么、输入范围、形成哪些产物、哪些建议被采纳/拒绝、谁核对、哪些仍未验证”；原始运行记录放 `50-evidence/ai-runs/raw/`，只写“原始记录留存备查”，不写运行方式。删除 PPT/讲稿中的工具名、版本、会话、退出码和耗时。
- **验收场景**：在正式提交的 AI 声明、SRS/SPEC、分析报告、PPT、讲稿中检索运行器/会话/退出码/事件字段等词，结果为 0；读者只凭声明就能说明两组分工、差异、取舍和人工责任；原始记录仍能在证据目录中定位，但不随提交包扩散。

### F27 “Codex / GPT / 第1组”混用，“GPT-6”没有可验证依据

- **问题**：文档时而用“第1组”，时而用“Codex”，时而用“GPT”；`shared/02` 说 GPT 精确快照未暴露，`08-AI` 却写“系统标识 GPT-6”。这既不符合“统一写成第1组使用 GPT、第2组使用 DeepSeek”的要求，也可能把展示名当成真实模型标识。
- **文件或需求编号**：`shared/02` 第 21 行；`requirements-analysis/08-AI使用声明.md` 第 13 行；`shared/01` 第 35、52 行；`requirements-analysis/10-课堂讲稿.md` 第 28 行。
- **依据**：`shared/02` 原文“GPT 精确快照未由本会话提供，不能从展示名称推断”；`08-AI` 原文“第1组实际由本 Codex 会话生成 GPT 初稿，系统标识 GPT-6，精确 API 快照未暴露”；`shared/01` 写“Codex 初稿、DeepSeek 审查、Codex 修订”。同一执行者在不同文档中有三种称谓。
- **建议**：建立术语表：`第1组（GPT）`、`第2组（DeepSeek）`、`整合人（第1组）`；`Codex`、`dsh` 等只出现在内部证据，不进入正式文档；若无法确认具体 GPT 版本，写“第1组使用 GPT 系列模型，具体版本以留存运行记录为准”，不要写 `GPT-6`。
- **验收场景**：正式文档中“Codex”只出现在 archive/evidence；组名统一为第1组/第2组；没有未经运行记录支持的 `GPT-6`；同一份 AI 声明中的模型标识与证据目录一致。

### F28 “双组独立分析”和“单主稿+第2组复核”没有分清，决策表缺少决定人与证据

- **问题**：10 月 23 日文档说两组“分别形成独立方案”，10 月 24 日文档说“同一份内容上连续复核/不是独立双组实验”，但两者都放在“双组对比”标题下；决策表只有“意见/处理决定/原因”，没有决定人、核对证据、状态（已落实/待实现/不采纳）。读者无法区分模型建议、人工决定、已验证事实和待实现事项。
- **文件或需求编号**：`requirements-analysis/08-AI使用声明.md` 第 15、51 行；`shared/02` 第 5、45—53 行；`ai-runs/2026-10-23-requirements-analysis/comparison-decisions.md`；`design-input/07-覆盖与决策记录.md` 第 4—5 节；`ai-runs/2026-10-19-classroom-iteration/04-采纳决策.md`。
- **依据**：`08-AI` 第 15 行说“DeepSeek 调用是独立首次会话；本轮不是‘GPT 初稿交给 DeepSeek 才开始分析’的串行模式”；第 51 行又说“本次为原稿重审与修订，未另作双组独立初稿实验”。`07` 表有“采纳/部分采纳/不采纳”，但没有“谁决定、依据哪条证据、落实状态”；`comparison-decisions` 表也没有决定人/日期/验证方式。
- **建议**：分成两个时间段：`2026-10-23 双组独立分析`（两组各自原稿+差异）与 `2026-10-24 第2组复核`（单主稿+审查建议），分别标注证据。建立统一决策台账：ID、来源（模型建议/课程要求/实测/人工判断）、建议内容、核对证据、决定、决定人、日期、影响 FR/DI/AC、状态（已落实/待实现/不采纳）、验证方式。明确“模型建议≠已验证事实”。
- **验收场景**：时间线能说明哪份是独立稿、哪份是复核稿；每条“采纳”都有决定人和证据；每条“待实现”在 AC/任务清单中可追踪；没有把模型回答直接写成“团队结论/已验证事实”。

### F29 人工验证与团队签核仍是待办，不能声称满足课程 AI 要求

- **问题**：课程要求说明 AI 使用环节、生成内容和人工验证情况；文档多次写“团队签核尚未完成”“人工团队尚需审阅”，只有提交者的一次授权，没有成员逐项核对记录。当前材料可以说明“AI 辅助过程”，但不能证明“人工验证已完成”。
- **文件或需求编号**：`shared/02` 第 57 行；`requirements-analysis/08-AI使用声明.md` 第 19、46 行；`00` 第 29 行；`requirements-analysis/01-需求分析报告.md` 第 151 行；NFR10/课程 AI 政策。
- **依据**：`shared/02` 写“提交者于 2026-10-19 明确授权……审查执行人为 Codex，采纳决定人为本次提交者；未把这条授权写成全体成员逐页签核”；`08-AI` 写“人工团队尚需审阅、理解并承担提交责任”；`00` 写“团队人工确认……尚需对应环境与人员完成”。这与课程“人工验证”要求之间有明确差距。
- **建议**：增加签核表（成员、角色、核对章节、日期、意见、结论），至少覆盖 SRS/SPEC/分析报告/模型/数据源边界/AI 声明；增加 2—3 个具体人工验证案例（例如“某成员核对认领状态与 AT09”“某成员核对 487 条来源与统计口径”）；未完成时在封面/声明中明确“未完成”，不要用“已整理”替代“已人工验证”。
- **验收场景**：AI 声明附签核表；每个核心文档有至少一名非 AI 执行者的核对记录；验证案例能定位到具体条款/数据；提交者授权与团队签核分开；未完成项在提交前保持可见。

### F30 AI 证据包与 `AGENTS.md` 可能把内部运行痕迹带入提交物

- **问题**：`ai-runs` 目录含 75 个文件，包含完整会话日志、事件、诊断、`before.zip`、旧 Word 等；`AGENTS.md` 含本机环境/工具调用约定。虽然 `final-material-manifest` 只覆盖 127 个文件，但不能证明提交 ZIP 不含这些内容。课程提交物不应包含会话日志、本机路径、凭据配置或内部推理。
- **文件或需求编号**：`docs/ai-runs/**`（尤其 `session.v4.jsonl.zstd`、`events.jsonl`、`run.json`、`stderr.log`）；`AGENTS.md`；`final-material-manifest.json`；`00` 第 29 行；NFR10。
- **依据**：`ai-runs` 下 75 个文件，其中 34 个非 md/docx/pdf/json 文件，包含压缩会话日志；`final-material-manifest` 不包含 `ai-runs`、`AGENTS.md`、`README.md`、`dist`；`shared/02` 说“原始事件导出删除内部推理、机器绝对路径及潜在敏感信息”，但目录中仍有完整 session 文件。
- **建议**：把 `ai-runs` 分为 `raw/`（内部留存，不提交）与 `public/`（提示词、最终回答、采纳记录，可提交）；对 `AGENTS.md` 提供“可提交的脱敏版/摘录”，不包含本机路径、凭据配置、会话 ID；提交包使用 allowlist + 文件清单，构建时扫描路径、密钥、会话日志。
- **验收场景**：提交包内不存在 session/事件/诊断日志、`C:\Users\...` 类路径、凭据配置、内部推理；`public/` 目录只含可公开材料；提交包清单覆盖 100% 文件；随机抽取一份 AI 证据可在 `raw/` 定位但不随包提交。

---

## 5. 可读性与文档质量问题（P2）

### F31 章节编号、标题层级和术语不统一

- **问题**：`01-需求调研报告` 从第 7 节跳到第 10 节；`requirements-analysis/00-阅读入口` 在一个 H1 下又嵌入一个 H1；`07/08/09` 也是双 H1；`04` 开头重复“版本 2.0，2026年10月24日”；同一概念在“门户/学者门户”“认领/绑定”“配额/预算”之间不统一。
- **文件或需求编号**：`requirements-research/01-需求调研报告.md` 第 99 行；`requirements-analysis/00-阅读入口.md` 第 9 行；`requirements-analysis/07/08/09`；`requirements-modeling/04-...md` 第 3—5 行；FR/DI 术语表。
- **依据**：第 7 节后直接第 10 节；`00-阅读入口` 第 1 行和第 9 行都是 H1；`04` 第 3、5 行重复版本句；文档未提供统一术语表。
- **建议**：生成目录并做 Markdown 标题层级检查；每文件只保留一个 H1；统一术语表（账号/学者/门户/绑定/认领/控制证明/复核单/提交单/更正单）；为不同读者提供阅读路径（评审者、实现者、提交者）。
- **验收场景**：Markdown lint 无跳级标题/重复 H1；目录链接可跳转；术语表覆盖 SRS/SPEC/DI/契约中的同义词；新成员按阅读路径能在 15 分钟内找到角色、数据、状态、验收四类信息。

---

## 6. 优先级修订清单（不依赖特定框架）

**优先级定义**：P0 = 不修就不能把 2.0 称为“当前基线”或不能提交；P1 = 进入系统设计/编码前必须补；P2 = 可读性、历史维护和长期质量。

### P0

| 编号 | 修订主题 | 完成判据 |
|---|---|---|
| F01/F02 | 建立 docs 治理与唯一源，正文/提交物/快照/证据分层 | 有 `docs/README.md`+治理文件；`content` 下无 Office 文件；每份提交物可追溯源；迁移表执行完成 |
| F07 | 统一课程依据，解决 CodeArts 与“工具自主”冲突 | 作业 3 PDF 有逐字 Markdown；课程依据有来源/页码/哈希；工具政策有教师确认或明确标为假设 |
| F08 | 补专利公开版本实体 | 同一申请多公开版本只计 1 项；每版本有种类/日期；缺种类进隔离；契约通过 |
| F09 | 补获奖机构/公告日期/发布状态/标识类型 | 公示不计入正式获奖；官方/局部编号可区分；详情显示日期与状态 |
| F10 | 补人工核实“验证中→待审核”和 24 小时请求 | 状态机/表/puml/AC 一致；旧请求 409；版本规则正确 |
| F26 | 正式 AI 文档去除工具运行细节 | 正式文档无运行器/会话/退出码/事件字段；原始记录只在内部分证据目录 |

### P1

| 编号 | 修订主题 | 完成判据 |
|---|---|---|
| F03 | 课堂快照独立层 | 原版/修订版/讲稿按日期冻结；正文不再放讲稿 |
| F04 | 去重与版本体系 | 每类材料一个当前源；无 1.0/1.1/2.0 混用；重复只进 archive |
| F05 | 构建清单与 current 包 | 每包有 source/derived 哈希、校验、状态；只有一个 current |
| F06 | 历史链接治理 | 当前 0 断链；archive 有已知断链说明；检查报告有范围 |
| F11 | 统一下架 404 语义 | 404 不泄露题名；旧游标 410；统计 503；merged 规则明确 |
| F12 | 统一幂等作用域与错误码 | 三处文本一致；`OPERATION_IN_PROGRESS` 进入契约；并发测试通过 |
| F13 | 复核队列严重度/类型/隔离计数 | 可按严重度排序/按类型筛；辅助实体计数和隔离原因可查 |
| F14 | 机构主数据治理 | 支持创建/映射/合并/重定向；排名不重复 |
| F15 | 来源目录补全与 DataSource 字段 | 487 条来源可对账；水科院有状态；`last_reviewed_at`/`allowed_hosts` 存在 |
| F16 | 部分日期与年度资助事件 | 只有年份不伪造月日；多年资助不膨胀项目数 |
| F17 | FieldDecision 与门户排序持久化 | 人工值可保护/可清除；排序可回读并影响列表 |
| F18 | 模型覆盖与状态图一致 | SRS §6 实体全覆盖；states/puml/文字一致；ReviewCase/Correction→Scholar 补齐 |
| F19 | 混合范围计数与快照元数据 | 检索/图/路径显示真实/模拟数量和快照时间；边证据带版本 |
| F20 | 校验报告与 DI→AC/NFR 追踪 | 五类校验分报告；每个 DI 有 AC 或设计标记；NFR 有验收 |
| F21 | 接口/权限映射与审计读取接口 | 90 操作有路由或 internal_only；OpenAPI 等价契约；来源/变更/绑定可追溯 |
| F22 | 数据约束与索引 | 唯一/FK/检查约束落地；Top 查询有执行计划；1M 索引可测 |
| F23 | 发布/索引/统计管线 | outbox 幂等、重试、死信、对账；60s/24h；下架 410/503 |
| F24 | 可观测性/部署/安全 | 指标+告警+runbook；trace；读取审计；密钥轮换；恢复演练；威胁清单 |
| F25 | AC 可执行与 NFR 套件 | 54 AC 有 fixture/请求/响应/清理/自动化 ID；NFR01—10 有结果 |
| F27 | 统一组名与模型标识 | 正式文档只用第1组/第2组；无未验证 GPT-6；术语表生效 |
| F28 | 决策台账与独立/复核分栏 | 每条采纳有来源/证据/决定人/状态；时间线清楚 |
| F29 | 人工验证与签核 | 有签核表与 2—3 个验证案例；未完成项可见 |
| F30 | AI 证据分包与脱敏 | 提交包无 session/路径/凭据；raw/public 分离；清单覆盖 |

### P2

| 编号 | 修订主题 | 完成判据 |
|---|---|---|
| F06 | 历史快照断链 | 能修则修；不能修则在 archive README 列明 |
| F31 | 章节/标题/术语可读性 | Markdown lint 通过；术语表/阅读路径可用 |
| F24 中的细节 | 指标目录、部署手册可逐步完善 | 先有指标名/阈值/runbook 框架，再补实测 |
| F30 中的 raw 证据 | 长期归档策略 | 有保留期、访问控制、脱敏记录 |

**最小可行动作（若只能先做 6 件）**：

1. 建 `docs/README.md` + `docs/00-文档治理.md`，完成 F01/F02 的目录与唯一源迁移。
2. 统一课程依据，补作业 3 Markdown，解决 CodeArts/工具自主冲突（F07）。
3. 补专利公开版本、获奖状态、人工核实状态三个数据/状态缺口（F08—F10）。
4. 把正式 AI 声明/PPT/讲稿中的工具运行细节移除，统一第1组/第2组（F26/F27）。
5. 把 `validation.json` 拆成可复核的 schema/coverage/state/link/artifact 报告，补 DI→AC/NFR（F20）。
6. 为高风险模块先写接口/约束/AC fixture 三张表：认领、采集、检索统计（F21/F22/F25）。

---

## 7. 评审结论

当前材料的**需求内容覆盖**明显强于**维护结构和实现约束**。SRS、SPEC、设计输入、操作契约和 54 个 AC 已经形成了可讨论的基线，且有较好的“未执行不写成已通过”的证据意识；但以下问题会直接导致后续设计返工：

- 课程依据的工具政策与保留 PDF 冲突，且作业 3 没有 Markdown；
- 正文源与 Word/PDF/PPT 混放，重复文档和版本号漂移；
- 专利公开版本、获奖发布状态、人工核实状态、部分日期、年度资助、字段级人工值、门户排序等数据/状态没有完整模型；
- 90 个操作只有 12 条具体路径，数据约束/索引/发布管线/可观测性/验收 fixture 不足；
- 正式 AI 文档混入工具运行细节，且“独立双组”与“单主稿复核”未分清，人工签核仍未完成。

建议先把 **P0 的 6 组问题**处理完，再以 P1 作为系统设计入口；在这些问题关闭前，不宜把当前 2.0 材料称为“无已知阻断业务问题”的最终基线。

本次评审仅做只读检查，未修改任何文件，未启动其他智能体；未把未读取的 Word/PPT/接口/运行结果当作已验证事实。
