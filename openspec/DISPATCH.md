# SHARE 首轮 10 人并行开发派发档案（已归档）

> **档案状态（2026-12-26 / 收口基准 `main @ fdae130`）**：首轮并行开发全部 11 个模块（`00-foundation` 及 `01`–`10`）均已完成编码、合入 `main`、通过工作区 Clippy/测试/前端构建门禁并上线生产站点 `https://share.ubaa.top`（~9.3 万真实学术成果）。
>
> 原活跃任务包已正式归档至 `openspec/changes/archive/<00..10>/`，最新现行规格统一以 [`openspec/specs/`](specs/README.md)（Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0 / Schema v2.20）为准；后续增量特性请在 [`openspec/changes/`](changes/README.md) 下按 `<new-change-id>/` 新建立项包。

---

## 一、首轮 10 人并行认领与归档交付总表

| 序号 | 模块 ID | 归档历史提案（`archive/`） | 现行 As-Built 规格（`specs/`） | 历史分支名 | 独占目录 | 归档交付要点（Baseline 3.0） | 首轮负责人 | 状态 |
| ---: | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `00-foundation` | [`archive/00-foundation`](changes/archive/00-foundation/proposal.md) | [`specs/00-foundation.md`](specs/00-foundation.md) | `main` | `share-{domain,core,storage}`、`apps/*`、`frontend/src/{api,router,shared}` | 20 份迁移（69 表）、7 个 `TxServices`、Outbox 字典、双池与 6 协程、`run_housekeeping_tick` | 底座组 | **已归档** |
| 1 | `01-auth-sessions` | [`archive/01-auth-sessions`](changes/archive/01-auth-sessions/proposal.md) | [`specs/01-auth-sessions.md`](specs/01-auth-sessions.md) | `feat/01-auth-sessions` | `backend/crates/share-mod-auth/` | 15 操作（含后台 `set_account_role`）、5 会话淘汰、双时限、唯一 `/capabilities`、2 个 CLI（106 passed） | 张鹤严 | **已归档** |
| 2 | `02-collection-control` | [`archive/02-collection-control`](changes/archive/02-collection-control/proposal.md) | [`specs/02-collection-control.md`](specs/02-collection-control.md) | `feat/02-collection-control` | `backend/crates/share-mod-collection/` | 12 操作（含 `get_source`/`get_collection_task_records`/`estimated_total`）、2 个 `TxWriter`、`enqueue-dataset` CLI | 张家禾 | **已归档** |
| 3 | `03-etl-pipeline` | [`archive/03-etl-pipeline`](changes/archive/03-etl-pipeline/proposal.md) | [`specs/03-etl-pipeline.md`](specs/03-etl-pipeline.md) | `feat/03-etl-pipeline` | `backend/crates/share-mod-etl/` | 19 操作（含 AI 自主可逆消歧治理 v4/v5 9 端点）、多源适配、`kw-v2` 术语补提、4 个 CLI | 范韶博 | **已归档** |
| 4 | `04-search-projection` | [`archive/04-search-projection`](changes/archive/04-search-projection/proposal.md) | [`specs/04-search-projection.md`](specs/04-search-projection.md) | `feat/04-search-projection` | `backend/crates/share-mod-search/` | 5 操作、OpenSearch `*_v2` 双索引、精准置顶加权 BM25、滚动 PIT 池、逐页可见性核对（覆盖率 94.41%） | 唐鸣远 | **已归档** |
| 5 | `05-portal-claim` | [`archive/05-portal-claim`](changes/archive/05-portal-claim/proposal.md) | [`specs/05-portal-claim.md`](specs/05-portal-claim.md) | `feat/05-portal-claim` | `backend/crates/share-mod-claim/` | 20 操作（含门户快照与绑定状态）、7 态认领、ORCID 302、100 并发唯一绑定、归属争议、`claim_maintenance` | 邢宇杰 | **已归档** |
| 6 | `06-governance-taxonomy` | [`archive/06-governance-taxonomy`](changes/archive/06-governance-taxonomy/proposal.md) | [`specs/06-governance-taxonomy.md`](specs/06-governance-taxonomy.md) | `feat/06-governance-taxonomy` | `backend/crates/share-mod-governance/` | 44 操作、机构层级、分类重分类、补录更正、合并拆分、字段覆盖、DI32 隐私异议（覆盖率 76.24%） | 李沐衡 | **已归档** |
| 7 | `07-stats-coauthor` | [`archive/07-stats-coauthor`](changes/archive/07-stats-coauthor/proposal.md) | [`specs/07-stats-coauthor.md`](specs/07-stats-coauthor.md) | `feat/07-stats-coauthor` | `backend/crates/share-mod-stats/` | 13 操作、分区统计缓存、多维热词洞察、首页概览、Team Atlas 超图星图与三档聚类（覆盖率 93.58%） | 刘绪跃 | **已归档** |
| 8 | `08-audit-ops` | [`archive/08-audit-ops`](changes/archive/08-audit-ops/proposal.md) | [`specs/08-audit-ops.md`](specs/08-audit-ops.md) | `feat/08-audit-ops` | `backend/crates/share-mod-ops/` | 10 操作（含 `/health`、统一收件箱、运行总览与 `generate_benchmark_dataset`）、审计查询、站内通知、死信重发、`gen-dataset` CLI | 胡昱纬 | **已归档** |
| 9 | `09-web-public` | [`archive/09-web-public`](changes/archive/09-web-public/proposal.md) | [`specs/09-web-public.md`](specs/09-web-public.md) | `feat/09-web-public` | `frontend/src/features/public/` | 5 条公开路由、双模式发现首页、ECharts 热词洞察、Sigma v3 WebGL + WebWorker 合作超图 | 李子恒 | **已归档** |
| 10 | `10-web-console` | [`archive/10-web-console`](changes/archive/10-web-console/proposal.md) | [`specs/10-web-console.md`](specs/10-web-console.md) | `feat/10-web-console` | `frontend/src/features/console/` | 11 条工作台路由 + 6 条活跃管理路由（4 大工作区 + AI 治理 v5 台 + 疑似署名自确认）+ 11 条重定向 | 孔祥超凡 | **已归档** |

