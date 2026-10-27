# SHARE 学术成果分享平台 作业3需求分析初稿

## 第2组（DeepSeek）独立方案｜供主控整合

**口径与边界**

- 本稿按统一口径作为**第2组（DeepSeek）AI辅助独立初稿**，供主控在第1组（GPT）方案独立形成后比较取舍；本稿不评价、不替代第1组方案，也不声称任何成员亲自调用模型、人工签核、访谈、课堂点评或系统实测。
- 仅读取指定材料：课程要求、4份需求建模Markdown、6份puml、需求调研报告；未读取其他AI原稿，未修改文件，未读取密钥，未启动dsh、Codex或其他智能体。
- 沿用既有 **FR01—FR16、UC01—UC12、SP01—SP05、AT01—AT16**，不重编号。新增验收场景用 **VS** 前缀，正式整合时并入对应AT的子检查项，不另立需求编号。
- 以下为PlantUML源，可直接渲染；导出PNG需主控在自主选择的工具中生成并与源一并交付。**不称其为CodeArts Modeling成果**。
- 所有容量、性能、并发、7天、60秒、24小时等均为需求/验收目标，未执行、未预填“通过”。

---

## 1 业务对象清单及FR/UC依据

### 1.1 核心与细化业务对象

| 业务对象 | 关键属性与关系 | FR/UC依据 |
|---|---|---|
| 账号 Account | account_id、roles、status、credential_ref；1账号对应0..*认领申请、0..*所有者绑定、0..*变更记录 | FR01/09/10/11/15；UC01/07/08/09/12 |
| 学者 Scholar | scholar_id、display_name、aliases、orcid_hint、claim_state；1学者对应0..*署名关系、0..*认领申请、0..*历史绑定（active至多1） | FR04/08/09/10/11/16；UC03/06/07/08/09 |
| 学术成果 Achievement（抽象） | achievement_id、type鉴别字段、title、stat_year、year_precision、data_scope、publish_state；1成果对应0..*署名关系、0..*机构关系、0..*领域关系、0..*来源记录 | FR03/04/06/07/08/11/12/13/16；UC02—06、UC09—11 |
| 论文 Paper | DOI、发表渠道、出版日期；继承Achievement | FR03/04/07；UC02/03/05 |
| 专利 Patent | 国家/地区、申请号、申请日、授权日、法律状态、核查时间；1专利申请实体对应0..*公开版本；发明人走Authorship，申请人/权利人走Authorship或AchievementOrganization | FR03/04/07/16；UC02/03/05 |
| 专利公开版本 PatentPublication | publication_no、kind_code、publication_date、document_type；组合于Patent，1个申请实体可有多个公开版本但只形成1项成果 | FR04/07/16；UC02/03/05；建议在SRS §6单列 |
| 科研项目 Project | 资助机构、批准号、起止日期、项目状态；负责人/参与者走Authorship，依托/完成单位走AchievementOrganization | FR03/04/07；UC02/03/05 |
| 获奖 Award | 奖项体系、颁奖机构、奖种、年度、等级、项目编号、公告日期、发布状态；完成人走Authorship，完成单位/颁奖机构走AchievementOrganization | FR03/04/07；UC02/03/05 |
| 署名/参与关系 Authorship | role_type（论文作者、专利发明人、项目负责人/参与者、获奖人、个人权利人）、order_no、affiliation_at_time、evidence_ref；连接Achievement与Scholar | FR04/07/08；BR01/BR03；UC04/05/06 |
| 机构 Organization | org_id、name、external_ids、org_type；1机构对应0..*成果机构关系 | FR04/05/07/12；UC03/05/10 |
| 成果-机构关系 AchievementOrganization | role_type（署名机构、申请人、权利人、依托单位、完成单位、颁奖机构）、order_no、source_org_name、evidence_ref；连接Achievement与Organization | FR07/12；BR03/BR06/BR07；UC05/10 |
| 学术领域 Topic | topic_id、system、version、level、code、parent_code、name；自关联父子层级 | FR05/06/12；UC03/04/10 |
| 领域映射 TopicMapping | source/target体系与版本、依据、审核状态、生效时间；连接源Topic与目标Topic | FR05；UC03 |
| 成果-领域关系 AchievementTopic | mapping_version、is_primary、review_status；连接Achievement与Topic | FR05/06/12；UC03/04/10 |
| 认领申请 ClaimApplication | claim_id、claim_status、control_status、evidence_version、reason、submitted_at；1申请人、1目标学者、0..*控制证明、0..1所有者绑定 | FR09/10/16；UC07/08/03 |
| 控制证明 ControlProof | channel、verified_at、expires_at、evidence_version、digest；组合于认领申请，绑定申请账号；不存明文验证码/code/token | FR09/10；UC07/08 |
| 门户所有者绑定 OwnershipBinding | binding_id、state（active/revoked）、binding_version、revoked_at；1学者、1账号、0..1来源申请、0..*争议；同一学者active至多1 | FR10/11/16；UC08/09/03 |
| 归属争议 OwnershipDispute | target_binding_version、evidence、decision、reason；1目标绑定、1争议人账号 | FR16；UC03 |
| 数据源登记 DataSource | source_id、name、license_basis、access_budget、mapping_version、last_reviewed_at、status；1来源对应0..*采集任务、0..*来源记录 | FR02/14；UC02；建议在SRS §6单列 |
| 采集任务 CollectionTask | task_id、status、range、batch_size、cursor、retry_count、task_version、lease_owner、lease_expires_at、counts、parent_task_id；1来源、0..1父任务、0..*来源记录 | FR02/03/14；UC02 |
| 来源记录 SourceRecord | stable_key、payload_hash、fetched_at、batch_no、raw_value、usage_basis、data_scope、quality_status、quarantine_reason、version_ref；1来源、0..1采集任务、0..1成果 | FR03/04/14/16；UC02/03 |
| 变更/更新记录 ChangeRecord | change_id、target_type/target_id、before_version、after_version、reason、operator、occurred_at、request_id；1操作者；目标多态 | FR15/16；UC12/03 |

