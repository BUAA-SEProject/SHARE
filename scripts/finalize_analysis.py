from pathlib import Path
import json,re,shutil,hashlib
R=Path(__file__).resolve().parents[1];B=R/'docs/submission-materials/requirements-analysis';A=R/'docs/ai-runs/2026-10-23-requirements-analysis'
def write(p,s):p.write_text(s,encoding='utf-8')
# Preserve original outputs. Add the accepted source registration object to final models.
p=B/'models/02-核心业务类图.puml';s=p.read_text(encoding='utf-8-sig').replace('top to bottom direction','left to right direction')
extra='''class "数据源登记" as DataSource {
  id: UUID
  licenseBasis: String
  accessBudget: String
  mappingVersion: String
  reviewedAt: DateTime
  +canCollect(): Boolean
}
DataSource "1" -- "0..*" CollectionTask
DataSource "1" -- "0..*" SourceRecord
'''
if 'class "数据源登记"' not in s:s=s.replace('@enduml',extra+'@enduml')
write(p,s)
p=B/'models/03-数据采集入库时序图.puml';s=p.read_text(encoding='utf-8');s=s.replace('opt 临时错误且同批重试数小于3','loop 临时错误且同批重试数小于3');write(p,s)
decisions='''# 双组方案比较与整合决定

2026年10月23日。第1组使用GPT，第2组使用DeepSeek；先存各自原稿再比较。核对执行与整合修改者为Codex，团队人工确认待完成。

| 议题 | GPT初稿 | DeepSeek独立意见 | 核对与最终取舍 |
| --- | --- | --- | --- |
| 数据源登记 | 只在流程前置条件表达 | 单列DataSource，P3 | 采纳，FR02确有登记要求；补对象清单、类图及来源关联 |
| 停止守卫 | leaseVersion及提交重检 | 补taskVersion、lease字段，P7 | 采纳职责，不锁定租约具体存储；分析模型保留版本守卫，详细字段后续设计 |
| 人员关联 | 学者端0..1，允许未消歧 | Authorship到Scholar为1 | 不采纳强制1：SRS第6节允许待消歧引用；最终保留0..1与sourceAuthorRef |
| 原始来源 | 每成果至少一条、来源可未归一化 | 图0..*，注释发布态至少1 | 统一最终发布态至少1；隔离来源可无成果；模拟也需生成依据 |
| 绑定来源 | 一个绑定必有一个已通过申请 | 两端均0..1 | 保留GPT约束：本期不支持绕过审批创建无申请绑定 |
| 模型覆盖 | 两个类视图与三主流程 | 大而全单类图及三流程，P1/P2 | 采纳覆盖要求，拆视图便于解释；另提供精简展示视图，完整图保留 |
| 通知与过期验收 | A04—A07引用已有AT | P5/P6补明确断言 | 采纳，在分析补充条款写1条outbox、0真实邮件、旧证明不得复用；不称已执行 |
| 管理员角色 | 本轮聚焦三主流程 | P4发现旧用例图漏公开能力 | 核实旧图确实缺泛化；补作业3用例衔接图，让Admin继承Visitor，不继承已认领角色 |
| NFR07追踪 | 新时序已写60秒/24小时 | P8要求显式追踪 | 采纳，补NFR07→SP01/SP03/SP05→AT14/AT06/AT12；未实测 |
| 管理员授予路径 | 沿用SP04授权流程 | P9建议管理员创建/授权 | 部分采纳：分析补充授权前置条件；本期未确认任意管理员可授予角色，不擅自扩大权限 |
| 快照与撤权 | 返回前重检当前可读性 | 保留公开范围与快照检查 | 保留GPT澄清：权限变化优先，提示结果变化；普通更新仍保证原快照稳定 |

本表为本次可定位的产物差异，不外推为模型品牌排名。DeepSeek没有阅读最终整合稿，不能称其复核通过。
'''
write(A/'comparison-decisions.md',decisions)
run=json.loads((A/'deepseek/run.json').read_text(encoding='utf-8-sig'))
run.update(sessionId='session-0986d0a3-919d-4c0d-93be-b55937708e31',provider='deepseek-official',model='deepseek-flash',permissionPreset='read-only',verification='exitCode=0; turn_end=completed; final present; stderr activation error absent; model and preset checked in persistent session')
write(A/'deepseek/run.json',json.dumps(run,ensure_ascii=False,indent=2))
write(B/'08-AI使用声明.md','''# 需求分析 AI使用声明与双组比较

作业3课前评审版1.0，2026年10月23日。

## 1 分组与实际使用

统一口径：第1组使用GPT，第2组使用DeepSeek。李沐衡协调第1组，范韶博协调第2组；双方围绕相同任务、来源范围和评价尺度形成独立方案，再比较整合。成员名单与分组沿用既有团队记录，不把AI自动执行署为个人亲自操作。

第1组实际由本Codex会话生成GPT初稿，系统标识GPT-6，精确API快照未暴露。第2组通过本机dsh 0.2.1-rc.2 headless新建只读会话，真实provider/model为deepseek-official / deepseek-flash。会话ID为session-0986d0a3-919d-4c0d-93be-b55937708e31；北京时间23:33:38至23:40:21，退出码0、turn_end为completed，final存在且未见权限插件启动错误。

两组使用同一任务提示与评价尺度，但GPT继承本聊天背景、DeepSeek仅接收指定文件，因此不是受控盲测。DeepSeek调用是独立首次会话；本轮不是“GPT初稿交给DeepSeek才开始分析”的串行模式。2026年10月19日旧材料确为同稿迭代，历史原稿保留，不改写成当时做过独立双组实验。

## 2 AI参与环节与核查

GPT负责独立对象/模型方案、来源核对、差异取舍、整合制图、文档/PPT构建与文件检查。DeepSeek负责同任务独立对象清单、完整类图、三个时序图、追踪与问题清单。主控实际核对模型建议与SRS/SPEC，未全量照收。人工团队尚需审阅、理解并承担提交责任；本次不填写全员签核或课堂评审已完成。

'''+decisions[decisions.index('| 议题'):]+'''

## 3 原始记录与验证边界

- [共同任务提示](../../ai-runs/2026-10-23-requirements-analysis/common-prompt.txt)
- [GPT原稿](../../ai-runs/2026-10-23-requirements-analysis/gpt/answer.md)
- [DeepSeek原稿](../../ai-runs/2026-10-23-requirements-analysis/deepseek/answer.md)
- [DeepSeek运行元数据](../../ai-runs/2026-10-23-requirements-analysis/deepseek/run.json)
- [输入材料哈希](../../ai-runs/2026-10-23-requirements-analysis/input-manifest.json)

原始事件和持久化会话保留在本地运行记录，提交包只纳入任务、最终原稿、选定运行元数据、材料哈希和采纳决定，避免提交内部推理或本机配置。未独立计量GPT用量、未得到费用账单，不比较耗时成本。未开展真实访谈、课堂互评、SMTP/ORCID联调、并发压测或系统功能验收。AI检查不替代团队人工审阅。
''')
write(B/'07-修改说明与版本记录表.md','''# 需求分析修改说明与版本记录表

作业3课前评审版1.0。当前记录真实的用户要求、AI分析与主控核查；课堂尚未举行，不将其标成教师或互评意见。课堂后按同表追加。

| 序号 | 修改项 | 反馈来源 | 修改内容 | 修改人 | 修改日期 | 验证方式 |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 双组口径 | 用户本次明确要求 | 第1组GPT、第2组DeepSeek，历史记录保留 | Codex | 2026-10-23 | 报告、PPT、讲稿及AI声明一致性核查 |
| 2 | 对象与类图 | 课程PDF、双组方案 | 核心及认领两视图、四类继承、专利版本组合 | Codex | 2026-10-23 | UML渲染与多重性走查 |
| 3 | 数据源与任务守卫 | DeepSeek P3/P7及FR02/BR09 | 数据源登记类、任务版本、提交前重检 | Codex | 2026-10-23 | 对照SP01；A01—A03 |
| 4 | 三流程时序 | 课程要求、双组方案 | 采集、认领审核、检索成功及异常分支 | Codex | 2026-10-23 | 渲染、消息顺序及A01—A11走查 |
| 5 | 公开能力与追踪 | DeepSeek P4/P5/P6/P8 | 管理员用例衔接图、outbox/过期子场景、NFR07追踪 | Codex | 2026-10-23 | 逐项核对既有SRS及接口附录 |
| 6 | 可读性与打包 | 主控文件检查 | 展示图简化、Word/PPT排版、包内源图与证据 | Codex | 2026-10-23 | 渲染检查及解压结构/内容校验 |

## 课堂后待追加

| 序号 | 修改项 | 反馈来源（教师/互评） | 修改内容 | 修改人 | 修改日期 | 验证方式 |
| --- | --- | --- | --- | --- | --- | --- |
| 待记录 | 待课堂反馈 | 未发生 | 不预填 | 待确定 | 待发生 | 待执行 |
''')
write(B/'09-提交材料自查清单.md','''# 需求分析提交材料自查清单

作业3课前评审版。文件准备和团队签核分别记录，不预填课后终稿完成。

| 序号 | 材料 | 是否完成 | 自查人 | 备注 |
| --- | --- | --- | --- | --- |
| 1 | 需求分析报告Word及对象清单 | 已形成 | Codex文件检查；团队待审 | 保留Markdown源 |
| 2 | 核心业务类图 | 已形成 | Codex模型检查；团队待审 | 两视图，PlantUML源与PNG；沿用项目工具自主选择 |
| 3 | 数据采集入库时序图 | 已形成 | Codex模型检查；团队待审 | 成功、重试、停止、回滚与发布 |
| 4 | 门户认领审核时序图 | 已形成 | Codex模型检查；团队待审 | 验证、补正、人工决定与冲突 |
| 5 | 检索请求处理时序图 | 已形成 | Codex模型检查；团队待审 | 两模式、快照、空状态、当前可读性 |
| 6 | 需求分析PPT及支撑材料 | 已形成 | Codex文件检查；团队待审 | 10页，12分钟讲稿，3分钟问答 |
| 7 | 修改说明与版本记录 | 已形成课前记录 | Codex | 课堂反馈待发生后补记 |
| 8 | AI使用声明 | 已形成 | Codex证据核查；团队待审 | 第1组GPT，第2组DeepSeek；真实调用可查 |
| 9 | 团队理解与人工确认 | 待完成 | 团队成员 | 不代填签字 |
| 10 | 课堂评审及课后迭代 | 待开展 | 团队记录员 | 10月28日课程安排，以通知为准 |
| 11 | 平台上传与互评 | 未执行 | 团队指定提交者 | 课前版可供预提交准备；课后终稿另确认 |

附件PDF要求全部通过后才提交终稿；本包明确为课前评审版。未声称已上传或已完成系统验收。
''')
write(B/'11-与需求建模基线的衔接补充.md','''# 需求分析与既有基线的衔接补充

本轮不重编号，也不回写10月19日的历史提交包。与作业3分析模型一起阅读以下补充；旧文档未被静默替换，后续升版需同步正式SRS与验收执行记录。

1. FR02的来源登记细化为DataSource，含使用依据、预算、字段映射版本和最近复核时间，关联任务及来源记录。任务提交以版本/租约守卫阻止停止后的迟到写入（BR09/SP01）。
2. 管理员具有普通用户公开读取能力。修正后的作业3用例衔接源图在models/01-系统用例衔接图.puml；Admin继承Visitor，不继承已认领科研人员，避免自动获得他人门户编辑权限。
3. AT10子检查沿用接口附录：并发批准1条outbox、0封真实邮件；重放不新增审计或通知；失败发送不回滚审批。AT09子检查：补正后旧验证码、state和证明不可复用；待审超过7天不得批准，重新验证有效后才继续。
4. NFR07明确追踪SP01/SP03/SP05和AT14/AT06/AT12：提交60秒可检索、统计24小时更新、撤权立即生效。旧快照不保留已撤销访问权；这一分析澄清见报告第6节与A09。
5. UC01的管理员身份由已授权的部署/管理流程赋予，普通注册不得自授。谁有权授予角色尚需团队设计阶段明确，不推导为“任意管理员可以授予管理员”。

以上为模型与条款补充，所有执行结果仍待真实系统实现与测试。
''')
old=R/'docs/submission-materials/requirements-modeling/models/01-系统用例图.puml'
s=old.read_text(encoding='utf-8-sig');s=s.replace('@enduml','Admin --|> Visitor\n@enduml')
write(B/'models/01-系统用例衔接图.puml',s)
write(B/'00-阅读入口.md','''# 作业3需求分析材料

2026年10月23日课前评审版。统一口径：第1组使用GPT，第2组使用DeepSeek。

- [需求分析报告源稿](01-需求分析报告.md)及同名前缀Word
- models目录：完整类图两视图、三个关键时序图、管理员公开能力衔接图；每图保留puml与PNG
- 06前缀PPT：10页汇报；[课堂讲稿](10-课堂讲稿.md)
- [修改说明](07-修改说明与版本记录表.md)、[AI声明与双组比较](08-AI使用声明.md)、[自查清单](09-提交材料自查清单.md)
- [既有需求基线衔接补充](11-与需求建模基线的衔接补充.md)

两组原始方案和真实调用证据保存在docs/ai-runs/2026-10-23-requirements-analysis。展示图是完整模型的可读摘要，图源另存display目录，不以其取代完整分析。2026年10月19日材料为作业1/2历史基线，不代表本轮AI组织口径。

本地打包完成不等于已上传。团队人工确认、10月28日课堂意见及课后迭代仍待开展；截止日期按所附课程文件为11月3日24:00，具体以平台通知为准。
''')
write(A/'README.md','''# 作业3双组AI分析记录

第1组GPT与第2组DeepSeek分别形成初稿后比较整合。common-prompt.txt为共同任务；input-manifest.json固定输入材料版本；gpt/answer.md与deepseek/answer.md是原始产物，不回写；comparison-decisions.md为后续整合取舍。GPT具有历史聊天背景，非盲测。

DeepSeek实际模型和只读权限已从持久化会话核对；run.json记录起止时间、会话和完成状态。事件原件保留本地，提交包不包含内部推理与本机配置。模型意见经主控核对，不冒充团队人工审阅或系统验收。
''')
# Archive actual session unchanged locally (never put it in the submission ZIP).
session=Path('C:/Users/admin/.dsh/sessions/--D-Code-SHARE--/session-0986d0a3-919d-4c0d-93be-b55937708e31/session.v4.jsonl.zstd')
shutil.copy2(session,A/'deepseek/session.v4.jsonl.zstd')
print('comparison, evidence, supplementary clauses and records saved')
