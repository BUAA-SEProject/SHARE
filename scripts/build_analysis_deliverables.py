"""Build editable assignment 3 documents and a ten-slide presentation."""
from pathlib import Path
import re,json
from docx import Document
from docx.shared import Inches,Pt,RGBColor
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from pptx import Presentation
from pptx.util import Inches as PI, Pt as PP
from pptx.dml.color import RGBColor as PC
from PIL import Image
ROOT=Path(__file__).resolve().parents[1]
B=ROOT/'docs/submission-materials/requirements-analysis'
OUT=ROOT/'docs/deliverables';(OUT/'docx/requirements-analysis').mkdir(parents=True,exist_ok=True);(OUT/'pptx/requirements-analysis').mkdir(parents=True,exist_ok=True)
SUF='-01组-自定义名称8'
# Markdown files are the authoritative editorial sources.

def clean(s):
 s=re.sub(r'\[([^\]]+)\]\(([^)]+)\)',r'\1（\2）',s)
 return s.replace('**','').replace('`','')
def doc_from_md(src):
 d=Document(); sec=d.sections[0]
 for el in list(d.styles.element.iter()):
  if el.tag==qn('w:pBdr'):el.getparent().remove(el)
 sec.top_margin=Inches(.65);sec.bottom_margin=Inches(.65);sec.left_margin=Inches(.65);sec.right_margin=Inches(.65)
 sec.page_width=Inches(8.27);sec.page_height=Inches(11.69)
 for sty in ['Normal','Title','Heading 1','Heading 2']:
  s=d.styles[sty];s.font.name='Microsoft YaHei';s._element.rPr.rFonts.set(qn('w:eastAsia'),'Microsoft YaHei');s.font.color.rgb=RGBColor.from_string('000000')
 d.styles['Normal'].font.size=Pt(10)
 d.styles['Normal'].paragraph_format.space_after=Pt(5)
 d.styles['Title'].font.size=Pt(23)
 d.styles['Heading 1'].font.size=Pt(16)
 lines=src.read_text(encoding='utf-8').splitlines(); i=0
 while i<len(lines):
  l=lines[i]
  if l.startswith('|'):
   rows=[]
   while i<len(lines) and lines[i].startswith('|'):
    vals=[v.strip() for v in lines[i].strip('|').split('|')]
    if not all(re.fullmatch(r'[-: ]+',v) for v in vals):rows.append(vals)
    i+=1
   t=d.add_table(rows=1,cols=len(rows[0]));t.style='Table Grid'
   for j,v in enumerate(rows[0]):t.rows[0].cells[j].text=clean(v)
   h=OxmlElement('w:tblHeader');t.rows[0]._tr.get_or_add_trPr().append(h)
   for row in rows[1:]:
    cells=t.add_row().cells
    for j,v in enumerate(row):cells[j].text=clean(v)
   for row in t.rows:
    pr=row._tr.get_or_add_trPr();pr.append(OxmlElement('w:cantSplit'))
    for c in row.cells:
     for p in c.paragraphs:
      p.paragraph_format.space_after=Pt(3)
      for r in p.runs:r.font.size=Pt(8.5)
   continue
  elif l.startswith('!['):
   m=re.match(r'!\[(.*?)\]\((.*?)\)',l); p=src.parent/m[2]
   # Let Word paginate naturally, keeping the figure heading with its image.
   d.add_heading(m[1],1)
   w,h=Image.open(p).size; width=min(6.95,7.5*w/h)
   d.add_picture(str(p),width=Inches(width))
  elif l.startswith('# '):d.add_paragraph(l[2:],'Title')
  elif l.startswith('## '):d.add_heading(l[3:],1)
  elif l.startswith('### '):d.add_heading(l[4:],2)
  elif l.strip():d.add_paragraph(clean(l))
  i+=1
 footer=sec.footer.paragraphs[0];footer.text='SHARE · 作业3需求分析 · 课前评审版  |  '
 fld=OxmlElement('w:fldSimple');fld.set(qn('w:instr'),'PAGE');footer._p.append(fld)
 out=OUT/'docx/requirements-analysis'/(src.stem+SUF+'.docx');d.save(out);return out

def build_docs():
 for name in ['01-需求分析报告','07-修改说明与版本记录表','08-AI使用声明','09-提交材料自查清单']:
  p=B/(name+'.md')
  if p.exists():
   if name=='01-需求分析报告':
    import runpy
    runpy.run_path(str(ROOT/'scripts/render_rewritten_report.py'),run_name='__main__')
   else:print(doc_from_md(p))