### 1.2 支撑对象（不冒充核心业务实体）

| 对象 | 作用 | 依据 |
|---|---|---|
| 检索快照 SearchSnapshot | snapshot_id、query_hash、filters、sort_version、data_scope、index_version、created_at/expires_at；保证同一快照分页无重无漏 | FR06；UC04；NFR07；SP03 |
| 统计快照 StatisticsSnapshot | stat_snapshot_id、scope、cutoff_at、rule_version、published_at；保证统计口径和截止时间稳定 | FR12/13；UC10/11；SP05 |
| 通知发件箱 NotificationOutbox | event_type、target、payload、status、retry_count；支撑“绑定、决定、审计、通知outbox同事务”，发送失败不回滚决定 | FR10；SP04 |

### 1.3 边界说明

- **“门户”不单列为实体**：学者门户是Scholar、成果、署名关系和当前active绑定的公开读模型；所有权只认OwnershipBinding.active，避免再造一个“门户所有者”字段。
- **成果类型用继承表达**：Achievement为抽象父类，Paper/Patent/Project/Award继承；`type`仅作持久化鉴别字段，不代替子类校验。
- **署名不等于所有权**：Authorship表达作者、发明人、负责人、参与者、获奖人和个人权利人；不表示论文著作权、专利权、项目所有权或奖项归属。
- **三类记录不混用**：SourceRecord保存原始来源证据；ChangeRecord保存治理/审计变更；CollectionTask.cursor保存采集水位。

---

## 2 核心业务类图PlantUML

