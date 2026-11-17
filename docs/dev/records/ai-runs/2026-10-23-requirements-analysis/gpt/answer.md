# 第1组 GPT 需求分析初稿

任务与来源：common-prompt.txt。由当前Codex会话按GPT组角色生成；已有聊天与历史项目上下文，因此并非盲测。未读取本轮DeepSeek答复后形成此稿。模型标识为系统告知GPT-6，精确API快照未暴露；没有独立token、费用与耗时计量。

业务对象采用SRS第6节的Account、Scholar、Achievement、Authorship、Organization、Topic、ClaimApplication、ControlProof、OwnershipBinding、OwnershipDispute、CollectionTask、SourceRecord、ChangeRecord。Authorship推广为成果人员关联，以role区分署名、发明、主持、参与和获奖；成果机构关联独立表达，不能从人员当前单位推导。四类成果用互斥完整继承，专利公开版本为确认所属申请后的组成部分；原始来源独立保留不级联删除。

FR02/03/04/05/14→UC02/03→SP01/02→AT02/03/04/05/14：采集任务、来源记录、成果、更新记录；同批重试，提交前租约守卫，数据水位事件原子提交，提交后发布。
FR01/09/10/11/15/16→UC01/07/08/09/03→SP04→AT01/09/10/11/15/16：账号、申请、证明、绑定及争议；控制不等于归属，冲突不得自动驳回，历史审批不决定当前权限。
FR06/07/08→UC04/05/06→SP03→AT06/07/08：成果、学者、机构、领域、人员关联；默认真实、确定性排序、快照游标及同名区分。
FR12/13→UC10/11→SP05→AT12/13：已确认成果人员边与机构关系，统计父领域和全站去重；本轮三张时序图不代替这些用例的后续交互细化。

分析发现：1 核心分析类图缺失→SRS第6节→已有对象但没有关系/职责图→补两视图→检查多重性与独立生命周期。2 三流程时序缺口→现有模型05只覆盖认证→补采集与检索及完整审核→检查成功、失败、并发、版本与重放。3 快照与立即撤权存在边界→SP03及共同契约→快照不能冻结权限→返回前再次检查可读性→旧游标不得读取已下架记录；此为本轮分析澄清，待团队确认。4 旧AI说明主叙事为同稿迭代→用户当前要求→本轮两组不同AI，历史保留→所有本轮交付同一口径。

验收场景：同批失败不推进游标；停止后旧租约提交拒绝；隔离不充数；100路批准仅1个绑定；补正后旧回调拒绝；过期控制证明不得批准；撤销绑定不更改历史申请；同快照无重无漏（撤权优先）；模拟默认排除；同名学者分行。这里只是模型场景走查，不声称系统测试已通过。