---

## 二、首轮里程碑收口摘要

- **M1（核心闭环与合作网络连通）**：已完成。`share-api`、`share-collector`、`share-projector` 与前后端全链路打通，验证了采集→ETL→OpenSearch 检索→合作网络最短路径→下架不可见闭环。
- **M2（完整治理、演示实库与核心覆盖率）**：已完成。全量合入 10 个业务模块与 10,396 条演示库闭环，并进一步演进至海淀 **~9.3 万真实学术成果**生产上线；`share-mod-search`（94.41%）、`share-mod-stats`（93.58%）、`share-storage`（91.36%）与 `share-mod-etl` 核心解析子模块（80%–100%）已留存真实 `cargo llvm-cov` 报告，Agentic 证据汇总见 [`docs/dev/agentic/README.md`](../docs/dev/agentic/README.md)。
- **M3（生产部署与后续验收追踪）**：已上线生产环境 `https://share.ubaa.top`（Nginx + `systemd` 原生 Rust 二进制 + Docker 数据层 + GitHub Actions 原子发布），并建设了 `scripts/bench/` 完整读混合/并发过载压测套件；百万级 30 分钟稳态压测与公网 ORCID 实证等未执行项在 [`docs/dev/design-input/contracts/acceptance.json`](../docs/dev/design-input/contracts/acceptance.json) 中如实标注，不以归档替代未执行验收。

---

## 三、后续增量变更快速提示词模板（后归档时代）

```text
请作为 SHARE 项目的增量开发工程师，开展新变更 `openspec/changes/<new-change-id>/`。
1. 先阅读根目录 `AGENTS.md`、受影响模块的现行规格 `openspec/specs/<00..10>.md` 与权威契约 `docs/dev/contracts/openapi.json`。
2. 如涉及数据库结构变更，仅新增幂等迁移 `infra/postgres/migrations/0021_*.sql`（严禁改 `0001_initial_schema.sql`）；如涉及接口变更，同步更新 `docs/dev/design-input/contracts/*.json` 并通过 `scripts/generate_unified_openapi.py` 与 `frontend` `npm run gen:api` 生成契约，严禁手改生成物。
3. 严禁读取、打印或提交 `.env` 或任何密钥凭据。提交前运行对应模块测试、`cargo clippy --workspace --all-targets -- -D warnings`、`cd frontend && npm run type-check && npm run build` 与 `make check-all`。
```