```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 14
skinparam shadowing false
skinparam backgroundColor white
skinparam classAttributeIconSize 0
skinparam nodesep 22
skinparam ranksep 36
hide empty members

title SHARE 核心业务类图（作业3初稿，FR/UC编号沿用现有基线）

package "身份、门户与认领" {
  class "账号 Account" as Account {
    - accountId: UUID
    - username: String
    - roles: Role[]
    - status: AccountStatus
    - credentialRef: String
    + can(action: String, targetId: UUID): boolean
    + disable(reason: String): void
  }

  class "学者 Scholar" as Scholar {
    - scholarId: UUID
    - displayName: String
    - aliases: String[]
    - orcidHint: String
    - claimState: ClaimState
    + publicPortal(scope: DataScope): PortalView
    + isClaimed(): boolean
  }

  class "认领申请 ClaimApplication" as ClaimApplication {
    - claimId: UUID
    - claimStatus: ClaimStatus
    - controlStatus: ControlStatus
    - evidenceVersion: int
    - reason: String
    - submittedAt: DateTime
    + submit(): void
    + addEvidence(payload: Evidence): void
    + withdraw(expectedVersion: int): void
    + canApprove(now: DateTime): GuardResult
  }

  class "控制证明 ControlProof" as ControlProof {
    - proofId: UUID
    - channel: ProofChannel
    - verifiedAt: DateTime
    - expiresAt: DateTime
    - evidenceVersion: int
    - digest: String
    + isValid(now: DateTime, version: int): boolean
  }

  class "所有者绑定 OwnershipBinding" as OwnershipBinding {
    - bindingId: UUID
    - state: BindingState
    - bindingVersion: int
    - revokedAt: DateTime
    + isActive(): boolean
    + revoke(disputeId: UUID, expectedVersion: int): void
  }

  class "归属争议 OwnershipDispute" as OwnershipDispute {
    - disputeId: UUID
    - targetBindingVersion: int
    - evidence: String
    - decision: DisputeDecision
    - reason: String
    + decide(adminId: UUID, decision: DisputeDecision): void
  }
}

package "成果、分类与来源" {
  abstract class "学术成果 Achievement" as Achievement {
    - achievementId: UUID
    - type: AchievementType
    - title: String
    - statYear: Integer
    - yearPrecision: YearPrecision
    - dataScope: DataScope
    - publishState: PublishState
    - updatedAt: DateTime
    + validateTypeSpecific(): ValidationResult
    + isPublishable(): boolean
    + detail(scope: DataScope): AchievementDetail
  }

  class "论文 Paper" as Paper {
    - doi: String
    - venue: String
    - publicationDate: LocalDate
    + normalizeDoi(): String
  }

  class "专利 Patent" as Patent {
    - country: String
    - applicationNo: String
    - applicationDate: LocalDate
    - grantDate: LocalDate
    - legalStatus: String
    - checkedAt: DateTime
    + isGranted(): boolean
    + linkPublicationVersion(version: PatentPublication): void
  }

  class "专利公开版本 PatentPublication" as PatentPublication {
    - publicationId: UUID
    - publicationNo: String
    - kindCode: String
    - publicationDate: LocalDate
    - documentType: String
  }

  class "科研项目 Project" as Project {
    - funder: String
    - grantNo: String
    - startDate: LocalDate
    - endDate: LocalDate
    - projectStatus: String
    + isActive(): boolean
  }

  class "获奖 Award" as Award {
    - awardSystem: String
    - awardType: String
    - awardYear: Integer
    - grade: String
    - projectNo: String
    - announcementDate: LocalDate
    - releaseStatus: String
    + isFormalAward(): boolean
  }

  class "署名/参与关系 Authorship" as Authorship {
    - authorshipId: UUID
    - roleType: ContributorRole
    - orderNo: int
    - affiliationAtTime: String
    - evidenceRef: String
    + isConfirmed(): boolean
  }

  class "机构 Organization" as Organization {
    - orgId: UUID
    - name: String
    - externalIds: String[]
    - orgType: OrgType
    + matchSource(sourceOrgId: String): boolean
  }

  class "成果-机构关系 AchievementOrganization" as AchievementOrganization {
    - relationId: UUID
    - roleType: OrgRole
    - orderNo: int
    - sourceOrgName: String
    - evidenceRef: String
  }

  class "学术领域 Topic" as Topic {
    - topicId: UUID
    - system: String
    - version: String
    - level: String
    - code: String
    - parentCode: String
    - name: String
    + isLeaf(): boolean
  }

  class "领域映射 TopicMapping" as TopicMapping {
    - mappingId: UUID
    - sourceSystem: String
    - targetSystem: String
    - sourceVersion: String
    - targetVersion: String
    - reviewStatus: String
    - effectiveAt: DateTime
  }

  class "成果-领域关系 AchievementTopic" as AchievementTopic {
    - relationId: UUID
    - mappingVersion: String
    - isPrimary: boolean
    - reviewStatus: String
  }

  class "数据源登记 DataSource" as DataSource {
    - sourceId: UUID
    - name: String
    - licenseBasis: String
    - accessBudget: String
    - mappingVersion: String
    - lastReviewedAt: DateTime
    - status: SourceStatus
    + canStartTask(now: DateTime): boolean
  }

  class "来源记录 SourceRecord" as SourceRecord {
    - sourceRecordId: UUID
    - stableKey: String
    - payloadHash: String
    - fetchedAt: DateTime
    - batchNo: int
    - rawValue: String
    - usageBasis: String
    - dataScope: DataScope
    - qualityStatus: QualityStatus
    - quarantineReason: String
    - versionRef: String
  }
}

package "采集治理与审计" {
  class "采集任务 CollectionTask" as CollectionTask {
    - taskId: UUID
    - status: TaskStatus
    - rangeSpec: String
    - batchSize: int
    - cursor: String
    - retryCount: int
    - taskVersion: int
    - leaseOwner: String
    - leaseExpiresAt: DateTime
    - counts: TaskCounts
    - parentTaskId: UUID
    + canCommit(batchNo: int, leaseVersion: int): boolean
    + stop(): void
    + recover(parentTaskId: UUID): CollectionTask
  }

  class "变更/更新记录 ChangeRecord" as ChangeRecord {
    - changeId: UUID
    - targetType: String
    - targetId: UUID
    - beforeVersion: String
    - afterVersion: String
    - reason: String
    - occurredAt: DateTime
    - requestId: String
    + diff(): ChangeDiff
  }
}

Achievement <|-- Paper
Achievement <|-- Patent
Achievement <|-- Project
Achievement <|-- Award

Patent "1" *-- "0..*" PatentPublication : 公开版本

Account "1" -- "0..*" ClaimApplication : 申请人
Scholar "1" -- "0..*" ClaimApplication : 目标门户
ClaimApplication "1" *-- "0..*" ControlProof : 持有证据
Account "1" -- "0..*" ControlProof : 验证账号
ClaimApplication "0..1" -- "0..1" OwnershipBinding : 产生
Scholar "1" -- "0..*" OwnershipBinding : 门户绑定
Account "1" -- "0..*" OwnershipBinding : 所有者账号
OwnershipBinding "1" -- "0..*" OwnershipDispute : 被争议
Account "1" -- "0..*" OwnershipDispute : 提出争议

Achievement "1" *-- "0..*" Authorship : 署名/参与
Scholar "1" -- "0..*" Authorship : 关联学者
Achievement "1" *-- "0..*" AchievementOrganization : 机构关系
Organization "1" -- "0..*" AchievementOrganization : 机构
Achievement "1" *-- "0..*" AchievementTopic : 分类
Topic "1" -- "0..*" AchievementTopic : 领域
Topic "0..1" -- "0..*" Topic : 父子
Topic "1" -- "0..*" TopicMapping : 源体系
Topic "1" -- "0..*" TopicMapping : 目标体系

DataSource "1" -- "0..*" CollectionTask : 创建
CollectionTask "0..1" -- "0..*" CollectionTask : 恢复为子任务
DataSource "1" -- "0..*" SourceRecord : 来源
CollectionTask "0..1" -- "0..*" SourceRecord : 批次产出
Achievement "0..1" -- "0..*" SourceRecord : 归并依据
Account "1" -- "0..*" ChangeRecord : 操作者
ChangeRecord ..> Achievement : 目标（多态）

note bottom of ClaimApplication
  claimStatus与controlStatus分离
  补正：evidenceVersion+1，controlStatus=unverified
  旧证明、旧挑战、旧回调失效；证明7天有效
end note

note bottom of OwnershipBinding
  同一Scholar最多1个active绑定
  撤销不回写历史ClaimApplication；权限只取active
end note

note bottom of Achievement
  type仅作持久化鉴别；四类差异由子类属性/校验表达
  发布态成果至少1条已映射SourceRecord；隔离记录可为0
end note

note bottom of AchievementOrganization
  roleType区分署名机构、申请人、权利人、
  依托单位、完成单位、颁奖机构
end note

note right of Authorship
  个人发明人/负责人/参与者/获奖人/个人权利人；
  不表示著作权、专利权或项目所有权
end note

note as Support
  检索快照、统计快照、通知outbox是查询/事务支撑对象，
  在时序图中出现，不冒充核心业务实体。
end note

@enduml
```

