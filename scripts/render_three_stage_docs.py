"""Render the maintained Markdown into editable Word; Office renders for QA."""
from pathlib import Path
import re,json,runpy
from docx import Document
from docx.shared import Inches,Pt,RGBColor
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.enum.section import WD_SECTION,WD_ORIENT
from PIL import Image
R=Path(__file__).resolve().parents[1];B=R/'docs/submission-materials';OUT=R/'docs/deliverables/docx';SUF='-01组-自定义名称8.docx'
def clean(t):return re.sub(r'!?\[([^\]]+)\]\(([^)]+)\)',r'\1',t).replace('**','').replace('`','').replace('\\|','|')
def document():
 d=Document();s=d.sections[0];s.page_width=Inches(8.27);s.page_height=Inches(11.69)
 s.top_margin=s.bottom_margin=Inches(.65);s.left_margin=s.right_margin=Inches(.7)
 for n,sz in [('Normal',10),('Title',22),('Heading 1',15),('Heading 2',12),('Heading 3',11),('Caption',9)]:
  st=d.styles[n];st.font.name='Microsoft YaHei';st.font.size=Pt(sz);st.font.color.rgb=RGBColor(0,0,0);st._element.get_or_add_rPr().rFonts.set(qn('w:eastAsia'),'Microsoft YaHei')
 d.styles['Normal'].paragraph_format.space_after=Pt(5);d.styles['Normal'].paragraph_format.line_spacing=1.1
 for el in list(d.styles.element.iter()):
  if el.tag==qn('w:pBdr'):el.getparent().remove(el)
 f=s.footer.paragraphs[0];f.text='SHARE · 三阶段材料 · 2026年10月24日  |  ';fld=OxmlElement('w:fldSimple');fld.set(qn('w:instr'),'PAGE');f._p.append(fld)
 return d
def add(d,p):
 lines=p.read_text(encoding='utf8').splitlines();i=0;code=False
 while i<len(lines):
  l=lines[i];i+=1
  if l.startswith('```'):code=not code;continue
  if code:
   if l.strip():
    q=d.add_paragraph(l);q.paragraph_format.space_after=Pt(0)
    for r in q.runs:r.font.name='Consolas';r.font.size=Pt(8)
   continue
  if l.startswith('|'):
   rows=[]
   while True:
    vals=[v.strip() for v in re.split(r'(?<!\\)\|',l.strip().strip('|'))]
    if not all(re.fullmatch(r'[-: ]+',v) for v in vals):rows.append(vals)
    if i==len(lines) or not lines[i].startswith('|'):break
    l=lines[i];i+=1
   cols=len(rows[0]);t=d.add_table(rows=1,cols=cols);t.style='Table Grid'
   for j,row in enumerate(rows):
    cells=t.rows[0].cells if j==0 else t.add_row().cells
    if len(row)>cols:row=row[:cols-1]+[' | '.join(row[cols-1:])]
    for k,v in enumerate(row):cells[k].text=clean(v)
   t.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:tblHeader'))
   for j,row in enumerate(t.rows):
    row._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
    for c in row.cells:
     for q in c.paragraphs:
      q.paragraph_format.space_after=Pt(3)
      if j==0:q.paragraph_format.keep_with_next=True
      for r in q.runs:r.font.size=Pt(8 if cols>=5 else 8.5);r.bold=(j==0)
   continue
  m=re.match(r'!\[(.*?)\]\((.*?)\)',l)
  if m:
   image=(p.parent/m[2]).resolve();w,h=Image.open(image).size
   q=d.add_paragraph(clean(m[1]),'Caption');q.paragraph_format.keep_with_next=True
   d.add_picture(str(image),width=Inches(min(6.85,8*w/h)));continue
  m=re.match(r'^(#{1,4}) (.*)',l)
  if m:d.add_paragraph(clean(m[2]),'Title' if len(m[1])==1 else 'Heading '+str(len(m[1])-1));continue
  if l.strip() and l.strip()!='---':d.add_paragraph(clean(l))
manifest=[]
for folder in ['requirements-research','requirements-modeling','shared']:
 for p in sorted((B/folder).glob('*.md')):
  d=document();add(d,p);out=OUT/folder/(p.stem+SUF);out.parent.mkdir(parents=True,exist_ok=True);d.save(out);manifest.append(str(out.relative_to(R)))
for name in ['07-修改说明与版本记录表','08-AI使用声明','09-提交材料自查清单']:
 p=B/'requirements-analysis'/(name+'.md');d=document();add(d,p);out=OUT/'requirements-analysis'/(p.stem+SUF);out.parent.mkdir(parents=True,exist_ok=True);d.save(out);manifest.append(str(out.relative_to(R)))
runpy.run_path(str(R/'scripts/render_rewritten_report.py'),run_name='__main__')
manifest.append(str((OUT/'requirements-analysis'/('01-需求分析报告'+SUF)).relative_to(R)))
d=document()
for index,p in enumerate(sorted((R/'docs/design-input').glob('[0-9][0-9]-*.md'))):
 if index:d.add_page_break()
 add(d,p)
d.add_page_break();d.add_heading('补充业务模型',0)
for index,p in enumerate(sorted((R/'docs/design-input/models').glob('*.png'))):
 if index==1:
  s=d.add_section(WD_SECTION.NEW_PAGE);s.orientation=WD_ORIENT.LANDSCAPE;s.page_width=Inches(11.69);s.page_height=Inches(8.27);s.left_margin=s.right_margin=Inches(.55)
 elif index>1:d.add_page_break()
 d.add_heading(p.stem,1);w,h=Image.open(p).size;d.add_picture(str(p),width=Inches(min(10.5,6.3*w/h) if index else min(6.85,7.6*w/h)))
out=OUT/'design-input/SHARE-系统设计输入说明.docx';out.parent.mkdir(parents=True,exist_ok=True);d.save(out);manifest.append(str(out.relative_to(R)))
(R/'tmp/design-readiness').mkdir(parents=True,exist_ok=True)
(R/'tmp/design-readiness/word-files.json').write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf8')
print(f'Rendered {len(manifest)} Word documents')
