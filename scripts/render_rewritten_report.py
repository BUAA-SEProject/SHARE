"""Build the course report from its edited Markdown source without regenerating prose."""
from pathlib import Path
import re
from docx import Document
from docx.shared import Inches,Pt,RGBColor
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from PIL import Image
R=Path(__file__).resolve().parents[1]
B=R/'docs/submission-materials/requirements-analysis'
OUT=R/'docs/deliverables/docx/requirements-analysis';OUT.mkdir(parents=True,exist_ok=True)
src=B/'01-需求分析报告.md'
d=Document();s=d.sections[0]
s.page_width=Inches(8.27);s.page_height=Inches(11.69)
s.top_margin=Inches(.7);s.bottom_margin=Inches(.8);s.left_margin=s.right_margin=Inches(.7)
for el in list(d.styles.element.iter()):
 if el.tag==qn('w:pBdr'):el.getparent().remove(el)
for name,size in [('Normal',10.5),('Title',22),('Heading 1',16),('Heading 2',12),('Caption',9)]:
 st=d.styles[name];st.font.name='Microsoft YaHei';st.font.size=Pt(size);st.font.color.rgb=RGBColor(0,0,0)
 st._element.get_or_add_rPr().rFonts.set(qn('w:eastAsia'),'Microsoft YaHei')
d.styles['Normal'].paragraph_format.space_after=Pt(6)
d.styles['Normal'].paragraph_format.line_spacing=1.15
d.styles['Heading 1'].paragraph_format.space_before=Pt(14)
d.styles['Heading 2'].paragraph_format.space_before=Pt(10)
def plain(t):return re.sub(r'\[([^\]]+)\]\(([^)]+)\)',r'\1',t).replace('**','').replace('`','')
lines=src.read_text(encoding='utf-8').splitlines();i=0
while i<len(lines):
 line=lines[i]
 if line.startswith('|'):
  rows=[]
  while i<len(lines) and lines[i].startswith('|'):
   vals=[x.strip() for x in lines[i].strip('|').split('|')]
   if not all(re.fullmatch(r'[-: ]+',v) for v in vals):rows.append(vals)
   i+=1
  t=d.add_table(rows=1,cols=len(rows[0]));t.style='Table Grid'
  for j,v in enumerate(rows[0]):t.rows[0].cells[j].text=plain(v)
  t.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:tblHeader'))
  for row in rows[1:]:
   cells=t.add_row().cells
   for j,v in enumerate(row):cells[j].text=plain(v)
  for k,row in enumerate(t.rows):
   row._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
   for cell in row.cells:
    if k==0:
     shade=OxmlElement('w:shd');shade.set(qn('w:fill'),'EAF0EA');cell._tc.get_or_add_tcPr().append(shade)
    for p in cell.paragraphs:
     p.paragraph_format.space_after=Pt(4)
     p.paragraph_format.keep_with_next=(k==0 or (len(rows)<=6 and k<len(rows)-1))
     for r in p.runs:r.font.size=Pt(9);r.bold=(k==0)
  d.add_paragraph().paragraph_format.space_after=Pt(0)
  continue
 elif line.startswith('!['):
  m=re.match(r'!\[(.*?)\]\((.*?)\)',line);f=B/m[2];w,h=Image.open(f).size
  width=min(6.87,5.6*w/h)
  p=d.add_paragraph();p.paragraph_format.keep_with_next=True;p.add_run().add_picture(str(f),width=Inches(width))
  p=d.add_paragraph(m[1],'Caption');p.paragraph_format.keep_with_next=False
 elif line.startswith('### '):d.add_heading(line[4:],2)
 elif line.startswith('## '):d.add_heading(line[3:],1)
 elif line.startswith('# '):d.add_paragraph(line[2:],'Title')
 elif line.strip():d.add_paragraph(plain(line))
 i+=1
foot=s.footer.paragraphs[0];foot.text='SHARE 需求分析报告  |  '
field=OxmlElement('w:fldSimple');field.set(qn('w:instr'),'PAGE');foot._p.append(field)
out=OUT/'01-需求分析报告-01组-自定义名称8.docx';d.save(out);print(out)
