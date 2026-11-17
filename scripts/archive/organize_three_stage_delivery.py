from pathlib import Path
R=Path(__file__).resolve().parents[2]; B=R/'docs/submission-materials'
index='''# 系统设计前的三阶段材料

版本2.0，2026年10月24日。第1组使用GPT，第2组使用DeepSeek。本轮整理需求调研、需求建模和需求分析，新增统一设计输入与逐项验收场景。模型意见经过主控核对后采纳，团队签核、课堂评审和程序测试分别保留真实状态。

## 建议阅读顺序

| 阶段 | 当前材料 | 作用 |
| --- | --- | --- |
| 需求调研 | [调研报告](requirements-research/01-需求调研报告.md)、[支撑材料](requirements-research/02-调研支撑材料与公开用户研究.md)、[访谈提纲](requirements-research/03-访谈提纲与问卷记录表.md) | 说明用户任务、范围与证据。访谈提纲属于待执行研究安排。 |
| 需求建模 | [SRS](requirements-modeling/01-SRS.md)、[SPEC](requirements-modeling/02-SPEC.md)、[模型与追踪矩阵](requirements-modeling/03-需求模型与追踪矩阵.md)、[认领与规模验收](requirements-modeling/04-认领认证接口与规模验收.md) | 定义需求、用例、业务计算、状态与验收目标。 |
| 需求分析 | [分析报告](requirements-analysis/01-需求分析报告.md)、[基线衔接](requirements-analysis/11-与需求建模基线的衔接补充.md)、[数据源选型](requirements-analysis/12-数据源选型与爬取测试.md) | 解释业务对象与协作，说明数据调查如何影响功能和约束。 |
| 统一设计输入 | [阅读入口](../design-input/00-设计输入与阅读顺序.md)、[覆盖与决定](../design-input/07-覆盖与决策记录.md) | 补齐三阶段共同使用的细节，作为后续系统设计依据。 |

各阶段主文档保留同名前缀Word；Markdown是可检索源稿。系统设计输入同时提供Word汇编和机器可检查的JSON。业务需求与模型编号保持不变，新增规则DI01—DI31、验收AC01—AC49用于补充细节。完整操作清单以contracts/operations.json为准。

## 证据与检查

- [实际来源测试](../data-source-tests/2026-10-24/README.md)：487条来源记录及API、网页、文件和现成客户端测试。来源记录不能直接等同于去重后的已发布成果。
- [本轮DeepSeek复核记录](../ai-runs/2026-10-24-design-readiness/README.md)：提示词、原始答复、运行信息与采纳结果。
- [AI使用声明](shared/02-AI使用声明与双组对比记录.md)、[修改记录](shared/03-修改说明与版本记录表.md)、[自查清单](shared/04-提交材料自查清单.md)。
- [三阶段设计输入校验](../design-input/validation.json)：需求覆盖、状态引用、JSON Schema及正反例检查，未把需求场景标成已实现通过。

## 版本使用规则

设计以本轮2.0版正文、DI规则及结构化定义为准。原有SRS、SPEC的编号、目标和算法继续有效；本轮明确替换的行为列在覆盖与决策记录。旧版材料及AI原稿作为历史证据保留，不能与当前规则混用。

15页调研建模PPT和10页需求分析PPT保留为原课堂展示快照，本轮未更新其全部设计细节。后续需要课堂展示时应据2.0正文另行同步。历史提交包保留原版本，本轮完整包单独命名。

系统实现后仍须执行功能、权限、故障恢复及性能测试。实际API额度、SMTP、ORCID客户端和团队人工确认尚需对应环境与人员完成。本地材料整理和打包不表示已经上传课程平台。
'''
(B/'00-材料索引与使用说明.md').write_text(index,encoding='utf8')
headers={
'shared/02-AI使用声明与双组对比记录.md':'''# AI使用声明与双组对比记录

## 当前口径：2026年10月24日，版本2.0

第1组使用GPT，第2组使用DeepSeek。10月23日需求分析任务保留两组原始输出及交叉审查，本轮由GPT主控整合三阶段文档、DeepSeek真实调用进行缺口与修订复核。连续复核沿用同一个只读会话，属于协作修订，不作为两模型独立性能实验。GPT精确快照未由本会话提供，不能从展示名称推断；DeepSeek真实provider/model以本轮运行记录为准。费用和独立效率没有可靠计量，不比较优劣。

[当前三阶段入口](../00-材料索引与使用说明.md)与[本轮调用和采纳记录](../../ai-runs/2026-10-24-design-readiness/README.md)为本次工作依据。人工访谈、团队签核和系统验收未用模型回答替代。

## 历史记录：2026年10月19日同稿迭代

下文仅记录当时的任务和结果，历史原稿与用量不回写。旧任务的组织表述不替代当前“两组使用不同AI”的口径。

''',
'shared/03-修改说明与版本记录表.md':'''# 修改说明与版本记录表

## 版本2.0：三阶段整理与设计输入补全

2026年10月24日。保留FR01—FR16、UC01—UC12、SP01—SP05、AT01—AT16、NFR01—NFR10。新增DI规则、业务操作、类型结构及AC验收场景，明确账号生命周期、来源接入、发布审核、人员关联、治理、统计、关系网络与运行条件。以真实采集调查更新来源选型，487条仍按来源记录解释。

主控根据DeepSeek多轮意见修改，具体采用与不采用的理由见[覆盖与决策记录](../../design-input/07-覆盖与决策记录.md)。所有新时限及容量限制是本轮项目决定，不补造访谈结论。当前Word与Markdown同步，原课堂PPT按历史展示材料保留。

## 历史修改记录

''',
'shared/04-提交材料自查清单.md':'''# 提交材料自查清单

## 版本2.0：当前检查范围

| 检查 | 结果及依据 |
| --- | --- |
| 三阶段阅读顺序 | 统一入口串联调研、建模、分析及设计输入。 |
| 编号与覆盖 | FR16项、UC12项及NFR10项保留；具体操作和验收映射见设计输入contracts。 |
| 来源证据 | 原始样本、网络结果和工具调查保留；不把隔离记录当已发布成果。 |
| DeepSeek合作 | 保存实际提示词、原始回复、会话和起止时间，逐项记录采纳。 |
| Word与模型 | 按当前源稿重建；结构、引用、图片和版面核查以交付validation记录为准。 |
| 实施验收 | 尚未执行；AC场景均标not_executed，百万规模及性能仍为目标。 |
| 人工确认及上传 | 尚待团队处理，不预填签字或课程平台提交成功。 |

## 历史自查记录

''',
'requirements-analysis/00-阅读入口.md':'''# 需求分析阶段阅读入口

当前正文已整合至2026年10月24日2.0版，与[三阶段入口](../00-材料索引与使用说明.md)及[系统设计输入](../../design-input/00-设计输入与阅读顺序.md)共同使用。第1组使用GPT，第2组使用DeepSeek。

以下保留此前课堂材料的组成说明。其中PPT与讲稿是原展示快照，完整设计依据使用本轮正文和DI补充。

## 历史课堂材料组成

'''}
for name,head in headers.items():
 p=B/name;t=p.read_text(encoding='utf8')
 if '版本2.0：' not in t and '当前口径：2026年10月24日' not in t and '需求分析阶段阅读入口' not in t:p.write_text(head+t,encoding='utf8')
for name in ['07-修改说明与版本记录表.md','08-AI使用声明.md','09-提交材料自查清单.md']:
 p=B/'requirements-analysis'/name;t=p.read_text(encoding='utf8')
 marker='本轮三阶段补充（2026年10月24日）'
 if marker not in t:p.write_text('# '+marker+'\n\n当前采用第1组GPT、第2组DeepSeek的组织口径。三阶段规则已整合至2.0版，详见[统一入口](../00-材料索引与使用说明.md)、[设计输入审查](../../design-input/07-覆盖与决策记录.md)与[真实AI记录](../../ai-runs/2026-10-24-design-readiness/README.md)。下文为此前课堂版本的记录，保留历史状态。系统运行和人工签核尚未完成。\n\n'+t,encoding='utf8')
print('Three-stage index and current/historical evidence separated')
