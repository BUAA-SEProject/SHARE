"""Create Chinese analysis views for the readable course report."""
from pathlib import Path
R=Path(__file__).resolve().parents[1]
B=R/'docs/submission-materials/requirements-analysis/models'
D=B/'report';D.mkdir(exist_ok=True)
terms={
'id: UUID':'编号','title: String':'题名','statisticalYear: Integer [0..1]':'统计年份（可缺省）','dataScope: real | simulated':'数据类别：真实或模拟','+isPublishable(): Boolean':'+检查是否满足发布条件()',
'doi: String [0..1]':'DOI（可缺省）','venue: String [0..1]':'发表渠道（可缺省）','+normalizeDoi()':'+规范化DOI()',
'country: String':'国家或地区','applicationNo: String':'申请号','grantDate: Date [0..1]':'授权日期（可缺省）','+hasVerifiedGrant(): Boolean':'+检查授权依据()',
'funder: String':'资助机构','approvalNo: String':'批准号','+statisticalYear()':'+取得立项年份()',
'awardSystem: String':'奖项体系','awardYear: Integer':'获奖年度','categoryLevel: String':'奖种与等级','projectNo: String':'项目编号','publicationStatus: String':'发布状态','+isFormallyAwarded(): Boolean':'+检查是否正式授奖()',
'publicationNo: String':'公开号','kindCode: String':'文献种类','+sourceReference()':'+查询来源依据()',
'displayName: String':'姓名','+publicProfile()':'+查看公开门户()',
'role: String':'关系类型','order: Integer [0..1]':'人员顺序（可缺省）','resolutionStatus: String':'身份关联状态','sourceAuthorRef: String':'来源中的人员标识','+confirmScholar()':'+确认关联学者()',
'name: String':'名称','+resolveSourceId()':'+核对来源机构标识()',
'atTime: String [0..1]':'成果发生时间（可缺省）','sourceRef: String':'来源依据','+verifyRelation()':'+核对机构关系()',
'code: String':'分类代码','systemVersion: String':'分类体系及版本','+descendants()':'+查找下级领域()',
'state: TaskState':'任务状态','cursor: String':'已完成的采集位置','leaseVersion: Integer':'执行版本','+requestStop()':'+停止采集()','+commitBatch()':'+保存当前批次()',
'stableKey: String':'来源记录标识','payloadHash: String':'内容摘要','qualityStatus: String':'数据质量状态','ruleVersion: String':'整理规则版本','+normalize()':'+整理原始数据()',
'targetId: UUID':'修改对象编号','beforeAfterVersion: String':'修改前后的版本','reason: String':'原因','+traceHistory()':'+查询修改历史()',
'licenseBasis: String':'使用依据','accessBudget: String':'访问额度','mappingVersion: String':'字段对应规则版本','reviewedAt: DateTime':'最近复核时间','+canCollect(): Boolean':'+检查采集条件()',
'+canReview(claim): Boolean':'+检查审核资格()','scholarId: UUID':'学者编号','+currentOwner()':'+查询当前维护者()',
'claim_status: ClaimState':'申请状态','control_status: ControlState':'身份验证状态','version: Integer':'版本','evidence_version: Integer':'证明材料版本','+supplement(expectedVersion)':'+补充材料()','+withdraw(expectedVersion)':'+撤回申请()',
'channel: String':'验证方式','evidenceVersion: Integer':'材料版本','verifiedAt: DateTime':'验证时间','expiresAt: DateTime':'到期时间','+isValid(now, version): Boolean':'+检查证明是否有效()',
'status: active | revoked':'状态：有效或已撤销','+revoke()':'+撤销维护权限()',
'expectedBindingVersion: Integer':'争议对应的绑定版本','decision: dismiss | revoke':'决定：驳回争议或撤销绑定','+decide()':'+处理争议()',
'actorId: UUID':'操作者编号','outcome: String':'处理结果','requestId: String':'操作编号','+trace()':'+追查审核过程()',
'active':'有效','unverified':'未验证'}
for n in ['02a-成果类型类图','02b-认领治理类图','02c-成果关系类图','02d-来源采集类图']:
 s=(B/(n+'.puml')).read_text(encoding='utf-8')
 for a,b in sorted(terms.items(),key=lambda kv:-len(kv[0])):s=s.replace(a,b)
 s=s.replace('class "学者门户" as Scholar','class "学者" as Scholar')
 s=s.replace('class "项目" as Project {','class "项目" as Project {\n  项目状态（可缺省）')
 s=s.replace('class "来源记录" as SourceRecord {','class "来源记录" as SourceRecord {\n  原始内容引用\n  取得时间与使用依据\n  数据类别：真实或模拟')
 s=s.replace('class "控制证明" as Proof {','class "控制证明" as Proof {\n  验证摘要')
 s=s.replace('class "更新记录" as ChangeRecord {','class "更新记录" as ChangeRecord {\n  操作者与修改时间')
 s=s.replace('class "审核尝试与审计" as Audit {','class "审核尝试与审计" as Audit {\n  审核时间')
 if n=='02a-成果类型类图':s=s.replace('@enduml','note bottom of Achievement : {disjoint, complete}\\n每项成果属于且仅属于四类中的一类\n@enduml')
 if n=='02c-成果关系类图':
  s=s.replace('Achievement "0..*" -- "0..*" Topic : 版本化归类','''class "成果领域关联" as Classification {
  分类依据
  映射版本
  审核状态
  +核对分类()
}
Achievement "1" -- "0..*" Classification
Topic "1" -- "0..*" Classification''')
 (D/(n+'.puml')).write_text(s,encoding='utf-8')
