# SHARE 设计输入 v2 复核（只读）

**结论**：v2 已关闭第一轮多数主干缺口，采集、认领、快照、统计、图边界、保留备份已有可执行规则。剩余问题集中在**多态输出结构、复核决定载荷、人工值写入、文件导入链、候选终止状态、死信收件人**。以下均为文档可定位的冲突或缺口，未把技术路由、DDL、外部联调当缺陷。

## 1 DS01—DS13 复核

| 原问题 | 结论 | 依据与残留 |
| --- | --- | --- |
| DS01 账号/管理员/找回 | 部分 | DI01—DI03、AC01—AC04 已覆盖；pending 24 小时到期清理无状态/操作，用户名邮箱何时可复用未定。 |
| DS02 学者/门户创建 | 部分 | DI10、DI08 已定强 ID/仅姓名/人工确认；无“拒绝来源人员关联”和 candidate 发布/终止操作。 |
| DS03 成果发布/补录 | 部分 | DI11—DI12、Submission 已分离；pending_review 无驳回/丢弃路径（R206）。 |
| DS04 合并/拆分绑定 | 关闭 | DI14 明确被吸收者无 active 绑定、拆分原 ID 保留绑定；AC23—AC24 可验。 |
| DS05 人工值/分类版本 | 部分 | DI13、DI15 已定字段级保护和存量重分类；缺人工值写入操作（R202）、映射退役操作（R210）。 |
| DS06 快照/撤权 | 关闭 | DI21 改为 public_visibility_version 失效旧游标，410/503 明确；学者搜索 409 遗漏见 R208。 |
| DS07 统计口径 | 部分 | DI22 已定机构角色、并列、Top-N、热词；StatisticsResult.rows 无字段定义（R204）。 |
| DS08 来源准入/映射/频率 | 部分 | DI07—DI09 已定来源状态、逐源计划和失败处理；文件上传与预览确认未入操作链（R205）。 |
| DS09 认领材料/版本 | 部分 | DI18 已定材料、双版本、过期；人工核实的状态迁移与状态表不一致（R207）。 |
| DS10 合作图边界 | 关闭 | DI23 明确 5000 节点/200000 边、200 展示、长路径列表、证据分页。 |
| DS11 通知失败 | 部分 | DI19 已定站内同事务、邮件 5 次重试、死信重发；死信无法定位收件人（R203）。 |
| DS12 输入/分页/错误 | 部分 | DI20/DI21 已定边界；学者检索旧游标 409 未写入契约（R208）。 |
| DS13 保留/备份/部署 | 关闭 | DI26 给出 365 天、证明 30 天、RPO 24h/RTO 4h、恢复演练；AC36 可验。 |

## 2 新增阻断问题（R201 起）

**R201（S1）复核决定没有承载载荷，`resolve_review_case` 无法执行 `create/link/correct`。**  
`operations.json` 仅收 `case_id、expected_version、decision、evidence、reason`；`decision` 含 `create/link/correct`，但没有 `scholar_spec`、`candidate_id`、`patch`。`DI15` 要求按问题类型作出这些决定。建议增加 `decision_payload` 分支必填：`create`→学者/成果 spec；`link`→候选 ID+目标 ID；`correct`→字段名/新值/证据；`retain_separate/quarantine/out_of_scope`→理由；并定义 `ReviewCase.candidates` 结构。验收：缺载荷 422；`correct` 只改指定字段；`create` 生成可发布对象。

**R202（S1）只有清除人工值，没有写入人工值。**  
`operations.json` 有 `clear_manual_override`，无 `set_manual_override`；`resolve_review_case` 的 `evidence` 是字符串，不能表达字段值。`DI13` 明确管理员可在冲突中选择来源值或输入人工值。建议新增 `set_manual_override(target_id, field_name, manual_value` 或 `source_record_id+version, evidence, expected_version, reason)`，并让复核决定调用它。验收：人工题名冻结、其他字段仍更新；清除时必须指定重采来源版本。

**R203（S1）死信重发不能定位到具体收件人。**  
`DI19` 以“事件 ID+接收账号”唯一；`retry_dead_letter` 只收 `notification_event_id`，`DeliveryAttempt` 与 `list_dead_letters` 均无 `recipient_id`。同一待办事件发给多名管理员时，无法只重发失败者。建议 `DeliveryAttempt` 增加 `recipient_id`，重发改收 `delivery_attempt_id` 或 `recipient_id`；列表返回收件人。验收：同事件两收件人一死信，只重发该人，不重复站内通知、不重复业务决定。

