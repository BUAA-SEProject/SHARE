# As-Built Spec: `04-search-projection` — OpenSearch 双索引投影、加权检索与逐页可见性核对

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0（ADR03、ADR07、ADR11）/ OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/04-search-projection/`](../changes/archive/04-search-projection/proposal.md)
- **对应需求与规则**：`FR06, FR07, FR08`；`DI10, DI11, DI20, DI21`；`AC09, AC11, AC13, AC43, AC46, AC52`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-search/`（16 个 `src/` 文件：`lib.rs`、`handlers.rs`、`service.rs`、`query.rs`、`rank.rs`、`cursor.rs`、`visibility.rs`、`policy.rs`、`text.rs`、`response.rs`、`ports.rs`、`pg_authority.rs`、`opensearch_index.rs`、`projector.rs`、`error.rs`、`mock.rs`）。
- **独占数据存储**：
  - PostgreSQL 基表：0 张（仅消费 `outbox_consumer_deliveries (consumer_name = 'search_projector')`，并以只读方式逐页核对 `achievements`、`scholars`、`organizations`、`organization_relations` 等权威库状态）。
  - OpenSearch 2.18 双索引：`share_works`（成果索引，生产采用 `share_works_v2` 别名切换）、`share_scholars`（学者索引，生产采用 `share_scholars_v2` 别名切换）。
- **跨模块共享 trait**：不导出 `TxWriter`；通过 `SearchServices::from_app_state(&state)` 与 `router_with_services(search)` 挂载到 `share-api`。
- **后台 Worker**：`run_projector_tick(state: &AppState)` 由 `apps/share-projector` 独立协程循环调用，优先消费 `priority = 1` 下架/合并/拆分事件再消费普通变更事件。
- **模块 CLI `[[bin]]`**：无（生产重建索引使用运维脚本 `scripts/deploy/reindex_opensearch_v2.sh`）。

---

## 2 已实现逻辑操作与 HTTP 路由全表（5 项 = 5 HTTP）

| Operation ID | 暴露方式 | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | HTTP 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| `search_achievements` | `http` | `POST /api/v1/search/achievements` | `public` | 否 | 否 | 四类学术成果全文/分面检索（精准置顶 + 加权 BM25 + PIT 游标 + 逐页权威库可见性核对） |
| `search_scholars` | `http` | `POST /api/v1/search/scholars` | `public` | 否 | 否 | 学者姓名/机构/主题/ORCID 检索（支持中英别名、机构层级展开与逐页可见性核对） |
| `get_achievement` | `http` | `GET /api/v1/achievements/{achievement_id}` | `public` | 否 | 否 | 四类成果详情查询（支持 `merged`/`split` 规范跳转提示，`hidden`/`rejected` 严格不可见） |
| `get_scholar` | `http` | `GET /api/v1/scholars/{scholar_id}` | `public` | 否 | 否 | 学者主页权威详情查询（含认领状态、机构归属、自定义主题与 `merged` 跳转提示） |
| `list_scholar_achievements` | `http` | `POST /api/v1/scholars/{scholar_id}/achievements/search` | `public` | 否 | 否 | 学者主页成果列表检索（支持门户置顶排序 `ordered_achievement_ids` 与类型/年份筛选） |

---

## 3 集成后新增核心演进能力

1. **Wave 0–3 高并发读链路优化（ADR11）**：
   - **滚动 PIT 池与 128 连接复用**（`opensearch_index.rs`）：引入可配置 `SHARE_SEARCH_PIT_CACHE_SECS`（默认 10s）的 Point-In-Time 游标池，避免高并发首页/翻页频繁创建和销毁 OpenSearch PIT，显著压低检索 P95 延迟；
   - **OpenSearch `*_v2` 双分片瘦身索引**（`scripts/deploy/reindex_opensearch_v2.sh`）：2 分片 + `refresh_interval=5s` + `translog.durability=async`，并从 `share_scholars` 文档剔除冗余 `confirmed_works[].organization_ids`，支持零停机 alias 切换；
   - **4 路并发流式 Bulk 投影**：`projector.rs` 批量消费 Outbox 并支持百万级成果高速重建索引。
2. **机构层级关系展开（配合迁移 `0007` `organization_relations`）**：检索与详情展示支持高校与下属学院/实验室的层级关系解析，按母机构筛选可准确命中下属单位成果与学者。
3. **全场景逐页可见性防泄漏**：检索命中结果在返回前端前均经 `pg_authority.rs` + `visibility.rs` 按 PostgreSQL 权威库实时核验 `publication_status = 'published'`，即使 OpenSearch 投影存在毫秒级延迟也不会泄漏刚下架/隐藏的成果或学者。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 检索排序严格遵循 ADR07：DOI / 申请号 / 项目编号 / ORCID 等精确标识命中置顶，全文相关性采用字段加权 BM25，支持按年份/相关度/引用等稳定次级排序键与 `search_after` PIT 游标防重复漏页；
  - 任何 `hidden`、`rejected` 或未发布状态的成果/学者严禁出现在公开搜索、详情或学者成果列表中；`merged` / `split` 状态返回明确规范替换标识（`replacement_id` / `replacement_ids`）；
  - 数据范围严格隔离：`data_scope = 'real'` 永不混入 `simulated` 基准记录；
  - `priority = 1` 下架事件在投影队列中始终抢占普通 `priority = 10` 更新事件。
- **实测测试与覆盖率依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-search`：**81 passed, 0 failed, 0 ignored**。
  - `cargo llvm-cov` 实测行覆盖率：**94.41%**（4,749/5,030，全工作区 run；核心三模块 run 为 **94.21%**），其中 `visibility.rs` **100.00%**、`policy.rs` **100.00%**、`error.rs` **100.00%**、`lib.rs` **99.43%**、`text.rs` **97.18%**、`opensearch_index.rs` **96.91%**、`projector.rs` **96.41%**、`query.rs` **93.58%**、`rank.rs` **93.49%**、`cursor.rs` **92.89%**、`pg_authority.rs` **91.76%**，远超课程 ≥80% 核心模块覆盖率要求。
  - `share-projector --once` 冒烟退出码 0；`cargo clippy --workspace --all-targets -- -D warnings` 0 告警。