style='''@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 20
skinparam sequenceMessageFontSize 21
skinparam sequenceParticipantFontSize 21
skinparam sequenceGroupFontSize 18
skinparam noteFontSize 18
skinparam shadowing false
skinparam participantBackgroundColor #EDF3EC
skinparam ArrowColor #355C4D
hide footbox
'''
flows={
'03-数据采集入库时序图':'''actor 管理员 as A
control 采集管理 as C
participant 数据来源 as S
control 数据整理 as N
database 成果库 as D
control 检索与统计 as Q
A -> C : 选择来源和采集范围
C -> C : 检查使用依据，建立采集任务
loop 分批读取数据
 C -> S : 请求下一批记录
 S --> C : 返回记录或失败原因
 break 无权访问、格式错误或重试耗尽
  C --> A : 结束任务，保留已完成进度
 end
 C -> N : 校验字段，核对重复成果与人员身份
 N --> C : 返回可入库记录和待复核记录
 opt 管理员要求停止
  A -> C : 停止任务
  C -> C : 标记已停止，禁止保存迟到批次
 end
 alt 任务仍允许执行且保存成功
  C -> D : 一起保存数据、修改记录和本批进度
  D --> Q : 通知更新检索和统计结果
 else 任务已停止或保存失败
  break 结束当前任务
   C --> A : 不写入本批数据，不推进采集位置
  end
 end
end
C --> A : 显示任务结果与待复核数量
note over C,N : 暂时性网络错误同批最多重试3次；成功后才进入数据整理
''',
'04-门户认领审核时序图':'''actor 申请人 as U
control 认领管理 as C
participant 身份验证 as V
actor 管理员 as A
database 申请与门户记录 as D
U -> C : 选择本人门户，提交关联材料
C -> D : 保存申请
alt 使用邮箱或ORCID
 C -> V : 发起邮箱验证或ORCID授权
 V --> U : 发送验证码或引导授权
 U -> V : 提交验证码或完成授权
else 使用人工替代核实
 A -> V : 通过公开联系方式核实并登记依据
end
V --> C : 返回验证结果及证明有效期
alt 证明有效且材料齐全
 C -> D : 将申请置为待审核
 A -> C : 查看材料并作出决定
 alt 批准且证明仍有效，门户尚未被认领
  C -> D : 一起保存批准结果和维护者绑定
 else 要求补充或明确驳回
  C -> D : 保存决定与原因
 else 门户已被其他申请认领
  C -> D : 保留待审核，记录冲突供管理员处理
 else 证明已过期或申请已撤回
  C --> A : 停止批准；过期需重新验证
 end
else 验证失败、材料缺失或证明过期
 C --> U : 说明需补充或重新验证的内容
 U -> C : 补充材料
 C -> D : 更新材料版本，原证明失效
 C -> V : 使用新材料重新验证
end
C --> U : 显示申请状态和处理原因
note over C,D : 管理员不能审核本人申请；撤回后迟到的审批无效
''',
'05-检索请求处理时序图':'''actor 用户 as U
boundary 检索页面 as P
control 检索处理 as C
database 已发布成果与学者数据 as D
U -> P : 选择检索对象，输入关键词和筛选条件
P -> C : 提交查询或翻页请求
C -> C : 检查输入，确定本次查询的数据版本
alt 条件无效或分页记录已过期
 C --> P : 提示修改条件或重新检索
else 查询有效
 C -> D : 按关键词与筛选条件查找
 D --> C : 返回符合条件的成果或学者
 C -> C : 排序，检查当前可读范围
 C --> P : 返回结果、筛选说明和下一页位置
 P --> U : 展示列表或无结果提示
end
note over C,D : 默认检索真实数据；同名学者分别展示；翻页沿用同一数据版本
'''}
for n,s in flows.items():(D/(n+'.puml')).write_text(style+s+'@enduml\n',encoding='utf-8')
