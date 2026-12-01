"""Generate repo-native OpenSpec module task packages (openspec/) from Baseline 2.2 contracts.

Guarantees:
- 100% of 97 operations in operation-routing.json assigned to exactly one backend module.
- 100% of 60 acceptance cases (AC01-AC60) assigned to at least one module.
- Explicit directory/crate & PostgreSQL table write allowlists + cross-module same-transaction
  service trait handoffs (P1 #1 & #2) + isolated per-module Agentic evidence files (P2 #2).
"""
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parents[1]
ROUTING_PATH = ROOT / 'docs/dev/contracts/operation-routing.json'
ACC_PATH = ROOT / 'docs/dev/design-input/contracts/acceptance.json'
OPENSPEC_DIR = ROOT / 'openspec'

MODULES = [
    {
        'id': '00-foundation',
        'title': '公共底座与共享内核（波次 0 冻结门槛）',
        'wave': 'wave0',
        'owner_dirs': [
            'backend/Cargo.toml',
            'backend/crates/share-domain/',
            'backend/crates/share-core/',
            'backend/crates/share-storage/',
            'backend/apps/share-api/',
            'backend/apps/share-collector/',
            'backend/apps/share-projector/',
            'frontend/package.json',
            'frontend/src/api/',
            'frontend/src/router/index.ts',
            'frontend/src/shared/',
            'infra/postgres/migrations/0001_initial_schema.sql',
        ],
        'write_tables': ['idempotency_records', 'audit_logs', 'outbox_events', 'outbox_consumer_deliveries'],
        'tx_handoffs': [
            '在 `share-core` 定义 7 个跨模块同事务写入 trait（均接收 `&mut PgTransaction`）并装配为 `TxServices`，确保表所有权仍归单一模块且多表变更严格原子：',
            '1. `CollectionTaskTxWriter::commit_batch_progress`（表所有者 `02`，调用方 `03`）',
            '2. `ManualSourceTxWriter::ensure_manual_public_source`（表所有者 `02`，调用方 `06`）',
            '3. `ReviewCaseTxWriter::open_auto_case`（表所有者 `06`，调用方 `03`）',
            '4. `BindingTxWriter::revoke_for_privacy_hide`（表所有者 `05`，调用方 `06`）',
            '5. `NotificationTxWriter::enqueue_in_app_and_email`（表所有者 `08`，调用方 `05`/`06`）',
            '6. `ClassificationTxWriter::apply_reclassification`（表所有者 `03`，调用方 `06`）',
            '7. `AchievementLineageTxWriter::{merge_sources_and_relations, split_sources_and_relations}`（表所有者 `03`，调用方 `06`，满足 DI14 / AC21 / AC22）',
        ],
        'forbidden': ['禁止在波次 0 未通过“Axum 中间件样例路由 + 可回滚 Outbox 事务 + Vue 双子路由挂载”验证前放行波次 1 并行编码'],
        'focus_notes': [
            '实现统一 ErrorResponse、X-Request-Id、Cache-Control: no-store、CSRF 校验（X-CSRF-Token 头）与脱敏日志中间件（DI04/DI27）。',
            '实现 24 小时幂等组件（16–128 可见 ASCII，操作者+操作+目标ID+键，并发等待≤5s 返 409 OPERATION_IN_PROGRESS，DI17）。',
            '实现 PostgreSQL 连接池、事务 + Outbox 写入封装与上述 5 个跨模块同事务 trait 接口；在 `frontend/src/router/index.ts` 预留 `publicRoutes` 与 `consoleRoutes` 挂载点。',
            '波次 0 冻结验收：1 条经公共中间件的健康/样例路由 + 1 笔可回滚 Outbox 事务测试 + `09`/`10` 各自导出子路由挂载通过。',
        ],
        'verify_cmd': 'cd backend && cargo test --workspace',
    },
    {
        'id': '01-auth-sessions',
        'title': '账号注册、激活、服务端会话与权限管理',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-auth/', 'docs/dev/agentic/modules/01-auth-sessions.md'],
        'write_tables': ['accounts', 'auth_tokens', 'sessions'],
        'tx_handoffs': [
            '调用 `share-storage` 审计与 Outbox 写入器；复用 `share_core::authenticate_request` 与 `share_storage::lookup_active_session`（已实现 30 分钟空闲滑窗与绝对时限封顶，无需重复实现 `SessionVerifier`）。',
            '本模块是 `GET /api/v1/capabilities`（`get_capabilities`）的唯一路由所有者，已在 `share-mod-auth/src/lib.rs` 预注册；限流按来源 IP 计数直接读取 `Extension(ClientIp(ip))` + `share_core::resolve_client_ip`（已由 `share-api` 通过 `ConnectInfo<SocketAddr>` 注入）。',
        ],
        'forbidden': ['backend/crates/share-core/', 'backend/crates/share-storage/', 'backend/apps/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '严格按 DI01—DI03 实现：注册建 pending + 30 分钟一次性激活令牌；邮件激活/重置链接统一使用 `state.config.public_base_url` + `/console/activate` 或 `/console/reset-password`；SMTP 缺失返回 503 不留半成品账号。',
            '第 6 次登录按账号串行锁定并淘汰最早建立的有效会话；空闲 30 分钟 / 绝对 12 小时双时限（活跃请求自动滑动续期且不超过绝对上限）。',
            'CSRF 严格采用 `share_storage::derive_csrf_token(&state.config.app_secret, raw_cookie_secret)` 确定性派生：数据库 `sessions.csrf_token_hash` 仅存 `sha256_hex(csrf_token)`，`login` 与 `get_session` 均可无状态返回相同明文 `X-CSRF-Token` 与 `SessionView.csrf_token`（支持刷新与多标签页不互踢）。',
            '严格按 `proposal.md` 操作表决定是否强制 `Idempotency-Key`（如 `register`/`login`/`logout` 为 `idempotent: no`）；路由注册不含 `/api/v1` 前缀且路径参数用 Axum 0.8 `{param}` 语法。',
            '受限维护命令 `set_admin_role` / `expire_pending_accounts`（`internal_only`）在本 crate 内提供 `[[bin]]` 入口（如 `cargo run -p share-mod-auth --bin set-admin-role`），禁止收回最后一个有效管理员。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-auth',
    },
    {
        'id': '02-collection-control',
        'title': '来源登记、文件上传预览与采集任务调度控制',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-collection/', 'docs/dev/agentic/modules/02-collection-control.md'],
        'write_tables': ['data_sources', 'stored_import_files', 'import_previews', 'collection_tasks'],
        'tx_handoffs': [
            '在 `share-mod-collection/src/lib.rs` 实现并替换 `collection_task_tx_writer()`（`CollectionTaskTxWriter`：含 `commit_batch_progress`、`mark_task_succeeded`、`mark_task_failed_or_retrying` 及 `lease_token`/拒绝与附属计数更新）与 `manual_source_tx_writer()`（`ManualSourceTxWriter`）；已由 `00-foundation` 自动注入 `AppState.tx_services`。',
            '实现已预接至 `apps/share-collector` 的 `run_scheduler_tick(state: &AppState)`（可通过 `cargo run -p share-collector -- --once` 联调）。',
        ],
        'forbidden': ['backend/crates/share-core/', 'backend/crates/share-storage/', 'backend/apps/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '支持 `api`/`html`/`file`/`manual_public` 四类取得方式；新建来源一律 disabled；凭据只存 `credential_ref`（DI07/DI12/DI24/DI31）。',
            'upload_import_file 采用 `multipart/form-data` 二进制上传（JSONL/文本 PDF ≤20MiB），通过 `state.config.s3_*` 写入 RustFS/S3 私有桶 `s3_bucket_raw_sources`；预览 30 分钟有效且单次消费。',
            '每来源最多一个 queued/running/retrying 任务（部分唯一索引兜底）；停止递增 execution_version 并撤销租约。',
            '网络抓取与重定向必须执行逐跳 DNS 解析 IP 检查，阻断本地/回环/私网/云元数据地址，最多 3 次重定向（DI09）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-collection',
    },
    {
        'id': '03-etl-pipeline',
        'title': '四类多源适配清洗、去重消歧、批次回执与实库入库',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-etl/', 'docs/dev/agentic/modules/03-etl-pipeline.md'],
        'write_tables': [
            'collection_batch_receipts', 'source_records', 'achievements (ingest)',
            'patent_publication_versions', 'project_annual_fundings', 'scholars (ingest)',
            'scholar_source_mappings', 'contributions (ingest)', 'achievement_organizations',
            'achievement_classifications',
        ],
        'tx_handoffs': [
            '在同一批次事务内通过 `state.tx_services.collection_task`（`commit_batch_progress` / `mark_task_succeeded` / `mark_task_failed_or_retrying`）推进游标、计数与终结状态，并通过 `state.tx_services.review_case.open_auto_case(&mut tx, ...)` 建立自动复核案；Outbox 事件统一引用 `share_domain::outbox_events` 常量。',
            '在 `share-mod-etl/src/lib.rs` 实现 `classification_tx_writer()`（供 `06` 存量重分类）、`achievement_lineage_tx_writer()`（供 `06` 合并/拆分同事务迁移 `source_records` 与重建 `achievement_organizations`，满足 DI14/AC21/AC22）与已预接至 `apps/share-collector` 的 `run_batch_worker_tick(state: &AppState)`（支持 `cargo run -p share-collector -- --once` 验收）。',
        ],
        'forbidden': ['backend/crates/share-core/', 'backend/crates/share-storage/', 'backend/apps/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '与 `08-audit-ops` 职责与格式清晰冻结：487 条真实归档种子位于 [`normalized-records.jsonl`](../../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl)（每行 JSON 含 `kind=paper|patent|project|award`、`source`、`source_record_id`、`source_url`、`title`、`source_fields` 等）；`08` 生成的 1 万/100 万数据集（默认输出 `data/generated/` + `dataset_manifest.json`）复用相同 JSONL 规范，`03` 统一走四类 ETL 入库。',
            '实现 SP01 清洗、SP02 去重与作者消歧：覆盖 OpenAlex API（使用 `state.config.openalex_api_key`）、NSF Awards API（项目）及国内专利/获奖规范文件适配，并支持 DI07 周期性增量/重抓幂等更新（专利周更新、授奖目录月复查通过 `02` 调度计划触发 `03` 幂等 upsert）；缺申请号的 64 条待关联专利以 `achievement_id=NULL` 存入 `source_records` 并隔离，不得虚计入规范成果数。',
            '单批次按 `(task_id, batch_seq)` 唯一回执同事务提交规范数据、来源映射、计数、游标与 Outbox；提交前重检租约（`lease_token`）与停止状态，完成或异常时调用 `mark_task_succeeded` / `mark_task_failed_or_retrying`。',
            'M2 须支撑 ≥10,000 条去重规范成果实际入库；核心清洗与消歧模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项，使用 `cargo llvm-cov -p share-mod-etl` 核验）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-etl',
    },
    {
        'id': '04-search-projection',
        'title': 'OpenSearch 检索投影、精准置顶加权 BM25、PIT 分页与逐页可见性核对',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-search/', 'docs/dev/agentic/modules/04-search-projection.md'],
        'write_tables': ['outbox_consumer_deliveries (search_projector)', 'OpenSearch: share_works, share_scholars'],
        'tx_handoffs': [
            '对 PostgreSQL 权威业务表严格只读；消费 `outbox_events` 时仅更新 `consumer_name = search_projector` 的投递行。',
            '实现已预接至 `apps/share-projector` 的 `run_projector_tick(state: &AppState)`（支持 `cargo run -p share-projector -- --once` 验收）。',
        ],
        'forbidden': ['禁止写 PostgreSQL 业务权威表', 'backend/crates/share-core/', 'backend/apps/'],
        'focus_notes': [
            '按基线 2.2 / ADR07 实现精确规范 DOI（切词前识别，等级 3）与完整题名（等级 2）置顶 + 字段加权 BM25（`title^5/keywords^3/author_names^2/venue^1`）+ 年份/UUID 决胜。',
            '查询按空白与标点拆词，允许跨字段组合命中；使用 PIT + `search_after` 10 分钟不透明游标（400/409/410）；`total` 为查询时刻索引命中总数（ADR04）。',
            '每页返回前批量查询 PostgreSQL 权威发布状态，移除已下架/隐藏对象不补位，返回 `visibility_adjusted` 与 `removed_in_page`。',
            '核心排序与查询构造测试行覆盖率目标 ≥80%（课程 NFR09 必查项）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-search',
    },
    {
        'id': '05-portal-claim',
        'title': '学者门户展示维护、7 态认领闭环、100 并发审批与绑定争议',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-claim/', 'docs/dev/agentic/modules/05-portal-claim.md'],
        'write_tables': [
            'claim_applications', 'claim_email_challenges', 'orcid_oauth_states',
            'control_proofs', 'ownership_bindings', 'ownership_disputes',
            'scholars (portal display fields: biography/display_topic_ids/ordered_achievement_ids)',
        ],
        'tx_handoffs': [
            '批准/驳回/撤销事务内通过 `state.tx_services.notification.enqueue_in_app_and_email(&mut tx, ...)` 写站内通知与异步邮件待办（已由 `00-foundation` 装配）。',
            '在 `share-mod-claim/src/lib.rs` 实现 `binding_tx_writer()`（`BindingTxWriter::revoke_for_privacy_hide`）供 `06` 批准 `hide_portal` 时同事务撤销 active 绑定。',
            '只读查询 `06` 拥有的 `organization_email_domains`（status=active）核验机构邮箱域名。',
        ],
        'forbidden': ['backend/crates/share-core/', 'backend/crates/share-storage/', 'backend/apps/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '保留 [`04-认领认证接口与规模验收.md`](../../../docs/dev/requirements/2-modeling/04-认领认证接口与规模验收.md) 既定 12 条路由；允许 1—5 条公开 HTTPS 材料，禁止私有附件；`create_claim` 已支持可选 `multi_portal_reason`（首次认领可省略，账号已有 ≥1 个有效绑定时必填，缺失返 422 满足 AC57）；统一渠道枚举 `email/orcid/manual`。',
            'ORCID `start_orcid` 与 `complete_orcid` 均返回 302 `Location` 重定向，使用 `state.config.orcid_*` 配置执行事务外换码，完成回调跳至冻结同源结果页 `PUBLIC_BASE_URL + /console/claims/{claim_id}?orcid=completed`（不含 `code/state`）。',
            '批准事务锁定门户行 + 校验非自审/双版本/7 天有效证明 + `ux_ownership_bindings_one_active`；冲突使用 SAVEPOINT 回滚并记录 409 + 冲突尝试审计（AC17）。',
            '支持主动解除绑定（DI32 `release_binding`）与绑定争议撤销：撤销 `ownership_bindings` 使旧门户持有人编辑门户立即返回 403，不自动转移权限，也不修改 `01` 拥有的 `sessions` 登录表（账号仍保持登录）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-claim',
    },
    {
        'id': '06-governance-taxonomy',
        'title': '补录更正、合并拆分、复核队列、字段决定、分类版本与隐私异议',
        'wave': 'wave2',
        'owner_dirs': ['backend/crates/share-mod-governance/', 'docs/dev/agentic/modules/06-governance-taxonomy.md'],
        'write_tables': [
            'organizations', 'organization_email_domains', 'organization_source_mappings',
            'topics', 'classification_mappings', 'reclassification_tasks',
            'submissions', 'corrections', 'review_cases', 'field_decisions', 'privacy_requests',
            'achievements (governance)', 'scholars (governance)', 'contributions (governance)',
        ],
        'tx_handoffs': [
            '在 `share-mod-governance/src/lib.rs` 实现 `review_case_tx_writer()`（`ReviewCaseTxWriter::open_auto_case`）供 `03` 建自动复核案。',
            '批准 `hide_portal` 时同事务调用 `state.tx_services.binding.revoke_for_privacy_hide`；批准补录调用 `state.tx_services.manual_source`；治理决定调用 `state.tx_services.notification`；重分类调用 `state.tx_services.classification`；成果合并/拆分调用 `state.tx_services.achievement_lineage.{merge_sources_and_relations, split_sources_and_relations}`（均已预装配至 `AppState`，无需直写 `03` 表）。',
        ],
        'forbidden': ['backend/crates/share-core/', 'backend/crates/share-storage/', 'backend/apps/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '波次 1 优先交付最小必需子集：`list_topics`、`search_organizations`、`list/get/resolve_review_case`、`link_contributor`、`set_publication`、`reject_candidate`。',
            '波次 2 补齐补录/更正、成果/学者/机构合并拆分（含 `organization_email_domains` 核验登记）、字段决定、分类退役与 DI32 隐私异议完整闭环（`submit/get/withdraw/decide_privacy_request`，含访客一次性 `withdraw_token` 与 `correct_profile` 结构化 `patch`）。',
            '所有治理动作强制 `expected_version` / `expected_versions` 校验、回避检查与前后版本审计。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-governance',
    },
    {
        'id': '07-stats-coauthor',
        'title': '统计汇总与交互式合作网络最短路径（波次 1 必交创新）',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-stats/', 'docs/dev/agentic/modules/07-stats-coauthor.md'],
        'write_tables': [
            'stat_summary_meta', 'stat_org_yearly', 'stat_topic_yearly',
            'stat_keyword_yearly', 'coauthor_edge_evidences', 'outbox_consumer_deliveries (stats_projector)',
        ],
        'tx_handoffs': [
            '对业务权威表严格只读；消费 `outbox_events` 时仅更新 `consumer_name = stats_projector` 的投递行。',
            '实现已预接至 `apps/share-projector` 的 `run_projector_tick(state: &AppState)`（支持 `cargo run -p share-projector -- --once` 验收）。',
        ],
        'forbidden': ['禁止写 PostgreSQL 业务权威表', 'backend/crates/share-core/', 'backend/apps/'],
        'focus_notes': [
            '前置至波次 1 交付！确保真实连通种子导入后即可演示“A→B→C 最短合作路径 + 逐边论文证据 + 下架后路径消失”。',
            '严格遵循 DI21/AC33/ADR05：受下架影响汇总未刷新前返回 `503 VIEW_REBUILDING`，其余照常；对跨维度组合过滤（如按领域筛选机构排名）由权威已发布表按成果 ID 去重兜底。',
            '严格遵循 DI23：仅已发布论文 confirmed 作者连无向边，超 5000 节点或 200000 边返回 422 `RANGE_TOO_LARGE`，Rust 内存确定性 BFS（按学者 UUID 升序）亚毫秒完成。',
            '核心统计与图计算模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项，使用 `cargo llvm-cov -p share-mod-stats` 核验）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-stats',
    },
    {
        'id': '08-audit-ops',
        'title': '审计查询、站内通知、邮件死信重发与分层数据生成器',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-ops/', 'docs/dev/agentic/modules/08-audit-ops.md'],
        'write_tables': ['notifications', 'notification_delivery_attempts', 'outbox_consumer_deliveries (notifier)'],
        'tx_handoffs': [
            '在 `share-mod-ops/src/lib.rs` 实现 `notification_tx_writer()`（`NotificationTxWriter::enqueue_in_app_and_email`）供 `05`/`06` 通过 `state.tx_services.notification` 同事务写站内通知与邮件待办。',
            '实现已预接至 `apps/share-projector` 的 `run_notifier_tick(state: &AppState)`（支持 `cargo run -p share-projector -- --once` 验收）。',
        ],
        'forbidden': ['audit_logs 仅只读查询，禁止删改历史审计', 'backend/crates/share-core/', 'backend/apps/'],
        'focus_notes': [
            '实现管理员审计分页查询（严格脱敏，排除密码/验证码/证明正文）与用户站内通知列表/已读。',
            '实现 notifier 后台逻辑：对接本地 Mailpit / SMTP（使用 `state.config.smtp_*`），消费 `share_domain::outbox_events::event_type::NOTIFICATION_CREATED`，最多 5 次重试转 dead，支持按 `delivery_attempt_id` 精确重发最新死信（DI19/DI31）。',
            '在本 crate 内提供独立 `[[bin]]` CLI（`cargo run -p share-mod-ops --bin gen-dataset`）产出三层数据集输入文件至 `data/generated/` 与 `dataset_manifest.json`（与 `03` 分工：`08` 产出规范 JSONL 输入，`03` ETL 负责入库）：① 复用并校验 [`normalized-records.jsonl`](../../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl) 487 条真实归档种子（显式标注 64 条缺申请号待关联专利）；② 1 万条课程演示闭环输入集；③ 100 万条 CR02 压测基准输入集。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-ops',
    },
    {
        'id': '09-web-public',
        'title': 'Vue 3 公开站点（检索、成果详情、学者门户、统计仪表盘与合作网络图）',
        'wave': 'wave1',
        'owner_dirs': ['frontend/src/features/public/', 'docs/dev/agentic/modules/09-web-public.md'],
        'write_tables': ['无（仅通过 OpenAPI 3.1 客户端调用 /api/v1）'],
        'tx_handoffs': ['导出 `publicRoutes` 数组供 `00-foundation` 维护的 `frontend/src/router/index.ts` 挂载。'],
        'forbidden': ['backend/', 'frontend/src/api/generated/（仅由脚本自动生成）', 'frontend/src/router/index.ts', 'frontend/package.json'],
        'focus_notes': [
            '使用 `frontend/src/api/client.ts` 中的强类型 `apiClient`（基于 `docs/dev/contracts/openapi.json` 生成的 `schema.d.ts`）；采用原生 CSS / Vue `<style scoped>`，不引入额外第三方 UI 组件库。',
            '遵守冻结共享路由表（详见 `openspec/specs/00-foundation.md` §3）：`/`（首页与公开检索）、`/works/:id`（四类成果详情，按 `kind: "detail" | "merged" | "split"` 渲染重定向提示）、`/scholars/:id`（学者门户，含跳转 `/console/claims/new?scholar_id=:id` 的认领按钮）、`/stats`（ECharts 统计仪表盘）、`/coauthor`（交互式合作网络与最短路径）。',
            '`echarts@^5.6.0` 已由 `00-foundation` 预装在 `frontend/package.json`：使用 ECharts 展示机构排名/领域分布/热词趋势，以及最多 200 节点的交互式合作网络力导向图、最短路径高亮与逐边论文证据抽屉。',
            '后端未就绪前，可在 `frontend/src/features/public/mocks/` 提供本地开关（`VITE_USE_MOCK=true`）进行页面联调；提交前须通过 `npm run gen:api && npm run type-check && npm run build`。',
        ],
        'verify_cmd': 'cd frontend && npm run type-check && npm run build',
    },
    {
        'id': '10-web-console',
        'title': 'Vue 3 科研人员工作台与管理员治理后台',
        'wave': 'wave1',
        'owner_dirs': ['frontend/src/features/console/', 'docs/dev/agentic/modules/10-web-console.md'],
        'write_tables': ['无（仅通过 OpenAPI 3.1 客户端调用 /api/v1）'],
        'tx_handoffs': ['导出 `consoleRoutes` 数组供 `00-foundation` 维护的 `frontend/src/router/index.ts` 挂载。'],
        'forbidden': ['backend/', 'frontend/src/api/generated/（仅由脚本自动生成）', 'frontend/src/router/index.ts', 'frontend/package.json'],
        'focus_notes': [
            '遵守冻结共享路由表（详见 `openspec/specs/00-foundation.md` §3）：`/console/login`、`/console/register`、`/console/activate`（接收激活链接）、`/console/reset-password`（接收重置链接）、`/console/claims/new`、`/console/claims/:claim_id`（接收 ORCID 302 回调 `?orcid=completed`）、`/console/portal`、`/console/submissions`、`/console/admin/*`（来源/导入/任务/认领审核/复核/治理/审计与死信）。',
            '个人侧：注册/激活/登录/改密（`apiClient` 自动捕获并回传 `X-CSRF-Token`，幂等写操作附带 `generateIdempotencyKey()`）、7 态门户认领向导（1—5 公开 HTTPS 链接、多门户时传 `multi_portal_reason`）、ORCID 授权启动必须使用 `startOrcidNavigation(claimId)` 触发浏览器顶层 302 导航、门户简介与排序维护、补录/更正与隐私异议。',
            '管理侧：来源登记启停、multipart 文件上传必须使用 `uploadImportFile({ file, declaredFormat })`（发送真实 `FormData`）与 30 分钟预览、采集任务进度/停止/恢复、认领审核（展示 `multi_portal_reason`、冲突标记与自审提示）、复核队列、治理合并拆分、审计与死信重发。',
            '采用原生 CSS / Vue `<style scoped>`，不引入额外 UI 库；界面隐藏按钮绝不替代服务端鉴权；后端未就绪前支持 `VITE_USE_MOCK=true` 本地联调。',
        ],
        'verify_cmd': 'cd frontend && npm run type-check && npm run build',
    },
]


def main():
    routing = json.loads(ROUTING_PATH.read_text(encoding='utf-8'))['operations']
    acc_cases = json.loads(ACC_PATH.read_text(encoding='utf-8'))['cases']

    ops_by_mod = {}
    op_to_mod = {}
    for r in routing:
        ops_by_mod.setdefault(r['module'], []).append(r)
        op_to_mod[r['operation_id']] = r['module']

    ac_by_mod = {}
    for c in acc_cases:
        mods = {op_to_mod[oid] for oid in c['operations']}
        for m in mods:
            ac_by_mod.setdefault(m, []).append(c)

    assigned_ops = sum(len(v) for v in ops_by_mod.values())
    assert assigned_ops == len(routing), f'Op count mismatch: {assigned_ops} != {len(routing)}'
    covered_acs = {c['id'] for clist in ac_by_mod.values() for c in clist}
    assert len(covered_acs) == len(acc_cases), f'Uncovered ACs: {set(c["id"] for c in acc_cases) - covered_acs}'

    OPENSPEC_DIR.mkdir(parents=True, exist_ok=True)
    (OPENSPEC_DIR / 'specs').mkdir(parents=True, exist_ok=True)
    (OPENSPEC_DIR / 'changes/archive').mkdir(parents=True, exist_ok=True)
    agentic_mod_dir = ROOT / 'docs/dev/agentic/modules'
    agentic_mod_dir.mkdir(parents=True, exist_ok=True)

    config_lines = [
        'schema: spec-driven',
        'project: SHARE',
        'baseline: "2.2"',
        'architecture: "1.4"',
        'tech_stack:',
        '  backend: "Rust (Cargo Workspace: Axum + SQLx + Serde + Tokio)"',
        '  frontend: "Vue 3 + TypeScript + Vite + openapi-typescript"',
        '  stores: ["PostgreSQL 17", "OpenSearch 2.18", "RustFS/S3", "Mailpit/SMTP"]',
        'authoritative_sources:',
        '  business_rules: "docs/dev/design-input/"',
        '  structured_contracts: "docs/dev/design-input/contracts/"',
        '  openapi: "docs/dev/contracts/openapi.json"',
        '  operation_routing: "docs/dev/contracts/operation-routing.json"',
        '  database_schema: "infra/postgres/migrations/0001_initial_schema.sql"',
        '  architecture: "docs/dev/architecture/02-系统架构设计说明书.md"',
        'rules:',
        '  - "openspec/changes/ 只按编号引用 DI/AC/Operation ID，禁止抄写或改写业务基线正文"',
        '  - "波次 0 (00-foundation) 已完成冻结验证（见 openspec/specs/00-foundation.md，含 7 个跨模块同事务 trait、TxServices 与 Vue 双子路由），波次 1 模块可立即并行开发"',
        '  - "每个模块 Agent 严格遵守 proposal.md 中的目录与数据库表写入白名单，并在 docs/dev/agentic/modules/<change-id>.md 记录本模块 Agentic 证据"',
        '  - "openspec/specs/ 仅保存已通过自动化验收并归档的 as-built 能力索引"',
        'modules:',
    ]
    for m in MODULES:
        config_lines.append(f"  - id: {m['id']}")
        config_lines.append(f"    wave: {m['wave']}")
        config_lines.append(f"    title: \"{m['title']}\"")
    (OPENSPEC_DIR / 'config.yaml').write_text('\n'.join(config_lines) + '\n', encoding='utf-8')

    (OPENSPEC_DIR / 'specs/README.md').write_text(
        '# SHARE 已实现规格索引（As-Built Specs）\n\n'
        '本目录仅记录**已完成编码、通过自动化测试与人工复核并归档**的能力增量。\n\n'
        '- 已归档规格：\n'
        '  - [`00-foundation.md`](00-foundation.md) — 公共底座、7 个跨模块同事务 trait、Outbox 字典、共享前端路由与冻结验证证据（`frozen_verified`）\n'
        '- 需求与业务规则唯一权威来源：[`docs/dev/design-input/`](../../docs/dev/design-input/00-设计输入与阅读顺序.md)\n'
        '- 统一 HTTP 接口契约：[`docs/dev/contracts/openapi.json`](../../docs/dev/contracts/openapi.json)\n'
        '- 活跃开发任务包：[`openspec/changes/`](../changes/README.md)\n\n'
        '当前业务模块（`01`—`10`）均处于已解除底座阻塞、可并行开发状态（`AC01—AC60` 保持 `not_executed`），待各模块验收合入后逐步归档入本目录。\n',
        encoding='utf-8',
    )

    index_lines = [
        '# SHARE 全局并行开发任务包索引（OpenSpec Changes）',
        '',
        '本目录将基线 2.2（97 项逻辑操作、60 项 AC）按“零写冲突 + 7 个跨模块同事务 trait”边界拆分为 11 个标准任务包，供 10 名团队成员各自使用 AI 智能体并行认领开发。详细用法见 [`openspec/README.md`](../README.md) 与 [`openspec/DISPATCH.md`](../DISPATCH.md)。',
        '',
        '## 启动顺序与当前状态',
        '',
        '1. **波次 0（已完成冻结验证）**：[`00-foundation`](../specs/00-foundation.md) 已完成 Axum 公共中间件、SQLx 池、24h 幂等与 fencing、Outbox 事务封装与事件常量、7 个跨模块同事务 trait 装配、worker `--once` 预接与 Vue 双子路由挂载并冻结。',
        '2. **波次 1（核心闭环 + 合作网络创新，全员立即并行）**：`01-auth-sessions`、`02-collection-control`、`03-etl-pipeline`、`04-search-projection`、`05-portal-claim`、`07-stats-coauthor`、`08-audit-ops`、`09-web-public`、`10-web-console`（以及 `06-governance-taxonomy` 的波次 1 最小复核/发布子集）。',
        '3. **波次 2（完整治理与课程 1 万条演示）**：`06-governance-taxonomy` 完整治理操作、绑定争议与死信重发。',
        '4. **波次 3（CR02 百万压测与全量 AC 回归）**：在 `08-audit-ops` 生成百万模拟基准输入并由 `03` 入库，完成 AC01—AC60 真实运行归档。',
        '',
        '## 任务包总表',
        '',
        '| Change ID | 波次 | 标题 | 操作数 | 关联 AC 数 | 独占代码路径 |',
        '| --- | --- | --- | ---: | ---: | --- |',
    ]

    for m in MODULES:
        mid = m['id']
        m_ops = ops_by_mod.get(mid, [])
        m_acs = ac_by_mod.get(mid, [])
        cdir = OPENSPEC_DIR / 'changes' / mid
        (cdir / 'specs').mkdir(parents=True, exist_ok=True)

        # Create per-module Agentic evidence file ONLY if absent (never overwrite existing files!)
        if mid != '00-foundation':
            mod_ag = agentic_mod_dir / f'{mid}.md'
            if not mod_ag.exists():
                mod_ag.write_text(
                    f'# Agentic Coding 模块证据记录：`{mid}`\n\n'
                    f'- **对应任务包**：[`openspec/changes/{mid}/`](../../../../openspec/changes/{mid}/proposal.md)\n'
                    f'- **负责人**：待填写\n'
                    f'- **PR / Commit 链接**：待编码填写（仅本模块开发者编辑，避免多人写同一汇总表冲突）\n\n'
                    f'## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）\n\n'
                    f'| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | 行覆盖率（`cargo llvm-cov` / 前端构建） | 状态 |\n'
                    f'| --- | --- | --- | --- | --- |\n'
                    f'| 待填 | 待填 | 待填 | 待实测 | `not_executed` |\n\n'
                    f'## 2 智能体五类任务应用实录与能力边界（第三章③）\n\n'
                    f'| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |\n'
                    f'| --- | --- | --- | --- |\n'
                    f'| 模块/代码生成 | 待据实填写 | 待填 | 待填 |\n'
                    f'| 代码续写与补全 | 待据实填写 | 待填 | 待填 |\n'
                    f'| 代码解释与依赖梳理 | 待据实填写 | 待填 | 待填 |\n'
                    f'| 单元测试与集成测试生成 | 待据实填写 | 待填 | 待填 |\n'
                    f'| 调试与缺陷修复 | 待据实填写 | 待填 | 待填 |\n\n'
                    f'## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）\n\n'
                    f'| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |\n'
                    f'| --- | --- | --- | --- | --- |\n'
                    f'| P-{mid[:2]}-01 | 待填 | v1.0 | 待填 | 待填 |\n\n'
                    f'### 提示词正文摘录（脱敏）\n\n'
                    f'```text\n'
                    f'（编码期粘贴实际使用的完整提示词正文，严禁包含任何密码、Cookie、API Key 或真实凭据）\n'
                    f'```\n\n'
                    f'## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）\n\n'
                    f'- **AI 审查发现项**：待填写\n'
                    f'- **人工审查额外发现项（AI 漏检）**：待填写\n'
                    f'- **关键 AI→人工修正案例**：问题现象 → 发现方式 → 人工决策与修改 → 复测命令与结果\n',
                    encoding='utf-8',
                )

        index_lines.append(
            f"| [`{mid}`]({mid}/proposal.md) | `{m['wave']}` | {m['title']} | {len(m_ops)} | {len(m_acs)} | `{m['owner_dirs'][0]}` |"
        )

        rules_set = sorted({r for op in m_ops for r in op['rules']})
        fr_set = sorted({r for op in m_ops for r in op['requirements']})
        prop = [
            f"# Change Proposal: `{mid}` — {m['title']}",
            '',
            f"- **所属波次**：`{m['wave']}`",
            f"- **依据基线**：Baseline 2.2 / Architecture 1.4（[`operation-routing.json`](../../../docs/dev/contracts/operation-routing.json)）",
            f"- **涉及需求与规则**：FR：`{', '.join(fr_set) or '公共底座/前端'}`；DI：`{', '.join(rules_set) or '公共底座/前端'}`",
            f"- **涉及验收场景**：`{', '.join(c['id'] for c in m_acs) or '底座/前端集成验收'}`（当前全部 `not_executed`）",
            '',
            '## 1 独占代码与数据库写入白名单（严禁越界）',
            '',
            '**允许修改的目录 / 文件**：',
            *[f'- `{d}`' for d in m['owner_dirs']],
            *(
                ['- `backend/Cargo.lock`（仅因修改自身 `Cargo.toml` 依赖自动产生时允许提交，PR 冲突由集成负责人统一合并）']
                if mid.startswith(('01-', '02-', '03-', '04-', '05-', '06-', '07-', '08-'))
                else []
            ),
            '',
            '**允许写入的数据存储对象**：',
            *[f'- `{t}`' for t in m['write_tables']],
            *(
                ['- 共享基础设施表（`idempotency_records`、`audit_logs`、`outbox_events`、`outbox_consumer_deliveries`）须通过 `share-storage` 辅助函数写入，严禁手写裸 SQL 绕过']
                if mid.startswith(('01-', '02-', '03-', '04-', '05-', '06-', '07-', '08-'))
                else []
            ),
            '',
            '**跨模块同事务交接约定（表所有权不变，通过 `&mut PgTransaction` 组合）**：',
            *[f'- {h}' for h in m['tx_handoffs']],
            '',
            '**禁止修改清单**：',
            *[f'- {f}' for f in m['forbidden']],
            '',
            '## 2 负责的逻辑操作清单',
            '',
        ]
        if m_ops:
            prop += ['| Operation ID | 波次 | 暴露方式 | 路由 | 鉴权 | 幂等 |', '| --- | --- | --- | --- | --- | --- |']
            for op in m_ops:
                route = f"`{op['method']} {op['path']}`" if op['path'] else '`internal_only`'
                prop.append(f"| `{op['operation_id']}` | `{op['wave']}` | `{op['exposure']}` | {route} | `{op['auth']}` | `{'yes' if op['idempotent'] else 'no'}` |")
        else:
            prop.append('本任务包为公共底座或前端消费端，不独占后端业务操作，详见 `design.md`。')
        (cdir / 'proposal.md').write_text('\n'.join(prop) + '\n', encoding='utf-8')

        des = [
            f"# Technical Design: `{mid}`",
            '',
            '## 1 权威引用（禁止复述业务原文，按编号对齐）',
            '',
            '- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../docs/dev/contracts/openapi.json)',
            '- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../infra/postgres/migrations/0001_initial_schema.sql)',
            '- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../docs/dev/architecture/05-架构决策记录ADR.md)',
            '',
            '## 2 关键实现约束与必防反例',
            '',
            *[f'- {note}' for note in m['focus_notes']],
            '',
            '## 3 提交前自检命令',
            '',
            '```bash',
            m['verify_cmd'],
            '```',
        ]
        (cdir / 'design.md').write_text('\n'.join(des) + '\n', encoding='utf-8')

        sp = [
            f"# Verification Scenarios: `{mid}`",
            '',
            '以下场景直接映射自 [`acceptance.json`](../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。',
            '',
        ]
        if m_acs:
            for c in m_acs:
                sp += [
                    f"## {c['id']} (`{c['operation']}`)",
                    f"- **Given**：{c['given']}",
                    f"- **When**：{c['when']}",
                    f"- **Then**：{c['then']}",
                    f"- **涉及操作**：`{', '.join(c['operations'])}`",
                    '',
                ]
        elif mid == '09-web-public':
            sp += [
                '## FE-PUB-01 公开检索、分面筛选与短页提示',
                '- **Given**：访客进入 `/`（公开首页与检索页），支持论文/专利/项目/获奖四类与学者双模式切换。',
                '- **When**：输入 DOI/题名/关键词或组合分面（类型、年份、领域、机构、数据范围 `real`/`simulated`/`mixed`）并翻页。',
                '- **Then**：调用 `apiClient` 正确传递 `SearchQuery`，展示排序解释、数据范围标签、真实/模拟计数；当 `visibility_adjusted=true` 时显示“部分已下架条目已隐藏”提示。',
                '',
                '## FE-PUB-02 成果详情重定向与学者门户跳转',
                '- **Given**：访客打开 `/works/:id` 或 `/scholars/:id`。',
                '- **When**：接口返回 `kind="detail" | "merged" | "split"`。',
                '- **Then**：`detail` 渲染四类成果类型化字段与来源溯源；`merged`/`split` 展示规范提示并可跳转至 `replacement_ids`；学者门户页提供跳转 `/console/claims/new?scholar_id=:id` 的认领入口。',
                '',
                '## FE-PUB-03 ECharts 统计仪表盘与交互式合作网络最短路径',
                '- **Given**：访客打开 `/stats` 与 `/coauthor`。',
                '- **When**：切换机构排名/领域分布/热词趋势，或在合作网络中选定两名学者查询最短路径并点击任意合作边。',
                '- **Then**：ECharts 正常渲染图表与 ≤200 节点力导向图；后端返回 `503 VIEW_REBUILDING` 时显示温和重建提示而不崩溃；`found=true` 高亮最短路径且点击边弹出逐边论文证据抽屉，`found=false` 提示无合作路径。',
                '',
                '## FE-PUB-04 类型零漂移与构建门禁',
                '- **Then**：`cd frontend && npm run gen:api && npm run type-check && npm run build` 0 报错且 `schema.d.ts` 无未提交漂移。',
                '',
            ]
        elif mid == '10-web-console':
            sp += [
                '## FE-CON-01 账号认证、会话恢复与 CSRF 闭环',
                '- **Given**：用户访问 `/console/register`、`/console/activate`、`/console/login`、`/console/reset-password`。',
                '- **When**：完成注册、激活、登录、刷新页面恢复会话（`get_session`）与修改密码。',
                '- **Then**：全部使用同源 Cookie（不存 localStorage），`apiClient` 自动同步 `X-CSRF-Token`，非幂等认证接口不强加 `Idempotency-Key`。',
                '',
                '## FE-CON-02 门户认领 7 态向导、ORCID 302 跳转与门户维护',
                '- **Given**：已登录用户进入 `/console/claims/new`、`/console/claims/:claim_id` 与 `/console/portal`。',
                '- **When**：提交 1—5 条公开 HTTPS 材料（已有门户时填写 `multi_portal_reason`），点击 ORCID 验证触发 `startOrcidNavigation(claimId)` 顶层导航，并在回调页 `?orcid=completed` 查看验证状态。',
                '- **Then**：按 `/api/v1/capabilities` 动态显隐邮箱/ORCID/人工渠道，写操作均携带 `generateIdempotencyKey()` 与乐观锁 `expected_version`。',
                '',
                '## FE-CON-03 管理员来源导入、审核、治理与审计后台',
                '- **Given**：管理员登录 `/console/admin/*`。',
                '- **When**：通过 `uploadImportFile({ file, declaredFormat })` 上传 JSONL/PDF 并查看 30 分钟预览、控制采集任务、审核认领（展示 `multi_portal_reason` 与自审提示）、处理复核队列/补录更正/合并拆分/隐私异议与死信重发。',
                '- **Then**：请求体严格匹配 `schema.d.ts`（含 `scope`、`source_record_version`、`expected_versions`），服务端 403/409/422 错误码可读展示 `message` 与 `request_id`。',
                '',
                '## FE-CON-04 类型零漂移与构建门禁',
                '- **Then**：`cd frontend && npm run gen:api && npm run type-check && npm run build` 0 报错且 `schema.d.ts` 无未提交漂移。',
                '',
            ]
        else:
            sp.append('- 验证编译、类型检查、契约客户端生成、公共中间件/路由挂载与端到端页面渲染（见 `tasks.md`）。\n')
        (cdir / 'specs/delta.md').write_text('\n'.join(sp) + '\n', encoding='utf-8')

        # Preserve existing checked-off tasks.md; generate frontend-specific tasks for 09/10
        tasks_path = cdir / 'tasks.md'
        if not tasks_path.exists() or '- [x]' not in tasks_path.read_text(encoding='utf-8'):
            ag_target = f'`docs/dev/agentic/modules/{mid}.md`' if mid != '00-foundation' else '`docs/dev/agentic/` 汇总表'
            if mid == '09-web-public':
                tk = [
                    f"# Implementation Tasks: `{mid}`",
                    '',
                    '- [ ] 1. 通读 `AGENTS.md`、`openspec/specs/00-foundation.md`（冻结共享路由表）、本包 `proposal.md`/`design.md` 与 `frontend/src/api/client.ts`。',
                    '- [ ] 2. 在 `frontend/src/features/public/routes.ts` 注册冻结路由（`/`、`/works/:id`、`/scholars/:id`、`/stats`、`/coauthor`），并搭建可选 `VITE_USE_MOCK=true` 本地模拟开关。',
                    '- [ ] 3. 实现公开成果/学者双模式检索页（分面筛选、排序解释、`data_scope` 标识、下架短页提示与 PIT 翻页）。',
                    '- [ ] 4. 实现四类成果详情页（含 `merged`/`split` 重定向卡片）与学者门户页（含“认领此门户”跳 `/console/claims/new` 入口）。',
                    '- [ ] 5. 使用预装 `echarts` 实现统计仪表盘（机构排名/领域分布/热词趋势/`503 VIEW_REBUILDING` 提示）与合作网络最短路径图及逐边论文证据抽屉。',
                    f"- [ ] 6. 逐条对照 `specs/delta.md`（FE-PUB-01~04）手测联调，运行 `cd frontend && npm run gen:api && npm run type-check && npm run build` 与 `make check-all`，并在 {ag_target} 登记 Agentic 证据。",
                ]
            elif mid == '10-web-console':
                tk = [
                    f"# Implementation Tasks: `{mid}`",
                    '',
                    '- [ ] 1. 通读 `AGENTS.md`、`openspec/specs/00-foundation.md`（冻结共享路由表）、本包 `proposal.md`/`design.md` 与 `frontend/src/api/client.ts`。',
                    '- [ ] 2. 在 `frontend/src/features/console/routes.ts` 注册冻结路由（登录/注册/激活/重置、认领向导与回调页、门户维护、补录更正、管理员后台），并搭建会话 Store（启动自动调用 `get_session` 恢复 CSRF）。',
                    '- [ ] 3. 实现账号认证闭环（按 `/api/v1/capabilities` 控制显隐）与个人门户认领 7 态向导（含 `multi_portal_reason` 与 `startOrcidNavigation` 顶层跳转）。',
                    '- [ ] 4. 实现门户简介/排序维护、成果补录/更正提交、站内通知与 DI32 隐私异议提交/撤回页。',
                    '- [ ] 5. 实现管理员后台：来源登记启停、`uploadImportFile` multipart 上传与 30 分钟预览、任务控制、认领审核、复核队列、治理合并拆分、审计分页与死信重发。',
                    f"- [ ] 6. 逐条对照 `specs/delta.md`（FE-CON-01~04）手测联调，运行 `cd frontend && npm run gen:api && npm run type-check && npm run build` 与 `make check-all`，并在 {ag_target} 登记 Agentic 证据。",
                ]
            else:
                tk = [
                    f"# Implementation Tasks: `{mid}`",
                    '',
                    '- [ ] 1. 通读根目录 `AGENTS.md`、`openspec/specs/00-foundation.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块 `state.tx_services`；先按本模块接口组将下方第 3–4 项细化为原子子项。',
                    '- [ ] 2. 在独占目录内实现领域类型、严格输入校验（`#[serde(deny_unknown_fields)]`）与显式错误映射。',
                    '- [ ] 3. 实现仓储层与跨模块同事务交接（调用 `state.tx_services` 与 `share-storage` 幂等/审计/Outbox 辅助函数，统一使用 `share_domain::outbox_events` 常量）。',
                    '- [ ] 4. 挂载不含 `/api/v1` 前缀的 Axum 0.8 `{param}` 子路由（或后台 `run_*_tick` / `[[bin]]` CLI），严格对照 `docs/dev/contracts/openapi.json` 校验路径、状态码与响应结构。',
                    f"- [ ] 5. 编写单元测试与 `specs/delta.md` 对应集成测试（单模块测试按 `00-foundation.md` 范例注入 mock `TxServices`），运行 `{m['verify_cmd']}` 与 `make check-all` 全部通过。",
                    f"- [ ] 6. 在本模块专属证据文件 {ag_target} 登记规范-代码映射、五类 AI 应用、提示词正文与 AI→人工修正案例（主控统一汇编总表）。",
                ]
            tasks_path.write_text('\n'.join(tk) + '\n', encoding='utf-8')

    (OPENSPEC_DIR / 'changes/README.md').write_text('\n'.join(index_lines) + '\n', encoding='utf-8')
    print(f'Generated OpenSpec packages: {len(MODULES)} changes, {assigned_ops}/{len(routing)} ops mapped, {len(covered_acs)}/{len(acc_cases)} ACs mapped')


if __name__ == '__main__':
    main()
