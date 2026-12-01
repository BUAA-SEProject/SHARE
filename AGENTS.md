# SHARE 项目智能体工作约定

## 1 项目范围

- 工作目录为本仓库根目录（跨平台支持 macOS / Linux / Windows WSL2 或 Git Bash；文件读写统一使用 UTF-8）。
- Markdown、JSON 契约、PlantUML 和验收模板是当前维护来源；Word、PDF、PPT 和 PNG 是展示或提交快照。
- 目录按用途分区：`docs/dev` 为开发参考（需求、设计输入、架构、证据、过程记录），`docs/course` 为课程提交（课程要求、生成的提交文件、阅读版），`docs/archive` 为停用材料，`dist` 为提交 ZIP。
- 第 1 组使用 GPT，第 2 组使用 DeepSeek。正式项目文档只说明两组的分工、差异、取舍和人工责任，不写运行器、会话、退出码或内部诊断细节。
- 不读取、打印、提交或保存密码、API Key、Cookie、令牌、完整请求头和其他凭据。不要把凭据写入提示词、运行记录或版本库。

## 2 DeepSeek 协作规则

- 用户明确要求 DeepSeek、双模型比较或独立复核时，必须真实调用；简单排版和局部文字修改不需要额外调用。
- 两组应使用相同任务、来源范围和评审尺度。分别保存提示词、原始回答、材料版本、人工修订和采纳决定，再进行整合。
- DeepSeek 默认负责只读分析和复核，主控负责核对、修改和验证。未经明确授权，不让两个智能体同时修改同一文件。
- 评审输出按“问题 → 文件或需求编号 → 依据 → 建议 → 验收场景”组织，并区分观察事实、模型建议、人工决定和待实现事项。
- 模型意见不自动成为用户访谈、团队签核、系统运行结果或课程验收结果。

## 3 只读评审调用

项目评审使用 `.dsh/review.patch.yml`，新会话必须显式使用 `read-only` 权限。提示词中的“不要修改”不能替代权限配置；不要启动交互式 Web 界面。

先确认命令和版本：

```powershell
Set-Location 'D:\Code\SHARE'
dsh --version
dsh --profile headless --help
```

普通评审使用：

```powershell
dsh --profile headless --patch '.\.dsh\review.patch.yml' '只阅读指定文件，输出问题、依据、建议和验收场景；不要修改文件。'
```

需要留存证据时使用 `--json -`，将提示词、事件摘要、运行元数据和最终回答保存到新的 `docs/dev/records/ai-runs/<日期-任务>/` 目录。不要覆盖已有运行目录。

一次调用只有同时满足以下条件才算完成：

1. 进程退出码为 0。
2. 存在最终 `final` 事件和最终回答。
3. 最后的 `status / turn_end` 原因是 `completed`。
4. 没有 `unknown preset`、`did not activate`、权限错误或其他启动诊断。

如果只得到部分输出，或权限插件没有启用，记录为失败并检查日志；不要把主控生成的内容标成 DeepSeek 原始回答。继续任务时只使用同一只读会话的真实 ID；独立评审必须新建会话。

## 4 文档修改规则

- 修改业务规则时同步检查 SRS、SPEC、设计输入、契约、模型和验收场景。保留原编号，新增规则使用现有 DI/AC 编号体系。
- 每项变更记录日期、原因、影响编号、影响对象、验证方式和未完成事项。发现冲突时写出优先适用条款，不用“自行理解”解决。
- 只修改 Markdown 和结构化契约，然后重新生成 Word、PDF、PPT 和 PNG。不要直接编辑生成物。
- 保持当前链接有效；移动文件时同步更新相对链接、生成脚本和材料包清单。
- 文档检查、Schema 正反例、模型渲染和材料包校验不等于功能、外部服务、性能、恢复或权限验收。

## 5 验证与交付

- 交付前检查 Markdown 链接、JSON 解析和 Schema、状态与操作引用、PlantUML/PNG 配对、Office ZIP 结构、占位符、敏感信息和材料包内容。
- 报告检查范围、排除项、输入版本和未验证边界。当前验收场景保持 `not_executed`，直到真实系统运行并留存证据。
- 提交材料使用 `docs/course/deliverables` 和 `dist` 中的当前包；旧包、课堂快照和原始证据不能冒充当前基线。

## 6 沟通方式

- 先说明结果，再给出依据、风险和下一步。
- 使用简洁、准确的中文；明确写出对象名称、状态和编号。
- 对不确定、未执行和未签核事项如实标记，不用夸张结论替代证据。