---

## 3 三个关键时序图

### 3.1 数据采集入库流程（含异常）

```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 15
skinparam shadowing false
skinparam backgroundColor white
skinparam sequenceMessageAlign left
autonumber

title 数据采集入库流程（FR02/03/04/05/14；UC02/03；SP01/02）

actor "管理员" as A
participant "采集服务\nCollectionService" as C
participant "来源适配器\nSourceAdapter" as SA
participant "外部数据源" as EXT
participant "清洗与消歧\nNormalizer" as N
database "业务库\n(单事务)" as DB
participant "索引发布\nIndexPublisher" as IDX
participant "检索服务" as Q
participant "审计" as AUD

A -> C : 创建任务(sourceId, range, batchSize, 幂等键)
C -> DB : 校验DataSource.canStartTask；写待执行任务
DB --> C : taskId/taskVersion/已提交游标

loop 每个批次
  opt 管理员请求停止
    A -> C : stop(taskId, expectedVersion)
    C -> DB : taskVersion+1 / 撤销租约
    C -> AUD : 记录停止
    C --> A : 已停止；已提交批次不回滚
  end

  C -> DB : 读取任务、租约、水位
  C -> SA : fetch(cursor, batchSize)
  SA -> EXT : 请求当前页

  alt 2xx且Content-Type/结构有效
    EXT --> SA : 原始载荷
    SA --> C : SourceEnvelope(原始值, 批次, 使用依据, 真实/模拟)
    C -> N : 类型映射、清洗、去重、消歧
    N --> C : Normalized/Quarantine + 四类计数

    alt 任务已停止或租约失效
      C -> AUD : 拒绝迟到写入；不提交
      C --> A : 已停止；保留最后水位
    else 租约有效
      C -> DB : 事务：规范数据+来源映射+计数+游标+索引outbox
      alt 事务成功
        DB --> C : commit
        C -> IDX : 发布outbox（目标60秒内可检索）
        IDX -> Q : 更新已发布索引
        C -> AUD : 批次审计
      else 事务失败
        DB --> C : rollback
        C -> AUD : 记录失败；游标不推进
        C --> A : 任务失败；保留最后水位
      end
    end

  else 429/5xx且retryCount < 3
    EXT --> SA : 429/5xx + Retry-After
    C -> C : retryCount++；退避2/4/8秒+抖动
    C -> AUD : 记录重试
    note right: 重检停止标记与租约；水位不变

  else 401/403、许可撤销、结构错误或重试耗尽
    EXT --> SA : 错误响应
    C -> AUD : 记录不可恢复原因
    C --> A : 任务失败；保留最后水位
    note right: 终止本任务，不进入下一批
  end
end

C -> DB : 全部页完成；任务成功（隔离数单列）
C -> A : 新增/更新/重复/隔离汇总

note over C,DB
  202验证页、200动态外壳/目录页不算成功空结果
  停止后迟到批次不得提交；恢复创建新任务并引用父任务/水位
  处理数=新增+更新+重复+隔离；隔离记录单列
end note

@enduml
```

### 3.2 门户认领审核流程（含异常）

