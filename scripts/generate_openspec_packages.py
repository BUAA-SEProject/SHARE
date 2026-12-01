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
            '在 `share-core` 定义 5 个跨模块同事务写入 trait（均接收 `&mut PgTransaction`），确保表所有权仍归单一模块且多表变更严格原子：',
            '1. `CollectionTaskTxWriter::commit_batch_progress`（表所有者 `02`，调用方 `03`）',
            '2. `ReviewCaseTxWriter::open_auto_case`（表所有者 `06`，调用方 `03`）',
            '3. `BindingTxWriter::revoke_for_privacy_hide`（表所有者 `05`，调用方 `06`）',
            '4. `NotificationTxWriter::enqueue_in_app_and_email`（表所有者 `08`，调用方 `05`/`06`）',
            '5. `ClassificationTxWriter::apply_reclassification`（表所有者 `03`，调用方 `06`）',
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
        'tx_handoffs': ['调用 `share-core` 审计与 Outbox 写入器；导出 `SessionVerifier` 供 `00-foundation` 中间件装配。'],
        'forbidden': ['backend/crates/share-core/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '严格按 DI01—DI03 实现：注册建 pending + 30 分钟一次性激活令牌；SMTP 缺失返回 503 不留半成品账号。',
            '第 6 次登录按账号串行锁定并淘汰最早建立的有效会话；空闲 30 分钟 / 绝对 12 小时双时限。',
            'login 与 get_session 同时返回 `X-CSRF-Token` 响应头与 `SessionView.csrf_token`；`session_id` 为 `public_id`，绝不等于 Cookie 凭据。',
            'set_admin_role 为受限维护命令（internal_only），禁止收回最后一个有效管理员。',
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
            '导出 `CollectionTaskTxWriter::commit_batch_progress(&mut tx, ...)` 供 `03-etl-pipeline` 在批次事务内原子更新游标、四类计数与租约校验。',
            '导出 `ManualSourceTxWriter::ensure_manual_public_source(&mut tx, ...)` 供 `06-governance-taxonomy` 批准补录时登记 `manual_public` 来源。',
        ],
        'forbidden': ['backend/crates/share-core/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '支持 `api`/`html`/`file`/`manual_public` 四类取得方式；新建来源一律 disabled；凭据只存 `credential_ref`（DI07/DI12/DI24/DI31）。',
            'upload_import_file 采用 `multipart/form-data` 二进制上传（JSONL/文本 PDF ≤20MiB），预览 30 分钟有效且单次消费。',
            '每来源最多一个 queued/running/retrying 任务（部分唯一索引兜底）；停止递增 execution_version 并撤销租约。',
            '网络抓取与重定向必须执行逐跳 DNS 解析 IP 检查，阻断本地/回环/私网/云元数据地址，最多 3 次重定向（DI09）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-collection',
    },
    {
        'id': '03-etl-pipeline',
        'title': '多源适配清洗、去重消歧、批次回执与真实连通种子导入',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-etl/', 'docs/dev/agentic/modules/03-etl-pipeline.md'],
        'write_tables': [
            'collection_batch_receipts', 'source_records', 'achievements (ingest)',
            'patent_publication_versions', 'project_annual_fundings', 'scholars (ingest)',
            'scholar_source_mappings', 'contributions (ingest)', 'achievement_organizations',
            'achievement_classifications',
        ],
        'tx_handoffs': [
            '在同一批次事务内调用 `02` 导出的 `CollectionTaskTxWriter::commit_batch_progress` 推进游标与四类计数，并调用 `06` 导出的 `ReviewCaseTxWriter::open_auto_case` 建立自动复核案。',
            '导出 `ClassificationTxWriter::apply_reclassification(&mut tx, ...)` 供 `06` 执行存量重分类。',
        ],
        'forbidden': ['backend/crates/share-core/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '实现 SP01 清洗、SP02 去重与作者消歧；缺申请号专利以 `achievement_id=NULL` 存入 `source_records`。',
            '单批次按 `(task_id, batch_seq)` 唯一回执同事务提交规范数据、来源映射、计数、游标与 Outbox；提交前重检租约与停止状态。',
            '优先实现 OpenAlex（CC0 免费 Key，带稳定作者 ID/机构/关键词）+ 归档 487 条真实四类种子离线导入 + NSF Awards API 适配器。',
            '核心清洗与消歧模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-etl',
    },
    {
        'id': '04-search-projection',
        'title': 'OpenSearch 检索投影、精准置顶加权 BM25、PIT 分页与逐页可见性核对',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-search/', 'docs/dev/agentic/modules/04-search-projection.md'],
        'write_tables': ['outbox_consumer_deliveries (search_projector)', 'OpenSearch: share_works, share_scholars'],
        'tx_handoffs': ['对 PostgreSQL 权威业务表严格只读；消费 `outbox_events` 时仅更新 `consumer_name = search_projector` 的投递行。'],
        'forbidden': ['禁止写 PostgreSQL 业务权威表', 'backend/crates/share-core/'],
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
            '批准/驳回/撤销事务内调用 `08` 导出的 `NotificationTxWriter::enqueue_in_app_and_email(&mut tx, ...)` 写站内通知与异步邮件待办。',
            '导出 `BindingTxWriter::revoke_for_privacy_hide(&mut tx, ...)` 供 `06` 批准 `hide_portal` 时同事务撤销 active 绑定。',
            '只读查询 `06` 拥有的 `organization_email_domains`（status=active）核验机构邮箱域名。',
        ],
        'forbidden': ['backend/crates/share-core/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
        'focus_notes': [
            '保留 04-认领认证接口与规模验收.md 既定 12 条路由；允许 1—5 条公开 HTTPS 材料，禁止私有附件；首次申请 `reason` 可空，多门户须填 `multi_portal_reason`；统一渠道枚举 `email/orcid/manual`。',
            'ORCID `start_orcid` 与 `complete_orcid` 均返回 302 `Location` 重定向，完成回调跳至不含 `code/state` 的同源结果页；换码须在事务外执行。',
            '批准事务锁定门户行 + 校验非自审/双版本/7 天有效证明 + `ux_ownership_bindings_one_active`；冲突使用 SAVEPOINT 回滚并记录 409 + 冲突尝试审计（AC17）。',
            '支持主动解除绑定（DI32 `release_binding`）与绑定争议撤销（不自动转移权限，立即失效旧编辑会话）。',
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
            '导出 `ReviewCaseTxWriter::open_auto_case(&mut tx, ...)` 供 `03` 建自动复核案。',
            '批准 `hide_portal` 时同事务调用 `05` 导出的 `BindingTxWriter::revoke_for_privacy_hide`；批准补录时调用 `02` 导出的 `ManualSourceTxWriter`；治理决定同事务调用 `08` 导出的 `NotificationTxWriter`；重分类调用 `03` 导出的 `ClassificationTxWriter`。',
        ],
        'forbidden': ['backend/crates/share-core/', 'infra/postgres/migrations/0001_initial_schema.sql', '其他 share-mod-* 目录'],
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
        'tx_handoffs': ['对业务权威表严格只读；消费 `outbox_events` 时仅更新 `consumer_name = stats_projector` 的投递行。'],
        'forbidden': ['禁止写 PostgreSQL 业务权威表', 'backend/crates/share-core/'],
        'focus_notes': [
            '前置至波次 1 交付！确保真实连通种子导入后即可演示“A→B→C 最短合作路径 + 逐边论文证据 + 下架后路径消失”。',
            '严格遵循 DI21/AC33/ADR05：受下架影响汇总未刷新前返回 `503 VIEW_REBUILDING`，其余照常；对跨维度组合过滤（如按领域筛选机构排名）由权威已发布表按成果 ID 去重兜底。',
            '严格遵循 DI23：仅已发布论文 confirmed 作者连无向边，超 5000 节点或 200000 边返回 422 `RANGE_TOO_LARGE`，Rust 内存确定性 BFS（按学者 UUID 升序）亚毫秒完成。',
            '核心统计与图计算模块测试行覆盖率目标 ≥80%（课程 NFR09 必查项）。',
        ],
        'verify_cmd': 'cd backend && cargo test -p share-mod-stats',
    },
    {
        'id': '08-audit-ops',
        'title': '审计查询、站内通知、邮件死信重发与分层数据生成器',
        'wave': 'wave1',
        'owner_dirs': ['backend/crates/share-mod-ops/', 'docs/dev/agentic/modules/08-audit-ops.md'],
        'write_tables': ['notifications', 'notification_delivery_attempts', 'outbox_consumer_deliveries (notifier)'],
        'tx_handoffs': ['导出 `NotificationTxWriter::enqueue_in_app_and_email(&mut tx, ...)` 供 `05`/`06` 同事务写站内通知与邮件待办；邮件实际发送保持异步。'],
        'forbidden': ['audit_logs 仅只读查询，禁止删改历史审计', 'backend/crates/share-core/'],
        'focus_notes': [
            '实现管理员审计分页查询（严格脱敏，排除密码/验证码/证明正文）与用户站内通知列表/已读。',
            '实现 notifier 后台进程：对接本地 Mailpit / SMTP，最多 5 次重试转 dead，支持按 `delivery_attempt_id` 精确重发最新死信（DI19/DI31）。',
            '提供三层数据集 CLI 工具：离线导入 487 条真实归档种子、生成 1 万条课程演示闭环集、生成 100 万条 CR02 压测基准集（输出 `dataset_manifest` 校验和）。',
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
        'forbidden': ['backend/', 'frontend/src/api/generated/（仅由脚本自动生成）', 'frontend/src/router/index.ts'],
        'focus_notes': [
            '使用 `openapi-typescript` 从 `docs/dev/contracts/openapi.json` 生成的强类型 `schema.d.ts` 与 `openapi-fetch` 调用接口。',
            '覆盖公开成果/学者检索（分面筛选、排序说明、下架短页提示、真实/模拟范围标识）、四类成果详情页、学者门户页。',
            '使用 ECharts 展示机构排名/领域分布/热词趋势，使用交互式图谱组件展示最多 200 节点合作网络、最短路径高亮与逐边论文证据抽屉。',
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
        'forbidden': ['backend/', 'frontend/src/api/generated/（仅由脚本自动生成）', 'frontend/src/router/index.ts'],
        'focus_notes': [
            '个人侧：注册/激活/登录/改密（从 `login`/`get_session` 同步取得 `csrf_token` 并在写请求附加 `X-CSRF-Token` 与 `Idempotency-Key`）、7 态门户认领向导（1—5 公开 HTTPS 链接）、ORCID 302 回调结果页、门户简介与排序维护、补录/更正与隐私异议。',
            '管理侧：来源登记启停、multipart 文件上传与 30 分钟预览、采集任务进度/停止/恢复、认领审核（含冲突标记与自审提示）、复核队列、治理合并拆分、审计与死信重发。',
            '界面隐藏按钮绝不替代服务端鉴权。',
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
        '  stores: ["PostgreSQL 17", "OpenSearch 2.18", "MinIO/S3", "Mailpit/SMTP"]',
        'authoritative_sources:',
        '  business_rules: "docs/dev/design-input/"',
        '  structured_contracts: "docs/dev/design-input/contracts/"',
        '  openapi: "docs/dev/contracts/openapi.json"',
        '  operation_routing: "docs/dev/contracts/operation-routing.json"',
        '  database_schema: "infra/postgres/migrations/0001_initial_schema.sql"',
        '  architecture: "docs/dev/architecture/02-系统架构设计说明书.md"',
        'rules:',
        '  - "openspec/changes/ 只按编号引用 DI/AC/Operation ID，禁止抄写或改写业务基线正文"',
        '  - "波次 0 (00-foundation) 必须先实现公共中间件、事务 Outbox、5 个跨模块同事务 trait 与 Vue 子路由挂载并冻结，随后放行波次 1 并行"',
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
        '- 需求与业务规则唯一权威来源：[`docs/dev/design-input/`](../../docs/dev/design-input/00-设计输入与阅读顺序.md)\n'
        '- 统一 HTTP 接口契约：[`docs/dev/contracts/openapi.json`](../../docs/dev/contracts/openapi.json)\n'
        '- 活跃开发任务包：[`openspec/changes/`](../changes/README.md)\n\n'
        '当前所有业务模块均处于开发前准备状态（`AC01—AC60` 为 `not_executed`），待各模块验收通过后逐步归档入本目录。\n',
        encoding='utf-8',
    )

    index_lines = [
        '# SHARE 全局并行开发任务包索引（OpenSpec Changes）',
        '',
        '本目录将基线 2.2（97 项逻辑操作、60 项 AC）按“零写冲突 + 显式跨模块同事务 trait”边界拆分为 11 个标准任务包，供 10 名团队成员各自使用 AI 智能体并行认领开发。',
        '',
        '## 启动顺序（严格遵循冻结门槛）',
        '',
        '1. **波次 0（必须先由主控实现并冻结）**：[`00-foundation`](00-foundation/proposal.md) 完成 Axum 公共中间件、SQLx 池、24h 幂等、Outbox 事务封装、5 个跨模块同事务 trait 与 Vue 子路由挂载点，并跑通波次 0 冻结验证。',
        '2. **波次 1（核心闭环 + 合作网络创新，全员并行）**：`01-auth-sessions`、`02-collection-control`、`03-etl-pipeline`、`04-search-projection`、`05-portal-claim`、`07-stats-coauthor`、`08-audit-ops`、`09-web-public`、`10-web-console`（以及 `06-governance-taxonomy` 的波次 1 最小复核/发布子集）。',
        '3. **波次 2（完整治理与课程 1 万条演示）**：`06-governance-taxonomy` 完整治理操作、绑定争议与死信重发。',
        '4. **波次 3（CR02 百万压测与全量 AC 回归）**：在 `08-audit-ops` 冻结百万数据集并完成 AC01—AC60 真实运行归档。',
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

        # Create isolated per-module Agentic evidence file if absent (never overwrite!)
        if mid != '00-foundation':
            mod_ag = agentic_mod_dir / f'{mid}.md'
            if not mod_ag.exists():
                mod_ag.write_text(
                    f'# Agentic Coding 模块记录：`{mid}`\n\n'
                    f'- **对应任务包**：[`openspec/changes/{mid}/`](../../../../openspec/changes/{mid}/proposal.md)\n'
                    f'- **代码提交与测试覆盖率**：待编码填写（仅本模块开发者编辑，避免多人写同一汇总表冲突）\n'
                    f'- **提示词版本与 AI→人工修正案例**：待编码据实记录\n',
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
            '',
            '**允许写入的数据存储对象**：',
            *[f'- `{t}`' for t in m['write_tables']],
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
        else:
            sp.append('- 验证编译、类型检查、契约客户端生成、公共中间件/路由挂载与端到端页面渲染（见 `tasks.md`）。\n')
        (cdir / 'specs/delta.md').write_text('\n'.join(sp) + '\n', encoding='utf-8')

        # Preserve existing tasks.md if already checked off
        tasks_path = cdir / 'tasks.md'
        if not tasks_path.exists() or '- [x]' not in tasks_path.read_text(encoding='utf-8'):
            ag_target = f'`docs/dev/agentic/modules/{mid}.md`' if mid != '00-foundation' else '`docs/dev/agentic/` 汇总表'
            tk = [
                f"# Implementation Tasks: `{mid}`",
                '',
                '- [ ] 1. 通读根目录 `AGENTS.md`、本目录 `proposal.md` 与 `design.md`，确认目录、写表白名单与跨模块同事务 trait。',
                '- [ ] 2. 在独占目录内实现领域类型、严格输入校验（拒绝未知字段）与显式错误映射。',
                '- [ ] 3. 实现仓储层 / 客户端调用，确保双键 UUID、版本号乐观锁、跨模块同事务交接与审计/outbox 写入合规。',
                '- [ ] 4. 挂载路由或入口命令，严格对照 `docs/dev/contracts/openapi.json` 校验路径、状态码与响应结构。',
                f"- [ ] 5. 编写单元测试与 `specs/delta.md` 对应集成测试，运行 `{m['verify_cmd']}` 全部通过。",
                f"- [ ] 6. 在本模块专属证据文件 {ag_target} 登记规范-代码映射、提示词记录与 AI→人工修正案例（主控统一汇编总表）。",
            ]
            tasks_path.write_text('\n'.join(tk) + '\n', encoding='utf-8')

    (OPENSPEC_DIR / 'changes/README.md').write_text('\n'.join(index_lines) + '\n', encoding='utf-8')
    print(f'Generated OpenSpec packages: {len(MODULES)} changes, {assigned_ops}/{len(routing)} ops mapped, {len(covered_acs)}/{len(acc_cases)} ACs mapped')


if __name__ == '__main__':
    main()
