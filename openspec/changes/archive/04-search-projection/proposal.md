# Change Proposal: `04-search-projection` — OpenSearch 检索投影、精准置顶加权 BM25、PIT 分页与逐页可见性核对

- **所属波次**：`wave1`
- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../../docs/dev/contracts/operation-routing.json)）
- **涉及需求与规则**：FR：`FR06, FR07, FR08`；DI：`DI10, DI11, DI20, DI21`
- **涉及验收场景**：`AC09, AC11, AC13, AC43, AC46, AC52`（当前全部 `not_executed`）

## 1 独占代码与数据库写入白名单（严禁越界）

**允许修改的目录 / 文件**：
- `backend/crates/share-mod-search/`
- `docs/dev/agentic/modules/04-search-projection.md`
- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）

**允许写入的数据存储对象**：
- `outbox_consumer_deliveries (search_projector)`
- `OpenSearch: share_works, share_scholars`
- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过

**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：
- 对 PostgreSQL 权威业务表严格只读；消费 `outbox_events` 时仅更新 `consumer_name = search_projector` 的投递行。
- 实现已预接至 `apps/share-projector` 的 `run_projector_tick(state: &AppState)`（支持 `cargo run -p share-projector -- --once` 验收）。

**禁止修改清单**：
- 禁止写 PostgreSQL 业务权威表
- backend/crates/share-core/
- backend/apps/

## 2 负责的逻辑操作清单

| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |
| --- | --- | --- | --- | --- | --- |
| `search_achievements` | `wave1` | `http` | `POST /api/v1/search/achievements` | `public` | `no` |
| `search_scholars` | `wave1` | `http` | `POST /api/v1/search/scholars` | `public` | `no` |
| `get_achievement` | `wave1` | `http` | `GET /api/v1/achievements/{achievement_id}` | `public` | `no` |
| `get_scholar` | `wave1` | `http` | `GET /api/v1/scholars/{scholar_id}` | `public` | `no` |
| `list_scholar_achievements` | `wave1` | `http` | `POST /api/v1/scholars/{scholar_id}/achievements/search` | `public` | `no` |
