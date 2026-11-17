"""Build architecture snapshots from maintained Markdown and PlantUML exports."""
from pathlib import Path
import re, json
from pptx import Presentation
from pptx.util import Inches, Pt
from pptx.dml.color import RGBColor
from PIL import Image
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.opc.constants import RELATIONSHIP_TYPE as RT

ROOT=Path(__file__).resolve().parents[1]
B=ROOT/'docs/dev/architecture'
OUT=ROOT/'docs/course/deliverables'
SUFFIX='-01组-自定义名称8'

def build():
    namespace={ '__file__':str(ROOT/'scripts/render_three_stage_docs.py') }
    source=(ROOT/'scripts/render_three_stage_docs.py').read_text(encoding='utf8').split('manifest=[]')[0]
    exec(compile(source,'markdown_word_helpers','exec'),namespace)
    manifest=[]
    for p in sorted(B.glob('*.md')):
        if p.name[:2] not in ('01','02','05','07','08','09','10'):continue
        doc=namespace['document']()
        # Headings otherwise inherit theme fonts (Calibri / empty East Asian), which fall back to odd substitutes.
        for style in doc.styles:
            if style.type not in (1,2):continue
            rpr=style.element.get_or_add_rPr();fonts=rpr.find(qn('w:rFonts'))
            if fonts is None:fonts=OxmlElement('w:rFonts');rpr.insert(0,fonts)
            for attr in ('asciiTheme','hAnsiTheme','eastAsiaTheme','cstheme'):fonts.attrib.pop(qn('w:'+attr),None)
            if style.name in ('Source Code','Macro Text') or 'Code' in style.name:continue
            for attr in ('ascii','hAnsi','eastAsia','cs'):fonts.set(qn('w:'+attr),'Microsoft YaHei')
        doc.sections[0].footer.paragraphs[0].text='SHARE · 架构设计 · 2026年11月17日 · 版本1.2'
        namespace['add'](doc,p)
        for label,url in re.findall(r'(?<!!)\[([^\]]+)\]\((https?://[^)]+)\)',p.read_text(encoding='utf8')):
            for paragraph in doc.paragraphs:
                if label not in paragraph.text: continue
                before,after=paragraph.text.split(label,1)
                paragraph.clear();paragraph.add_run(before)
                hyperlink=OxmlElement('w:hyperlink');hyperlink.set(qn('r:id'),doc.part.relate_to(url,RT.HYPERLINK,is_external=True))
                run=OxmlElement('w:r');props=OxmlElement('w:rPr');style=OxmlElement('w:rStyle');style.set(qn('w:val'),'Hyperlink');props.append(style);run.append(props)
                content=OxmlElement('w:t');content.text=label;run.append(content);hyperlink.append(run);paragraph._p.append(hyperlink);paragraph.add_run(after)
                break
        doc.core_properties.author='SHARE 项目组'
        doc.core_properties.title=p.stem[3:]
        dest=OUT/'4-architecture/docx'/(p.stem+SUFFIX+'.docx')
        dest.parent.mkdir(parents=True,exist_ok=True);doc.save(dest)
        manifest.append({'source':str(p.relative_to(ROOT)),'output':str(dest.relative_to(ROOT))})
    prs=Presentation();prs.slide_width=Inches(13.333);prs.slide_height=Inches(7.5)
    sections=re.split(r'\n## ',(B/'06-架构设计汇报.md').read_text(encoding='utf8'))[1:]
    def text(slide,s,x,y,w,h,size=24,color='243A32',bold=False):
        box=slide.shapes.add_textbox(Inches(x),Inches(y),Inches(w),Inches(h))
        tf=box.text_frame;tf.word_wrap=True
        tf.margin_left=tf.margin_right=Inches(.03)
        for i,line in enumerate(s.split('\n')):
            p=tf.paragraphs[0] if i==0 else tf.add_paragraph();p.text=line;p.font.name='Microsoft YaHei';p.font.size=Pt(size);p.font.bold=bold;p.font.color.rgb=RGBColor.from_string(color)
            p.space_after=Pt(10)
            for run in p.runs:
                rpr=run._r.get_or_add_rPr()
                for tag in ('a:ea','a:cs'):
                    el=rpr.find(qn(tag))
                    if el is None:el=OxmlElement(tag);rpr.append(el)
                    el.set('typeface','Microsoft YaHei')
        return box
    for i,section in enumerate(sections):
        title,body=section.split('\n',1);main,note=body.split('讲稿',1)
        slide=prs.slides.add_slide(prs.slide_layouts[6]);dark=i in (0,11)
        slide.background.fill.solid();slide.background.fill.fore_color.rgb=RGBColor.from_string('243A32' if dark else 'F6F5EF')
        fg='FFFFFF' if dark else '243A32'
        text(slide,title[3:],.7,.45,11.9,.8,32,fg,True)
        text(slide,f'SHARE  /  架构设计                                      {i+1:02} / 12',.7,6.96,12,.3,11,fg)
        m=re.search(r'!\[.*?\]\((.*?)\)',main)
        if m:
            img=B/m[1].strip('< >');w,h=Image.open(img).size;scale=min(11.8/w,5.2/h)
            slide.shapes.add_picture(str(img),Inches((13.333-w*scale)/2),Inches(1.4),width=Inches(w*scale),height=Inches(h*scale))
        else:
            paras=[x.strip() for x in main.strip().split('\n\n') if x.strip()]
            if i==0:
                text(slide,'\n'.join(paras),.85,1.65,11.6,4.8,23,fg)
            else:
                height=min(1.25,4.8/len(paras));gap=.16
                for j,p in enumerate(paras):
                    y=1.6+j*(height+gap)
                    shape=slide.shapes.add_shape(1,Inches(.75),Inches(y),Inches(.12),Inches(height-.1));shape.fill.solid();shape.fill.fore_color.rgb=RGBColor.from_string('B18445');shape.line.fill.background()
                    text(slide,p,1.05,y,11.25,height,24,fg)
        slide.notes_slide.notes_text_frame.text='讲稿'+note.strip()
    dest=OUT/'4-architecture/pptx'/('06-架构设计汇报'+SUFFIX+'.pptx');dest.parent.mkdir(parents=True,exist_ok=True);prs.save(dest)
    manifest.append({'source':str((B/'06-架构设计汇报.md').relative_to(ROOT)),'output':str(dest.relative_to(ROOT))})
    (ROOT/'tmp/architecture/artifacts.json').write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf8')
    print(f'Built {len(manifest)} Office files')

if __name__=='__main__':build()