```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 15
skinparam shadowing false
skinparam backgroundColor white
skinparam sequenceMessageAlign left
autonumber

title 门户认领审核流程（FR01/09/10/11/15/16；UC07/08/03；SP04）

actor "申请人" as U
participant "认领API\nClaimService" as API
participant "SMTP / ORCID" as IDP
database "申请/证明/绑定/审计库" as DB
actor "审核管理员\n(非申请人)" as A
participant "通知Outbox" as OUT

U -> API : 登录后提交申请(scholarId, 公开材料, 幂等键)
API -> DB : 校验学者存在、无active绑定
alt 门户已有active绑定
  API --> U : 409 PORTAL_ALREADY_CLAIMED\n引导争议；不覆盖现有所有者
else 可申请
  API -> DB : 创建claim(已提交, evidenceVersion=1)
  API --> U : claimId + claimStatus/controlStatus
  U -> API : 发起控制验证（机构邮箱/ORCID）

  alt 机构邮箱
    API -> IDP : 发送6位验证码
    IDP --> U : 邮件验证码
    U -> API : 提交验证码
    API -> DB : 校验5分钟/5次/账号/版本；一次性消费
    API -> DB : controlStatus=verified
  else ORCID授权码
    API -> IDP : 生成state并跳转授权
    IDP --> U : 授权页
    U -> IDP : 授权
    IDP --> API : callback(code, state)
    API -> DB : 短事务抢占state；后台换码；重检账号/版本/撤回
    API -> DB : 写控制摘要；controlStatus=verified
  else 无可用渠道
    A -> API : 登记人工控制证据(来源、核实时间、方法)
    API -> DB : controlStatus=manual_verified, verifierId
  end

  API -> DB : 校验当前evidenceVersion与证明时效
  alt 验证失败/过期/材料不全
    API -> DB : controlStatus=expired/failed；claim=待补充
    API --> U : 缺项/失败原因；旧证明不得显示为已验证
  else 验证成功
    API -> DB : claim=待审核；proofExpiresAt=now+7d\n进入待审核时检查7天
    API --> U : 待审核（控制验证≠归属批准）
  end
end

opt 申请已创建并进入待审核
  A -> API : 查看申请、控制摘要、公开关联材料
  A -> API : decision(approve/reject/request_supplement,\nexpectedVersion, reason, 幂等键)
  API -> DB : 重检非自审、claimStatus/evidenceVersion、\n证明7天有效、active唯一

  alt 决定=request_supplement 或证明过期
    API -> DB : claim=待补充；过期时control=expired；审计
    API --> A : 需补充/已过期
    U -> API : 补正材料(expectedVersion)
    API -> DB : 同事务：evidenceVersion+1；control=unverified\nclaim=验证中；旧证明、旧code/state失效
    API --> U : 重新验证

  else 决定=reject
    API -> DB : claim=已驳回；理由+审计
    API --> A : 200 已驳回

  else 决定=approve 且门户已被占用
    API -> DB : claim保持待审核+ownership_conflict\n记录失败尝试；不写绑定/通过决定/outbox
    API --> A : 409 PORTAL_ALREADY_CLAIMED

  else 决定=approve 且守卫通过
    API -> DB : 事务：binding=active + claim=已通过 + 审计 + outbox
    DB --> API : commit
    API -> OUT : 通知事件（发送失败可重试，不回滚决定）
    API --> A : 200 已通过
    API --> U : 仅active绑定授予门户权限
  end
end

opt 申请人撤回
  U -> API : withdraw(expectedVersion)
  API -> DB : 未决且版本匹配：claim=已撤回\n迟到验证/批准失效
end

opt 后续绑定撤销（FR16/UC03，独立治理单）
  A -> API : revoke(bindingId, expectedBindingVersion, reason)
  API -> DB : binding=revoked；立即收回编辑权限；审计
  API --> A : 撤销完成
  note over DB: 历史claim仍为已通过；公开门户保留；不转移给争议人
end

note over API,DB
  补正同事务增版本并置unverified；旧证明/挑战/回调失效
  7天有效期在进入待审核和批准时均检查
  首次批准必须人工；自审或系统服务身份403
  撤回/批准竞争由同一状态事务决定，先提交者生效
end note

@enduml
```

### 3.3 检索请求处理流程（含异常与快照分页）

