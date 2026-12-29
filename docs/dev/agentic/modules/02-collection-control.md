# 成员 2 · 来源登记、导入与采集控制

2026-12-21，成员 2。基于 `0e27003` 在本地分支 `feat/02-collection-control` 实现 [02 任务包（已归档）](../../../../openspec/changes/archive/02-collection-control/proposal.md)，对应 **As-Built 现行规格**：[`openspec/specs/02-collection-control.md`](../../../../openspec/specs/02-collection-control.md)。需求为 FR02、FR03、FR14，依据 DI07、DI08、DI09、DI17、DI31 和 [OpenAPI](../../contracts/openapi.json)。本次仅修改 [采集模块](../../../../backend/crates/share-mod-collection/)、依赖锁文件及本文档。进度按个人分工的文件白名单记录在此。

## 规范、代码与测试

下表中的 src 与 tests 均相对采集模块。2026-12-21 在 Windows、Rust 1.100.1、PostgreSQL 17.6 空库和本机 Moto S3 测试服务执行。单元测试 4 项，集成测试 4 项，全部通过。未测行覆盖率。全系统验收状态保留 `not_executed`。

| 操作 | 实现 | 自动化证据与结果 |
| --- | --- | --- |
| list_sources、save_source、set_source_status | src/sources.rs、src/pages.rs | AC05、AC54。ac05_07_35_54_control 验证缺配置拒绝、显式启用、版本冲突和分页。schedule_once_and_complete 验证禁用时无派发、并发只派发一次及成功终结 |
| upload_import_file、preview_import | src/files.rs、src/network.rs | AC32。ac32_pdf、limits_and_bad_rows、ac32_network 验证文本提取、无文本拒绝、文件和行限制、地址与路径控制 |
| create_collection_task | src/tasks.rs、src/files.rs | AC40。ac32_40_import 通过私有桶接口写入与回读。无预览 422，过期 410，文件引用或映射变化 409，原幂等键返回原任务 |
| get_collection_task、list_collection_tasks、stop_collection_task、resume_collection_task | src/tasks.rs、src/pages.rs、src/worker.rs | AC07、AC35。ac05_07_35_54_control 和 ac35_watermark 验证失效租约、累计计数、子任务和回退 7 天或分片开头 |
| 管理员和事务边界 | src/lib.rs、src/worker.rs | administrator_and_input_checks 验证未登录、无效 CSRF、非法字段与游标。集成测试调用实际的两个事务写入器，验证人工来源复用、批次、成功、重试和停止 |

## 复测与模块对接

从 backend 目录运行以下命令。集成测试明确标为 ignored，需使用专用空库及可丢弃的 S3 私有测试桶，设置底座要求的环境变量。测试创建账号、会话和来源前置数据并调度测试库任务，不能在业务库执行。运行第二条命令才会包含全部集成测试。

```sh
cargo test -p share-mod-collection
cargo test -p share-mod-collection -- --include-ignored --test-threads=1
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p share-collector -- --once
cd ..
make check-all
```

- 03 从 running 任务取执行版本和租约，通过同一事务更新。租约为 5 分钟，提交批次续租。恢复任务通过 parent_task_id 追溯原始文件预览，避免二次占用唯一 preview_id。四类计数从新任务零值开始，承接父游标。失效游标支持 expired、expires_at 或 CURSOR_EXPIRED，时间水位使用 last_committed_at、record_time 或 updated_at，回退后读取 from，否则保持 shard 并从 offset 0 开始。429 重试时，冻结接口没有独立 Retry-After 字段，约定 error_message 传秒数或 Retry-After 加冒号及秒数，外部错误原文不落库。
- 计划采用上海时区。冻结表要求 created_by 非空，来源表没有创建者，自动任务引用首个有效管理员。没有可用管理员时不会生成计划任务。需由集成负责人确认该归属策略。调度更新 stale，告警投递由运维联调确认。
- 数据库只接受 real 或 simulated，写入 mixed 返回 422。来源名称上限按物理列 160，凭据引用上限 128。没有成功记录、未复核或无计划时对应时间为 null，OpenAPI 当前把这些时间声明为非空。建议集成负责人协调契约。新建来源默认 disabled，未声明计划以空对象返回。
- 预览返回原始样本与问题，mapped_fields 为 null，规范化与去重由 03 负责。远程请求助手限制注册入口、每跳解析与连接地址、重定向次数和响应大小。OpenAlex 验证使用固定官方 works 地址，凭据请求禁止跳转。未使用真实 OpenAlex 凭据，未对 RustFS 实例或外部重定向链做实网验证。03 当前批次入口为占位实现，重复入库去重、发布、索引与实际请求预算需联调。

## 五类智能体应用与复核

