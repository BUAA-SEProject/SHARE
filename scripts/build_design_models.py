from pathlib import Path
R=Path(__file__).resolve().parents[1];D=R/'docs/design-input/models';D.mkdir(parents=True,exist_ok=True)
style='''@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 18
skinparam shadowing false
skinparam backgroundColor white
skinparam ArrowColor #355C4D
skinparam stateBackgroundColor #EDF3EC
skinparam classBackgroundColor #EDF3EC
hide empty description
'''
models={
'01-成果发布状态':r'''state "待复核\npending_review" as Pending
state "已发布\npublished" as Published
state "已下架\nhidden" as Hidden
state "已合并\nmerged" as Merged
state "已拆分\nsplit" as Split
state "已拒绝\nrejected" as Rejected
[*] --> Pending : 需要人工核对的规范候选
[*] --> Published : 合格自动来源 / 补录审批通过
Pending --> Published : 非提交者管理员批准\n发布字段及来源齐全
Pending --> Rejected : 管理员拒绝并记录理由
Rejected --> [*]
Published --> Hidden : 管理员下架及理由
Hidden --> Published : 管理员重新核对并恢复
Published --> Merged : 被合并到明确保留ID
Hidden --> Merged : 被合并到明确保留ID
Published --> Split : 完整不重叠来源分组
Hidden --> Split : 完整不重叠来源分组
note bottom of Hidden
下架即失效旧公开快照，公众详情404
重建中不返回旧统计与合作证据
end note
note bottom of Merged
旧ID保留更正说明，不重复计数
split指向多个新ID，不擅自选择一个
end note
''',
'02-补录与更正状态':r'''state "草稿 draft" as Draft
state "已提交 submitted" as Submitted
state "待补正 needs_changes" as Changes
state "已批准 approved" as Approved
state "已驳回 rejected" as Rejected
state "已撤回 withdrawn" as Withdrawn
[*] --> Draft
Draft --> Draft : 本人编辑 / 版本匹配
Draft --> Submitted : 本人送审 / 必填字段齐全
Submitted --> Changes : 非提交人管理员要求补充
Changes --> Changes : 本人编辑 / 版本匹配
Changes --> Submitted : 本人重新送审
Submitted --> Approved : 非提交人管理员批准\n绑定仍有效、目标版本匹配
Submitted --> Rejected : 非提交人管理员驳回并说明理由
Draft --> Withdrawn : 本人撤回
Submitted --> Withdrawn : 本人撤回
Changes --> Withdrawn : 本人撤回
note bottom of Submitted
送审后冻结内容；审批与撤回只有先提交者生效
绑定失效或目标变更时不得直接批准
end note
Approved --> [*]
Rejected --> [*]
Withdrawn --> [*]
''',
'03-业务对象补充关系':r'''left to right direction
class "账号" as Account {
  用户名 / 邮箱 / 角色
  pending | active | disabled
  +激活()
  +禁用与恢复()
}
class "学者" as Scholar {
  姓名 / 来源映射
  candidate | published | hidden | merged | rejected
  +确认人员关联()
}
class "门户绑定" as Binding {
  active | revoked
  版本 / 审批申请ID
}
class "补录单" as Submission {
  状态 / 材料 / 版本
  +送审()
  +审批()
}
class "成果" as Achievement {
  类型 / 发布状态 / 来源
  +发布与下架()
}
class "更正单" as Correction {
  目标版本 / 字段补丁
  +核对当前数据()
}
class "字段决定" as Decision {
  字段 / 值 / 来源依据
  人工或来源 / 决定人 / 版本
}
class "分类关联" as Classification {
  领域ID / 体系版本
  映射版本 / 依据 / 状态
}
class "站内通知" as Notification {
  事件ID / 接收账号
  已读时间
}
Account "1" -- "0..*" Binding
Scholar "1" -- "0..*" Binding
Account "1" -- "0..*" Submission
Submission "0..*" -- "0..1" Achievement : 审批结果
Account "1" -- "0..*" Correction
Correction "0..*" -- "1" Achievement : 目标
Achievement "1" -- "0..*" Decision
Achievement "1" -- "0..*" Classification
Account "1" -- "0..*" Notification
note bottom of Binding : 每学者至多1个有效绑定\n合并和拆分不得自动转移权限
''',
'04-下架与公开快照交互':r'''actor 管理员 as A
control 治理服务 as G
database 权威数据 as D
control 公开查询 as Q
control 视图重建 as V
actor 用户 as U
A -> G : 下架对象、版本、理由
G -> D : 同事务保存hidden、审计、提高可见版本
D --> G : 提交成功
G --> A : 下架成功
U -> Q : 读取旧搜索游标
Q -> D : 检查当前公开可见版本
D --> Q : 版本已变化
Q --> U : 410，重新检索
U -> Q : 请求旧统计或合作图
Q --> U : 503，结果重建中
V -> D : 读取当前可公开数据
V -> V : 形成不含下架对象的新视图
V --> Q : 切换新版本（目标60秒）
note over G,Q : 绑定撤销只收回编辑权限，不触发成果下架
'''}
for n,s in models.items():(D/(n+'.puml')).write_text(style+s+'@enduml\n',encoding='utf-8')
(D/'README.md').write_text('''# 系统设计输入补充模型

新增模型说明前期三张主流程图以外的发布、补录、治理及公开结果一致性。源文件与同名PNG成对保存。

- [成果发布状态](01-成果发布状态.png)
- [补录与更正状态](02-补录与更正状态.png)
- [业务对象补充关系](03-业务对象补充关系.png)
- [下架与公开快照交互](04-下架与公开快照交互.png)

详细守卫和例外以[发布与治理规则](../03-发布与治理规则.md)及[检索规则](../05-检索统计与合作网络.md)为准。状态表同时保存在contracts/states.json，图形不替代文字中的版本、权限和幂等校验。
''',encoding='utf-8')
# Public-use inheritance is required by the existing permission table.
p=R/'docs/submission-materials/requirements-modeling/models/01-系统用例图.puml';s=p.read_text(encoding='utf-8-sig')
if 'Admin --|> Visitor' not in s:s=s.replace('@enduml','Admin --|> Visitor\n@enduml');p.write_text(s,encoding='utf-8')
print('design input models created')
