# SHARE OpenSpec 使用指南（仓内原生规范驱动开发）

本仓库采用 **OpenSpec 仓内原生目录协议（Repo-Native Spec-Driven）**：**无需安装任何 OpenSpec CLI 插件**，无论组员使用 Antigravity、Claude Code、Codex、Cursor 还是 Copilot，直接读取本目录文件即可按统一合同并行开发。

## 1 目录结构与角色

| 路径 | 角色 | 谁可以改 |
| --- | --- | --- |
| [`DISPATCH.md`](DISPATCH.md) | 10 人认领总表、一键启动 Agent 提示词与 M1—M3 验收门槛 | 团队负责人填写认领表 |
| [`config.yaml`](config.yaml) | 全局技术栈、权威基线路径与模块清单 | 由脚本生成，不手改 |
| [`changes/<change-id>/`](changes/README.md) | **活跃开发中的模块任务包**（`01`—`10`） | 仅允许在开发过程中勾选本模块的 `tasks.md` |
| [`specs/`](specs/README.md) | **已通过自动化验收的既成规格（As-Built）**，当前已归档 [`00-foundation.md`](specs/00-foundation.md) | 模块验收合入 `main` 后由集成负责人归档 |
| `changes/archive/` | 已完成并归档的历史任务包 | 集成负责人维护 |

## 2 每个任务包 4 份文件怎么用

接手任一模块 `openspec/changes/<change-id>/` 时，按顺序阅读并执行：

1. **`proposal.md`（范围与防撞车合同）**：先看清楚你的**独占目录白名单**、**允许写入的数据库表**、**跨模块同事务 `state.tx_services` trait**，以及本模块必须实现的全部 `Operation ID`（路由、鉴权、是否需要 HTTP `Idempotency-Key`）。
2. **`design.md`（技术约束与避坑指南）**：看清关键业务反例、配置读取方式、冻结路由/事件常量和本地自检命令。
3. **`specs/delta.md`（验收用例清单）**：后端对照其中的 `ACxx` 编写自动化测试；前端对照 `FE-*` 场景完成页面交互与构建验证。
4. **`tasks.md`（可执行进度清单）**：开始写代码前，先按 `proposal.md` 的接口组把 `tasks.md` 细化为原子子项；每完成 2 个子项即把 `- [ ]` 勾选为 `- [x]`，并暂停向组员汇报当前 `git diff` 与测试输出。

## 3 变更与缺口处理铁律

- **禁止修改 `proposal.md`、`design.md`、`specs/delta.md` 来降级需求或绕过白名单**；这些文件由权威基线 `docs/dev/design-input/` 与 `docs/dev/contracts/openapi.json` 生成。
- **如遇到共享底座缺口、跨模块契约缺失或基线矛盾**：立即停止编码并上报集成负责人，由 `00-foundation` 统一修补后同步给全员，严禁私自修改 `share-core`、`share-storage`、`backend/apps/*` 或他模块代码。
- **如果本地安装了 OpenSpec CLI**：可将其作为只读视图查看目录，但禁止用 CLI 覆盖已生成的 `proposal.md` / `specs/delta.md`。

## 4 从领任务到归档的 5 步闭环

1. 在群内确认认领模块并填入 [`DISPATCH.md`](DISPATCH.md)，切出分支 `git checkout -b feat/<change-id>`。
2. 将 [`DISPATCH.md`](DISPATCH.md) 第三节的一键启动提示词复制给你的 Agent（替换 `<change-id>`）。
3. 仅在白名单内编码，按 `tasks.md` 每 2 项勾选并人工复核一次。
4. 提交 PR 前跑通模块验证命令、`cargo clippy --workspace --all-targets -- -D warnings`（后端）或 `npm run gen:api && npm run type-check && npm run build`（前端）以及 `make check-all`，并填好本模块专属证据文件 `docs/dev/agentic/modules/<change-id>.md`。
5. PR 合并并通过联调验收后，由集成负责人将既成能力写入 `openspec/specs/<change-id>.md`，并将原目录归档至 `openspec/changes/archive/`。