| 工作 | 产出 | 仍需人工判断 |
| --- | --- | --- |
| 代码生成 | 由操作表生成 10 个管理接口及鉴权提取器 | 核对管理台状态展示 |
| 续写补全 | 在预装配工厂接入两个事务写入器与调度函数 | 确认 03 的游标字段与重试约定 |
| 依赖梳理 | 比对来源、预览、任务的物理约束及外部响应 | 确认长度与空值契约变更 |
| 测试生成 | tests/control.rs 使用真实 SQL 事务、路由请求与 S3 兼容服务 | 在部署环境复核对象存储权限 |
| 调试修复 | Windows 上将编译缓存移至 D 盘，显式选择 Python 解释器运行契约检查 | 复核团队 CI 的 Linux 环境 |

### P-02-01 · v1.0 · Codex

原始委托如下，配合本地成员 2 分工文件确定白名单及验收边界。该提示足以定位开发任务，缺少真实外部服务和人工验收记录。

```text
[https://github.com/BUAA-SEProject/SHARE/blob/main/openspec/DISPATCH.md](https://github.com/BUAA-SEProject/SHARE/blob/main/openspec/DISPATCH.md)这是我们的项目，我的任务在文件夹里的md文档上有写。[https://github.com/BUAA-SEProject](https://github.com/BUAA-SEProject)这是我们的项目，你可以进入这个网站查看并读取项目内容，现在你帮我根据我的分工完成任务，允许你打开浏览器和网页进行操作。完成任务后再通知我
```

AI 自审发现任务详情原先只返回空的发布进度，修改为只读关联 source_records 和 achievements，按去重成果统计已关联、已发布与待审数，重新运行模块测试通过。人工评审尚未进行，暂无人工额外发现、签核或人工修正案例。

## 2026-12-23 至 2026-12-26 基线 3.0 演进与实测收口

- **真实演进提交（`main`）**：
  - `5b223af`（2026-12-23）：新增采集实体联想 `GET /api/v1/admin/collection/lookup`（`lookup_collection_entities`）、规模预估 `POST /api/v1/admin/collection/estimate`（`estimate_collection_scope`）及任务记录明细 `GET /api/v1/admin/collection-tasks/{task_id}/records`（`get_collection_task_records`）；支持 OpenAlex Awards、The Lens Patents（`LENS_API_KEY`）与 `haidian_public_files` 数据源配置。
  - `ef6b17b`（2026-12-25）：配合迁移 `0010_collection_estimated_total.sql`，在 `collection_tasks` 持久化 `estimated_total`，打通跨适配器与任务恢复的真实进度及 ETA 展示（同步更新 `TasksView.vue`）。
- **现行模块 CLI 与独占表**：模块 CLI 二进制 `enqueue-dataset`（`src/bin/enqueue-dataset.rs`）；物理表覆盖 `data_sources`、`stored_import_files`、`import_previews`、`collection_tasks`（Schema v2.20，含 `estimated_total`）。
- **2026-12-26 隔离库实测结果（`05-real-test-and-coverage.txt` / `05b-per-crate-coverage.txt`）**：
  - `cargo test --workspace` 中 `share-mod-collection` 默认测试 **12 passed / 0 failed / 4 ignored**（`lib` 11 项 + `enqueue-dataset` 1 项；`tests/control.rs` 4 项需专用空库与 S3 私有桶标记 `#[ignore]`）。
  - `cargo llvm-cov` 默认测试行覆盖率 **25.71%**（469 / 1,824 行；因 `tests/control.rs` 4 项重型 DB+S3 集成测试默认 `#[ignore]` 未计入默认覆盖）。

## 2026-12-29 线上“采集与导入”列表慢查询修复

- **问题现象**：线上（`share.ubaa.top`）打开后台“采集与导入”时 `GET /api/v1/admin/collection-tasks` 耗时 `7.8–14.3 s`（冷缓存）/ `1.1–1.4 s`（热缓存）。线上 `EXPLAIN (ANALYZE, BUFFERS)` 实测主查询仅 `0.445 ms`，`99.997%`（`14,299 ms`）消耗在 `tasks::SELECT` 的 `publication_progress` 相关子查询（对 16 个任务的 429,922 条 `source_records` 逐条回 `achievements` 堆表，触发 169 万 buffer hit + 40,959 磁盘读），而列表 UI 并未使用该字段。
- **修复内容**：
  - [tasks.rs](../../../../backend/crates/share-mod-collection/src/tasks.rs) 与 [pages.rs](../../../../backend/crates/share-mod-collection/src/pages.rs)：拆分 `SELECT_LIST` 与 `SELECT`，列表查询直接返回 `'{}'::jsonb`，仅单任务详情与变更回显计算 `publication_progress`；同时将详情子查询改写为先按 `task_id` 去重 `achievement_id` 再关联 `achievements`，消除 3 次独立 `COUNT(DISTINCT)` 排序开销。
  - 新增幂等迁移 [0022_collection_tasks_perf_index.sql](../../../../infra/postgres/migrations/0022_collection_tasks_perf_index.sql)：为 `achievements (id) INCLUDE (publication_status)` 建立覆盖索引，使单任务详情走 `Index Only Scan`。
