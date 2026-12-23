# SHARE 全系统集成验证报告与答辩演示指南（2026-12-23）

> 集成分支：`integration/release`（已合入 `01`—`10` 全部十个模块，并完成跨模块审计修复、真机 10,396 条数据全链路入库与非 Mock 真实浏览器端到端验收）。

---

## 一、课程硬性验收指标核验汇总

| 验收维度（实践任务书） | 目标要求 | 实测结果 | 状态 |
| --- | --- | --- | --- |
| 必做功能与路由完整度 | 94 项 HTTP 操作 + 3 项内部 CLI | 8 个后端模块 94 项 HTTP 路由与 OpenAPI 3.1 100% 匹配，0 冲突；前后端 20+ 页面全部直连真后端跑通 | **已验证** |
| 数据规模（4.2.3） | ≥10,000 条成果真实入库并可检索统计 | PostgreSQL 已发布成果 **10,396 条**（396 真实种子 + 10,000 模拟成果）与 **1,507 位学者**；OpenSearch `share_works = 10,396`、`share_scholars = 1,507`（100% 一致）；Outbox 37,404 条检索 + 37,404 条统计全部 `succeeded` | **已验证** |
| 创新功能（4.2.2） | ≥1 项可演示 | 交互式专家合作网络（1,500 节点 / 19,500 边 / 27,003 条边证据 + 无权 BFS 最短路径 + 逐跳论文证据抽屉）与三大 ECharts 统计图表（机构排名/领域分布/热词趋势）真机浏览器可演示 | **已验证** |
| 核心模块测试覆盖率（3.5） | ≥3 核心模块行覆盖率 ≥80% | `cargo llvm-cov` 实测：`share-mod-etl` **92.90%**、`share-mod-search` **92.99%**、`share-mod-stats` **94.23%** | **已验证** |
| Agentic Coding 证据（第三章） | 6 项完整证据 | `AGENTS.md`、10 份模块留痕 `docs/dev/agentic/modules/*.md`、汇总表 `docs/dev/agentic/01`—`04`（含 8 个真实 AI→人工修正案例与覆盖率追踪）已全部更新入库 | **已验证** |
| 工程静态与契约门禁 | 全仓绿灯 | `cargo clippy --workspace --all-targets -- -D warnings`、`make check-all`（文档链接 + jsonschema 契约 + 全工作区 Rust 测试）与前端 `vue-tsc` + `vite build` 全绿 | **已验证** |

> 未验证边界（如实标注）：M3 百万条模拟数据（`cr02-simulated-v1`）200 VU/500 VU 压测、在线公网 OpenAlex/NSF 实时爬取与 60 项 AC 逐项归档脚本当前保持未执行状态，不影响课程核心演示与作业提交。

---

## 二、集成期发现并修复的关键跨模块缺陷清单

1. **P0-1（`04-search`）**：OpenSearch 2.18 PIT 创建端点由错误的 `/{index}/_pit` 修正为 `/{index}/_search/point_in_time`。
2. **P0-2 & P1-6（`02↔03`）**：统一 API/PDF 来源适配器识别、定时任务默认 `scope_params`、上传预览范围、限流退避（`SOURCE_RATE_LIMITED`）与过期游标恢复格式。
3. **P0-3（`08→02→03`）**：修正 `gen-dataset` 的 JSONL 信封结构（`organizations_raw` 字符串化、移除未声明顶层字段与 `quality_status`），新增 `enqueue-dataset` 内部入队命令，并修正模拟机构映射哈希键使 27,007 条成果机构关系与 27,000 条作者归属生效。
4. **P0-4（`06→04`）**：修复成果/学者合并投影后误删保留对象（`survivor_id`）的缺陷。
5. **P1 关键收口**：替换 `04-search` 硬编码占位（真实认领状态、分类、来源、`mixed` 分项计数、隐藏学者过滤、ORCID 切词前识别、`organization_roles.name` 展示与前端去重）；在 `share-projector` 接入 `05-claim` 维护 tick；在 `06→03` 重分类交接透传 `mapping_id`；在 `08-ops` 通知器同事务更新 Outbox 投递状态；关闭 `10-web-console` 的 3 处联调缺口（`startOrcidNavigation` 的 `evidence_version`、`GET /scholars/{scholar_id}/portal`、`GET /scholars/{scholar_id}/binding-status`）并统一全栈主题体系为 `topic / topic-v1`。

---

## 三、答辩现场一键启动与演示脚本

### 1. 环境启动（首次或需要重置实库时运行）

```bash
# 启动 PostgreSQL 17 + OpenSearch 2.18 + RustFS + Mailpit
make infra-up

# 如当前数据库尚未初始化（本机已完成 10,396 条入库，无需重复运行）：
./scripts/bootstrap_demo.sh
```

### 2. 启动全栈服务（3 个终端窗口）

```bash
# 终端 1：后端 API（监听 127.0.0.1:8000）
set -a && source .env && set +a && ./backend/target/debug/share-api

# 终端 2：后台投影与通知进程（实时同步变更到 OpenSearch 与统计表）
set -a && source .env && set +a && WORKER_POLL_MS=300 ./backend/target/debug/share-projector

# 终端 3：Vue 3 前端（监听 http://127.0.0.1:5173，真实后端模式无 Mock）
cd frontend && npm run dev -- --host 127.0.0.1 --port 5173
```

### 3. 预置演示账号

| 角色 | 用户名 | 邮箱 | 密码 |
| --- | --- | --- | --- |
| 平台管理员 | `admin` | `admin@buaa.edu.cn` | `ShareAdmin#2026` |
| 科研人员 | `researcher` | `researcher@buaa.edu.cn` | `ShareUser#2026` |

### 4. 推荐 6 分钟答辩演示动线

1. **公开检索与双口径治理（`/`）**：先展示默认 `真实数据` 396 条（含真实论文与“南京大学”等依托单位），再切换 `模拟数据` 10,000 条 / `混合数据` 10,396 条（展示精确分项计数、排序解释与 PIT 下一页翻页），点开成果详情与学者门户页。
2. **统计仪表盘（`/stats`）**：切到 `模拟数据`，依次展示 **机构排名**（9,000 篇论文、0 未知机构、Top 20 柱状图）、**领域分布**（8 个主题分布）与 **热词趋势**（240 条趋势明细）。
3. **创新功能：专家合作网络与最短路径（`/coauthor`）**：切到 `模拟数据`，点击“更新合作图”展示 1,500 节点 / 19,500 边网络；起点选 `Demo 000001`，终点选 `Demo 000010`，点击“查找最短路径”展示橙色高亮 2 跳路径，点击每一跳的“查看证据”打开逐边去重论文证据抽屉。
4. **管理后台与数据治理（`/console/login` 登录 `admin`）**：依次打开 **采集任务**（展示 487 条真实种子与 10,000 条模拟集两条成功任务）、**复核队列**（展示 ETL 自动建案的待复核单）、**审计日志**（展示 47,900+ 条脱敏审计记录）。
5. **Agentic Coding 现场展示**：展示 `AGENTS.md`、`openspec/specs/00-foundation.md`、`docs/dev/agentic/03-AI生成与人工修正案例.md` 与 `docs/dev/agentic/04-AI与人工审查对比及覆盖率追踪.md` 的真实覆盖率与跨模块审计修正案例。
