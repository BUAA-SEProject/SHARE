from pathlib import Path
B=Path(__file__).resolve().parents[1]/'docs/submission-materials/requirements-analysis/models/display';B.mkdir(exist_ok=True)
style='''@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 21
skinparam sequenceMessageFontSize 26
skinparam sequenceParticipantFontSize 24
skinparam sequenceGroupFontSize 22
skinparam sequenceGroupHeaderFontSize 22
skinparam noteFontSize 21
hide footbox
skinparam shadowing false
skinparam classBackgroundColor #EDF3EC
skinparam participantBackgroundColor #EDF3EC
skinparam ArrowColor #355C4D
hide empty members
'''
items={
'02-核心业务类图':'''top to bottom direction
abstract class "学术成果" as A {
 id、题名、统计年、数据范围
 +isPublishable()
}
class "论文" as P {
 DOI、发表渠道
}
class "专利" as T {
 国家/地区、申请号、授权日
}
class "项目" as J {
 资助机构、批准号
}
class "获奖" as W {
 体系、年度、奖种、编号
}
class "公开版本" as V {
 公开号、文献种类
}
A <|-- P
A <|-- T
A <|-- J
A <|-- W
T "1" *-- "0..*" V
note bottom of V : 未确认申请的版本先保留为来源记录
''',
'02b-认领治理类图':'''left to right direction
class "账号" as A {
 id、角色
}
class "学者门户" as S {
 scholarId
}
class "认领申请" as C {
 双状态、申请版本、证据版本
 +supplement()
 +withdraw()
}
class "控制证明" as P {
 渠道、版本、到期时间
 +isValid()
}
class "所有者绑定" as B {
 active / revoked、版本
 +revoke()
}
A "1" -- "0..*" C : 申请
S "1" -- "0..*" C : 目标
C "1" *-- "0..*" P
C "1" -- "0..1" B
S "1" -- "0..*" B : 历史
note bottom of B : 每门户至多1个active；撤销保留历史申请
''',
'03-数据采集入库时序图':'''actor 管理员 as A
control 采集协调 as C
participant 来源与清洗 as S
database 业务存储 as D
control 索引统计 as P
A -> C : 创建任务与来源范围
loop 每批次；同批最多3次重试
 C -> S : 获取、校验、清洗去重
 S --> C : 规范项、重复项、隔离项
 C -> D : 重检状态/租约，原子提交
 alt 守卫或写入失败
  D --> C : 拒绝/回滚；不推进水位
 else 成功
  D -> D : 数据+游标+更新记录+发布事件
  D --> P : 已提交事件（幂等消费）
  P -> P : 60秒可检索；24小时统计
 end
end
C --> A : 状态、数量、异常及发布进度
''',
'04-门户认领审核时序图':'''actor 申请人 as U
control 认领服务 as C
participant 控制适配器 as V
actor 管理员 as A
database 业务存储 as D
U -> C : 提交申请与材料
C -> V : 验证当前证据版本
V --> C : 证明有效且材料齐全
C -> D : 待审核；补正须失效旧证明
A -> C : 人工决定、理由、版本、幂等键
C -> D : 校验非自审、版本、7天证明与状态
alt 门户已占用
 D --> C : 409，保留待审并记冲突审计
else 批准守卫满足
 D -> D : 绑定+通过决定+审计+outbox同事务
end
C --> U : 决定或明确错误
note over C,D : 系统不得自动批准/驳回；完整异常分支见报告图04
''',
'05-检索请求处理时序图':'''actor 访客 as U
control 检索服务 as S
control 快照与权限 as G
database 已发布索引 as I
U -> S : 模式、词项、过滤、游标
S -> S : 校验输入；默认真实范围
S -> G : 建立或校验10分钟快照游标
alt 游标失效或参数不匹配
 G --> S : 重新检索提示；过期410
else 有效
 S -> I : 先过滤后排序；沿同一快照分页
 I --> S : 结果、总数、命中依据
 S -> G : 重检当前可读性；下架不返回
 S --> U : 结果/空状态、解释、下一游标
end
note over S,I : 成果与学者模式分开；同名ID不合并；演示范围显式标记
'''}
for n,s in items.items():(B/(n+'.puml')).write_text(style+s+'@enduml\n',encoding='utf-8')
print('presentation UML views saved')

