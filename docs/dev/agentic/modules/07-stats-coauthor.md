# Agentic Coding 模块证据记录：`07-stats-coauthor`

- **对应任务包**：[`openspec/changes/07-stats-coauthor/`](../../../../openspec/changes/07-stats-coauthor/proposal.md)
- **负责人**：`xuyue-git`
- **开发分支**：`feat/07-stats-coauthor`

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | 行覆盖率（`cargo llvm-cov` / 前端构建） | 状态 |
| --- | --- | --- | --- | --- |
| `get_shortest_path` 的计算层，DI23 / AC28 / AC29 | `share-mod-stats/src/collaboration.rs`，`CollaborationGraph::new` 和 `shortest_path` | `share-mod-stats/tests/collaboration_path.rs` | 待实测 | 6 项图计算测试通过，含 UUID 决胜、范围过滤、零跳、长路径及规模边界。 |
| `get_shortest_path` 和 `get_edge_evidence`，DI21 / DI23 | `collaboration_http.rs`、`collaboration_store.rs`、`load_collaboration.sql`、`edge_evidence.sql` | `share-mod-stats/tests/collaboration_http.rs` | 待实测 | PostgreSQL 17.12 的测试库中，确认两跳路径、逐边分页、游标签名和参数绑定、机构诱导子图、下架后原版本逐篇核对，以及 250 节点完整路径与展示图省略。 |
| `get_collaboration_graph`，DI23 / AC29 | `collaboration_http.rs` | `share-mod-stats/tests/collaboration_http.rs` | 待实测 | 验证了子图计数、展示排序及从子图版本继续查询路径。 |
| `get_statistics` 和统计投影，DI21 / DI22 / AC26 / AC27 / AC33 / AC51 / AC58 | `statistics.rs`、`statistics.sql`、`projector.rs`、`rebuild_projection.sql` | `share-mod-stats/tests/collaboration_http.rs` | 待实测 | PostgreSQL 17.12 合成数据验证了排名并列和截断、父领域去重、热词覆盖率、旧机构 ID 合并计数，以及下架后按范围返回 503 和投影更新后恢复。 |

第一批运行了 `cargo test --locked --offline -p share-mod-stats`，共 7 项通过，其中 1 项为原有模块测试。

2026-12-03 第二批使用应用路由与 PostgreSQL 17.12 运行 `cargo test --locked --offline -p share-mod-stats --test collaboration_http -- --ignored`。合著投影由测试夹具写入，项目正式数据与后台投影联调待验，完整 AC28 / AC29 仍为 `not_executed`。路径版本在 API 进程内保留十分钟，API 重启后客户端需重新查询以取得版本。

2026-12-15 补齐四个公开接口并接入投影刷新。后台按数据范围在事务内刷新机构、领域、热词和合著投影，并在 `stat_summary_meta` 记录处理过的事件版本。冻结的共享存储缺少投递确认接口，统一 Outbox 的投递状态仍待对接。课程正式数据、端到端验收和百万成果压力测试待执行。

用 `cargo llvm-cov --locked --offline -p share-mod-stats --summary-only --fail-under-lines 80 -- --include-ignored` 运行 10 项模块测试，含 PostgreSQL 17.12 的专用集成测试。模块 Rust 行覆盖率为 **93.39%**，其中统计请求实现为 **93.53%**，图计算为 **96.25%**。另以 `share-projector --once` 验证空库可初始化三种数据范围的投影版本。

全仓 Clippy 通过。由于本地检出采用稀疏目录，从同一上游提交恢复门禁依赖的文件并叠加本模块改动后，`make check-all` 的文档、契约和后端测试三项全部通过。

2026-12-17 接入共享 `share-storage` 确认接口。`projector.rs` 在同一事务提交投影版本和 `stats_projector` 的投递状态。`collaboration_http.rs` 在 PostgreSQL 17.12 合成数据测试中验证确认失败时回滚投影、重试成功后记录处理时间、同一事件的搜索投递继续待处理、重复轮询返回零，并验证已有本地回执的投递补确认后保留原投影版本。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | 为第 7 项实现 `src/collaboration.rs` | 构造有界无向诱导子图，按 UUID 升序遍历并保留完整路径 | 图计算以仓储层已核对的节点和边为输入。 |
| 代码续写与补全 | 在路径算法上接入 PostgreSQL 和两条 HTTP 路由 | 提供可展示的最短路径、同版本边证据及分页 | 尚需连接后台投影与课程正式数据完成验收。 |
| 代码解释与依赖梳理 | 对照 DI23、OpenAPI 与冻结底座拆分 `tasks.md` | 复用 `ScholarId` 与 `AppError`，把图计算、数据库查询与响应组装分为可测试的子项 | 接口和跨模块联调仍须对照契约验证。 |
| 单元测试与集成测试生成 | 实现前添加 Rust 图测试和端到端接口夹具 | 先观测路由返回 404，接入后以 PostgreSQL 17.12 验证路径和证据 | 完整 AC 仍需在正式数据和后台投影上验证。 |
| 调试与缺陷修复 | 在 PostgreSQL 17.12 上复测统计查询和投影 | 修复测试领域夹具的列名歧义，建立投影后验证下架分片恢复 | 合成数据测试未验证生产规模下的重建时延。 |

## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-07-01 | 开始实现已确认的第 7 项 | v1.0 | Codex | 完成合作路径计算的第一批本地实现和测试。 |
| P-07-02 | 继续第二批数据库和接口开发 | v1.0 | Codex | 接好路径与证据接口，并在隔离的 PostgreSQL 17.12 通过合成数据集成测试。 |
| P-07-03 | 实现第 7 项剩余接口和投影 | v1.0 | Codex | 完成子图、统计及已发布数据的投影，并验证下架与机构合并用例。 |
| P-07-04 | 接入统计投递确认并在本地测试 | v1.0 | Codex | 通过数据库约束模拟确认失败，验证事务回滚、重试及旧回执补确认。 |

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

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **AI 审查发现项**：DI23 的规模限制以过滤后、去重后的无向图为准。两端同属过滤图但不连通时返回无路径，端点被过滤时返回 `ENDPOINT_OUTSIDE_SCOPE`。两种情况均已纳入本批测试。
- **人工审查额外发现项（AI 漏检）**：待代码评审后据实记录。
- **关键 AI→人工修正案例**：待模块评审后记录人工修正及复测结果。