## 02-核心业务类图
```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 16
skinparam shadowing false
skinparam backgroundColor white
skinparam ArrowColor #355C4D
skinparam classBackgroundColor #EDF3EC
skinparam participantBackgroundColor #EDF3EC
skinparam sequenceMessageAlign center
hide empty members
left to right direction
abstract class "学术成果" as Achievement {
  id: UUID
  title: String
  statisticalYear: Integer [0..1]
  dataScope: real | simulated
  +isPublishable(): Boolean
}
class "论文" as Paper {
  doi: String [0..1]
  venue: String [0..1]
  +normalizeDoi()
}
class "专利申请实体" as Patent {
  country: String
  applicationNo: String
  grantDate: Date [0..1]
  +hasVerifiedGrant(): Boolean
}
class "项目" as Project {
  funder: String
  approvalNo: String
  +statisticalYear()
}
class "获奖" as Award {
  awardSystem: String
  awardYear: Integer
  categoryLevel: String
  projectNo: String
  publicationStatus: String
  +isFormallyAwarded(): Boolean
}
class "专利公开版本" as PatentPublication {
  publicationNo: String
  kindCode: String
  +sourceReference()
}
Achievement <|-- Paper
Achievement <|-- Patent
Achievement <|-- Project
Achievement <|-- Award
Patent "1" *-- "0..*" PatentPublication : 已确认所属申请
class "学者" as Scholar {
  id: UUID
  displayName: String
  +publicProfile()
}
class "成果人员关联" as Contribution {
  role: String
  order: Integer [0..1]
  resolutionStatus: String
  sourceAuthorRef: String
  +confirmScholar()
}
Achievement "1" -- "0..*" Contribution
Scholar "0..1" -- "0..*" Contribution : 待消歧可为空
class "机构" as Organization {
  id: UUID
  name: String
  +resolveSourceId()
}
class "成果机构关联" as Affiliation {
  role: String
  atTime: String [0..1]
  sourceRef: String
  +verifyRelation()
}
Achievement "1" -- "0..*" Affiliation
Organization "1" -- "0..*" Affiliation
class "学术领域" as Topic {
  code: String
  systemVersion: String
  +descendants()
}
Achievement "0..*" -- "0..*" Topic : 版本化归类
Topic "0..1" -- "0..*" Topic : 父子
class "采集任务" as CollectionTask {
  id: UUID
  state: TaskState
  cursor: String
  leaseVersion: Integer
  +requestStop()
  +commitBatch()
}
class "来源记录" as SourceRecord {
  stableKey: String
  payloadHash: String
  qualityStatus: String
  ruleVersion: String
  +normalize()
}
CollectionTask "0..*" -- "0..*" SourceRecord : 批次处理与重放
Achievement "0..1" -- "1..*" SourceRecord : 当前规范映射
class "更新记录" as ChangeRecord {
  targetId: UUID
  beforeAfterVersion: String
  reason: String
  +traceHistory()
}
Achievement "0..1" -- "0..*" ChangeRecord : 成果更新
CollectionTask "0..1" -- "0..*" ChangeRecord : 采集引发
note bottom of Achievement
四类特化互斥且完整；不跨类型合并。
人员关系保留署名、发明、主持、获奖等语义。
机构关系不由人员当前单位推断。
end note
@enduml
```
## 02b-认领治理类图
```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 16
skinparam shadowing false
skinparam backgroundColor white
skinparam ArrowColor #355C4D
skinparam classBackgroundColor #EDF3EC
skinparam participantBackgroundColor #EDF3EC
skinparam sequenceMessageAlign center
hide empty members
left to right direction
class "账号" as Account {
  id: UUID
  role: String
  +canReview(claim): Boolean
}
class "学者门户" as Scholar {
  scholarId: UUID
  +currentOwner()
}
class "认领申请" as Claim {
  id: UUID
  claim_status: ClaimState
  control_status: ControlState
  version: Integer
  evidence_version: Integer
  +supplement(expectedVersion)
  +withdraw(expectedVersion)
}
class "控制证明" as Proof {
  channel: String
  evidenceVersion: Integer
  verifiedAt: DateTime
  expiresAt: DateTime
  +isValid(now, version): Boolean
}
class "所有者绑定" as Binding {
  id: UUID
  status: active | revoked
  version: Integer
  +revoke()
}
class "绑定争议" as Dispute {
  expectedBindingVersion: Integer
  decision: dismiss | revoke
  reason: String
  +decide()
}
class "审核尝试与审计" as Audit {
  actorId: UUID
  outcome: String
  requestId: String
  +trace()
}
Account "1" -- "0..*" Claim : 申请人
Scholar "1" -- "0..*" Claim : 目标
Claim "1" *-- "0..*" Proof : 仅证明摘要
Claim "1" -- "0..1" Binding : 通过后产生
Account "1" -- "0..*" Binding
Scholar "1" -- "0..*" Binding : 历史绑定
Binding "1" -- "0..*" Dispute
Account "1" -- "0..*" Dispute : 争议人
Claim "1" -- "0..*" Audit
Account "1" -- "0..*" Audit : 审核人
note bottom of Binding
每门户 active 绑定至多1个。
撤销绑定保留历史已通过申请。
新候选须新申请，不直接转移权限。
end note
note bottom of Claim
管理员不得自审；证明有效不等于批准。
补正同事务递增证据版本并使旧证明失效。
证明7天有效，待审期间不停表。
end note
@enduml
```
## 03-数据采集入库时序图
```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 16
skinparam shadowing false
skinparam backgroundColor white
skinparam ArrowColor #355C4D
skinparam classBackgroundColor #EDF3EC
skinparam participantBackgroundColor #EDF3EC
skinparam sequenceMessageAlign center
hide empty members
actor 管理员 as A
boundary 任务入口 as UI
control 采集协调 as C
participant 外部来源 as X
control 清洗与消歧 as N
database 业务存储 as DB
control 发布投影 as P
A -> UI : 创建来源与范围
UI -> C : 校验来源登记与取得依据
C -> DB : 建立待执行任务
loop 每个批次（新批次清零重试数）
 C -> X : 获取当前游标页
 X --> C : 状态、类型、载荷
 opt 临时错误且同批重试数小于3
  C -> C : 2/4/8秒退避并服从Retry-After
  C -> X : 重试同一游标（最多3次）
  X --> C : 重试结果
 end
 break 授权/结构错误或重试耗尽
  C -> DB : 标记失败；不推进水位
 end
 C -> N : 响应结构校验后清洗、主标识去重
 N --> C : 规范记录、重复项、隔离项与理由
 C -> DB : 原子提交批次（重检状态及租约）
 alt 已停止或版本失效
  DB --> C : 拒绝迟到提交
  break 任务终止
   C -> C : 保留此前已提交数据
  end
 else 批次写入失败
  DB --> C : 回滚数据、水位及发布事件
  break 保存失败状态
   C -> DB : 标记失败；恢复需新任务引用父任务
  end
 else 提交成功
  DB -> DB : 来源/规范映射/更新记录/游标/发布事件同事务
  DB --> C : 已保存、计数
  P -> DB : 读取已提交发布事件
  P -> P : 幂等更新索引（60秒内）及统计（24小时内）
 end
end
C -> DB : 全部页完成后标记成功，保留隔离计数
C --> UI : 展示保存与发布状态、异常汇总
note over C,DB
初次尝试+最多3次重试；同稳定键同哈希重放不新增实体。
停止撤销租约；恢复使用新任务及最后已提交游标。
end note
@enduml
```
## 04-门户认领审核时序图
```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 16
skinparam shadowing false
skinparam backgroundColor white
skinparam ArrowColor #355C4D
skinparam classBackgroundColor #EDF3EC
skinparam participantBackgroundColor #EDF3EC
skinparam sequenceMessageAlign center
hide empty members
actor 申请人 as U
boundary 认领页面 as UI
control 认领服务 as C
participant 控制验证适配器 as V
actor 管理员 as A
database 业务存储 as DB
U -> UI : 提交目标门户及关联材料
UI -> C : 创建申请（登录、幂等键）
C -> DB : 校验未绑定并保存已提交申请
C -> V : 发起邮箱/ORCID/人工控制核实
V --> C : 控制结果、账号、申请与证据版本
alt 失败、缺项或过期
 C -> DB : 待补充；不写人工驳回
 U -> C : 补正（expected_version）
 C -> DB : 同事务版本加1、置unverified、转验证中
 C -> V : 新版本重新验证；旧回调拒绝
 V --> C : 新版本结果
end
break 证明仍无效或申请已撤回
 C --> UI : 待补充或撤回；无绑定
end
C -> DB : 当前版本证明有效且材料齐全→待审核
A -> C : 人工决定、理由、版本、幂等键
C -> DB : 查幂等结果；校验非自审及当前状态版本
alt 明确驳回或要求补充
 C -> DB : 保存人工决定与审计；不建立绑定
else 人工批准
 C -> DB : 同事务锁门户、重检7天证明及版本
 alt 已占用
  DB -> DB : 保留待审核、冲突标记及失败尝试审计
  DB --> C : 409 PORTAL_ALREADY_CLAIMED
 else 已撤回、版本冲突或证明无效
  DB --> C : 拒绝；到期转待补充，不绑定
 else 守卫均满足
  DB -> DB : 已通过 + 唯一active绑定 + 审计 + outbox
  DB --> C : 提交成功
 end
end
C --> UI : 决定/冲突及理由
note over C,DB
同键同体返回原结果，不增加副作用；不同体409。
通知在提交后发送，失败重试不回滚审批。
撤回与批准仅先提交者生效；系统不得自动批准或驳回。
end note
@enduml
```
## 05-检索请求处理时序图
```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 16
skinparam shadowing false
skinparam backgroundColor white
skinparam ArrowColor #355C4D
skinparam classBackgroundColor #EDF3EC
skinparam participantBackgroundColor #EDF3EC
skinparam sequenceMessageAlign center
hide empty members
actor 访客 as U
boundary 检索页面 as UI
control 检索服务 as S
control 快照与权限 as G
database 已发布索引 as I
U -> UI : 成果/学者模式、词项、过滤与游标
UI -> S : 请求（默认真实范围、每页20）
S -> S : 规范化并校验q≤200、每页≤50及年份
break 输入不合法
 S --> UI : 输入错误说明；不执行检索
end
S -> G : 新建快照或校验游标参数绑定
break 游标超过10分钟或与参数不符
 G --> S : 过期410；参数变化须重新开始
 S --> UI : 重新检索提示
end
G --> S : snapshot_id、当前可读范围
S -> I : 快照内先过滤后排序
alt 成果模式
 I -> I : 维度间AND/维度内OR；DOI/题名等级优先
 I -> I : 同等级R、年份、ID确定性排序
else 学者模式
 I -> I : 姓名/别名/可靠ORCID匹配；同名ID分行
 I -> I : 机构等条件在同一已确认关联成果上联合满足
end
I --> S : 候选页、总数、命中依据
S -> G : 返回前检查当前下架/权限（撤销立即生效）
G --> S : 可公开结果；被撤销记录不返回
S --> UI : results、filters、解释、snapshot_id、next_cursor
UI --> U : 结果或合法空状态；演示数据显式标记
note over S,I
普通数据更新不改变同一快照分页；权限撤销优先于快照。
不能用实时offset冒充快照游标；下架使页缩短时明确说明。
end note
@enduml
```