```plantuml
@startuml
skinparam defaultFontName Microsoft YaHei
skinparam defaultFontSize 15
skinparam shadowing false
skinparam backgroundColor white
skinparam sequenceMessageAlign left
autonumber

title 检索请求处理流程（FR06/07/08/12/13；UC04/05/06/10/11；SP03/05）

actor "用户\n含访客" as U
participant "检索API" as API
participant "查询校验/解析" as P
participant "索引与快照" as IDX
database "已发布规范数据" as DB

U -> API : GET /search(q, type, year, topic, org, scope, pageSize, cursor)
API -> P : 校验并规范化

alt 参数非法
  P --> API : 400（q>200、年份非法、pageSize>50等）
  API --> U : 错误体 code/message/request_id
else 参数合法
  P --> API : 词项/DOI/过滤条件；scope缺省=real

  alt 无cursor：首次查询
    API -> IDX : 创建快照（过滤+排序+scope+索引版本）
    IDX -> DB : 固定已发布数据版本
    IDX --> API : 结果页 + total + snapshotId + nextCursor
  else 有cursor：后续页
    API -> IDX : 按snapshotId读取
    alt 快照过期（>10分钟）
      IDX --> API : 410 SNAPSHOT_EXPIRED
      API --> U : 提示重新检索；不得回退实时offset
    else 快照有效
      IDX --> API : 同一快照下一页
    end
  end

  alt 索引/快照不可用
    IDX --> API : 503 UPSTREAM_UNAVAILABLE
    API --> U : retryable=true；不伪造空结果
  else 查询成功
    alt total=0
      API --> U : 200 空状态 + 调整条件提示
    else total>0
      API -> API : 组装命中说明、排序解释、范围构成
      API --> U : 200 results,total,applied_filters,data_scope,scope_counts,\nsnapshot_id,next_cursor
    end
  end
end

note over API,IDX
  默认真实数据；simulated/mixed必须显式选择并显示数量构成
  同快照分页无重无漏；参数变化新建快照；游标10分钟过期
  仅查询已发布且当前可读的规范记录；详情/门户分别走UC05/UC06
  采集提交后目标60秒内可检索，统计快照目标24小时内更新
end note

@enduml
```

---

## 4 追踪矩阵与验收场景

### 4.1 FR追踪矩阵（不重编号）

| FR | 主要业务对象 | UC | SP | AT | 本稿模型/说明 |
|---|---|---|---|---|---|
| FR01 账号与权限 | Account、OwnershipBinding | UC01 | SP04 | AT01 | 类图；认证/越权分支 |
| FR02 采集任务管理 | DataSource、CollectionTask | UC02 | SP01 | AT02 | 采集时序；来源许可前置 |
| FR03 数据清洗 | SourceRecord、Achievement | UC02 | SP01 | AT03 | 采集时序；隔离与四类计数 |
| FR04 去重与作者消歧 | Achievement、Authorship、SourceRecord | UC03 | SP02 | AT04 | 类图；专利公开版本组合 |
| FR05 领域分类 | Topic、TopicMapping、AchievementTopic | UC03 | SP01 | AT05 | 类图；版本化映射 |
| FR06 成果与学者检索 | Achievement、SearchSnapshot | UC04 | SP03 | AT06 | 检索时序；快照分页 |
| FR07 成果详情 | 四类成果、Authorship、AchievementOrganization | UC05 | SP03 | AT07 | 类图；类型专属字段 |
| FR08 学者门户 | Scholar、Achievement | UC06 | SP03 | AT08 | 类图；门户为读模型 |
| FR09 门户认领申请 | ClaimApplication、ControlProof | UC07 | SP04 | AT09 | 认领时序；补正/7天 |
| FR10 认领审核 | ClaimApplication、OwnershipBinding、NotificationOutbox | UC08 | SP04 | AT10 | 认领时序；409/outbox |
| FR11 成果维护 | OwnershipBinding、Achievement | UC09 | SP04 | AT11 | 类图；active权限 |
| FR12 统计与基础关系 | StatisticsSnapshot、AchievementOrganization、Topic | UC10 | SP05 | AT12 | 类图；统计口径 |
| FR13 合作路径解释 | Authorship、StatisticsSnapshot | UC11 | SP05 | AT13 | 类图；边证据 |
| FR14 增量更新 | CollectionTask、SourceRecord | UC02 | SP01 | AT14 | 采集时序；水位/重放 |
| FR15 操作审计 | ChangeRecord | UC12 | SP04 | AT15 | 类图；敏感信息不入日志 |
| FR16 冲突处理与可追溯更正 | OwnershipDispute、OwnershipBinding、ChangeRecord | UC03 | SP02/SP04 | AT16 | 认领时序；撤销不改历史通过 |

### 4.2 三个时序流程覆盖

| 流程 | 覆盖FR | UC | SP | AT | 关键异常 |
|---|---|---|---|---|---|
| 数据采集入库 | FR02/03/04/05/14 | UC02/03 | SP01/02 | AT02/03/04/05/14 | 429重试、401/403、结构错误、停止、事务失败、隔离；数据与水位同事务 |
| 门户认领审核 | FR01/09/10/11/15/16 | UC07/08/03 | SP04 | AT01/09/10/11/15/16 | 验证失败/过期、补正版本、409冲突、自审403、撤回竞争、绑定撤销 |
| 检索请求处理 | FR06/07/08/12/13 | UC04/05/06/10/11 | SP03/05 | AT06/07/08/12/13 | 400参数错误、410快照过期、503索引不可用、空结果、默认范围、快照稳定 |

### 4.3 验收场景（VS为草案，并入对应AT子检查项）

