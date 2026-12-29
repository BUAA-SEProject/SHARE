# Agentic Coding 模块证据记录：`04-search-projection`

- **对应任务包（已归档）**：[`openspec/changes/archive/04-search-projection/`](../../../../openspec/changes/archive/04-search-projection/proposal.md)；**As-Built 现行规格**：[`openspec/specs/04-search-projection.md`](../../../../openspec/specs/04-search-projection.md)
- **负责人**：唐鸣远
- **PR / Commit 链接**：待编码填写
- **进度**：功能、`make check-all`、**llvm-cov Lines 91.87%（≥80%）** 均已绿；DISPATCH 提 PR 门禁就模块侧已齐（待提交/填 PR 链接）

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | 行覆盖率 | 状态 |
| --- | --- | --- | --- | --- |
| 校验/游标/排序/可见性 AC43/52 | `query`/`cursor`/`rank`/`visibility` | 模块单测 | rank 93.49%；其余 ≥86% | 单测绿 |
| `search_*` / AC11/13/09 | `service` + `mock` + `OpenSearchIndex` | mock + **wiremock** OS 测；真机 verify | `opensearch_index` **97.27%** | 绿 |
| `get_achievement` AC46 | `response` + `PgAuthorityStore` | mock AC46 + **PG live** | `pg_authority` **89.25%** | 绿 |
| 投影 3.4/4.7 | `projector.rs` | `--once` 真机 + **PG+wiremock live** | `projector` **90.80%** | 绿 |
| **包合计** | `share-mod-search` | `cargo llvm-cov -p share-mod-search --summary-only` | **Lines 91.87% / Regions 90.81%** | **≥80% 达标** |

验证命令：

```bash
cd backend && cargo clippy -p share-mod-search --all-targets -- -D warnings
cd backend && cargo test -p share-mod-search
python3 infra/opensearch/verify-search-v2.py
# 需 DATABASE_URL 指向 compose Postgres（本机常用 5433）
cargo run -p share-projector -- --once
cargo llvm-cov -p share-mod-search --summary-only
# 2026-12-18 收口实测 Lines 91.87%（需 DATABASE_URL；wiremock 不依赖本机 OpenSearch）
```

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景 | AI 产出有效部分 | AI 局限/人工接管 |
| --- | --- | --- | --- |
| 模块/代码生成 | 阶段 B：`pg_authority`/`opensearch_index`/`projector` | PIT 查询、权威只读、Outbox 消费闭环 | `share-storage` 无投递 poll API，模块内 SQL 更新投递行并记入证据 |
| 调试 | Docker 镜像 magic number；5432 被 OpenGauss 占用；audit_logs CHECK | 改 5433、清缓存重拉 OS、system 审计不带 operator_id | `init-index.sh` CRLF 仍需手工绕过；本地 `.env` 已改为 LF |
| 测试生成 | 阶段 A mock AC；阶段 B 真机 seed+projector | 47 单测保持绿 | 全仓 `make check-all` / llvm-cov 未宣称通过 |
| 门禁易项 | RustFS 建桶 + workspace clippy + DISPATCH 认领 | `init-buckets.py`；workspace clippy Finished；`make check-all` 通过 | — |
| 覆盖率 | wiremock 覆盖 OS HTTP；PG live 覆盖 `pg_authority`/`projector`；补 rank 分支 | 包级 Lines **91.87%** | live 测依赖 `DATABASE_URL` 且 projector 用例需串行锁防抢 Outbox |

## 3 实际提示词资产（第三章⑥）

| 编号 | 用途 | 版本 | 效果 |
| --- | --- | --- | --- |
| P-04-03 | 阶段 A | v1.0 | 有效 |
| P-04-04 | 规划并依次完成阶段 B，干净完善 | v1.0 | 有效；环境端口/CRLF/审计约束需人工确认 |

### 提示词正文摘录（脱敏）

```text
规划剩余阶段 B 执行顺序，仍秉持干净且完善，依次完成：中间件自检 → 3.2 PG →
3.3 OpenSearch → 3.4/4.7 投影 → 测试与门禁。只改白名单目录。
```

## 4 AI 审查 vs 人工审查 / AI→人工修正

- **AI 发现**：投影审计用 `actor_kind=system` 时不得带 `operator_id`（否则 `audit_logs` CHECK 失败，索引已写但投递回滚为 pending）。
- **人工环境决策**：本机 5432 被 `opengaussdb` 占用 → `.env` 使用 `POSTGRES_PORT=5433`；OpenSearch 大层需清缓存后单独拉取。
- **复测**：`cargo test -p share-mod-search` 47 passed；`verify-search-v2.py` passed；`share-projector --once` → `processed_items=1`。

## 2026-12-26 · 机构显示名（DI20、AC11、AC46）