## 7 多智能体并行开发约定（Baseline 2.2 / Architecture 1.4 / OpenSpec）

- **唯一开发权威**：可观察业务行为以 `docs/dev/design-input/`（DI01—DI32、97 操作、60 AC）、`docs/dev/contracts/openapi.json`（OpenAPI 3.1.0）与 `infra/postgres/migrations/0001_initial_schema.sql`（Schema v2）为准；`dist/01组-自定义名称8-构件设计成果.zip` 仅作课程快照与 UI 布局参考。
- **技术栈边界（ADR08）**：后端为 `backend/`（Rust Cargo Workspace：`Axum` + `SQLx` + `Serde`），前端为 `frontend/`（Vue 3 + TypeScript + Vite + `openapi-typescript` + `echarts`）；对外标识统一小写 `public_id uuid`，认证统一 PostgreSQL 服务端 Cookie 会话 + CSRF Token，外部请求结构体一律 `#[serde(deny_unknown_fields)]`。
- **核心数据流（ADR02 / ADR03 / ADR06）**：
  `多源输入（OpenAlex / NSF / 487 真实归档种子 / 离线文件 / 1 万与 100 万基准集）` → `share-collector`（`02` 调度控制 + `03` 四类成果 ETL 清洗/去重消歧/批次回执） → `PostgreSQL 17 权威库 + 同事务 Outbox & 审计` → `share-projector`（`04` OpenSearch 双索引投影 / `07` 统计汇总投影 / `08` 站内通知与 Mailpit 异步邮件） → `share-api`（`/api/v1` 统一鉴权、幂等与逐页可见性核对） → `Vue 3 前端`（`09` 公开站与图谱 / `10` 工作台与治理后台）。
- **常用开发与验证命令**：
  - 本地环境与中间件：`make env`、`make infra-up`、`make init-storage`（初始化 RustFS/S3 私有桶）、`make verify-schema`、`make init-search`、`make verify-search`
  - 后端检查与启动：`cd backend && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`；运行服务：`cargo run -p share-api`、`cargo run -p share-collector -- --once`、`cargo run -p share-projector -- --once`；`internal_only` CLI 放在对应模块 crate 的 `[[bin]]`（如 `cargo run -p share-mod-auth --bin set-admin-role`、`cargo run -p share-mod-ops --bin gen-dataset`）；覆盖率：`cargo llvm-cov -p share-mod-etl -p share-mod-search -p share-mod-stats --summary-only`
  - 前端检查与启动：`cd frontend && npm run gen:api && npm run type-check && npm run build`；开发服：`npm run dev`
  - 全仓契约与链接门禁：`make check-all`（自动加载 `.env` 并跑文档、契约与 Rust 测试）
- **OpenSpec 使用方法与模块隔离（无需安装外部 CLI，详见 `openspec/README.md`）**：
  1. 接手模块前必读 `openspec/specs/00-foundation.md`（含冻结的 7 个跨模块 trait、Outbox 事件字典、`08`→`03` 数据集格式、前后端共享路由表与单模块测试范例）及本包 `openspec/changes/<change-id>/{proposal.md,design.md,specs/delta.md,tasks.md}`。
  2. 编码前先按 `proposal.md` 接口组细化 `tasks.md`，每完成 2 项勾选 `- [x]` 并向人工汇报；严禁修改 `proposal.md` / `design.md` / `specs/delta.md` 降级需求。
  3. 严禁修改白名单外的共享文件（如 `share-core`、`share-storage`、已锁定迁移、`apps/*`、`frontend/src/router/index.ts`、`frontend/package.json` 或其他 `share-mod-*` 目录）；后端模块可在自身 `share-mod-*/Cargo.toml` 新增依赖并提交随之更新的 `backend/Cargo.lock`（冲突由集成负责人统一合并），写共享基础表统一调用 `share-storage` 辅助函数；如遇底座缺口立即停止并上报。
  4. PR 合入并验收通过后，由集成负责人将既成能力归档至 `openspec/specs/<change-id>.md` 与 `openspec/changes/archive/`。
- **提交前红绿灯**：运行对应模块验证命令与 `make check-all`；严禁虚报测试通过；编码期同步在 `docs/dev/agentic/modules/<change-id>.md` 如实留存规范-代码映射、五类 AI 应用记录、完整提示词与 AI→人工修正真实案例。

