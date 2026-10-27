# 第三轮 SHARE 设计输入收口复核

**结论**：R213—R217 及上一轮 3 条 S3 均已按当前文件解决；本轮审查范围内**未发现新的 S1/S2 阻断**。`validation.json` 的 `passed` 仅表示结构、字段和 schema 样例校验通过；54 个 AC 仍全部 `not_executed`，不能据此宣称实现验证通过。

## 1 R213—R217 与 S3 核对

| 项 | 结论 | 核对依据 |
| --- | --- | --- |
| R213 治理提案回读 | 关闭 | `responses.json` 的 `ReviewCase` 已含 `proposal/decision_payload/submitted_by/target_type/target_version`；`get_review_case` 明确提交者裁剪视图、无利益冲突管理员完整视图；DI31 规定原提案保存与采用；AC50 覆盖。 |
| R214 关键词排名 | 关闭 | `KeywordTrendRow` 已把 `rank` 列为必填；DI31 明确使用 DI22 竞赛排名；AC51 覆盖。 |
| R215 查询模式 | 关闭 | `SearchQuery.mode` 已必填；`search_achievements`、`list_scholar_achievements` 只接受 `achievement`，`search_scholars` 只接受 `scholar`，错误 422；AC52 覆盖。 |
| R216 空冲突合并 | 关闭 | `FieldChoices` 改为 `minProperties:0`；DI31 明确无冲突接受 `{}`，有冲突必须逐字段给选择；AC53 覆盖。 |
| R217 来源初始状态 | 关闭 | DI31 规定新增来源一律 `disabled`，`save_source` 更新不改状态，只有显式 `set_source_status` 且通过准入、凭据、预算检查才可采集；AC54 覆盖。 |
| S3-1 人员关联状态 | 关闭 | `set_contribution_status` 已限定只设 `unresolved/rejected` 并清空 `scholar_id`；`confirmed` 须走 `link_contributor`。 |
| S3-2 路径错误码 | 关闭 | `get_shortest_path` 已拆分 `422 RANGE_TOO_LARGE` 与 `422 ENDPOINT_OUTSIDE_SCOPE`。 |
| S3-3 预览错误数 | 关闭 | `ImportPreview.invalid_rows` 已明确为 `integer>=0`；逐行问题在 `sample_rows.issues`。 |
| 状态图关联 | 关闭 | `04-认领申请状态图.puml` 已增加 `已提交→待审核`、`待补充→待审核` 的人工核实路径，与 `states.json` 和 DI31 一致。 |

## 2 关联检查

- **结构与覆盖**：90 个操作均有已定义输出；54 个 AC 全部进入 `coverage.json`；35 个 schema 覆盖四类成果详情、统计行、复核载荷、导入预览、公开投影；未发现孤立操作或未映射 AC。
- **复核安全**：`ReviewCase.proposal` 保存原始提案，`decision_payload` 保存决定；提交者只读本人提案和公开决定，管理员读完整依据；治理 `correct` 采用原提案，变更建议须新建关联复核单。该链条可支持“不能暗中替换提案”的审核要求。
- **来源与任务**：新建来源 `disabled`，更新不改状态，启用才允许计划/手动任务；文件任务必须绑定未过期 `preview_id`，API 任务不传；来源、文件、映射变化分别 409/410/422，流程闭合。
- **统计与检索**：关键词行有 `rank`；查询 `mode` 必填并按操作限定；合并空冲突和冲突必选均有 AC；未发现与 DI20—DI23 的新冲突。

## 3 仅余 S3（非阻断，建议同步）

- `set_publication` 的成功描述仍写“隐藏/恢复”，未直接写 `candidate→published`、`pending_review→published`。行为可由 DI10/DI11 与状态表推出，不阻断，但建议补一句，避免前后端对“发布候选”理解不同。
- `get_review_case` 的提交者视图只写“公开决定”，未明确 `decision_payload` 是否裁剪。建议明确：提交者仅得到公开决定摘要，或仅得到与其提案相同的结构化内容；管理员才读完整 `decision_payload`。这是输出裁剪的文案收紧，不是当前流程阻断。

## 4 边界

本轮只完成文档与契约收口。SMTP、ORCID、OpenAlex Key、真实数据接入、百万容量、200/500 VU、备份恢复演练均未执行；Word/PPT 同步和团队签核不作为业务缺口。当前可开展系统设计，但实现后仍须按 54 个 AC 执行功能、权限、并发、恢复和性能测试。
