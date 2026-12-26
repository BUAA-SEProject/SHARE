# Agentic Coding 实践证据目录（课程任务书第三章交付落点）

> 适用基线：**Baseline 3.0（2026-12-26）· Architecture 2.0（ADR01—ADR13）· OpenAPI 3.0.0（138 操作：135 HTTP + 3 `internal_only`）· Schema v2.20（20 份迁移、69 张物理表）**

本目录沉淀编码、跨模块集成、生产演进与隔离库实测全流程的 Agentic Coding 真实证据，对应课程实践任务书第三章全部六项要求（NFR10）：

| 文件 | 对应任务书要求 | 维护方式与当前基线 |
| --- | --- | --- |
| [`01-规范与代码对应表.md`](01-规范与代码对应表.md) | （一）规范驱动开发（SDD）：规范—代码—测试对应关系 | 对齐 11 份 As-Built 规范（`openspec/specs/00..10.md`）、138 项逻辑操作、69 张物理表与 8 个模块 CLI |
| [`02-提示词资产清单.md`](02-提示词资产清单.md) | （六）提示词资产管理：用途、版本、防御性设计、效果评估 | 纳入 Git 版本管理，只追加新版本（现收录 `PROMPT-01` 至 `PROMPT-10`） |
| [`03-AI生成与人工修正案例.md`](03-AI生成与人工修正案例.md) | （三）代码智能体深度应用：关键“AI 生成→人工修正”实证案例 | 基于真实审查与 `git log` 实证增量记录（现收录案例 01–12，严禁编造） |
| [`04-AI与人工审查对比及覆盖率追踪.md`](04-AI与人工审查对比及覆盖率追踪.md) | （五）AI Gold Zone / Human Zone 审查对比；至少 3 个核心模块行覆盖率 ≥80% | 记录 2026-12-26 隔离库全量迁移、Clippy、586 项默认测试及 `cargo-llvm-cov` 逐 crate 实测覆盖率 |
| `modules/<module-id>.md`（10 份独立模块记录） | （一）/（三）/（五）/（六）各模块独占开发留证与基线 3.0 演进收口 | 保留并行开发原始提示词与过程记录，同步归档链接（`openspec/changes/archive/`）与 As-Built 规范链接（`openspec/specs/`） |

相关协同与审计入口：
- 根目录 [`AGENTS.md`](../../../AGENTS.md)：对应任务书第三章（二）项目上下文文件与多模型协作宪法；
- [`openspec/specs/README.md`](../../../openspec/specs/README.md) 与 [`openspec/changes/README.md`](../../../openspec/changes/README.md)：落实（一）SDD 与（四）上下文工程/防御性提示约束（首批 `00`–`10` 基线包已正式归档至 `openspec/changes/archive/`，现行规格以 `openspec/specs/00..10.md` 为准）；
- [`2026-12-26-基线3.0与架构2.0全量同步记录.md`](../records/reviews/2026-12-26-基线3.0与架构2.0全量同步记录.md)：本次全量文档/契约/OpenSpec/覆盖率同步的治理审查与验证口径记录。
