# SHARE 全局并行开发任务包索引（OpenSpec Changes）

本目录将基线 2.2（97 项逻辑操作、60 项 AC）按“零写冲突 + 显式跨模块同事务 trait”边界拆分为 11 个标准任务包，供 10 名团队成员各自使用 AI 智能体并行认领开发。

## 启动顺序（严格遵循冻结门槛）

1. **波次 0（已完成实现并冻结验证）**：[`00-foundation`](00-foundation/proposal.md) 已归档至 [`openspec/specs/00-foundation.md`](../specs/00-foundation.md)，可直接按 [`openspec/DISPATCH.md`](../DISPATCH.md) 派发波次 1 并行任务。
2. **波次 1（核心闭环 + 合作网络创新，全员并行）**：`01-auth-sessions`、`02-collection-control`、`03-etl-pipeline`、`04-search-projection`、`05-portal-claim`、`07-stats-coauthor`、`08-audit-ops`、`09-web-public`、`10-web-console`（以及 `06-governance-taxonomy` 的波次 1 最小复核/发布子集）。
3. **波次 2（完整治理与课程 1 万条演示）**：`06-governance-taxonomy` 完整治理操作、绑定争议与死信重发。
4. **波次 3（CR02 百万压测与全量 AC 回归）**：在 `08-audit-ops` 冻结百万数据集并完成 AC01—AC60 真实运行归档。

## 任务包总表

| Change ID | 波次 | 标题 | 操作数 | 关联 AC 数 | 独占代码路径 |
| --- | --- | --- | ---: | ---: | --- |
| [`00-foundation`](00-foundation/proposal.md) | `wave0` | 公共底座与共享内核（波次 0 冻结门槛） | 0 | 0 | `backend/Cargo.toml` |
| [`01-auth-sessions`](01-auth-sessions/proposal.md) | `wave1` | 账号注册、激活、服务端会话与权限管理 | 14 | 7 | `backend/crates/share-mod-auth/` |
| [`02-collection-control`](02-collection-control/proposal.md) | `wave1` | 来源登记、文件上传预览与采集任务调度控制 | 10 | 6 | `backend/crates/share-mod-collection/` |
| [`03-etl-pipeline`](03-etl-pipeline/proposal.md) | `wave1` | 多源适配清洗、去重消歧、批次回执与真实连通种子导入 | 2 | 3 | `backend/crates/share-mod-etl/` |
| [`04-search-projection`](04-search-projection/proposal.md) | `wave1` | OpenSearch 检索投影、精准置顶加权 BM25、PIT 分页与逐页可见性核对 | 5 | 6 | `backend/crates/share-mod-search/` |
| [`05-portal-claim`](05-portal-claim/proposal.md) | `wave1` | 学者门户展示维护、7 态认领闭环、100 并发审批与绑定争议 | 18 | 12 | `backend/crates/share-mod-claim/` |
| [`06-governance-taxonomy`](06-governance-taxonomy/proposal.md) | `wave2` | 补录更正、合并拆分、复核队列、字段决定、分类版本与隐私异议 | 39 | 22 | `backend/crates/share-mod-governance/` |
| [`07-stats-coauthor`](07-stats-coauthor/proposal.md) | `wave1` | 统计汇总与交互式合作网络最短路径（波次 1 必交创新） | 4 | 7 | `backend/crates/share-mod-stats/` |
| [`08-audit-ops`](08-audit-ops/proposal.md) | `wave1` | 审计查询、站内通知、邮件死信重发与分层数据生成器 | 5 | 3 | `backend/crates/share-mod-ops/` |
| [`09-web-public`](09-web-public/proposal.md) | `wave1` | Vue 3 公开站点（检索、成果详情、学者门户、统计仪表盘与合作网络图） | 0 | 0 | `frontend/src/features/public/` |
| [`10-web-console`](10-web-console/proposal.md) | `wave1` | Vue 3 科研人员工作台与管理员治理后台 | 0 | 0 | `frontend/src/features/console/` |
