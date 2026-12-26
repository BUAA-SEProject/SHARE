# Verification Scenarios: `06-governance-taxonomy`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC09 (`link_contributor`)
- **Given**：两位同名学者与一个只有姓名的来源作者
- **When**：人工确认前后分别检索
- **Then**：确认前不建同名合并/合作边；确认后只关联指定学者
- **涉及操作**：`link_contributor, create_scholar, search_scholars`

## AC10 (`approve_classification_mapping`)
- **Given**：旧记录使用v1，新映射v2已批准
- **When**：新入库，再手动重分类
- **Then**：新记录用v2；旧记录仍v1直到重分类；人工分类不被覆盖
- **涉及操作**：`approve_classification_mapping, save_topic, list_topics, save_classification_mapping, list_mappings, reclassify_records, get_reclassification_task`

## AC12 (`set_publication`)
- **Given**：有活动搜索/统计/关系快照
- **When**：下架一篇成果后读取旧游标与边
- **Then**：详情404；旧游标对应页与新查询均逐页核对权威公开状态并移除该对象，给出visibility_adjusted与removed_in_page；total按索引查询时刻命中数报告且不暴露已下架对象详情；受影响统计/边不返回已下架数据
- **涉及操作**：`set_publication`

## AC19 (`submit_submission`)
- **Given**：已绑定用户有补录草稿
- **When**：提交、修改冻结稿、管理员批准
- **Then**：提交前后均不公开；冻结稿不能改；合格批准后发布并记录来源
- **涉及操作**：`submit_submission, save_submission, withdraw_submission, decide_submission, list_submissions_and_corrections, get_submission_or_correction`

## AC20 (`decide_correction`)
- **Given**：管理员人工改过题名
- **When**：新来源改变题名并补充未知日期
- **Then**：题名保持人工值并建冲突，独立未知日期可补充；清除人工值须指定来源版本
- **涉及操作**：`decide_correction`

## AC21 (`merge_achievements`)
- **Given**：同类型两项成果、各有来源和作者
- **When**：按明确保留ID合并
- **Then**：一个成果计数；旧ID给更正说明；原始来源和历史可追溯
- **涉及操作**：`merge_achievements`

## AC22 (`split_achievement`)
- **Given**：一个误合并成果有4条来源
- **When**：遗漏一条分组；然后完整分组
- **Then**：遗漏时拒绝；完整分组创建新ID，旧ID指向全部新ID且不计数
- **涉及操作**：`split_achievement`

## AC23 (`merge_scholars`)
- **Given**：两个学者都有active绑定
- **When**：尝试合并；经独立争议撤销被吸收者绑定后再合并
- **Then**：先409；条件齐全后只保留原保留ID绑定，无自动转移权限
- **涉及操作**：`merge_scholars`

## AC24 (`split_scholar`)
- **Given**：原学者已认领，无未决申请或争议
- **When**：按完整来源和署名分组拆分
- **Then**：原ID保留绑定；新ID未认领，旧所有者不能编辑新门户
- **涉及操作**：`split_scholar`

## AC37 (`resolve_review_case`)
- **Given**：待复核需要create/link/correct
- **When**：缺分支载荷后再补齐正确载荷
- **Then**：缺载荷422无变更；正确载荷只处理指定对象，返回确定候选/结果
- **涉及操作**：`resolve_review_case, list_review_cases, get_review_case`

## AC38 (`set_manual_override`)
- **Given**：已有来源题名
- **When**：管理员写人工值、后续自动更新、再明确解除
- **Then**：人工字段冻结，其他字段照常更新；清除采用明确来源版本
- **涉及操作**：`set_manual_override, clear_manual_override`

## AC41 (`reject_candidate`)
- **Given**：待复核成果和候选学者
- **When**：管理员拒绝
- **Then**：状态rejected，公开查询统计不含，原始依据保留
- **涉及操作**：`reject_candidate`

## AC44 (`merge_scholars`)
- **Given**：两个允许合并学者的姓名/简介不同
- **When**：未明确字段选择再提供完整选择
- **Then**：未选择拒绝；明确后唯一结果，别名/领域规则可追踪
- **涉及操作**：`merge_scholars`

## AC45 (`retire_classification_mapping`)
- **Given**：approved映射
- **When**：退役后尝试新任务
- **Then**：新任务拒绝使用retired，旧记录保留版本和依据
- **涉及操作**：`retire_classification_mapping`

## AC48 (`save_correction`)
- **Given**：修改目标与版本必需
- **When**：缺target_id或错误创建/更新版本
- **Then**：422，不能产生无目标更正或不明确的更新
- **涉及操作**：`save_correction, submit_correction, withdraw_correction`

## AC49 (`submit_governance_issue`)
- **Given**：本人被错误关联论文
- **When**：提出解除本人关联异议，其他管理员核实处理
- **Then**：提交不直接删除关联；本人不可自审；依据不足保留并解释，确认错误后仅撤除指定关联并失效旧公开视图
- **涉及操作**：`submit_governance_issue, resolve_review_case, set_contribution_status`

## AC50 (`submit_governance_issue`)
- **Given**：现有DOI A被确认录错
- **When**：提交建议A到B后管理员读取复核单
- **Then**：回读包含原值A、建议B、依据及提交人；批准只改目标字段，审计关联提案
- **涉及操作**：`submit_governance_issue`

## AC53 (`merge_achievements`)
- **Given**：两条重复记录非身份字段无冲突
- **When**：提供空field_choices合并
- **Then**：允许空对象；存在冲突时缺对应选择422
- **涉及操作**：`merge_achievements`

## AC55 (`decide_privacy_request`)
- **Given**：已绑定门户的学者经机构邮箱核实后提交hide_portal
- **When**：非涉事管理员批准；绑定所有者和异议人本人尝试审核
- **Then**：本人审核403；批准后学者hidden，检索/门户/人员统计/合作边均不含该学者，成果仍可读但不链接门户；绑定revoked(privacy_hidden)；审计一条
- **涉及操作**：`decide_privacy_request, submit_privacy_request`

## AC57 (`decide_claim`)
- **Given**：账号已绑定门户A，申请门户B且B疑似A的重复实体
- **When**：不写理由提交；写理由后管理员审核
- **Then**：缺理由422；管理员判定重复实体时只能要求补充或驳回并转merge_scholars，不产生第二个绑定
- **涉及操作**：`decide_claim, create_claim, merge_scholars`

## AC58 (`merge_organizations`)
- **Given**：两个机构实体指同一单位，各有论文
- **When**：管理员提交 expected_versions 合并两个机构后，更新保留机构并执行检索、统计和旧机构 ID 访问
- **Then**：旧ID重定向到保留ID；机构过滤与排名按合并后计数且同一成果只计1；历史映射可追溯
- **涉及操作**：`merge_organizations, search_organizations, save_organization, get_statistics`

## AC60 (`withdraw_privacy_request`)
- **Given**：匿名访客提交的异议A（持一次性withdraw_token）与登录用户提交的correct_profile异议B
- **When**：他人尝试撤回A；原访客凭withdraw_token撤回A；涉事管理员与合格管理员分别调用get_privacy_request读取B；合格管理员以缺失patch和合法patch分别审批B
- **Then**：他人撤回403；原访客撤回A转withdrawn且不可再审批；涉事管理员读取B返回403，合格管理员可读材料与版本；B缺patch返回422，携合法patch批准后按DI13写入字段级人工值并留审计
- **涉及操作**：`submit_privacy_request, get_privacy_request, withdraw_privacy_request, decide_privacy_request`