**R204（S1）关键多态输出只有容器名，设计者仍需自造字段。**  
`responses.json` 的 `StatisticsResult.rows`、`Achievement.type_details`、`ReviewCase.candidates`、`ImportPreview.sample_rows` 均无子结构；`AC27` 要求 `rank`，`DI06` 四类专属字段也没有 JSON 键名。建议定义 `oneOf`：统计行按 `institution_ranking/topic_distribution/keyword_trend` 分别给 `rank/id/name/count` 等；成果 `type_details` 按四类给字段；复核候选给 `candidate_type/id/version/evidence`；预览行给原字段与映射结果。验收：四类详情、三类统计、复核候选、预览均能按 schema 校验。

**R205（S1）文件导入缺上传操作，预览确认也未绑定任务。**  
`preview_import` 与 `create_collection_task` 都收 `file_ref`，但操作清单无上传/登记文件操作；`preview_id` 未被 `create_collection_task` 使用，后者也无 `mapping_version`。`DI09` 要求先预览最多 20 条并确认来源、类型、映射版本后建任务。建议新增 `upload_import_file` 返回 `file_ref/hash/size/format`；建任务改收 `preview_id`（或 `file_ref+mapping_version`），校验预览未过期、哈希/来源/映射一致。验收：未预览不能建任务；换文件或映射返回 409。

**R206（S1）pending_review 成果与 candidate 学者没有终止路径。**  
`states.achievement` 只有 `pending_review→published`；`states.scholar` 只有 `candidate→published`，无 rejected/discarded；`set_publication` 的布尔值也表达不了。`DI11` 明确复核候选可保留原成果，候选本身必须能终止。建议新增 `pending_review→rejected`、`candidate→rejected`（或 `discarded`）及 `reject_candidate` 操作，终态不公开、不计数、保留证据。验收：不合并的候选可关闭，公开检索与统计均无该对象。

**R207（S2）人工核实“材料完整则进入待审核”与状态表不一致。**  
`DI18` 的 `record_manual_proof` 成功语允许直接进入待审核；`states.claim` 只有 `已提交→验证中(start_verification)`、`验证中→待审核`，无 manual 事件或 `已提交→待审核`。建议二选一：人工核实前必须先 `start_verification`；或增加 `[已提交, manual_verified_complete, 待审核]`。验收：已提交状态直接人工核实的最终状态可预测，且审计只记一次。

**R208（S2）学者检索旧游标 409 未写入契约。**  
`DI21` 规定换参数旧游标返回 409 QUERY_CHANGED；`search_achievements` 有 409，`search_scholars` 无 409，`list_scholar_achievements` 无 409/400。建议两操作补 `409 QUERY_CHANGED`、`400 INVALID_CURSOR`。验收：换参数旧游标 409，损坏游标 400。

**R209（S2）学者合并没有字段采用规则。**  
`merge_achievements` 有 `field_choices`，`merge_scholars` 没有；`DI14` 只讲来源映射和 confirmed 关联合并，未说姓名、别名、简介、领域、公开状态采用谁。建议增加 `field_choices`，或固定“保留者姓名/简介优先，别名与领域并集，简介差异须选择”。验收：两学者简介/领域不同，合并结果唯一且可审计。

**R210（S2）映射退役状态可达但无操作。**  
`states.mapping` 有 `approved→retired`，操作清单无 `retire_classification_mapping`；`approve_classification_mapping` 只说“旧版可 retired”。建议新增该操作，收 `mapping_id、expected_version、reason`。验收：retired 不再用于新入库，旧记录仍可追溯。

**R211（S2）公共成果输出未定义裁剪。**  
`Achievement` 公共响应含 `classifications`、`source_refs`；`DI06` 的 `Classification` 含审核状态，`source_refs` 可含内部质量信息。`DI20` 只排除认领证据和内部审核备注，未给公共投影规则。建议定义 `PublicAchievement` 与 `AdminAchievement`：公共版去除审核状态、内部来源/质量状态、人工决定。验收：公众看不到审核状态与内部备注，管理员仍可查。

**R212（S2）条件必填字段与 `required:false` 冲突。**  
`fields.json` 中 `target_id` 为 `required:false`，但 `save_correction`、`clear_manual_override` 必须指定目标；`save_source` 输入无 `source_id`，更新仅靠未写明的 `source_spec.id`。建议按操作声明 create/update 条件：上述两操作 `target_id` 必填；`save_source` 增加 `source_id` 或明确 `source_spec.id` 为更新键。验收：缺目标 422；创建/更新分支可判定。
