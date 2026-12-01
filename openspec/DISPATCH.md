# SHARE 全员任务派发单（10 人并行开发开箱即用）

> **底座状态**：`00-foundation` 已完成实现、真机验证并冻结（详见 [`openspec/specs/00-foundation.md`](specs/00-foundation.md)），**现在可以直接向全员发布 `01`—`10` 全部任务包**！

---

## 一、全员开干前 3 分钟环境准备（发到群里）

```bash
# 1. 拉取最新 main（包含已冻结的 00-foundation 底座）
git pull origin main

# 2. 切出你认领模块的独立分支（严禁直接在 main 开发）
git checkout -b feat/<change-id>

# 3. 准备本地基础设施（PostgreSQL 17 + OpenSearch 2.18 + MinIO + Mailpit）
make env
make infra-up
make init-search

# 4. 确认本机工具链正常
make check-all
```

**全员必须遵守的 4 条防撞车铁律（已写入根目录 `AGENTS.md`）**：
1. **只改白名单目录**：只能改各自任务包 `proposal.md` 声明的 `backend/crates/share-mod-*` 或 `frontend/src/features/*` 与 `docs/dev/agentic/modules/<id>.md`；**严禁修改 `share-core`、`share-storage`、`0001_initial_schema.sql`、`share-api/src/main.rs`、`frontend/src/router/index.ts` 或他人模块目录**。
2. **跨模块同事务走 trait**：不要直接写他人模块的表，统一调用 `share_core::tx_handoffs` 中冻结的 5 组 trait（接收 `&mut PgTx`）。
3. **契约零漂移**：所有输入结构必须 `#[serde(deny_unknown_fields)]`，路径、参数、状态码与响应字段严格对照 [`docs/dev/contracts/openapi.json`](../docs/dev/contracts/openapi.json)。
4. **提 PR 前红绿灯**：必须通过各自模块测试、`cargo clippy --workspace --all-targets -- -D warnings`（后端）或 `npm run type-check && npm run build`（前端），以及 `make check-docs`，并如实记录本模块 Agentic 证据至 `docs/dev/agentic/modules/<id>.md`。

---

## 二、10 人并行任务分配总表（可直接填姓名认领）

| 序号 | 认领模块（Change ID） | 建议分支名 | 启动波次 | 独占目录 | 核心交付物（简要） | 负责人（填写） |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | [`01-auth-sessions`](changes/01-auth-sessions/proposal.md) | `feat/01-auth-sessions` | **波次 1（立即可开）** | `backend/crates/share-mod-auth/` | 注册/激活/登录/5 会话串行淘汰/双时限/改密/重置/禁用（14 操作，AC01—04/34/36/59） | 待分配 |
| 2 | [`02-collection-control`](changes/02-collection-control/proposal.md) | `feat/02-collection-control` | **波次 1（立即可开）** | `backend/crates/share-mod-collection/` | 来源登记启停/文件上传与 30 分钟预览/任务租约/停止恢复/SSRF 检查（10 操作，AC05—07/32/35/40/54） | 待分配 |
| 3 | [`03-etl-pipeline`](changes/03-etl-pipeline/proposal.md) | `feat/03-etl-pipeline` | **波次 1（立即可开）** | `backend/crates/share-mod-etl/` | SP01 清洗/SP02 去重消歧/批次回执/OpenAlex+487 种子+NSF 适配（覆写率≥80%，AC06/08—09） | 待分配 |
| 4 | [`04-search-projection`](changes/04-search-projection/proposal.md) | `feat/04-search-projection` | **波次 1（立即可开）** | `backend/crates/share-mod-search/` | OpenSearch 双索引投影 + 精确置顶/加权 BM25 + PIT 游标 + 逐页核对（覆盖率≥80%，AC11—13/43/52） | 待分配 |
| 5 | [`05-portal-claim`](changes/05-portal-claim/proposal.md) | `feat/05-portal-claim` | **波次 1（立即可开）** | `backend/crates/share-mod-claim/` | 门户维护/7 态认领（保留 12 条路由）/ORCID 302 回调/100 并发审批/解绑争议（18 操作，AC14—18/25/42/56—57） | 待分配 |
| 6 | [`06-governance-taxonomy`](changes/06-governance-taxonomy/proposal.md) | `feat/06-governance-taxonomy` | **波次 1 先最小集 → 波次 2 完整** | `backend/crates/share-mod-governance/` | 波次 1：复核队列/发布下架/主题机构查询；波次 2：补录更正/合并拆分/字段决定/分类映射/DI32 隐私异议（39 操作） | 待分配 |
| 7 | [`07-stats-coauthor`](changes/07-stats-coauthor/proposal.md) | `feat/07-stats-coauthor` | **波次 1（立即可开·创新必交）** | `backend/crates/share-mod-stats/` | 机构排名/领域分布/热词趋势/503 重建 + 合作网络诱导子图/BFS 最短路径/边证据（覆盖率≥80%，AC26—29/33/51） | 待分配 |
| 8 | [`08-audit-ops`](changes/08-audit-ops/proposal.md) | `feat/08-audit-ops` | **波次 1（立即可开）** | `backend/crates/share-mod-ops/` | 审计脱敏查询/站内通知/Mailpit 邮件重试与死信重发 + 487/1 万/100 万三层数据生成器（5 操作，AC30—31/36/39） | 待分配 |
| 9 | [`09-web-public`](changes/09-web-public/proposal.md) | `feat/09-web-public` | **波次 1（立即可开·可 Mock）** | `frontend/src/features/public/` | Vue 3 公开检索/成果详情/学者门户/ECharts 统计仪表盘/交互式合作网络最短路径图 | 待分配 |
| 10 | [`10-web-console`](changes/10-web-console/proposal.md) | `feat/10-web-console` | **波次 1（立即可开·可 Mock）** | `frontend/src/features/console/` | Vue 3 注册登录/个人认领与门户维护/管理员来源任务、审核、复核、治理与审计后台 | 待分配 |

