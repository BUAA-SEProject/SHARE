# Agentic Coding 模块证据记录：`04-search-projection`

- **对应任务包**：[`openspec/changes/04-search-projection/`](../../../../openspec/changes/04-search-projection/proposal.md)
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
