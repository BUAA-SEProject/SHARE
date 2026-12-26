# SHARE 变更任务包活跃区与归档索引（OpenSpec Changes）

> **当前状态（2026-12-26 / Baseline 3.0 / Architecture 2.0 / `main @ fdae130`）**：首批 11 个基线并行开发任务包（`00-foundation` 至 `10-web-console`）已**全部实现、集成验证并正式归档至 [`archive/`](archive/00-foundation/proposal.md)**，对应的现行 As-Built 规范均已落盘至 [`openspec/specs/`](../specs/README.md)。
>
> **当前活跃变更区无未决任务包**。后续增量需求、跨模块演进或架构变更须在本目录下按 `openspec/changes/<new-change-id>/{proposal.md,design.md,specs/delta.md,tasks.md}` 立项，并在合并验证通过后归档至 `archive/<new-change-id>/` 及更新 `openspec/specs/`。使用规范详见 [`openspec/README.md`](../README.md) 与首轮派发档案 [`openspec/DISPATCH.md`](../DISPATCH.md)。

## 1 首批 11 个归档任务包 ↔ 现行 As-Built 规范对照索引表

| 模块 ID | 首轮波次 | 归档历史任务包（`archive/`） | 现行 As-Built 规范（`specs/`） | 逻辑操作数（HTTP / 内部） | PostgreSQL 独占基表 | 核心代码目录 |
| --- | --- | --- | --- | ---: | ---: | --- |
| `00-foundation` | `wave0` | [`archive/00-foundation/`](archive/00-foundation/proposal.md) | [`specs/00-foundation.md`](../specs/00-foundation.md) | 0（底座） | 4（共享基础表） | `backend/crates/share-{domain,core,storage}/`、`backend/apps/*`、`frontend/src/{api,router,shared}/` |
| `01-auth-sessions` | `wave1` | [`archive/01-auth-sessions/`](archive/01-auth-sessions/proposal.md) | [`specs/01-auth-sessions.md`](../specs/01-auth-sessions.md) | 15（13 HTTP + 2 内部） | 3 | `backend/crates/share-mod-auth/` |
| `02-collection-control` | `wave1` | [`archive/02-collection-control/`](archive/02-collection-control/proposal.md) | [`specs/02-collection-control.md`](../specs/02-collection-control.md) | 12（12 HTTP） | 4 | `backend/crates/share-mod-collection/` |
| `03-etl-pipeline` | `wave1` | [`archive/03-etl-pipeline/`](archive/03-etl-pipeline/proposal.md) | [`specs/03-etl-pipeline.md`](../specs/03-etl-pipeline.md) | 19（19 HTTP） | 25 | `backend/crates/share-mod-etl/` |
| `04-search-projection` | `wave1` | [`archive/04-search-projection/`](archive/04-search-projection/proposal.md) | [`specs/04-search-projection.md`](../specs/04-search-projection.md) | 5（5 HTTP） | 0（OpenSearch 双索引） | `backend/crates/share-mod-search/` |
| `05-portal-claim` | `wave1` | [`archive/05-portal-claim/`](archive/05-portal-claim/proposal.md) | [`specs/05-portal-claim.md`](../specs/05-portal-claim.md) | 20（20 HTTP） | 6 | `backend/crates/share-mod-claim/` |
| `06-governance-taxonomy` | `wave2` | [`archive/06-governance-taxonomy/`](archive/06-governance-taxonomy/proposal.md) | [`specs/06-governance-taxonomy.md`](../specs/06-governance-taxonomy.md) | 44（44 HTTP） | 12 | `backend/crates/share-mod-governance/` |
| `07-stats-coauthor` | `wave1` | [`archive/07-stats-coauthor/`](archive/07-stats-coauthor/proposal.md) | [`specs/07-stats-coauthor.md`](../specs/07-stats-coauthor.md) | 13（13 HTTP） | 13 | `backend/crates/share-mod-stats/` |
| `08-audit-ops` | `wave1` | [`archive/08-audit-ops/`](archive/08-audit-ops/proposal.md) | [`specs/08-audit-ops.md`](../specs/08-audit-ops.md) | 10（9 HTTP + 1 内部） | 2 | `backend/crates/share-mod-ops/`（含 `share-api` `/health`） |
| `09-web-public` | `wave1` | [`archive/09-web-public/`](archive/09-web-public/proposal.md) | [`specs/09-web-public.md`](../specs/09-web-public.md) | 0（5 公开路由） | 0 | `frontend/src/features/public/` |
| `10-web-console` | `wave1` | [`archive/10-web-console/`](archive/10-web-console/proposal.md) | [`specs/10-web-console.md`](../specs/10-web-console.md) | 0（17 活跃路由 + 11 重定向） | 0 | `frontend/src/features/console/` |
| **合计** | — | **11 个归档任务包** | **11 份 As-Built 规范** | **138（135 HTTP + 3 内部）** | **69 张物理基表** | **OpenAPI 3.0.0 / Schema v2.20** |

## 2 后续增量变更立项约定

1. **先读现行规范**：在修改任一既有模块前，必读对应的 [`openspec/specs/<00..10>.md`](../specs/README.md) 与权威基线 [`docs/dev/design-input/`](../../docs/dev/design-input/00-设计输入与阅读顺序.md)。
2. **新变更目录结构**：跨模块或涉及 Schema / OpenAPI 变更的特性，在 `openspec/changes/<new-change-id>/` 创建 `proposal.md`、`design.md`、`specs/delta.md`、`tasks.md`。
3. **契约派生零漂移**：新增 HTTP 操作或迁移须同步更新 `infra/postgres/migrations/0021_*.sql`（严禁改 `0001`）、`docs/dev/design-input/contracts/*.json`，经生成器重生成 `openapi.json` / `operation-routing.json` / `frontend/src/api/generated/schema.d.ts` 后通过 `make check-all`。
4. **验收归档**：PR 合入 `main` 并通过验证后，更新 `openspec/specs/` 对应规格并将 `<new-change-id>/` 移入 `archive/`（同步修正相对链接深度）。
