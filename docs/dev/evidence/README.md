# 证据与历史记录

本目录保存外部来源原件、数据源实测输入和历史材料清单。证据用于追溯资料来源、接口观察和当时状态，不直接覆盖现行规范；现行规则与契约以 **Baseline 3.0 / OpenAPI 3.0.0（138 操作 / 71 AC）** 的 [`docs/dev/design-input/`](../design-input/00-设计输入与阅读顺序.md) 与 [`docs/dev/contracts/openapi.json`](../contracts/openapi.json) 为准。

## 目录内容

- `research-sources/`：外部调研与数据源报告原件（Word）及说明。
- `data-source-tests/`：数据源实测的请求记录、原始响应、解析结果、PDF 输入与工具说明（其中 `2026-10-24/normalized-records.jsonl` 作为 487 条真实归档种子输入供 `gen-dataset` 校验与生成）。
- [current-material-manifest.json](current-material-manifest.json)：历史整理阶段的材料清单快照（不含实时运行态与后续代码变更）。

## 关联记录位置

- 多模型独立评审的提示词、原始答复与取舍记录：[`docs/dev/records/ai-runs/`](../records/)
- 集成与基线收敛验证记录：[2026-12-23 集成验证记录](../records/integration-verification-2026-12-23.md)
- Agentic Coding 规范-代码映射与人工修正案例：[Agentic 交付目录](../agentic/README.md)
- 性能基准与压测工具：[`scripts/bench/README.md`](../../../scripts/bench/README.md)

## 证据边界声明

证据目录中的“已保存/已完成”仅代表原始材料或某次探测观察已经留存，**不自动代表**全部功能、外部服务（如公网 ORCID）、百万级稳态性能、灾备恢复或全部 71 项验收场景（`AC01`—`AC71`）均已通过；未执行的事项保持 `not_executed`。