| 编号/覆盖 | 前置与输入 | 操作 | 预期判据 |
|---|---|---|---|
| VS01 类图与对象完整性（AT04/07/16，模型验收） | 本稿类图与对象表 | 渲染puml；逐项核对 | 四类成果均继承Achievement；Patent组合PatentPublication；ClaimApplication组合ControlProof；关联多重性可读；无孤立FR；1学者active绑定≤1；不作为CodeArts成果声称 |
| VS02 采集事务、水位与60秒（AT02/14，NFR04/07） | 受控导入数据10000条；第k批注入事务失败；索引可用 | 运行、失败、重启、重放同批 | 重复批不新增；失败批游标不前进；重启从最后已提交水位恢复；数据+计数+游标+索引outbox同事务；成功提交后目标60秒内可检索；统计目标24小时内更新；处理数=新增+更新+重复+隔离 |
| VS03 采集异常与停止（AT02/03/14） | 202验证页、200动态外壳、429+Retry-After、401、运行中停止 | 逐项触发 | 202/外壳不算成功空结果；429最多初次+3次重试后失败；401/403立即失败不循环；停止在批次边界生效，迟到批次不提交；隔离有原因，水位不推进 |
| VS04 控制验证与人工审批分离（AT01/09/10） | 申请人有有效邮箱控制证明；无active绑定；管理员可登录 | 系统服务身份调用决定；申请人自审；管理员未人工核对即批准；管理员正常批准 | 系统服务身份403；自审403；无人工核对不得通过；控制验证成功只进入待审核，不自动授予门户；管理员公开检索/详情/门户/统计可正常使用，后台写权限仍受限 |
| VS05 补正版本与7天有效期（AT09/10） | 申请处于待审核；证明在T日验证成功；T+6日补正；T+8日尝试批准 | 补正、旧验证码/旧state重放、过期后批准 | 补正同事务evidenceVersion+1、control=unverified、claim=验证中；旧证明/旧挑战/旧回调不可复用；T+8批准返回409或转待补充，不写绑定；重新验证有效后可继续 |
| VS06 100路并发批准与outbox（AT10） | 隔离门户、100个有效控制证明申请、不同幂等键、同一非申请人管理员；3轮 | 并发批准；同键重放 | 每轮1个200、99个409；1个active绑定、1条通过决定、100条审核尝试审计（99条冲突）、1条批准outbox、0封真实邮件；99个冲突申请保留待审核及冲突标记；同键重放不新增绑定/审计/outbox |
| VS07 绑定撤销与历史通过（AT16） | 已通过申请+active绑定；争议人提交治理单 | 管理员revoke；原所有者编辑；争议人访问 | binding=revoked，旧所有者编辑权限立即收回；历史claim仍为已通过，不回写；公开门户保留；不直接转移给争议人；新候选须新申请并重新验证/审批；审计含旧绑定版本和理由 |
| VS08 默认真实与模拟显式（AT06/08/12） | 同时含真实与明确标记模拟成果的数据集 | 默认检索/门户/统计；显式选择simulated/mixed | 默认仅真实，`data_scope=real`；显式演示返回模拟/混合并显示用途和数量构成；检索、门户、统计范围一致；不静默混入模拟数据 |
| VS09 快照分页稳定（AT06） | 冻结快照、多页结果；两页之间数据变化 | 取第1页；改变数据；取第2页；修改参数；使用过期游标 | 同snapshot分页无重无漏，total稳定；参数变化必须新建快照；游标超过10分钟返回410；不得用实时offset冒充快照分页 |
| VS10 检索异常与空结果（AT06/07） | q>200、非法年份、pageSize>50；无匹配；索引不可用 | 逐项请求 | 非法输入400并指出字段；无结果200空状态+调整提示；索引不可用503且retryable，不伪造空结果；仅返回已发布可读记录 |
| VS11 检索可见性与权限撤销（AT14/16，NFR07） | 采集成功批次；统计快照；已撤销绑定 | 提交后计时检索；查询统计；撤销后访问 | 目标60秒内可检索；统计目标24小时内更新；撤销后受限详情/编辑立即阻断，索引残留不泄露；记录实际时间与环境，不预填通过 |
| VS12 追踪与图源交付一致性（文档/模型验收） | SRS、SPEC、03、04及本稿puml | 交叉检查编号、链接、渲染、导出 | 不新增/重编FR/UC/SP/AT；每个FR有UC/SP/AT/对象定位；三张时序图和类图均被03引用；puml可渲染；导出PNG与源一致；不声称CodeArts成果 |

> 以上均为验收场景草案。执行时须记录环境、输入版本、期望/实际输出、日志、代码/文档版本；本轮未执行，不写“已通过”。

---

## 5 现有材料中的问题 → 文件或编号 → 依据 → 建议 → 验收场景

