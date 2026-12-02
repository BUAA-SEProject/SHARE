# SHARE 全员任务派发单（10 人并行开发开箱即用）

> **底座状态**：`00-foundation` 已完成实现、跨模块 `TxServices`、Outbox 字典、共享前端路由与后台进程预装配、真机验证并冻结（详见 [`openspec/specs/00-foundation.md`](specs/00-foundation.md)，OpenSpec 用法速查见 [`openspec/README.md`](README.md)），**现在可以直接向全员发布 `01`—`10` 全部任务包**！

---

## 一、全员开干前 3 分钟环境准备（发到群里）

```bash
# 1. 拉取最新 main（包含已冻结的 00-foundation 底座）
git pull origin main

# 2. 切出你认领模块的独立分支（严禁直接在 main 开发；先在群里确认编号防重）
git checkout -b feat/<change-id>

# 3. 准备本地基础设施（PostgreSQL 17 + OpenSearch 2.18 + RustFS/S3 + Mailpit）
make env
make infra-up
make init-storage
make init-search

# 4. 确认本机工具链与数据库测试全绿（自动加载 .env；Windows 请在 WSL2 / Git Bash 运行）
make check-all
```

**全员必须遵守的 4 条防撞车铁律（已写入根目录 `AGENTS.md`）**：

1. **只改白名单目录**：只能改各自任务包 `proposal.md` 声明的 `backend/crates/share-mod-*` 或 `frontend/src/features/*`、本包 `tasks.md`（仅勾选进度）与 `docs/dev/agentic/modules/<id>.md`；**严禁修改 `share-core`、`share-storage`、`0001_initial_schema.sql`、`backend/apps/*`、`frontend/src/router/index.ts`、`frontend/package.json` 或他人模块目录**。
   - **共享依赖与基础表治理**：后端模块可在自己的 `backend/crates/share-mod-*/Cargo.toml` 新增依赖并提交随之产生的 `backend/Cargo.lock`（合并冲突由集成总负责人统一解决），写 4 张共享基础表统一调用 `share-storage` 辅助函数；`internal_only` CLI 放在本 crate `[[bin]]`；前端图表/图谱库 `echarts@^5.6.0` 已由 `00-foundation` 预装，`09`/`10` 直接 `import * as echarts from 'echarts'` 即可。
2. **跨模块同事务走 `state.tx_services`**：不要直接写他人模块的表，也不要让业务 crate 互相依赖。各表所有者在自己的 `src/lib.rs` 实现对应的 `*_tx_writer()` 工厂函数，调用方直接从 `state.tx_services.<service>` 调用；Outbox 事件统一引用 `share_domain::outbox_events` 常量；后台消费模块直接填充已预接的 `run_scheduler_tick` / `run_batch_worker_tick` / `run_projector_tick` / `run_notifier_tick` 即可，支持 `cargo run -p share-collector -- --once` 与 `cargo run -p share-projector -- --once` 联调。
3. **契约零漂移**：所有输入结构必须 `#[serde(deny_unknown_fields)]`，路径、参数、状态码与响应字段严格对照 [`docs/dev/contracts/openapi.json`](../docs/dev/contracts/openapi.json)；后端模块 `router()` 注册**不含 `/api/v1` 前缀**的相对路径并使用 Axum 0.8 `{param}` 语法；前后端跳转路径严格遵守 [`00-foundation.md`](specs/00-foundation.md) §3.3 共享路由表。
4. **提 PR 前红绿灯**：必须通过各自模块测试、`cargo clippy --workspace --all-targets -- -D warnings`（后端）或 `npm run type-check && npm run build`（前端），以及 `make check-all`，并如实填写本模块 [`docs/dev/agentic/modules/<id>.md`](../docs/dev/agentic/README.md) 的规范映射、五类 AI 应用、提示词正文与 AI→人工修正记录。

---

## 二、10 人并行任务分配总表（可直接填姓名认领）

