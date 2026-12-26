# SHARE 项目智能体协作宪法

## 1 安全红线与项目范围（最高优先级）

- **零凭据红线**：严禁读取、打印、提交、转发或保存任何密码、API Key、Cookie、会话令牌、SSH 私钥、完整认证请求头以及 `.env` 中的任何凭据。严禁将凭据写入提示词、日志、运行记录或版本库。
- 工作目录为本仓库根目录（跨平台支持 macOS / Linux / Windows WSL2 或 Git Bash；文件读写统一使用 UTF-8）。
- Markdown、JSON 契约、统一 OpenAPI 3.0.0、PlantUML 和 SQL 迁移是现行维护来源；Word、PDF、PPT、PNG 与 `dist/*.zip` 是展示或提交快照。
- 目录按用途分区：`docs/dev/` 为开发参考，`docs/course/` 为课程提交，`docs/archive/` 为停用材料，`dist/` 为课程提交 ZIP，`openspec/` 为规范与归档工作区。
- 正式项目文档只说明多模型协作的分工、差异、取舍和人工责任，不泄露凭据、会话密钥或内部诊断细节。

## 2 多模型协作规则（GPT/Astra · Gemini · DeepSeek）

- 团队按任务复杂度与独立复核需要协作调用多种模型：**GPT / Codex（Astra）**、**Gemini（Carbon / Neon / Helium）** 与 **DeepSeek**。用户明确要求双模型比较或独立复核时，必须真实调用对应模型；简单排版和局部文字修改无需额外调用。
- 独立评审应使用相同任务、来源范围和评审尺度，分别保存提示词、原始回答、材料版本、人工修订和采纳决定，再由主控核对整合。
- 复核模型默认使用**只读**权限与职责；主控负责核对、修改、运行验证与合入。未经明确授权，严禁让两个智能体同时编辑同一文件。
- 评审输出按“问题 → 文件或需求编号 → 依据 → 建议 → 验收场景”组织，并严格区分**观察事实、模型建议、人工决定和待实现/待验证事项**。
- 任何模型意见均不自动成为用户访谈、团队签核、系统运行结果或课程验收结果。

## 3 跨平台只读评审与证据留存

在 macOS / Linux / Windows WSL2（或 Git Bash）下统一使用项目根目录作为工作目录，新评审会话必须显式限定只读权限（如 `.dsh/review.patch.yml` 的 `read-only` 模式或对应工具的只读沙箱），提示词中的“不要修改”不能替代权限配置。

```bash
# 在仓库根目录确认 DeepSeek 只读评审 CLI（示例，按本机安装路径执行）
dsh --version
dsh --profile headless --help

# 普通只读评审
dsh --profile headless --patch ./.dsh/review.patch.yml \
  '只阅读指定文件，输出问题、依据、建议和验收场景；不要修改文件。'
```

- 需要留存审计证据时，将提示词、事件摘要、运行元数据和最终回答写入新的 `docs/dev/records/ai-runs/<日期-任务>/` 目录，不要覆盖已有运行目录。
- 只有进程退出码为 0、存在最终完整回答且无权限/插件启动错误时，才算一次有效调用；失败必须如实记录，严禁把主控生成的内容标成外部模型原始回答。
- 续聊复核只复用同一只读会话 ID；独立评审必须新建会话。

## 4 文档与契约修改规则

- 修改业务规则时同步检查 SRS、SPEC、设计输入、契约 JSON、模型、OpenSpec 规格和验收场景；保留原编号（`FR01`—`FR16`、`BR01`—`BR10`、`NFR01`—`NFR10`、`UC01`—`UC12`、`SP01`—`SP05`、`AT01`—`AT16`），新增规则使用 `DI`/`ADR`/`AC` 编号体系。
- 每项变更记录日期、原因、影响编号、影响对象、验证方式和未完成事项。发现文档与代码冲突时，写明优先适用条款，不用“自行理解”消解矛盾。
- **严禁绕过 `scripts/generate_unified_openapi.py` 手工修改 `docs/dev/contracts/openapi.json`、`docs/dev/contracts/operation-routing.json` 或 `frontend/src/api/generated/schema.d.ts`**。
- 只修改 Markdown、JSON 契约和 PlantUML，然后重新生成 Office/PDF/PPT/PNG；不要直接编辑生成物。
- 保持相对 Markdown 链接有效；移动或归档文件时同步更新相对深度与入口索引。

## 5 验证与交付口径

- 交付前检查 Markdown 链接、JSON 解析与 Schema、OpenAPI 三方双射、状态与操作引用、PlantUML/PNG 配对、敏感信息扫描与对应代码构建测试。
- 报告检查范围、排除项、输入版本和未验证边界。文档检查、Schema 正反例和模型渲染不等于功能、外部服务、性能、恢复或权限验收。
- 验收场景（`AC01`—`AC71`）如实标注验证状态：未在真实系统执行并留存证据的场景必须保持 `not_executed`；严禁虚报测试通过。
- 提交材料使用 `docs/course/deliverables/` 和 `dist/` 中的当前包；旧包、课堂快照和原始证据不能冒充当前基线。