| # | 问题（文件/编号） | 依据 | 建议 | 验收场景 |
|---|---|---|---|---|
| 1 | **核心业务类图缺失**。`03-需求模型与追踪矩阵.md` §1称“当前共六张模型图”，§3—§9只有用例图、两张活动图、两张状态图、一张认领验证时序图；`models/`下无类图。 | `course-requirements.txt` 第80—85、95—98、204—222行要求核心业务类图、属性/方法/关联聚合/继承组合及源+导出图。 | 采用本稿§2类图；补PatentPublication与DataSource；在03新增“核心业务类图”章节并引用源/图。现有六图基础上新增类图+三张时序图，保留05作为认领验证细化，总计十图。 | VS01、VS12 |
| 2 | **三个关键时序图不齐**。现有`05-认领身份验证时序图.puml`只展开邮箱/ORCID验证与决定接口，缺数据采集入库、检索请求处理，也缺认领审核端到端的补正/409/撤销分支。 | 课程要求第83—85、204—222行；提交清单第3—5项。 | 新增本稿§3三张时序图；05保留为验证子流程，不替代端到端认领审核时序。 | VS02、VS04、VS09、VS12 |
| 3 | **SRS §6未单列数据源登记对象**。`01-SRS.md` FR02要求来源登记含许可依据、访问预算、字段映射、更新策略、最近复核日期，但§6数据要求表只有CollectionTask/SourceRecord，未列DataSource。 | `01-SRS.md` FR02第47—51行、§6第161—175行。 | 在§6增加DataSource行：source_id、license_basis、access_budget、mapping_version、last_reviewed_at、status；类图关联1..*CollectionTask/SourceRecord；SP01统一引用。 | VS02、VS03、VS01 |
| 4 | **管理员公开查询能力在用例图中缺失**。`01-系统用例图.puml`中Admin只连UC01/02/03/08/12，未继承Visitor，也未连UC04/05/06/10/11。 | `01-SRS.md` §2角色表第25行明确管理员“检索 详情 门户 公开统计”允许；UML角色泛化/关联应与权限表一致。 | 增加`Admin --|> Visitor`，或显式连接UC04/05/06/10/11；不要用`Admin --|> Scholar`，以免多授认领/维护权限。保留管理员专属写用例。 | VS04、VS12 |
| 5 | **AT10未断言通知outbox与0封真实邮件**。AT10只写1个200、99个409、1个绑定、1条通过决定、100条尝试审计。 | `01-SRS.md` FR10第97行要求“绑定、审计、通知outbox同事务”；`04` §7第91行要求1条批准outbox、0封真实邮件。 | AT10增加子检查：1条批准outbox、0封真实邮件、99条冲突审计；通知失败不回滚决定；同键重放不新增outbox。 | VS06 |
| 6 | **AT09未明确“补正后旧证明/旧code/旧state不可复用”和“待审核超过7天后批准”的判据**。 | `01-SRS.md` AT09第253行、FR09第91行；`02-SPEC.md` §5.2第136、145—147行。 | AT09增加：补正后旧验证码/ORCID state/证明摘要不可用；待审核停留超过7天后批准返回409或转待补充；重新验证有效后可继续。 | VS05 |
| 7 | **CollectionTask数据表缺task_version/lease字段**。§6只列状态、游标、计数、重试次数，但BR09/SP01要求停止时递增任务版本或撤销租约以阻断迟到写入。 | `01-SRS.md` §6第173行、BR09第155行；`02-SPEC.md` §2.2第46行。 | CollectionTask增加task_version、lease_owner、lease_expires_at；采集时序在提交前校验；停止后迟到批次提交0行。 | VS03 |
| 8 | **NFR07的60秒/24小时未显式映射到SP01/AT14**。03 §10只笼统写“NFR01和NFR07约束SP03与性能一致性验收”，未把采集后检索可见性落到SP01与AT14。 | `03` §10第229行；`01-SRS.md` NFR07第225行、AT14第258行。 | 增加NFR07追踪行：NFR07→SP01/SP03→AT14/AT06；采集时序的索引发布明确目标60秒；统计快照目标24小时。 | VS02、VS11 |
| 9 | **UC01未描述管理员账号的授权创建路径**。UC01参与者列管理员，但基本流只写科研人员注册；SP04规定管理员只能经授权流程赋予。 | `03` UC01第32—42行；`02-SPEC.md` §5第124行；`01-SRS.md` FR01第41—45行。 | UC01增加备选流：授权管理员创建/授予管理员角色；注册不能自授；重复用户名/越权拒绝；与AT01联动。 | VS04、VS12 |

---

## 主控整合提示

1. 先保存第1组GPT与第2组DeepSeek的独立原稿，再比较取舍；不要把本稿直接当作两组共同结论。
2. 将本稿§2、§3的puml作为可编辑源，实际渲染并导出PNG；图中不写“CodeArts”，交付说明写“团队自主选择PlantUML”。
3. 将第5节P3、P7、P8、P9的字段/追踪补入SRS、SPEC、03、04；FR/UC/SP/AT编号保持不变，只增加子检查项。
4. 将VS01—VS12并入对应AT或验收执行模板；未执行前统一写“待执行”，不预填“通过”。
5. AI使用记录保存提示词、实际模型/会话标识、时间、原始输出与人工修改；**不伪造成员亲自调用、人工签核、访谈、课堂点评、费用或质量排名**。
