from pathlib import Path
R=Path(__file__).resolve().parents[1];D=R/'docs/design-input'
def change(p,a,b):
 t=p.read_text(encoding='utf8')
 if a in t:p.write_text(t.replace(a,b),encoding='utf8')
change(D/'03-发布与治理规则.md','candidate/published/hidden/merged。','candidate/published/hidden/merged/rejected。')
change(D/'03-发布与治理规则.md','pending_review/published/hidden/merged/split。','pending_review/published/hidden/merged/split/rejected。')
change(D/'03-发布与治理规则.md','| published | 管理员下架','| pending_review | 管理员拒绝并说明理由 | rejected；保留来源及历史，不再自动公开。 |\n| published | 管理员下架')
change(D/'03-发布与治理规则.md','允许更正题名、日期、主标识、机构、领域和人员关联。删除本人误归属应提交人员关联更正，审核前原关联保留；','普通字段更正使用DI30的白名单补丁。主标识、机构、领域和人员关联的异议通过专门的治理申请提交，并进入ReviewCase。删除本人误归属应提交人员关联异议，审核前原关联保留；')
change(D/'04-交互与业务操作.md','业务搜索使用DI18的固定快照','业务搜索使用DI21的固定快照')
change(D/'04-交互与业务操作.md','人工替代核实成功同样走该条件，不直接批准。','人工核实可从已提交、验证中或待补充直接转待审核，版本和材料条件见DI31，不能直接批准。')
change(D/'00-设计输入与阅读顺序.md','| 7 | [覆盖与决策记录]','| 8 | [结构化数据与操作载荷](08-结构化数据与操作载荷.md) | 请求与返回的嵌套结构、分支参数和第二轮补充规则。 |\n| 7 | [覆盖与决策记录]')
change(D/'08-结构化数据与操作载荷.md','论文author_affiliation、专利applicant或rights_owner、项目host、获奖completion','论文affiliation、专利applicant或rightsholder、项目host或implementer、获奖completing_organization')
change(D/'08-结构化数据与操作载荷.md','分别为author、inventor、principal_investigator和contributor','允许论文author，专利inventor/individual_applicant/individual_rightsholder，项目principal_investigator/participant，获奖recipient')
change(D/'08-结构化数据与操作载荷.md','专利只能发布已有授权依据的记录。','专利只能发布已有授权依据且授权日期已核实的记录；granted_on为空的候选留待复核。')
change(D/'08-结构化数据与操作载荷.md','topic-v1的初始词表在部署数据中版本化','topic-v1的初始词表采用DI15列出的根节点和子节点，并在部署数据中版本化')
for p in [D/'01-业务范围与账号权限.md',D/'02-数据字典与来源接入.md',D/'03-发布与治理规则.md',D/'04-交互与业务操作.md']:
 t=p.read_text(encoding='utf8')
 if '结构化定义与补充条件' not in t:p.write_text(t+'\n结构化定义与补充条件见[DI30—DI31](08-结构化数据与操作载荷.md)。\n',encoding='utf8')
for p in (R/'docs/submission-materials').rglob('*.md'):
 change(p,'Supplementation','Submission')
 change(p,'83项操作','90项操作');change(p,'83个操作','90个操作');change(p,'36项补充验收','49项补充验收');change(p,'36个验收','49个验收');change(p,'AC01—AC36','AC01—AC49')
print('Text synchronized')