def build_slides():
 p=Presentation();p.slide_width=PI(13.333);p.slide_height=PI(7.5)
 green='244B3A';cream='F5F3EB';accent='D8A547';ink='20362C'
 def txt(s,text,x,y,w,h,size=22,color=ink,bold=False):
  tb=s.shapes.add_textbox(PI(x),PI(y),PI(w),PI(h));tf=tb.text_frame;tf.word_wrap=True
  for i,line in enumerate(text.split('\n')):
   para=tf.paragraphs[0] if i==0 else tf.add_paragraph();para.text=line;para.font.name='Microsoft YaHei';para.font.size=PP(size);para.font.bold=bold;para.font.color.rgb=PC.from_string(color);para.space_after=PP(12)
  return tb
 def slide(title,sub='',dark=False):
  s=p.slides.add_slide(p.slide_layouts[6]);s.background.fill.solid();s.background.fill.fore_color.rgb=PC.from_string(green if dark else cream)
  txt(s,title,.6,.35,12.1,.65,30,'FFFFFF' if dark else ink,True)
  if sub:txt(s,sub,.65,1.07,12,.5,14,'D9E9DD' if dark else '53665B')
  txt(s,f'SHARE  /  需求分析  /  {len(p.slides):02d}',.65,7.03,10,.25,10,'D9E9DD' if dark else '53665B')
  return s
 def card(s,title,body,x,y,w,h):
  sh=s.shapes.add_shape(1,PI(x),PI(y),PI(w),PI(h));sh.fill.solid();sh.fill.fore_color.rgb=PC.from_string('E4EBE0');sh.line.fill.background()
  txt(s,title,x+.2,y+.15,w-.4,.5,23,green,True);txt(s,body,x+.2,y+.8,w-.4,h-.85,18)
 def pic(s,name,x,y,w,h):
  f=B/'models/display'/f'{name}.png'
  if not f.exists():f=B/'models'/f'{name}.png'
  iw,ih=Image.open(f).size;r=min(w/iw,h/ih)
  s.shapes.add_picture(str(f),PI(x+(w-iw*r)/2),PI(y+(h-ih*r)/2),width=PI(iw*r),height=PI(ih*r))
 s=slide('SHARE 学术成果分享平台','《软件系统分析与设计》  |  作业3需求分析  |  01组 自定义名称8',True)
 txt(s,'从业务对象到一致的交互模型',.7,1.9,11.9,.9,34,'FFFFFF',True)
 txt(s,'第1组 · GPT\n李沐衡、孔祥超凡、张家禾、张鹤严、唐鸣远\n第2组 · DeepSeek\n范韶博、胡天灏、邢宇杰、李子恒、刘绪跃',.7,3.15,11.9,2.4,22,'FFFFFF')
 txt(s,'分工：各组分析相同任务与来源，比较后整合；负责人协调组内审阅与展示。',.7,6.15,11.9,.5,16,'D9E9DD')
 s.notes_slide.notes_text_frame.text='课前版，计划10月28日展示。本页30秒。第1组使用GPT，第2组使用DeepSeek；协作记录不等于成员签核。'
 s=slide('对象来自任务与规则','识别依据：调研三类用户诉求 → SRS第6节 → 独立身份、状态与生命周期')
 card(s,'成果与关系','学者 · 四类学术成果\n机构 · 领域\n人员关联 · 机构关联',.65,1.9,3.85,3.7)
 card(s,'可信归属','账号 · 认领申请\n控制证明 · 所有者绑定\n争议 · 审核审计',4.75,1.9,3.85,3.7)
 card(s,'可追溯采集','采集任务 · 来源记录\n规范实体 · 更新记录\n来源证据独立保存',8.85,1.9,3.85,3.7)
 txt(s,'FR01—FR16编号保持不变；页面和数据库技术不作为核心业务对象。',.7,6,12,.6,21)
 s.notes_slide.notes_text_frame.text='2分30秒，结合报告对象清单解释识别依据，业务对象部分累计3分钟。'
 s=slide('核心类图：成果与来源分离','成果类型展示视图；完整关系、多重性与采集对象见报告配图')
 pic(s,'02-核心业务类图',.6,1.65,9.8,5.2);txt(s,'四类继承\n主标识不同\n\n关系经关联类\n人员、机构、领域\n\n来源独立留存',10.5,1.95,2.3,4.8,18)
 s.notes_slide.notes_text_frame.text='2分钟。打开配套PNG可放大核对多重性；组合不意味着删除原始证据。'
 s=slide('认领类图：申请与绑定分离','已通过是历史事实；当前编辑权限只取active绑定')
 pic(s,'02b-认领治理类图',.6,1.6,9.7,5.3);txt(s,'控制≠归属\n有效期7天\n\n补正失效旧证明\n\n每门户\n至多1个active',10.45,1.9,2.3,4.8,18)
 s.notes_slide.notes_text_frame.text='2分钟。说明账号与学者独立、证明组合、历史绑定多重性与active唯一约束。'
 for title,name,sub,note in [
 ('采集入库：提交后才推进水位','03-数据采集入库时序图','同批最多3次重试；停止阻断迟到提交；隔离项不充数','1分20秒。按创建、获取、校验、清洗、事务、发布说明；失败不走成功分支。'),
 ('认领审核：人工决定与原子绑定','04-门户认领审核时序图','控制验证 → 待审 → 人工决定；409保留待审，禁止自动驳回','1分20秒。解释版本守卫、7天有效期、幂等与并发唯一性。'),
 ('检索处理：快照稳定与当前可读性','05-检索请求处理时序图','默认真实数据；维度间AND、维度内OR；权限撤销立即生效','1分20秒。说明成果与学者两种模式、空结果和游标过期。')]:
  s=slide(title,sub);pic(s,name,.6,1.6,12.1,5.28);s.notes_slide.notes_text_frame.text=note
 s=slide('一致性检查连接到既有验收','本轮完成模型场景走查；下表不是系统测试通过报告')
 card(s,'采集','FR02/03/04/05/14\nUC02/03 → SP01/02\nAT02/03/04/05/14\n失败不推进水位',.65,1.8,3.85,4.3)
 card(s,'认领','FR09/10/15/16\nUC07/08/03 → SP04\nAT09/10/15/16\n100路批准至多1绑定',4.75,1.8,3.85,4.3)
 card(s,'检索','FR06/07/08\nUC04/05/06 → SP03\nAT06/07/08\n同名分行、快照分页',8.85,1.8,3.85,4.3)
 s.notes_slide.notes_text_frame.text='20秒，作为结尾一致性总结；详细场景在报告A01—A11。'
 s=slide('两组使用不同AI，比较后整合','第1组 GPT  /  第2组 DeepSeek  |  原稿、实际调用与采纳决定分别保留')
 card(s,'GPT组方案','对象生命周期与基线追踪\n成果与来源分离\n补齐三流程异常守卫',.65,1.8,5.85,3.65)
 card(s,'DeepSeek组方案','补数据源登记与任务守卫\n补outbox与过期子场景\n人员关联强制1未采纳\n保留待消歧0..1',6.8,1.8,5.85,3.65)
 txt(s,'不把AI调用写成人工签核；不据不同上下文做速度、费用或品牌排名。',.7,5.9,12,.75,21)
 s.notes_slide.notes_text_frame.text='20秒。解释两组人员组织、AI选型和最终取舍，说明人工团队仍需审阅并承担验收责任。'
 s=slide('下一步：从分析职责到架构设计','展示12分钟 + 问答3分钟',True)
 txt(s,'01  团队课前审阅对象关系与异常分支\n02  课堂记录教师和互评意见，逐项修订\n03  设计存储、索引与事务边界，再实现并验收',.8,2,11.8,3.1,27,'FFFFFF')
 txt(s,'当前成果：需求分析模型与材料已形成\n待开展：课堂评审、人工签核、系统联调与性能测试、平台上传',.8,5.6,11.7,1,19,'D9E9DD')
 s.notes_slide.notes_text_frame.text='20秒结束；小结三页共1分钟。问答建议：为何不是账号继承学者？为何证明有效仍需人工？为何游标稳定还需重检权限？'
 p.save(OUT/'pptx/requirements-analysis'/('06-需求分析汇报'+SUF+'.pptx'))
 (B/'10-课堂讲稿.md').write_text('# 需求分析课堂讲稿\n\n'+ '\n\n'.join(f'## 第{i+1}页\n'+s.notes_slide.notes_text_frame.text for i,s in enumerate(p.slides)),encoding='utf-8')
if __name__=='__main__':build_docs();build_slides()