## 6 沟通方式

- 先说明结果，再给出依据、风险和下一步。
- 使用简洁、准确的中文；明确写出对象名称、状态和编号。
- 对不确定、未执行、未验证和未签核事项如实标记，不用夸张结论替代证据。

## 7 后归档时代工程约定（Baseline 3.0 / Architecture 2.0 / OpenSpec）

- **唯一开发权威**：
  - 需求与业务规则：[`docs/dev/design-input/`](docs/dev/design-input/00-设计输入与阅读顺序.md)（`DI01`—`DI36`、138 逻辑操作、`AC01`—`AC71`）
  - 统一接口契约：[`docs/dev/contracts/openapi.json`](docs/dev/contracts/openapi.json)（OpenAPI 3.1.0，`info.version: "3.0.0"`，135 HTTP + 3 `internal_only`）
  - 数据库物理模式：[`infra/postgres/migrations/`](infra/postgres/migrations/)（**Schema v2.20**，`0001`—`0020` 共 20 份迁移、69 张物理表）
  - 系统架构决策：[`docs/dev/architecture/05-架构决策记录ADR.md`](docs/dev/architecture/05-架构决策记录ADR.md)（**Architecture 2.0**，`ADR01`—`ADR13`）
  - `docs/dev/component-design/` 与 `dist/01组-自定义名称8-构件设计成果.zip` 仅作作业 5 历史快照参考。
- **技术栈边界（ADR08—ADR13）**：
  - 后端 `backend/`：Rust Edition 2024 Workspace（`Axum` + `SQLx` + `Tokio` + `Serde`），3 共享 crate + 8 业务模块 crate + 3 服务守护进程 + 8 模块 CLI（详见 [`DEVELOPMENT.md`](DEVELOPMENT.md)）。对外标识统一小写 `public_id uuid`，认证统一 PostgreSQL 服务端 Cookie 会话 + CSRF Token，外部请求结构体一律 `#[serde(deny_unknown_fields)]`。
  - 前端 `frontend/`：Vue 3.5 + TypeScript + Vite 6 + Tailwind v4 + Pinia + Reka UI + `openapi-typescript` / `openapi-fetch` + ECharts 5.6 + Sigma.js v3 WebGL + Graphology WebWorker。
- **当前真实数据流（ADR02 / ADR03 / ADR06 / ADR09—ADR13）**：
  ```text
  多源输入（OpenAlex / OpenAlex Awards / The Lens Patents / 官方公开文件 / 487 真实归档种子 / 离线文件 / 1 万与 100 万基准集）
    → 双池 share-collector（etl_pool(8) 采集与四类成果 ETL + ai_pool(32) AI 自主可逆消歧治理 v4/v5）
    → PostgreSQL 17（Schema v2.20：69 张物理表 + 同事务 Outbox & 审计 + 可逆决策账本）
    → 6 协程 share-projector（OpenSearch v2 双索引 / 分区统计与下架抢占合并 / Team Atlas 星图 / 认领维护 / 通知与 Mailpit / housekeeping 周期自洁）
    → share-api（无锁 Bytes 超图与统计缓存 + 滚动 PIT 池 + /api/v1 统一鉴权、幂等与逐页可见性核对）
    → Vue 3 前端（09 公开站、双模首页与 Sigma.js v3 超图 / 10 工作台与治理后台）
  ```
- **OpenSpec 归档后维护协议**：
  1. 修改任何既有模块前，必须先阅读对应的 As-Built 规格 `openspec/specs/<00..10>.md`（入口见 [`openspec/specs/README.md`](openspec/specs/README.md) 与 [`openspec/specs/00-foundation.md`](openspec/specs/00-foundation.md)）。
  2. 首批 `00`—`10` 基线任务包已归档至 `openspec/changes/archive/`（统一索引见 [`openspec/changes/README.md`](openspec/changes/README.md)）；**任何新增跨模块需求必须在 `openspec/changes/<new-id>/` 新建立项包**，严禁篡改历史归档包。
  3. 严禁修改任务范围外的共享底座或跨模块代码；如需数据库变更，一律新增 `0021+` 幂等迁移，**严禁修改 `0001_initial_schema.sql`**。
- **常用验证门禁（提交前红绿灯）**：
  - 契约派生：`python3 scripts/generate_unified_openapi.py` → `cd frontend && npm run gen:api && git diff --exit-code src/api/generated/schema.d.ts`
  - 后端：`cd backend && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
  - 前端：`cd frontend && npm run type-check && npm run build`
  - 全仓门禁：`make check-all`（文档链接 + JSON/Schema 校验 + OpenAPI 双射 + Rust Workspace 测试）
  - 生产冒烟：`make smoke-prod`（`bash scripts/deploy/smoke_check.sh https://share.ubaa.top`）
- 编码与重大变更须同步在 [`docs/dev/agentic/`](docs/dev/agentic/README.md) 留存规范-代码映射与 AI→人工修正记录，严禁虚报测试结果。
