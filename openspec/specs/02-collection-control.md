# As-Built Spec: `02-collection-control` — 来源登记、文件上传预览与采集任务调度控制

- **归档日期**：2026-12-26（收口基准：`main @ fdae130`）
- **基线版本**：Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0 / Schema v2.20
- **状态**：`as_built_verified`
- **历史任务包**：[`openspec/changes/archive/02-collection-control/`](../changes/archive/02-collection-control/proposal.md)
- **对应需求与规则**：`FR02, FR03, FR14`；`DI07, DI09`；`AC05, AC07, AC32, AC35, AC40, AC54`

---

## 1 模块物理边界

- **独占代码目录**：`backend/crates/share-mod-collection/`（8 个 `src/` 文件：`lib.rs`、`sources.rs`、`files.rs`、`tasks.rs`、`pages.rs`、`network.rs`、`worker.rs`、`bin/enqueue-dataset.rs`；集成测试 `tests/control.rs`）。
- **独占 PostgreSQL 表（4 张）**：`data_sources`、`stored_import_files`、`import_previews`、`collection_tasks`（含迁移 `0010` 新增的 `estimated_total` 列）。
- **对象存储**：私有桶 `S3_BUCKET_RAW_SOURCES`（默认 `share-raw-sources`）存放离线导入上传的原始文件。
- **跨模块共享 trait（导出 2 个 TxWriter）**：
  - `collection_task_tx_writer() -> Arc<dyn CollectionTaskTxWriter>`：供 `03-etl-pipeline` 同事务校验 `(execution_version, lease_token)` 并推进游标/四类计数/拒绝计数/终结任务状态。
  - `manual_source_tx_writer() -> Arc<dyn ManualSourceTxWriter>`：供 `06-governance-taxonomy` 在批准补录时同事务登记或复用 `manual_public` 来源。
- **后台 Worker**：`run_scheduler_tick(state: &AppState)` 由 `apps/share-collector` 循环调用，负责扫描到期可调度任务、回收过期租约与驱动状态流转。
- **模块 CLI `[[bin]]`（1 个）**：
  - `enqueue-dataset`（`src/bin/enqueue-dataset.rs`）：将本地 487 种子、1 万演示集或 100 万压测集 JSONL 登记为离线采集任务并入队供 `share-collector` 执行。

---

## 2 已实现逻辑操作与 HTTP 路由全表（12 项 = 12 HTTP）

| Operation ID | 暴露方式 | HTTP 路由（`/api/v1` 下） | 鉴权 | CSRF | HTTP 幂等键 | 核心职责 |
| --- | --- | --- | --- | :---: | :---: | --- |
| `list_sources` | `http` | `GET /api/v1/admin/sources` | `admin` | 否 | 否 | 分页与筛选查询已登记数据源 |
| `get_source` | `http` | `GET /api/v1/admin/sources/{source_id}` | `admin` | 否 | 否 | 查询单个数据源完整配置与凭据就绪状态 |
| `save_source` | `http` | `POST /api/v1/admin/sources` | `admin` | 是 | 是 | 登记或更新外部 API/公开文件数据源（含 SSRF 校验） |
| `set_source_status` | `http` | `POST /api/v1/admin/sources/{source_id}/status` | `admin` | 是 | 是 | 启停数据源（带 `source_version` 乐观锁） |
| `upload_import_file` | `http` | `POST /api/v1/admin/import-files` | `admin` | 是 | 是 | `multipart/form-data` 上传离线文件至 S3 私有桶并校验魔数/SHA-256 |
| `preview_import` | `http` | `POST /api/v1/admin/import-previews` | `admin` | 是 | 是 | 生成 30 分钟有效的离线导入预览（校验结构、记录数与错误样本） |
| `list_collection_tasks` | `http` | `GET /api/v1/admin/collection-tasks` | `admin` | 否 | 否 | 分页与状态筛选查询采集任务列表 |
| `create_collection_task` | `http` | `POST /api/v1/admin/collection-tasks` | `admin` | 是 | 是 | 创建在线采集或离线导入任务（支持范围与预估量写入） |
| `get_collection_task` | `http` | `GET /api/v1/admin/collection-tasks/{task_id}` | `admin` | 否 | 否 | 查询采集任务实时进度、游标、拒绝统计与 `estimated_total` |
| `get_collection_task_records` | `http` | `GET /api/v1/admin/collection-tasks/{task_id}/records` | `admin` | 否 | 否 | 分页查看某次采集任务落库的来源记录与处理状态 |
| `stop_collection_task` | `http` | `POST /api/v1/admin/collection-tasks/{task_id}/stop` | `admin` | 是 | 是 | 请求协作式停止运行/排队中的采集任务（带 `execution_version` 乐观锁） |
| `resume_collection_task` | `http` | `POST /api/v1/admin/collection-tasks/{task_id}/resume` | `admin` | 是 | 是 | 从断点游标恢复已停止或失败的采集任务并递增 `execution_version` |

---

## 3 集成后新增核心演进能力

1. **采集进度规模预估与跨续跑 ETA（迁移 `0010_collection_estimated_total.sql`）**：为 `collection_tasks` 增加非负可空列 `estimated_total`（建表时从 `import_previews` 自动回填，在线任务支持由前端先调 `03` 的 `estimate_collection_scope` 传入），使前端进度条跨停止/恢复保持准确百分比。
2. **数据源与任务记录明细查询闭环**：补充 `get_source` 与 `get_collection_task_records` 两个只读管理接口，支撑管理后台 `SourcesView.vue` 与 `TasksView.vue` 的配置回显和逐条入库排障。
3. **多源真实供给适配登记**：在 `sources.rs` 与 `bootstrap_haidian.sh` 中支持 OpenAlex Works、`openalex_awards`（科研项目 API）、`lens_patents`（检查 `LENS_API_KEY` 配置态）及 `haidian_public_files`（政府/高校公开公告文件源）四类主力来源。
4. **一键数据集入队 CLI**：新增 `enqueue-dataset` 工具打通 `08` 生成的 JSONL 与 `02`/`03` 正式采集流水线，用于演示库（1 万）与基准压测库（100 万）标准化导入。

---

## 4 核心不变量、测试套件与实测覆盖率依据

- **核心不变量**：
  - 严格 SSRF 防护（`network.rs`）：禁止向内网私网段、回环地址、链路本地与非白名单协议发起外联采集配置；
  - 离线导入须经“上传落私有桶 → 30 分钟有效期预检 → 引用未过期 `preview_id` 建任务”三段式校验，拒绝非法 PDF/伪造扩展名；
  - 任务租约 fencing：`commit_batch_progress` / `mark_task_succeeded` / `mark_task_failed_or_retrying` 均校验 `expected_execution_version` 与 `lease_token`，停止或抢占后的旧批次无法覆盖进度；
  - 严禁在 API 响应或审计中回显任何外部来源 API Key 或凭据明文。
- **实测测试依据（2026-12-26，`main @ fdae130`）**：
  - `cargo test -p share-mod-collection`：**12 passed, 0 failed, 4 ignored**（`lib` 单测 11 passed + `bin/enqueue-dataset` 单测 1 passed；`tests/control.rs` 4 个全栈 PG/S3 集成用例标记 `#[ignore]`）。
  - `share-collector --once` 冒烟验证退出码 0；`cargo clippy --workspace --all-targets -- -D warnings` 0 告警通过。
