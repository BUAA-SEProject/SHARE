# As-Built Spec: `07-stats-coauthor` — 分区统计汇总、关键词洞察与多尺度合作网络引擎

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0（ADR05、ADR10、ADR11、ADR13）/ OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/07-stats-coauthor/`](../changes/archive/07-stats-coauthor/proposal.md)
- **对应需求与规则**：`FR12, FR13`；`DI21, DI22, DI23, DI34, DI35`；`AC26–AC29, AC33, AC51, AC58, AC70`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-stats/`（11 个 `src/` 文件：`lib.rs`、`statistics.rs`、`projector.rs`、`collaboration.rs`、`collaboration_store.rs`、`collaboration_http.rs`、`team_atlas.rs`、`team_clustering.rs`、`keyword_hygiene.rs`、`keyword_insights.rs`、`home_overview.rs`；集成测试：`tests/{collaboration_http,collaboration_path,query_regressions}.rs`）。
- **独占 PostgreSQL 表（13 张）**：
  - **多维统计与热词预聚合（8 张）**：`stat_summary_meta`、`stat_org_yearly`、`stat_topic_yearly`、`stat_keyword_yearly`、`stat_yearly_totals`（迁移 `0015`）、`stat_keyword_org_yearly`（迁移 `0020`）、`stat_keyword_topic_yearly`（迁移 `0020`）、`stat_keyword_dimension_totals`（迁移 `0020`）。
  - **合作网络与团队超图（5 张）**：`coauthor_edge_evidences`、`coauthor_large_paper_authors`（迁移 `0007`）、`coauthor_team_atlas`（迁移 `0012`，含迁移 `0015` `core_payload`、迁移 `0018` `overview_seeds`、迁移 `0020` `total_edges`）、`coauthor_team_members`（迁移 `0012`）、`coauthor_teams`（迁移 `0015`）。
  - 另消费 `outbox_consumer_deliveries (consumer_name = 'stats_projector')`。
- **跨模块共享 trait**：不导出 `TxWriter`；对外导出 `has_urgent_takedown_pending`、`rebuild_statistics`、`request_statistics_rebuild`、`refresh_team_atlases` 与 `run_projector_tick` 供 `share-projector` 调度。
- **后台 Worker（由 `apps/share-projector` 托管 2 个协程）**：
  - `run_projector_tick(state)`：消费 `stats_projector` Outbox，配合 `STATS_COALESCE_MS`（默认 30,000ms）批合并窗口与 `has_urgent_takedown_pending` 下架抢占感知，执行分区增量统计重建（支持 `SKIP_COAUTHOR_EDGE_EVIDENCE_WRITES` 开关）。
  - `refresh_team_atlases(state)`：每 `TEAM_ATLAS_INTERVAL_SECS`（默认 900s、首次延迟 2s）周期预计算并刷新 `coauthor_team_atlas` / `coauthor_teams` / `coauthor_team_members` 与 `overview_seeds`。
- **模块 CLI `[[bin]]`**：无。

---

## 2 已实现逻辑操作与 HTTP 路由全表（13 项 = 13 HTTP）

| Operation ID | 暴露方式 | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| `get_statistics` | `http` | `POST /api/v1/statistics/query` | `public` | 否 | 否 | 机构排名、学科领域分布、年度产出趋势与汇总元数据查询（含 600s 版本化无锁缓存与 503 重建保护） |
| `get_keyword_insights` | `http` | `POST /api/v1/statistics/keyword-insights` | `public` | 否 | 否 | 多维（全域/机构/学科）关键词趋势洞察：词形归并清洗、年度补零、同比增速与下钻排行 |
| `get_public_home_overview` | `http` | `GET /api/v1/public/home-overview` | `public` | 否 | 否 | 双模式公开首页导览数据（全库概览指标、热门学科分布与前沿热词 Sparkline） |
| `get_collaboration_overview` | `http` | `GET /api/v1/collaboration/overview` | `public` | 否 | 否 | 合作网络全局概览与推荐核心学者/机构种子（直读 `overview_seeds`） |
| `get_collaboration_teams` | `http` | `GET /api/v1/collaboration/teams` | `public` | 否 | 否 | 团队聚合超图星图（默认全域直出进程内无锁 `Bytes` 缓存，筛选态走三档实时聚类） |
| `get_collaboration_team_detail` | `http` | `GET /api/v1/collaboration/teams/{team_id}` | `public` | 否 | 否 | 团队下钻详情（团队内部成员拓扑、核心骨干与跨团连接摘要） |
| `get_collaboration_team_edge_evidence` | `http` | `GET /api/v1/collaboration/team-edges/{source_team_id}/{target_team_id}/evidence` | `public` | 否 | 否 | 跨团队超边合作论文证据分页下钻 |
| `get_scholar_collaboration` | `http` | `GET /api/v1/collaboration/scholars/{scholar_id}` | `public` | 否 | 否 | 单学者 1.5 跳个人合作 Ego 诱导子图与核心合著者列表 |
| `get_collaboration_graph` | `http` | `POST /api/v1/collaboration/graph` | `public` | 否 | 否 | 按年份/机构/学科筛选构建合作诱导子图与 12 分钟版本化快照 |
| `get_shortest_path` | `http` | `POST /api/v1/collaboration/shortest-path` | `public` | 否 | 否 | 复用快照或实时计算两位学者间最短合作路径与展示子图（上限 200 节点 / 800 边） |
| `find_collaboration_path` | `http` | `POST /api/v1/collaboration/path` | `public` | 否 | 否 | 与 `get_shortest_path` 共用同一处理器 `shortest_path` 的路径别名接口 |
| `find_direct_collaboration_path` | `http` | `POST /api/v1/collaboration/path-direct` | `public` | 否 | 否 | 轻量无快照直连路径查询（顶层筛选字段，`max_hops` 1..6 默认 4，直接返回节点与证据边） |
| `get_edge_evidence` | `http` | `GET /api/v1/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence` | `public` | 否 | 否 | 两位学者间合作边逐篇论文证据列表（严格过滤非公开成果） |

