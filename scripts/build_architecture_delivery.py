"""Build architecture snapshots from maintained Markdown and PlantUML exports."""
from pathlib import Path
import re, json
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
        doc.sections[0].footer.paragraphs[0].text='SHARE · 架构设计 · 2026年11月17日 · 版本1.3'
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
    from architecture_slides import build_slides
    dest=OUT/'4-architecture/pptx'/('06-架构设计汇报'+SUFFIX+'.pptx')
    build_slides(B/'06-架构设计汇报.md',dest)
    manifest.append({'source':str((B/'06-架构设计汇报.md').relative_to(ROOT)),'output':str(dest.relative_to(ROOT))})
    (ROOT/'tmp/architecture/artifacts.json').write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf8')
    print(f'Built {len(manifest)} Office files')

if __name__=='__main__':build()
