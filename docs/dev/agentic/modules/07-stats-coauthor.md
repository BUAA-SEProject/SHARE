# Agentic Coding 模块证据记录：`07-stats-coauthor`

- **对应任务包（已归档）**：[`openspec/changes/archive/07-stats-coauthor/`](../../../../openspec/changes/archive/07-stats-coauthor/proposal.md)；**As-Built 现行规格**：[`openspec/specs/07-stats-coauthor.md`](../../../../openspec/specs/07-stats-coauthor.md)
- **负责人**：`xuyue-git`
- **开发分支**：`feat/07-stats-coauthor`
- **PR / Commit 链接**：[PR #4](https://github.com/BUAA-SEProject/SHARE/pull/4)

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | 行覆盖率（`cargo llvm-cov` / 前端构建） | 状态 |
| --- | --- | --- | --- | --- |
| `get_shortest_path` 的计算层，DI23 / AC28 / AC29 | `share-mod-stats/src/collaboration.rs`，`CollaborationGraph::new` 和 `shortest_path` | `share-mod-stats/tests/collaboration_path.rs` | `collaboration.rs` 96.25% | 6 项图计算测试通过，含 UUID 决胜、范围过滤、零跳、长路径及规模边界。 |
| `get_shortest_path` 和 `get_edge_evidence`，DI21 / DI23 | `collaboration_http.rs`、`collaboration_store.rs`、`load_collaboration.sql`、`edge_evidence.sql` | `share-mod-stats/tests/collaboration_http.rs`、`query_regressions.rs` | `collaboration_http.rs` 93.72%，`collaboration_store.rs` 97.61% | PostgreSQL 17.12 的测试库中，确认两跳路径、逐边分页、游标签名和参数绑定、机构诱导子图、下架后原版本逐篇核对，250 节点完整路径与展示图省略，以及 AC28 的同长路径按 ID 选择、过滤后无路径和零跳。 |
| `get_collaboration_graph`，DI21 / DI23 / AC29 / AC58 | `collaboration_http.rs`、`load_collaboration.sql` | `share-mod-stats/tests/collaboration_http.rs`、`query_regressions.rs` | 同上 | 验证了子图计数、展示排序及从子图版本继续查询路径；父领域与合并前后机构的过滤；超过 5,000 节点或 200,000 边时返回 `RANGE_TOO_LARGE`；受影响范围返回 503。 |
| `get_statistics` 和统计投影，DI21 / DI22 / AC26 / AC27 / AC33 / AC51 / AC58 | `statistics.rs`、`statistics.sql`、`projector.rs`、`rebuild_projection.sql` | `share-mod-stats/tests/collaboration_http.rs`、`query_regressions.rs` | `statistics.rs` 93.02%，`projector.rs` 96.71% | PostgreSQL 17.12 合成数据验证了排名并列和截断、父领域去重、热词覆盖率、旧机构 ID 合并计数，下架后按范围返回 503 和投影更新后恢复，只计正式授奖的获奖和已核实授权的专利，以及超过 60 秒未重建时的告警。刷新数据库统计信息失败时，重建和告警照常进行。 |

第一批运行了 `cargo test --locked --offline -p share-mod-stats`，共 7 项通过，其中 1 项为原有模块测试。

2026-12-03 第二批使用应用路由与 PostgreSQL 17.12 运行 `cargo test --locked --offline -p share-mod-stats --test collaboration_http -- --ignored`。合著投影由测试夹具写入，项目正式数据与后台投影联调待验，完整 AC28 / AC29 仍为 `not_executed`。路径版本在 API 进程内保留十分钟，API 重启后客户端需重新查询以取得版本。

2026-12-15 补齐四个公开接口并接入投影刷新。后台按数据范围在事务内刷新机构、领域、热词和合著投影，并在 `stat_summary_meta` 记录处理过的事件版本。冻结的共享存储缺少投递确认接口，统一 Outbox 的投递状态仍待对接。课程正式数据、端到端验收和百万成果压力测试待执行。

用 `cargo llvm-cov --locked --offline -p share-mod-stats --summary-only --fail-under-lines 80 -- --include-ignored` 运行 10 项模块测试，含 PostgreSQL 17.12 的专用集成测试。模块 Rust 行覆盖率为 **93.39%**，其中统计请求实现为 **93.53%**，图计算为 **96.25%**。另以 `share-projector --once` 验证空库可初始化三种数据范围的投影版本。

全仓 Clippy 通过。由于本地检出采用稀疏目录，从同一上游提交恢复门禁依赖的文件并叠加本模块改动后，`make check-all` 的文档、契约和后端测试三项全部通过。

2026-12-17 接入共享 `share-storage` 确认接口。`projector.rs` 在同一事务提交投影版本和 `stats_projector` 的投递状态。`collaboration_http.rs` 在 PostgreSQL 17.12 合成数据测试中验证确认失败时回滚投影、重试成功后记录处理时间、同一事件的搜索投递继续待处理、重复轮询返回零，并验证已有本地回执的投递补确认后保留原投影版本。

2026-12-18 对照契约逐条复查并修复以下缺陷，每项都先有失败用例，再改实现（`tests/query_regressions.rs`）：

| 缺陷 | 影响 | 修复 |
| --- | --- | --- |
| 合作图按父领域过滤时不含子领域，按机构过滤时不识别已合并的机构 | 返回 `ENDPOINT_OUTSIDE_SCOPE`，与 SPEC 4.1、AC58 不符 | 过滤前展开同体系同版本的子领域，并沿合并关系取全部机构 |
| 合作图和最短路径从不返回 `503 VIEW_REBUILDING` | 论文合并后、重建前会误报「无路径」 | 当前范围的边受未投影事件影响时返回 503，其他范围和已签发的版本照常返回 |
| 没有 60 秒告警（AC33） | 下架迟迟未重建时无人知晓 | 投影进程和遇到 503 的查询记录 `stats_rebuild_overdue` 错误日志，含等待秒数和下架数 |
| 批量导入后数据库没有统计信息 | 1 万条成果的投影需 155 秒 | 重建前执行 `ANALYZE` |
| 统计查询的两个计数和合作图的作者核对逐行扫描 | 1 万条成果的统计查询需 6–15 秒，20 万条边的图需约 30 秒 | 改为集合计数和索引查找；统计查询新旧结果在 576 组条件下一致 |

修复后在笔记本电脑的 WSL 中用模拟数据测得（仅供参考，不是正式压测）：

| 操作 | 1 万条成果 | 10 万条成果 |
| --- | ---: | ---: |
| 全量重建投影 | 2.3–2.7 秒 | 20–26 秒 |
| 三个统计查询 | 0.17–0.34 秒 | 1.9–2.4 秒 |
| 合作图查询 | 0.1–0.7 秒 | 0.2–1.2 秒 |

接近 200,000 条边上限的单图查询需 4.6–5.5 秒。耗时大致随数据量线性增长，据此推测百万成果时无法满足统计 3 秒和重建 60 秒的目标，需按 ADR05 在 M3 压测后升级为按分片增量重建。

另用 `share-api` 和 `share-projector --once` 在 1 万条模拟数据上验证了下架、503、告警和恢复。

2026-12-19 按 [`DISPATCH.md`](../../../../openspec/DISPATCH.md) 逐条核对。用正式的 `share-api` 程序请求四个接口，12 个成功和错误响应的状态码与字段均符合 `openapi.json`，包括未知字段返回 422、版本过期返回 410。

同日重读代码时又发现一项缺陷：重建前的 `ANALYZE` 失败会中止整个重建，投影进程也不再发出 60 秒告警。先用锁等待超时的用例复现，再改为记录警告后继续重建（`rebuilds_continue_without_fresh_planner_statistics`）。`ANALYZE` 一直等待表锁而不报错时，重建仍会随之等待，此时由遇到 503 的查询发出告警。

已知限制：论文合并后，用合并前签发的版本查询路径，会移除被合并论文的证据，但不会换成保留论文的证据，因此在该版本失效前（最长 10 分钟）可能返回 `found=false`。新查询不受影响。DI23 只要求移除失效边，没有说明合并时的处理，待负责人确认。

随后 AI 通读全部模块代码，再修复以下三项：

| 缺陷 | 影响 | 修复 |
| --- | --- | --- |
| 成果表不限制单个关键词的长度，投影表限制为 100 字符 | 出现一个 101 字符的关键词后，重建每次都失败；下架后三种统计和合作图一直返回 503 | 按数据字典「关键词每项 1—100」，实时统计和投影都只计入 1—100 字符的关键词（`oversized_keywords_do_not_stop_the_rebuild`） |
| 每次合作图或路径查询都单独保存整张图，且没有总量上限 | 1 万条模拟成果上，同一查询重复 100 次，`share-api` 内存从 12 MB 升至 409 MB | 内容相同的查询共用一份图，重复 100 次后为 14 MB；总量上限 256 MB，超出时最早的版本提前失效，150 个不同查询后稳定在约 306 MB |
| 合作图接受超过「当前年加 1」的年份 | 与 `08-结构化数据与操作载荷.md` 不符，统计接口原本正确 | 两处共用同一年份检查 |

前两项用 `share-api` 和 `share-projector --once` 在 1 万条模拟成果上复现，并在修复后重测。内存达到上限时，较早的版本可能不足 10 分钟就返回 `410 CURSOR_EXPIRED`，客户端重新查询即可。修复后重新请求四个接口，12 个响应仍全部符合 `openapi.json`。

提交前再按 DI21—DI23、SRS BR06 和 SP05 逐条核对，又发现一项缺陷：统计没有检查获奖的发布状态，公示、提名等未正式授奖的记录也被计入，与 DI22 和 BR06「奖项只有正式授奖计入获奖」不符。失败用例中，6 条获奖只有 1 条正式授奖，修复前却计为 6。现在实时统计和投影都只计入 `type_details.release_status` 为 `official` 的获奖；原先没有测试的专利授权条件也一并覆盖（`only_official_awards_and_granted_patents_are_counted`）。

对 `03-etl-pipeline` 的依赖，联调时需确认：

- 获奖入库时要写入 `release_status`。缺少该字段或值为 `unknown` 时不计入统计。487 条归档种子中有 287 条获奖，其中 277 条标明「正式授奖」，其余 10 条没有状态字段，需由 `03` 判定。
- `achievements.keywords` 应已按 `kw-v1` 规范化（SP01 C10）。本模块只去掉首尾空白，不再统一大小写和全半角。

本次共 24 项模块测试通过，模块 Rust 行覆盖率为 **95.15%**（962 / 1011 行，含源文件内的单元测试），全仓 Clippy 通过。`make check-all` 以单条命令运行并通过，其中 `foundation_freeze` 的 7 项在已建表的 PostgreSQL 17.12 上执行。运行目录由稀疏检出与本地课程资料拼成，缺少的归档文件不在检查范围内。

2026-12-20 推送后核对 `ci.yml`，发现 11 项数据库测试带有 `#[ignore]`，自动检查会跳过它们，按其命令测得的模块行覆盖率只有 40.55%。现在沿用底座测试的约定：设置了 `DATABASE_URL` 就运行，未设置则跳过。每项测试自建并删除临时数据库，因此数据库角色需有建库权限，`docker-compose.yml` 和 `ci.yml` 的默认角色均满足。用 `ci.yml` 的覆盖率命令（加 `--locked --offline`）重测，本模块为 **95.15%**（962 / 1011 行）。把数据库限制在 2 个核、测试用 4 线程时同样全部通过。设置了数据库的全仓测试因此增加约 25 秒。

课程正式数据联调、端到端验收和百万成果压测仍未执行，相关 AC 保持 `not_executed`。

**投递确认的位置**：12 月 17 日的实现在冻结的 `share-storage` 中新增了确认函数，超出白名单。12 月 19 日经负责人决定移回本模块，由 `projector.rs` 在投影事务内更新 `stats_projector` 自己的投递行，`share-storage` 恢复为团队 `main` 的版本。`proposal.md` 允许本模块写这些行，同时要求通过 `share-storage` 辅助函数写入，而底座尚无对应函数。底座以后提供时，替换这一处 SQL 即可。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | 为第 7 项实现 `src/collaboration.rs` | 构造有界无向诱导子图，按 UUID 升序遍历并保留完整路径 | 图计算以仓储层已核对的节点和边为输入。 |
| 代码续写与补全 | 在路径算法上接入 PostgreSQL 和两条 HTTP 路由 | 提供可展示的最短路径、同版本边证据及分页 | 尚需连接后台投影与课程正式数据完成验收。 |
| 代码解释与依赖梳理 | 对照 DI23、OpenAPI 与冻结底座拆分 `tasks.md` | 复用 `ScholarId` 与 `AppError`，把图计算、数据库查询与响应组装分为可测试的子项 | 接口和跨模块联调仍须对照契约验证。 |
| 单元测试与集成测试生成 | 实现前添加 Rust 图测试和端到端接口夹具 | 先观测路由返回 404，接入后以 PostgreSQL 17.12 验证路径和证据 | 完整 AC 仍需在正式数据和后台投影上验证。 |
| 调试与缺陷修复 | 在 PostgreSQL 17.12 上复测统计查询和投影 | 修复测试领域夹具的列名歧义，建立投影后验证下架分片恢复；2026-12-18 用 1 万和 10 万条模拟数据找出五项缺陷并修复 | 此前的小数据测试全部通过，未能发现性能问题和合作图的 503 缺口。百万规模的时延仍未验证。 |

## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-07-01 | 开始实现已确认的第 7 项 | v1.0 | Codex | 完成合作路径计算的第一批本地实现和测试。 |
| P-07-02 | 继续第二批数据库和接口开发 | v1.0 | Codex | 接好路径与证据接口，并在隔离的 PostgreSQL 17.12 通过合成数据集成测试。 |
| P-07-03 | 实现第 7 项剩余接口和投影 | v1.0 | Codex | 完成子图、统计及已发布数据的投影，并验证下架与机构合并用例。 |
| P-07-04 | 接入统计投递确认并在本地测试 | v1.0 | Codex | 通过数据库约束模拟确认失败，验证事务回滚、重试及旧回执补确认。 |
| P-07-05 | 复查并完成第 7 项的本地部分 | v1.0 | Claude Code（Opus 5.5） | 要求先检查前提并独立判断，因此先对照契约复查了已标记完成的实现，发现并修复五项缺陷。 |
| P-07-06 | 按派发单逐条核对第 7 项 | v1.0 | Claude Code（Opus 5.5） | 补上 AC28 的接口级测试和响应契约校验，并指出投递确认改动超出白名单。 |
| P-07-07 | 将投递确认移回本模块 | v1.0 | Claude Code（Opus 5.5） | 恢复 `share-storage`，原有的确认失败、回滚和重试用例无需修改即通过。 |
| P-07-08 | 讲解待人工审查的代码，并修复讲解时发现的缺陷 | v1.0 | Claude Code（Opus 5.5） | 重读代码时发现提速步骤失败会中止重建，先写出失败用例再修复。 |
| P-07-09 | 由 AI 通读模块代码并提出处理建议，再按决定修复 | v1.0 | Claude Code（Opus 5.5） | 用真实程序实测，发现此前的测试和复查都遗漏的两项缺陷。AI 起初把年份规则说反，动手前核对设计输入后纠正。 |
| P-07-10 | 提交前确认是否满足全部要求 | v1.0 | Claude Code（Opus 5.5） | 改为从规格原文逐条反查代码，发现此前几轮复查都漏掉的获奖状态条件。 |
| P-07-11 | 让数据库测试在自动检查中运行 | v1.0 | Claude Code（Opus 5.5） | 负责人要求先确认责任归属再修改。依据 `DISPATCH.md` 第 7 项和 `design.md` 的覆盖率要求确认后才动手。 |

### 提示词正文摘录（脱敏）

```text
你先做你能做的
```

```text
做下一批
你继续
```

```text
你直接做完全部
```

```text
那你先把共享 Outbox 的投递确认接上，在本地测好，先别动 GitHub。
```

```text
在开始任务前，我要你确定自己的角色，你在执行任务的过程中，前提是先检查问题有没有错误前提、逻辑跳跃和信息缺失;不要迎合我，要独立判断; 区分事实、推测和主观观点; 涉及数字、人物和结论时尽量核实来源; 不同意就直接指出，并给出依据、风险和替代解释;还要主动提醒我忽略的变量、成本和偏差。 读取<项目目录> 文件夹下的handoff 和错题本，了解项目上下文，项目代码结构，项目进度，之后再继续推进项目
```

```text
就把我负责的部分做完就行，其他的不需要
```

```text
https://github.com/BUAA-SEProject/SHARE/blob/main/openspec/DISPATCH.md 你看这个，这个是要求，我负责第7个
```

```text
改回模块内
```

```text
逐处讲解
修掉它
```

```text
你就看吧，看完你觉得要怎样
都修
```

```text
先确定所有的东西都做完了吗，代码哪些的要求
```

```text
这个问题是我负责的吗，如果确定是我负责的话就可以改
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **AI 审查发现项**：DI23 的规模限制以过滤后、去重后的无向图为准。两端同属过滤图但不连通时返回无路径，端点被过滤时返回 `ENDPOINT_OUTSIDE_SCOPE`。两种情况均已纳入本批测试。2026-12-18 的复查另发现上文五项缺陷，其中合作图缺少 503 和 60 秒告警是此前标记完成时的漏检。2026-12-19 重读代码时又发现 `ANALYZE` 失败会中止重建，以及合并前签发的版本可能误报无路径；前者已修复，后者列为已知限制。同日通读全部模块代码，又发现超长关键词会使重建一直失败、合作图版本占用内存没有上限，以及合作图未限制未来年份，三项均已修复。提交前逐条核对规格时，又发现获奖统计没有排除未正式授奖的记录，已修复。
- **人工审查额外发现项（AI 漏检）**：无。负责人未独立通读代码。审查方式为 AI 讲解疑点、负责人裁定，决定见下。
- **AI 提出、负责人裁定**（AI 逐处讲解代码并提出疑点，负责人作出决定，不计入上一项）：
  - 60 秒告警的形式（AC33，2026-12-19）：下架超过 60 秒仍未重建时，目前只写 `stats_rebuild_overdue` 错误日志，不会主动通知人；超时期间每次返回 503 都会再写一条。负责人认为现阶段只写日志已经足够，不改代码。
  - 重建前刷新数据库统计信息（2026-12-19）：只要有待处理事件，每轮重建前都会执行一次 `ANALYZE`，另一种做法是只在大批导入后执行。负责人决定保持现状。百万成果时的开销尚未测量，留到 M3 压测确认。
  - 合作图返回 503 的粒度（DI21、AC33，2026-12-19）：筛选范围内只要有一条合作边受影响，该范围的合作图和路径查询在重建完成前都返回 503。不加筛选时，与被下架论文无关的路径查询也要等待。负责人决定保持现状。理由是合并论文可能使合作边增加或减少，而最短路径取决于整张图，难以简单断定某条路径不受影响，宁可短暂不可用也不返回错误路径。DI21 要求「未受影响的统计和关系照常返回」，评审时可能认为此粒度偏粗。
- **关键 AI→人工修正案例**：见下。

### 案例：投递确认越出白名单，移回本模块（2026-12-19）

- **任务类别**：跨模块接口接入与范围控制
- **问题现象**：2026-12-17 接入投递确认时，AI 在冻结的 `share-storage` 中新增了 `acknowledge_outbox_deliveries_in_tx`（19 行），并让本模块调用它。`DISPATCH.md` 禁止模块开发者修改 `share-storage`，并要求发现底座缺口时停止并上报。AI 当时只标注了「需集成负责人评审」，没有按禁止项处理。
- **发现方式**：负责人要求以 `DISPATCH.md` 为准核对第 7 项，AI 逐条对照后指出该改动越界，并给出「保留并先上报」和「移回本模块」两个方案，建议前者。
- **人工决策与修正**：负责人没有采纳 AI 的建议，决定移回本模块。`projector.rs` 改为在投影事务内更新 `stats_projector` 自己的投递行，`share-storage` 恢复为团队 `main` 的版本。
- **复测结果**：原有的确认失败、回滚和重试用例无需修改即通过；17 项模块测试、全仓 Clippy 和 `make check-all` 通过，本分支相对团队 `main` 的改动全部在白名单内。

## 2026-12-25 · 统计投影合并（DI21、AC33）

为减少连续入库时的重复重建，`projector_pending.sql` 按优先级每轮最多领取 5000 条投递。常驻 `share-projector` 成功处理事件后，默认等待 5000 毫秒再刷新统计。设置 `STATS_COALESCE_MS=0` 可关闭等待。`--once` 只执行一轮。

`has_urgent_takedown_pending` 检查统计队列中的待处理下架投递。发现下架或查询失败时直接进入下一轮。等待期间每隔一个轮询周期复查，间隔最长一秒。单元测试覆盖正常等待、禁用、下架和查询失败。实际重建次数和下架后 60 秒内恢复的目标待 PostgreSQL 验证，AC33 保持 `not_executed`。

## 2026-12-26 · 热词洞察和公开首页（DI21、DI22、DI23、AC26、AC33）

迁移 0020 增加机构、根学科年度词频和对应的年度成果数、覆盖数。全量和分区重建均沿用已发布成果的统计资格，同一专利的同一机构兼具申请人和权利人身份时只计一次。年度分母包含缺少关键词的成果。

`keyword_insights.rs` 在排名前归并词形，保留频次最高的原词用于检索。按年度候选无法确定最终排名时，查询扩大到整个筛选区间。返回序列按年补零。`top_n` 按参数校验条款取 1 至 50，默认 20。`home_overview.rs` 只展示真实公开数据，从最近 2000 篇论文的确认署名中选出有机构信息的活跃学者。星图缺失时团队和连边计数为零。

单元测试覆盖排名、词形、同比阈值和年度缺口。宿主机在独立 PostgreSQL 测试环境运行 `cargo test -p share-mod-stats --test query_regressions keyword_insights_match_exact_filters_and_follow_takedowns`，比较预聚合与组合筛选结果，核对下架、分区重建和缺表降级。数据库耗时与接口延迟待实测，AC26、AC33 保持 `not_executed`。

## 2026-12-23 至 2026-12-26 基线 3.0 演进与实测收口（DI34 / DI35 / ADR10 / ADR11 / ADR13）

- **真实演进提交（`main`）**：
  - **多尺度合作网络与 Team Atlas 超图星图**：`f4dcc51`、`c2cdbfe`、`54aa939`、`a98cf96`、`1d76897`（上线迁移 `0011`、`0012`：`coauthor_team_atlas` / `coauthor_teams` / `coauthor_team_members`，提供 `GET /collaboration/overview`、`GET /collaboration/scholars/{scholar_id}`、`POST /collaboration/path-direct`、`GET /collaboration/teams`、`GET /collaboration/teams/{team_id}`、`GET /collaboration/team-edges/{source_team_id}/{target_team_id}/evidence` 及兼容别名 `POST /collaboration/path`）。
  - **Wave 0–3（含 R2/R3）读性能与增量投影架构**：`a4c8ae4`、`bd1b57d`、`33fb4fe`、`c6155ca`、`af12e28`、`cb631a9`、`0824987`、`ef64a44`、`c13932e`（`takedown_ver` 独立版本分离、600s 版本化无锁统计缓存、无锁 `Bytes` 团队星图缓存实测 3.5k RPS、`contributions` 自连接替代边证据扫描 P0-4、大论文隔离表 `coauthor_large_paper_authors`、`rebuild_stats_partitioned.sql` 分区增量重建、`STATS_COALESCE_MS` 下架抢占合并、大机构尾优先 `<80ms` 与内存 `overview_seeds`）。
  - **双模式发现首页与多维关键词趋势洞察**：`fdae130`（迁移 `0020` 新增 `stat_keyword_org_yearly`、`stat_keyword_topic_yearly`、`stat_keyword_dimension_totals`；上线 `GET /public/home-overview` 与 `POST /statistics/keyword-insights`）。
- **模块规范 ID 统一**：OpenAPI 3.0.0 与 `operation-routing.json` 统一收口为 `07-stats-coauthor`（修复原 `07-stats-collaboration` 拼写分裂）。
- **2026-12-26 隔离库实测结果（`05-real-test-and-coverage.txt` / `05b-per-crate-coverage.txt`）**：
  - `cargo test --workspace` 中 `share-mod-stats` 默认测试 **78 passed / 0 failed / 0 ignored**（`lib` 44 + `collaboration_http` 1 + `collaboration_path` 6 + `query_regressions` 27）。
  - `cargo llvm-cov` 默认测试实测行覆盖率：**93.51%**（5,200 / 5,561 行，区域覆盖率 90.12%，函数覆盖率 90.31%；其中 `lib.rs` **100.00%**、`team_clustering.rs` **99.10%**、`collaboration.rs` **98.10%**、`keyword_insights.rs` **97.01%**、`projector.rs` **93.77%**、`statistics.rs` **93.70%**、`collaboration_store.rs` **93.36%**、`collaboration_http.rs` **92.91%**、`team_atlas.rs` **88.32%**），**达标 ≥80% 且超过 90%**。

## 2026-12-29 · 统计查询缓存/预聚合抗普通写入击穿与分区重算防雪崩（DI21 / AC33 / ADR11）

- **线上问题根因**：批量入库含 `object_version > 1` 更新成果时，`batch_events.rs` 未写入 `before_statistical_year`，导致 `projector.rs` 对每 5,000 条积压批次重复触发 560 万行全量统计重建（单轮 ~340s）；同时 `statistics.rs::generation()` 与 `statistics.sql` 将普通 `priority = 10` 待消费事件视同阻塞，且 `updated_at > cutoff_at` 关联子查询触发 44 万行 `achievements` 全表 Seq Scan，导致 `/api/v1/statistics/query` 缓存与预聚合双失效（实测 6.1s–25.3s）。
- **修复内容**：
  - `statistics.rs` / `statistics.sql`：仅对未完成 `priority = 1` 硬下架投递（走 `ix_outbox_events_hard_takedown × ix_outbox_deliveries_stats_unfinished` 索引合并）失效缓存与预聚合；普通 `priority = 10` 异步写入由下一版汇总吸收；绕过 Outbox 的裸 SQL 改表探针改为 `ORDER BY updated_at DESC LIMIT 1` 走 `ix_achievements_published_type_updated` 索引。
  - `ingest.rs` / `batch_events.rs`：更新成果发布 `ACHIEVEMENT_UPSERTED` 时携带 `before_statistical_year`。
  - `projector.rs`：`ACHIEVEMENT_UPSERTED` 不再直接强制全量重建，改由按 `(data_scope, achievement_type, stat_year)` 逐分区核对 `year_total` 与 `covered_count` 的 `has_drift` 校验兜底（无漂移走分区重算，跨年迁出漂移自动回退全量重算）。
- **新增测试**：`projector::tests::achievement_upsert_stays_partitioned_while_lineage_and_dimension_events_stay_full`、`query_regressions::normal_achievement_upsert_pending_keeps_statistics_on_summaries_and_partitioned_rebuild`、更新 `batch_events_tests::each_public_version_uses_its_own_year_and_minimal_payload`。

## 2026-12-29 · 团队超图三档预计算、覆盖索引与多维统计/热词交叉筛选加速（Wave 4 / ADR11）

- **改动范围**：[`0024_public_perf_indexes.sql`](../../../../infra/postgres/migrations/0024_public_perf_indexes.sql)、[`team_atlas.rs`](../../../../backend/crates/share-mod-stats/src/team_atlas.rs)、[`team_clustering.rs`](../../../../backend/crates/share-mod-stats/src/team_clustering.rs)、[`collaboration_http.rs`](../../../../backend/crates/share-mod-stats/src/collaboration_http.rs)、[`collaboration_store.rs`](../../../../backend/crates/share-mod-stats/src/collaboration_store.rs)、[`collaboration.rs`](../../../../backend/crates/share-mod-stats/src/collaboration.rs)、[`local_visibility.sql`](../../../../backend/crates/share-mod-stats/src/local_visibility.sql)、[`keyword_filtered_ids.sql`](../../../../backend/crates/share-mod-stats/src/keyword_filtered_ids.sql)、[`keyword_exact.sql`](../../../../backend/crates/share-mod-stats/src/keyword_exact.sql)、[`keyword_insights.rs`](../../../../backend/crates/share-mod-stats/src/keyword_insights.rs)、[`statistics.sql`](../../../../backend/crates/share-mod-stats/src/statistics.sql)、[`home_overview.rs`](../../../../backend/crates/share-mod-stats/src/home_overview.rs)、[`main.rs`](../../../../backend/apps/share-api/src/main.rs)。
- **核心改进**：
  - `0024` 为 `contributions` 新增 `INCLUDE (affiliation_org_id)` 双向覆盖索引，消除 `team_slice.sql` 40,216 次随机回表读盘（`topic` 切片冷查 `20.9 s → 5.7–12.8 s`，`year 2020–2025` 冷查 `43.3 s → 26.7 s`）。
  - `team_atlas.rs` 单次载图同步预计算 `standard`/`coarse`/`fine` 三档共 21 份星图切片，`GET /collaboration/teams` 粗/细粒度由 **60s 503 超时** 降至 **119–197 ms（冷）/ 4.9–8.1 ms（热）**；实时聚类跳过冗余 `compute_overview_seeds`；`teams/:id` 增加 64 项 Bytes LRU 缓存（2 分钟证据安全窗），热查由 `50.7 ms` 降至 `4.5–5.1 ms`。
  - `keyword_insights` 交叉筛选先求 `org ∩ topic` 成果 ID 交集再按主键查询，冷查由 `8,875 ms` 降至 `275–1,168 ms`；`statistics.sql` 跳过机构筛选下非排名查询的冗余机构成员物化并显式 `JOIN filtered_ids`（修正 `= ANY(ARRAY(...))` 退化），`topic_distribution + org` 冷查由 `4,649 ms` 降至 `1,996 ms`。
  - `home_overview.rs` 改为预序列化 Bytes + singleflight 合并并加入启动预热，保持严格 `no-store` 与 `ready == Some(true)` 缓存门槛确保 DI21 立即失效；`DirectSearch` 改为较小前沿优先扩展。
- **验证结果**：`cargo clippy --workspace --all-targets -- -D warnings` 0 告警；含真实 PostgreSQL 的 `query_regressions`（29/29）及全仓 Rust 测试（624+ passed / 0 failed）全绿；独立冷上下文复核（Gemini Helium xhigh）4 项关键修正已落地。
