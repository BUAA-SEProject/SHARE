from pathlib import Path
import json,shutil,hashlib,re
from datetime import datetime
import zstandard
R=Path(__file__).resolve().parents[2];A=R/'docs/records/ai-runs/2026-10-24-design-readiness';D=R/'docs/design-input'
session=Path('C:/Users/admin/.dsh/sessions/--D-Code-SHARE--/session-f95c237c-abfd-4cdc-abf3-386825f0901f/session.v4.jsonl.zstd')
with session.open('rb') as f:rows=[json.loads(x) for x in zstandard.ZstdDecompressor().stream_reader(f).read().decode().splitlines() if x.strip()]
routes=[];presets=[]
def walk(x):
 if isinstance(x,dict):
  if isinstance(x.get('provider'),str) and isinstance(x.get('model'),str):routes.append((x['provider'],x['model']))
  if 'preset' in x and isinstance(x['preset'],str):presets.append(x['preset'])
  for v in x.values():walk(v)
 elif isinstance(x,list):
  for v in x:walk(v)
walk(rows)
assert ('deepseek-official','deepseek-flash') in routes and 'read-only' in presets
shutil.copy2(session,A/'session.v4.jsonl.zstd')
runrows=[]
for n in range(1,5):
 p=A/f'round{n}'/'run.json';x=json.loads(p.read_text(encoding='utf-8-sig'));assert x['exitCode']==0 and x['completion']=='completed'
 x.update(provider='deepseek-official',model='deepseek-flash',permissionPreset='read-only',modelVerification='persistent session request config and route fields inspected',elapsedSeconds=round((datetime.fromisoformat(x['finishedAt'])-datetime.fromisoformat(x['startedAt'])).total_seconds(),3))
 p.write_text(json.dumps(x,ensure_ascii=False,indent=2),encoding='utf8');runrows.append(x)