---

## 三、发给组员的“一键启动 Agent 提示词”（把 `<change-id>` 换成认领编号即可直接粘贴）

```text
请作为 SHARE 项目的模块开发工程师，接手 OpenSpec 任务包 `openspec/changes/<change-id>/`。

硬性约束（违反任意一条均视为失败）：
1. 开始编码前，必须先完整阅读：
   - 根目录 `AGENTS.md`
   - 已冻结底座说明 `openspec/specs/00-foundation.md`
   - 本任务包全部 4 份文件：`openspec/changes/<change-id>/{proposal.md,design.md,specs/delta.md,tasks.md}`
   - `docs/dev/contracts/openapi.json` 中本模块对应的路径与 Schema 定义
2. 严禁修改 `proposal.md` 白名单之外的任何共享文件（尤其是 `share-core`、`share-storage`、`0001_initial_schema.sql`、`share-api/src/main.rs`、`frontend/src/router/index.ts` 及其他模块目录）。跨模块同事务一律调用 `share_core::tx_handoffs` 中冻结的 trait；前端路由一律写在各自 `features/*/routes.ts`。如发现底座缺口立即停止并上报。
3. 后端所有外部输入结构体必须启用 `#[serde(deny_unknown_fields)]`，对外 ID 一律使用 `public_id` 小写 UUID，写操作严格执行版本号乐观锁、权限实时复查、24h 幂等与脱敏审计。前端一律使用 `frontend/src/api/client.ts` 的强类型 `apiClient`。
4. 预计超过 1 小时的任务，每完成 `tasks.md` 中 2 个子项即暂停汇报当前 diff 与测试结果，待人工确认后再继续。
5. 提交前必须运行本模块 `design.md` 中的验证命令、`cargo clippy --workspace --all-targets -- -D warnings`（或前端 `npm run type-check && npm run build`）以及 `make check-docs`，并贴出真实输出；同步更新 `docs/dev/agentic/modules/<change-id>.md` 的规范映射与 AI→人工修正案例（如有）。严禁虚报测试通过。
```

---

## 四、合入节奏与检查点（给团队负责人）

1. **里程碑 M1（真实连通主闭环 + 合作路径可演示）**：优先合入 `01` + `02` + `03`（含 OpenAlex 切片与 487 真实种子导入）+ `04` + `07`（合作最短路径）+ `05`（核心认领）+ `06` 波次 1 子集 + `08`（基础通知/审计）+ `09`/`10` 首页闭环。
2. **里程碑 M2（完整治理 + 课程 1 万条 + ≥3 模块 80% 覆盖率）**：合入 `06` 波次 2 完整治理与 DI32 隐私异议、`05` 争议、`08` 1 万条生成器，收集所有 `docs/dev/agentic/modules/*.md` 汇编入 `docs/dev/agentic/` 课程答辩总表。
3. **里程碑 M3（CR02 百万压测 + AC01—AC60 全量归档）**：冻结百万模拟基准集与 1,000 查询集，执行 200 VU / 500 VU 压测与备份恢复演练，在全部自动化通过后将各模块依次归档至 `openspec/specs/`。
