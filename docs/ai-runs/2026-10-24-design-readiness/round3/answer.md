# 设计输入 v2 收口复核

**范围**：已读 00—08、contracts 全部 JSON、validation.json，以及指定旧材料。结论：**R201—R212 全部关闭**；但仍有 1 个 S1、4 个 S2 跨文件缺口，集中在治理建议回读、统计行、查询模式、空冲突合并、来源初始状态。`validation.json` 的 passed 只证明结构与样例校验，49 个 AC 均 `not_executed`，不代表实现或联调通过。

## 1 R201—R212 核对

| 编号 | 结论 | 依据 |
| --- | --- | --- |
| R201 复核载荷 | 关闭 | `resolve_review_case` 增 `decision_payload`；`ReviewDecisionPayload` 覆盖 link/create/retain/correct/quarantine。 |
| R202 人工值写入 | 关闭 | 新增 `set_manual_override`，保留 `clear_manual_override`。 |
| R203 死信收件人 | 关闭 | `retry_dead_letter` 改收 `delivery_attempt_id`；`DeliveryAttempt` 增 `recipient_id`。 |
| R204 多态输出 | 关闭 | 35 个 schema；统计行、四类 `type_details`、`ReviewCandidate`、`ImportPreviewRow` 均有定义。 |
| R205 文件导入 | 关闭 | 新增 `upload_import_file`；任务收 `preview_id` 与 `mapping_version`，并校验哈希/来源/映射。 |
| R206 候选终止 | 关闭 | 成果/学者增 `rejected`，新增 `reject_candidate`。 |
| R207 人工核实迁移 | 关闭 | 状态表增 `已提交/待补充→待审核`；验证中由既有 `valid_proof_complete_materials` 覆盖。 |
| R208 学者检索 409 | 关闭 | `search_scholars`、`list_scholar_achievements` 均补 400/409/410。 |
| R209 学者合并字段 | 关闭 | `merge_scholars` 收 `field_choices`；DI30 明确 name/biography/别名/领域规则。 |
| R210 映射退役 | 关闭 | 新增 `retire_classification_mapping`。 |
| R211 公开投影 | 关闭 | `PublicAchievement`/`PublicScholar` 去除审核状态、内部来源和决定人。 |
| R212 条件必填 | 关闭 | 每操作有 `required_inputs/optional_inputs/conditional_inputs`；`target_id` 按操作声明。 |

## 2 新发现 S1/S2

**R213（S1）治理建议提交后无法在复核单中读回，管理员不能据此决定。**  
`operations.json` 的 `submit_governance_issue` 收 `governance_proposal`，输出 `ReviewCase`；`responses.json` 的 `ReviewCase` 字段只有 `type/target_id/source_record_version/candidates/evidence/decision/reason/version/...`，没有 `governance_proposal` 或 `decision_payload`。`get_review_case` 同样读不到旧值/建议值。`DI31` 要求 `GovernanceProposal` 明确旧值、建议值、对象和依据，否则审核人只能看到候选和证据。最小修改：`ReviewCase` 增 `proposal:GovernanceProposal|null`（或 `decision_payload`），提交时保存、`get_review_case` 返回、`resolve_review_case` 的 `correct` 直接使用该提案。验收：提交“旧 DOI A→新 DOI B”后，`get_review_case` 返回 A/B/依据；批准后只改该字段，审计含提案。

**R214（S2）关键词趋势行缺 `rank`，与 DI22 冲突。**  
`DI22` 要求关键词每年“固定条数并给出并列 rank”；`payload-schemas.json` 的 `KeywordTrendRow` 必填字段为 `kind/keyword/year/count/year_total/keyword_coverage`，无 `rank`。前端无法显示并列名次，后端只能自造。最小修改：`KeywordTrendRow` 增必填 `rank`（integer≥1）。验收：两词同分均 rank 1，下一词 rank 3；`top_n=20` 时第 20/21 名同分仍只返回固定 20 条并给正确 rank。

**R215（S2）`SearchQuery.mode` 可选，且两个检索操作共用同一 schema，错误模式无守卫。**  
`DI20` 规定查询模式为 `achievement` 或 `scholar`；`SearchQuery` 的 `required` 为空，`mode` 非必填，`search_achievements` 与 `search_scholars` 都只收同一 `search_query`，没有“本操作只允许某模式”的约束。客户端可在学者检索传 `mode=achievement`，或不传模式，设计者只能自行猜默认/拒绝规则。最小修改：将 `mode` 设为必填且按操作 const（或删除 `mode`，由操作决定）；`list_scholar_achievements` 固定 achievement。验收：错误 mode 返回 422；不传 mode 返回 422（若保留字段）；两种检索结果不串。

**R216（S2）`FieldChoices` 至少 1 项，与“只对冲突字段选择”冲突。**  
`DI30` 说成果合并的 `field_choices` 对每个冲突字段明确选择；但 `FieldChoices` 为 `minProperties:1`，`merge_achievements`/`merge_scholars` 又强制必填。两条来源字段完全一致、无冲突时，管理员无法提交空选择，正常去重合并被 422 阻断。最小修改：允许 `{}`（`minProperties:0`），仅当存在冲突时要求对应键；或把 `field_choices` 改为条件必填。验收：两条完全相同的重复记录用空 `field_choices` 合并成功；有冲突时缺键 422。

**R217（S2）新来源的初始状态未定义，`SourceSpec` 不含 `status`。**  
`DI06` 的 DataSource 有 `enabled/disabled/blocked`；`SourceSpec` 必填字段不含 `status`；`save_source` 只写“创建/更新来源”，未说创建后是 enabled 还是 disabled。`DI07` 又分别规定 OpenAlex、NSF/NIH/Nobel “默认disabled”，Crossref/arXiv 等准备接入。设计者必须猜：若默认 enabled，OpenAlex 可能在无 Key 时被计划任务取用；若默认 disabled，其他来源需额外启用。最小修改：明确“新建来源一律 disabled，须 `set_source_status` 启用”，或在 `SourceSpec` 增 `status` 并给默认值。验收：新建 OpenAlex 为 disabled 且无计划任务；Crossref 创建后显式启用才可建任务。

## 3 S3（非阻断，建议同步）

- `set_contribution_status` 的 success 写“confirmed/unresolved/rejected 明确转换”，但 `contribution_status` 枚举只有 `unresolved/rejected`；建议改为“仅撤销/拒绝已有 confirmed 关联”。
- `get_shortest_path` 的 422 仍合并 `range_too_large_or_endpoint_outside`，与 DI23 的 `ENDPOINT_OUTSIDE_SCOPE` 分开提示不一致；建议拆分 code 或用 details 区分。
- `ImportPreview.invalid_rows` 未给类型；建议明确为 `ImportIssue[]` 或整数计数，避免前端猜。

**边界说明**：本轮只完成文档与契约收口。SMTP、ORCID、OpenAlex Key、真实数据接入、百万容量、200/500 VU、备份恢复演练均未执行，仍属实施测试风险；不得把 `validation.json` 的 schema 通过或 AC 设计写成系统验收通过。