---

## 3 集成后新增核心演进能力

1. **团队聚合超图星图与三档实时聚类（ADR10 / DI34）**：
   - `team_atlas.rs` + `team_clustering.rs` 实现“离线预计算星图（`coauthor_team_atlas` / `coauthor_teams` / `coauthor_team_members`）+ 筛选条件下三档粒度实时聚类”双引擎，实现“星图超节点 → 团队成员子图 → 跨团/学者级论文证据”三级下钻；
   - 默认全域星图以进程内无锁 `Bytes` 缓存直接响应（配合 `share-api` 启动预热，支撑千级 RPS 低延迟返回）。
2. **双模式发现首页与多维关键词洞察引擎（ADR13 / DI35 / AC70）**：
   - `home_overview.rs` 驱动公开首页无检索词时的导览视图；
   - `keyword_hygiene.rs` + `keyword_insights.rs` 基于迁移 `0020` 新增的 `stat_keyword_org_yearly`、`stat_keyword_topic_yearly`、`stat_keyword_dimension_totals`，执行停用词过滤、中英词形归一化合并、缺年补零、精确年度独立分母与同比增速计算。
3. **Wave 0–3 高并发统计与合著性能体系（ADR11）**：
   - **`takedown_ver` 分离与 600s 版本化统计缓存**：下架事件变更单调可见性版本号立即击穿旧缓存，普通读取全走内存无锁快路径；
   - **分区增量统计重建与下架抢占合并**：仅重算受影响 `(data_scope, year)` 分区而非全表扫库；`STATS_COALESCE_MS` 批合并期间遇 `priority = 1` 下架事件立即打断等待优先落盘；
   - **大论文作者隔离与 P0-4 自连接优化**：`coauthor_large_paper_authors` 隔离超多作者论文，避免 `O(k²)` 合著边爆炸。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 统计口径严格排除 `hidden`、`merged`、`split`、`rejected` 与 `pending_review` 成果，且 `real` 与 `simulated` 数据范围绝不混算；
  - 任何边证据、团队成员、最短路径节点返回前均核验当前公开可见性；下架成果/学者后不再出现在路径与边证据中；
  - `find_direct_collaboration_path` 强制校验 `max_hops ∈ [1, 6]`；`shortest_path` 复用快照须匹配归一化筛选条件且在 12 分钟 TTL 内，超过 200 节点时显式设置 `graph_omitted = true`。
- **实测测试与覆盖率依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-stats`：**78 passed, 0 failed, 0 ignored**（`lib` 单测 44 passed、`tests/collaboration_http.rs` 1 passed、`tests/collaboration_path.rs` 6 passed、`tests/query_regressions.rs` 27 passed）。
  - `cargo llvm-cov` 实测行覆盖率：**93.58%**（5,204/5,561，全工作区 run；核心三模块 run 为 **93.51%**），其中 `lib.rs` **100.00%**、`team_clustering.rs` **99.10%**、`collaboration.rs` **98.10%**、`keyword_insights.rs` **97.01%**、`projector.rs` **93.77%**、`statistics.rs` **93.70%**、`collaboration_store.rs` **93.36%**、`collaboration_http.rs` **92.91%**、`team_atlas.rs` **88.32%**、`home_overview.rs` **81.12%**，远超课程 ≥80% 核心模块覆盖率门槛。
  - `share-projector --once` 冒烟退出码 0；`cargo clippy --workspace --all-targets -- -D warnings` 0 告警。
