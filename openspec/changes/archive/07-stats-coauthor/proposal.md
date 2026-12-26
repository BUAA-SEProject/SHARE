# Change Proposal: `07-stats-coauthor` — 统计汇总与交互式合作网络最短路径（波次 1 必交创新）

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR12, FR13`；DI：`DI21, DI22, DI23`
- **涉及验收场景**：`AC26, AC27, AC28, AC29, AC33, AC51, AC58`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-stats/`
- `docs/dev/agentic/modules/07-stats-coauthor.md`
- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）

**允许写入的数据存储对象**：
- `stat_summary_meta`
- `stat_org_yearly`
- `stat_topic_yearly`
- `stat_keyword_yearly`
- `coauthor_edge_evidences`
- `outbox_consumer_deliveries (stats_projector)`
- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 对业务权威表严格只读；消费 `outbox_events` 时仅更新 `consumer_name = stats_projector` 的投递行。
- 实现已预接至 `apps/share-projector` 的 `run_projector_tick(state: &AppState)`（支持 `cargo run -p share-projector -- --once` 验收）。

**禁止修改清单**：
- 禁止写 PostgreSQL 业务权威表
- backend/crates/share-core/
- backend/apps/

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `get_statistics` | `wave1` | `http` | `POST /api/v1/statistics/query` | `public` | `no` |
| `get_collaboration_graph` | `wave1` | `http` | `POST /api/v1/collaboration/graph` | `public` | `no` |
| `get_shortest_path` | `wave1` | `http` | `POST /api/v1/collaboration/shortest-path` | `public` | `no` |
| `get_edge_evidence` | `wave1` | `http` | `GET /api/v1/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence` | `public` | `no` |