readme='''# 三阶段设计输入的DeepSeek协作记录

2026年10月24日，第1组使用GPT，第2组使用DeepSeek。GPT主控检查、修改和验证材料，DeepSeek通过本机dsh进行只读评审。四轮为同一任务的连续修订，第一轮新建会话，后续沿用会话，不作为相互独立的性能比较。

实际路由为deepseek-official / deepseek-flash，dsh版本0.2.1-rc.2，权限preset为read-only。模型及权限标识已从持久化会话核对。会话ID：session-f95c237c-abfd-4cdc-abf3-386825f0901f。GPT精确API快照未暴露，不填写推测名称。

| 轮次 | 原始意见 | 主控处理与复核结果 |
| --- | --- | --- |
| 1 | [13类设计缺口](round1/answer.md) | 补账号、来源、发布、治理、检索、统计和运行规则，保留不采纳建议的理由。 |
| 2 | [R201—R212](round2/answer.md) | 补操作参数、分支载荷、类型结构、公开投影及状态；第三轮确认全部关闭。 |
| 3 | [R213—R217及3项文字问题](round3/answer.md) | 补治理提案回读、热词rank、模式限制、空冲突合并及来源初始disabled；第四轮确认关闭。 |
| 4 | [收口复核](round4/answer.md) | 本轮审查范围内未发现新的S1/S2阻断；主控随后补清候选发布及提交者decision_payload裁剪两处S3文字。 |

第四轮原始回答标题误写“第三轮”，原文保留；轮次由目录、提示词、事件及run.json确定。每轮提示词为prompt.txt，运行信息为run.json。四轮退出码均0，turn_end均completed，final存在，未出现权限preset或插件启动异常。

修改前材料保存在本地before.zip及input-manifest.json。第三、四轮保存输入文件摘要；第二轮未逐文件冻结输入，不声称能够用逐字相同上下文重跑该轮。完整持久化会话、事件及诊断日志在本地保留，交付包只含提示词、原始回答及必要运行元数据，避免无关工具日志随包扩散。

新时限、字段边界和治理规则是依据用户授权确定的项目决定，并非新增访谈结果或全体成员签核。结构校验与Schema正反例已执行，54个业务验收场景仍是待执行规范。真实数据源的小样本测试有独立证据；业务系统尚未完成运行验收。

当前规则见[设计输入](../../design-input/00-设计输入与阅读顺序.md)，逐项处理见[覆盖与决策记录](../../design-input/07-覆盖与决策记录.md)。
'''
(A/'README.md').write_text(readme,encoding='utf8')
p=D/'07-覆盖与决策记录.md';t=p.read_text(encoding='utf-8-sig').split('## 5 第二轮复核')[0]
t+='''## 5 第二轮至第四轮复核

| 意见 | 最终修改 | 验收依据 |
| --- | --- | --- |
| R201/R204 复核分支与嵌套结构 | ReviewDecisionPayload、四类详情、预览行、候选及统计行均有JSON Schema。 | AC37、Schema正反例 |
| R202 人工值写入口 | set_manual_override与clear_manual_override明确字段、值及来源版本。 | AC38 |
| R203 死信收件人 | 按delivery_attempt_id确定事件、收件人和渠道，只重试当前死信。 | AC39 |
| R205 文件任务绑定 | 上传、30分钟预览、哈希/来源/映射校验及单次消费。 | AC40 |
| R206 候选拒绝 | candidate/pending_review可转rejected，保留依据且不自动重新公开。 | AC41 |
| R207 人工核实状态 | 已提交或待补充可在材料、双版本满足时直接进入待审核。 | AC42 |
| R208 游标例外 | 成果、学者和门户成果列表统一400/409/410。 | AC43 |
| R209 合并选值 | 学者姓名、简介冲突必须选择，别名与确认领域按明确规则合并。 | AC44 |
| R210 映射退役 | 独立操作与状态转换；历史记录保留，禁止新任务使用。 | AC45 |
| R211 公开输出 | PublicAchievement/PublicScholar明确排除内部数据。 | AC46 |
| R212 必填与对象定位 | 每操作列必填、可选及条件输入，创建/更新版本与对象ID明确。 | AC47—AC48 |
| R213 治理提案回读 | 保存原始proposal和决定载荷，审核人可读，提交人视图裁剪。 | AC49—AC50 |
| R214 热词rank | 必填名次及固定Top-N边界。 | AC51 |
| R215 查询模式 | mode必填且按操作限定，错误422。 | AC52 |
| R216 无冲突合并 | 无冲突允许空field_choices，有冲突必须逐字段选择。 | AC53 |
| R217 来源初始状态 | 所有来源新建disabled，显式启用后方可启动任务。 | AC54 |

第二轮12项问题在第三轮确认关闭，第三轮5项阻断与3项说明问题在第四轮确认关闭。第四轮在其审查范围内未发现新的S1/S2阻断。原始意见、提示词、耗时及真实模型标识见[协作记录](../ai-runs/2026-10-24-design-readiness/README.md)。第四轮另外提出的候选发布、提交者决定载荷裁剪两条S3已由主控补清，未冒充第五轮AI确认。

## 6 设计输入结论

本轮形成31条DI规则、90项业务操作、35个类型Schema和54个AC验收场景。原FR16项、UC12项、SP5项、AT16项及NFR10项保留。业务范围、权限、输入输出、状态、数据来源、异常结果和验收依据均有对应位置，可以据此开展一期系统设计；当前没有尚待开发者自行决定的已知阻断业务问题。

后续设计仍需确定模块结构、数据表、索引、接口路由及部署技术。外部配置、实际服务额度、百万容量性能、并发和恢复必须在实现环境测试。54个AC均标not_executed，模型复核和文档校验不能替代运行结果。新问题应按原编号记录影响并同步修改相关规则，不能在实现中悄悄改变约定。
'''
p.write_text(t,encoding='utf8')
# Keep narrative counts synchronized with the machine-readable source.
for base in [D,R/'docs/submission-materials']:
 for p in base.rglob('*.md'):
  s=p.read_text(encoding='utf-8-sig');s=s.replace('83个逻辑操作','90个逻辑操作').replace('83个独立服务','90个独立服务').replace('36个AC场景','54个AC场景').replace('36个具体场景','54个具体场景').replace('这36项','这54项').replace('AC01—AC49','AC01—AC54')
  p.write_text(s,encoding='utf8')
print(json.dumps({'rounds':len(runrows),'provider':'deepseek-official','model':'deepseek-flash','preset':'read-only','elapsedSeconds':[x['elapsedSeconds'] for x in runrows]},ensure_ascii=False))