同一机构的中英文署名可能同时出现在一项成果中。`pg_authority.rs` 的详情查询优先取机构规范名，未关联机构时保留原始署名。详情与 `opensearch_index.rs` 的列表摘要均按角色和显示名去重。索引仍保留机构标识供筛选。单元测试覆盖同角色去重和不同角色保留，数据库与索引的联合查询待宿主机验证。

## 2026-12-23 至 2026-12-26 基线 3.0 演进与实测收口（ADR07 / ADR11）

- **真实演进提交（`main`）**：
  - `f4dcc51`（2026-12-23）：异步并发投影与 OpenSearch Bulk 批量写入。
  - `9a7d3b3` / `6f51242` / `0a9c239` / `a4c8ae4` / `bd1b57d`（2026-12-24）：紧急下架 Outbox 优先级修复（`< 10`）、修复 PIT 泄漏、上线滚动 OpenSearch PIT 池（`SHARE_SEARCH_PIT_CACHE_SECS`）与 128 连接复用池。
  - `31425d1` / `d8d7f03` / `75dee5a`（2026-12-24）：支持公开双语学者姓名检索与 AI 消歧投影增量更新。
  - `c6155ca` / `af12e28` / `0824987` / `fdae130`（2026-12-25–26）：Wave 1–3 性能改造（集合式权威检索文档构造、`*_v2` 瘦身映射与 4 路并发 Bulk 重建、机构中英文规范名去重展示）。
- **2026-12-26 隔离库实测结果（`05-real-test-and-coverage.txt` / `05b-per-crate-coverage.txt`）**：
  - `cargo test --workspace` 中 `share-mod-search` 默认测试 **81 passed / 0 failed / 0 ignored**。
  - `cargo llvm-cov` 默认测试实测行覆盖率：**94.21%**（4,739 / 5,030 行，区域覆盖率 93.55%，函数覆盖率 86.99%；其中 `visibility.rs`/`error.rs`/`policy.rs` **100.00%**、`lib.rs` **99.43%**、`text.rs` **97.18%**、`opensearch_index.rs` **96.91%**、`projector.rs` **96.41%**），**在全部核心 crate 中排名第 1，远超 ≥80% 要求**。
  - `share-projector --once` 隔离库冒烟通过（退出码 0）。

## 2026-12-26 · 学者中文检索拼音与多音姓氏容错增强（DI20 / SP03）

- **改动范围**：[`opensearch_index.rs`](../../../../backend/crates/share-mod-search/src/opensearch_index.rs) 的 `name_pinyin(q)` 查询展开。
- **核心改进**：对齐 `name_key.rs` 的全部 30 个复姓与 24 个多音姓氏（如 `单`→`shan`、`解`→`xie`、`区`→`ou`、`查`→`zha`、`翟`→`zhai`）；对含 `ü` 音节同步展开 `lv`/`lyu`/`lu` 与 `nv`/`nu` 变体（如 `吕晓军` 命中 `Xiaojun Lu` / `Xiaojun Lv`）；对双字名同时生成连写、连字符（`Xiao-Jun`）及空格拆分变体（上限 24 条防查询膨胀）。
- **验证结果**：`cargo test -p share-mod-search --lib` **82 passed / 0 failed**；线上 `POST https://share.ubaa.top/api/v1/search/scholars` 实测 `吕晓军`、`单志广`、`黄晓军`、`王定胜`、`李亚栋`、`谷林`、`关大博` 等 14 组检索全部命中。

## 2026-12-29 · 公开检索与学者门户性能优化（Wave 4 / ADR11）

- **改动范围**：[`service.rs`](../../../../backend/crates/share-mod-search/src/service.rs)、[`pg_authority.rs`](../../../../backend/crates/share-mod-search/src/pg_authority.rs)、[`ports.rs`](../../../../backend/crates/share-mod-search/src/ports.rs)、[`mock.rs`](../../../../backend/crates/share-mod-search/src/mock.rs)、[`opensearch_index.rs`](../../../../backend/crates/share-mod-search/src/opensearch_index.rs)。
- **核心改进**：`list_scholar_achievements` 改用轻量 `get_scholar_achievement_context()` 消除 `/scholars/:id` 首屏与翻页重复完整聚合；`get_achievement` 对非 `published` 状态提前返回；成果搜索设置 OpenSearch `_source.includes` 裁剪传输字段；分离成果/学者双索引 PIT 刷新锁；新增 15s 空查询首页索引层缓存并保留逐页 PostgreSQL 可见性复核（严格满足 DI21）。
- **验证结果**：`cargo test -p share-mod-search` 全绿；生产 0-RTT 实测 `POST /search/achievements`（空浏览）热查由 `88.8–121.0 ms` 降至 `8.0–11.3 ms`，`POST /search/scholars`（空浏览）热查由 `68.8–94.3 ms` 降至 `7.7–10.0 ms`。