| 序号           | 认领模块（Change ID）                                                   | 建议分支名                      | 启动波次                                 | 独占目录                                                                | 核心交付物（简要）                                                                                                                                                                                 | 负责人（填写）       |
| -------------- | ----------------------------------------------------------------------- | ------------------------------- | ---------------------------------------- | ----------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| 1              | [`01-auth-sessions`](changes/01-auth-sessions/proposal.md)             | `feat/01-auth-sessions`       | **波次 1（立即可开）**             | `backend/crates/share-mod-auth/`                                      | 注册/激活/登录/5 会话串行淘汰/双时限/来源 IP 限流/改密/重置/禁用/唯一 `/capabilities`（14 操作，AC01—04/36/47/59）                                                                              | 待分配               |
| 2              | [`02-collection-control`](changes/02-collection-control/proposal.md)   | `feat/02-collection-control`  | **波次 1（立即可开）**             | `backend/crates/share-mod-collection/`                                | 来源登记启停/multipart 上传与 30 分钟预览/任务租约/停止恢复/SSRF 检查/导出 2 个 TxWriter（10 操作，AC05/07/32/35/40/54）                                                                           | 待分配               |
| 3              | [`03-etl-pipeline`](changes/03-etl-pipeline/proposal.md)               | `feat/03-etl-pipeline`        | **波次 1（立即可开）**             | `backend/crates/share-mod-etl/`                                       | SP01 清洗/SP02 去重消歧/批次回执/四类多源适配入库/合并拆分来源迁移 TxWriter（覆盖率≥80%，AC06/08—09）                                                                                            | 范韶博               |
| 4              | [`04-search-projection`](changes/04-search-projection/proposal.md)     | `feat/04-search-projection`   | **波次 1（立即可开）**             | `backend/crates/share-mod-search/`                                    | OpenSearch 双索引投影 + 精确置顶/加权 BM25 + PIT 游标 + 逐页核对（覆盖率≥80%，AC09/11/13/43/46/52）                                                                                               | 待分配               |
| 5              | [`05-portal-claim`](changes/05-portal-claim/proposal.md)               | `feat/05-portal-claim`        | **波次 1（立即可开）**             | `backend/crates/share-mod-claim/`                                     | 门户维护/7 态认领（含 `multi_portal_reason` 与 12 条路由）/ORCID 302 回调/100 并发审批/解绑争议（18 操作，AC02/14—18/25/34/42/56—57/59）                                                       | 邢宇杰               |
| 6              | [`06-governance-taxonomy`](changes/06-governance-taxonomy/proposal.md) | `feat/06-governance-taxonomy` | **波次 1 先最小集 → 波次 2 完整** | `backend/crates/share-mod-governance/`                                | 波次 1：复核队列/发布下架/主题机构查询；波次 2：补录更正/合并拆分（调用 `03` 迁移 trait）/字段决定/分类映射/DI32 隐私异议（39 操作，AC09—10/12/19—24/37—38/41/44—45/48—50/53/55/57—58/60） | 待分配               |
| 7              | [`07-stats-coauthor`](changes/07-stats-coauthor/proposal.md)           | `feat/07-stats-coauthor`      | **波次 1（立即可开·创新必交）**   | `backend/crates/share-mod-stats/`                                     | 机构排名/领域分布/热词趋势/503 重建 + 合作网络诱导子图/BFS 最短路径/边证据（覆盖率≥80%，AC26—29/33/51/58）                                                                                       | 刘绪跃               |
| 8              | [`08-audit-ops`](changes/08-audit-ops/proposal.md)                     | `feat/08-audit-ops`           | **波次 1（立即可开）**             | `backend/crates/share-mod-ops/`                                       | 审计脱敏查询/站内通知/Mailpit 邮件重试与死信重发 + 三层数据集输入准备与生成器（487/1 万/100 万，交由 `03` ETL 入库；5 操作，AC30—31/39）                                                        | 待分配               |
| 9              | [`09-web-public`](changes/09-web-public/proposal.md)                   | `feat/09-web-public`          | **波次 1（立即可开·可 Mock）**    | `frontend/src/features/public/`                                       | Vue 3 公开检索/四类成果详情/学者门户/ECharts 统计仪表盘/交互式合作网络最短路径图                                                                                                                   | 待分配               |
| 10             | [`10-web-console`](changes/10-web-console/proposal.md)                 | `feat/10-web-console`         | **波次 1（立即可开·可 Mock）**    | `frontend/src/features/console/`                                      | Vue 3 注册登录/个人认领（ORCID 顶层跳转）与门户维护/管理员上传（`uploadImportFile`）、任务、审核、复核、治理与审计后台                                                                           | 孔祥超凡              |
| **总控** | **集成与答辩总负责人（兼任）**                                    | `main` 集成分支               | **贯穿 M1—M3**                    | `backend/Cargo.lock`、`docs/dev/agentic/`（汇编）、部署与答辩交付物 | 合并共享 `Cargo.lock`、组织 M1/M2/M3 联调验收、汇总测试报告与 ≥3 模块 80% 覆盖率、筹备部署环境/答辩 PPT/≥2 项现场 Agentic 演示                                                                 | **待指定组长** |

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
2. 严禁修改 `proposal.md` 白名单之外的任何共享文件（尤其是 `share-core`、`share-storage`、`0001_initial_schema.sql`、`backend/apps/*`、`frontend/src/router/index.ts` 及其他模块目录）。跨模块同事务一律通过 `state.tx_services` 调用冻结 trait 并在本 crate 导出自己的 `*_tx_writer()`；后台任务直接实现本 crate 预接的 `run_*_tick`；前端路由一律写在各自 `features/*/routes.ts`。如发现底座缺口立即停止并上报。
3. 后端所有外部输入结构体必须启用 `#[serde(deny_unknown_fields)]`，对外 ID 一律使用 `public_id` 小写 UUID，子路由不含 `/api/v1` 前缀且路径参数用 Axum 0.8 `{param}` 语法，Outbox 事件统一引用 `share_domain::outbox_events` 常量；严格按 `proposal.md` 操作表逐项执行鉴权、版本号乐观锁与幂等（仅 **HTTP** `idempotent: yes` 操作强制 `Idempotency-Key` 头并调用 `acquire_idempotency` / `complete_idempotency_in_tx` / `release_idempotency`；内部 `process_batch` 按 `(task_id, batch_seq)` 批次回执保证幂等；`idempotent: no` 如注册/登录/退出不强加幂等头），并写脱敏审计。前端严格遵守 `00-foundation.md` §3.3 共享路由表，JSON 请求使用 `frontend/src/api/client.ts` 的 `apiClient`，multipart 上传使用 `uploadImportFile`，ORCID 302 授权启动使用浏览器顶层导航 `startOrcidNavigation`。
4. 写代码前先按 `proposal.md` 接口组/页面清单将 `tasks.md` 细化为原子子项；预计超过 1 小时的任务，每完成 `tasks.md` 中 2 个子项即勾选 `- [x]` 并暂停汇报当前 diff 与测试结果，待人工确认后再继续。
5. 提交前必须运行本模块 `design.md` 中的验证命令、`cargo clippy --workspace --all-targets -- -D warnings`（或前端 `npm run type-check && npm run build`）以及 `make check-all`，并贴出真实输出；同步按模板完善 `docs/dev/agentic/modules/<change-id>.md`（规范映射、五类 AI 应用、提示词正文与版本、AI/人工审查对比及修正案例）。严禁虚报测试通过。
```

---

## 四、合入节奏与课程整体验收门槛（由集成与答辩总负责人牵头）

1. **里程碑 M1（真实连通主闭环 + 合作路径可演示）**：
   - 优先合入 `01` + `02` + `03`（OpenAlex 切片 + 487 真实四类种子 + NSF 通过 `share-collector` 实际入库）+ `04` + `07`（合作最短路径）+ `05`（核心认领）+ `06` 波次 1 子集 + `08`（通知/审计 + 487 种子输入）+ `09`/`10` 主页面。
   - **M1 验收证据**：从正式二进制 `share-api` + `share-collector --once` + `share-projector --once` 跑通“采集→清洗入库→检索→A→B→C 最短路径与边证据→下架后不可见”端到端闭环。
2. **里程碑 M2（完整治理 + 课程 ≥1 万条实库演示 + ≥3 核心模块 80% 覆盖率）**：
   - 合入 `06` 波次 2 完整治理与 DI32 隐私异议、`05` 争议与多门户（AC57）、`08` 1 万条输入生成器并由 `03` ETL 完整入库。
   - **M2 课程验收门槛（总负责人核验）**：
     - PostgreSQL 实际入库且 `publication_status = 'published'` 的去重规范成果 **≥10,000 条**（明确排除 487 样本中 64 条缺申请号待关联专利），OpenSearch 索引数一致且检索、机构排名、领域分布、热词趋势、合作最短路径均可演示；
     - 使用 `cargo llvm-cov` 产出 **`03`、`04`、`07`（≥3 个核心模块）真实行覆盖率 ≥80%** 报告；
     - 汇编全部 10 份 `docs/dev/agentic/modules/*.md` 至 `docs/dev/agentic/` 总表（补齐课程第三章 6 项全部证据）。
3. **里程碑 M3（CR02 百万压测 + AC01—AC60 全量归档 + 部署与答辩交付）**：
   - 冻结百万模拟基准集（论文 ≥95 万、专利 ≥3 万、项目 ≥1.5 万、获奖 ≥0.5 万）与 1,000 查询集，执行 200 VU / 500 VU 压测、3 轮 100 并发认领与恢复演练，在全部自动化通过后将各模块依次归档至 `openspec/specs/`。
   - **答辩总交付清单（总负责人按同一冻结提交汇总）**：可访问的部署环境、完整系统测试报告（含 AC01—AC60 真实结果）、最终答辩 PPT、完整数据链路现场演示脚本、以及 **≥2 项现场 Agentic Coding 演示**（如需求→代码生成、AI 调试修复或测试补全）。
