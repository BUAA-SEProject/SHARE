# SHARE 现行规格索引（As-Built Specs · Baseline 3.0）

本目录保存 SHARE 系统**已实现、经自动化测试/构建验证并合入 `main @ fdae130`** 的全套 As-Built 模块规格（共 11 份，覆盖全部 **138 项逻辑操作 = 135 HTTP + 3 `internal_only`**、**20 份 PostgreSQL 迁移 / 69 张物理基表**、**8 个后端模块 CLI** 与 **22 条活跃 Vue 3 路由**）。

- 需求与业务规则权威来源：[`docs/dev/design-input/`](../../docs/dev/design-input/00-设计输入与阅读顺序.md)（Baseline 3.0，`DI01`–`DI36`、`AC01`–`AC71`）
- 系统架构与决策记录：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../docs/dev/architecture/02-系统架构设计说明书.md)（Architecture 2.0，`ADR01`–`ADR13`）
- 统一 HTTP 接口契约：[`docs/dev/contracts/openapi.json`](../../docs/dev/contracts/openapi.json)（OpenAPI 3.1.0 / `v3.0.0`）
- 活跃变更区与历史归档：[`openspec/changes/`](../changes/README.md)

## 现行模块规格全表（`00`–`10`）

| 规格文档 | 模块职责摘要 | 操作数 | 独占基表 | 实测验证摘要（2026-12-26） |
| --- | --- | ---: | ---: | --- |
| [`00-foundation.md`](00-foundation.md) | 公共底座、`0001`–`0020` 迁移、7 个 `TxServices`、Outbox 字典、双池与 6 协程、`run_housekeeping_tick` | 0 | 4（共享基础表） | 69 表迁移 + `verify_schema_v2` 通过；`share-storage` 覆盖率 **91.36%**；底座全绿 |
| [`01-auth-sessions.md`](01-auth-sessions.md) | 注册/激活/登录/5 会话串行淘汰/双时限/限流/唯一 `/capabilities`/双轨角色管理 + 2 CLI | 15（13 HTTP + 2 内部） | 3 | `cargo test` **106 passed / 0 failed** |
| [`02-collection-control.md`](02-collection-control.md) | 多源登记/S3 私有桶上传与 30m 预检/任务租约与 `estimated_total`/2 `TxWriter` + `enqueue-dataset` CLI | 12（12 HTTP） | 4 | `cargo test` **12 passed / 4 DB-ignored**；`share-collector --once` 通过 |
| [`03-etl-pipeline.md`](03-etl-pipeline.md) | 四类多源清洗入库/AI 自主可逆消歧治理 v4/v5/门户疑似建议/`kw-v2` 术语补提 + 4 CLI | 19（19 HTTP） | 25 | `cargo test` **216 passed / 141 DB&AI-ignored**；核心解析文件覆盖率 **80%–100%** |
| [`04-search-projection.md`](04-search-projection.md) | OpenSearch `*_v2` 双索引投影/精准置顶加权 BM25/滚动 PIT 池/逐页可见性核对 | 5（5 HTTP） | 0（OS 双索引） | `cargo test` **81 passed**；行覆盖率 **94.41%** |
| [`05-portal-claim.md`](05-portal-claim.md) | 门户快照维护/7 态认领闭环/ORCID 302/100 并发唯一绑定/归属争议/`claim_maintenance` | 20（20 HTTP） | 6 | `cargo test` **12 passed / 23 DB-ignored**；`share-projector --once` 通过 |
| [`06-governance-taxonomy.md`](06-governance-taxonomy.md) | 机构层级/分类重分类/补录更正/复核队列/合并拆分/字段覆盖/DI32 隐私异议 | 44（44 HTTP） | 12 | `cargo test` **52 passed / 3 ignored**；行覆盖率 **76.24%** |
| [`07-stats-coauthor.md`](07-stats-coauthor.md) | 分区统计缓存/多维热词洞察/首页概览/团队超图星图（Team Atlas）与三档聚类/最短路径 | 13（13 HTTP） | 13 | `cargo test` **78 passed**；行覆盖率 **93.58%** |
| [`08-audit-ops.md`](08-audit-ops.md) | 健康探针 `/health`/审计只读查询/统一审批收件箱/站内通知/Mailpit 重试死信 + `gen-dataset` CLI | 10（9 HTTP + 1 内部） | 2 | `cargo test` **12 passed**；行覆盖率 **56.12%**（无 live Mailpit） |
| [`09-web-public.md`](09-web-public.md) | Vue 3 公开站 5 路由、双模式发现首页、ECharts 热词洞察、Sigma v3 WebGL + WebWorker 合作超图 | 0（5 公开路由） | 0 | `gen:api` + `type-check` + `build` 全绿；`https://share.ubaa.top` 冒烟通过 |
| [`10-web-console.md`](10-web-console.md) | Vue 3 科研人员工作台（含疑似署名自确认）与 6 活跃管理路由 / 4 大工作区 / AI 治理台 | 0（17 活跃路由） | 0 | `gen:api` + `type-check` + `build` 全绿；`https://share.ubaa.top/console/login` 冒烟通过 |
| **合计** | **全系统 11 个模块 As-Built 完整收敛** | **138（135 HTTP + 3 内部）** | **69 张基表** | **Rust 586 passed / 0 failed（171 ignored），Clippy 0 告警** |
