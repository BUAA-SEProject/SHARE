"""Create Markdown reading companions for retained Office and PDF snapshots."""
from pathlib import Path
import os, re, json, shutil
import pymupdf
from docx import Document
from pptx import Presentation

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / 'docs'
OUT = DOCS / 'course/reading'
# Source folders and their companion folders under OUT (layout kept stable across reorganisations).
# 2026-11-17: archived decks and course PDFs no longer get reading copies; course PDFs map to
# the maintained transcriptions in docs/course/requirements instead.
# 5-component/docx/ is explicitly included under deliverables.
SOURCES = ((DOCS/'course/deliverables', 'deliverables'), (DOCS/'dev/evidence', 'evidence'))
FORMAT_PRIORITY = {'.docx': 0, '.pptx': 1, '.pdf': 2}
COURSE_PDF_TRANSCRIPTIONS = (
    'ssad05.架构设计.pdf',
    '《软件系统分析与设计》课程实践作业课堂展示与提交要求（架构设计）.pdf',
)

def link(target, parent):
    return os.path.relpath(target, parent).replace('\\', '/')

def main():
    entries = []
    previous_companions = set(OUT.rglob("*.md"))
    for base, sub in SOURCES:
        groups = {}
        for p in sorted(base.rglob('*')):
            suffix = p.suffix.lower()
            if suffix not in FORMAT_PRIORITY:
                continue
            if '4-architecture' in p.parts:
                continue
            if p.name.startswith('~$'):
                continue
            key = p.relative_to(base).with_suffix('')
            groups.setdefault(key, []).append(p)
        for key, paths in sorted(groups.items()):
            # Avoid same-stem overwrites (.docx/.pptx/.pdf): prefer .docx > .pptx > .pdf.
            paths.sort(key=lambda item: FORMAT_PRIORITY[item.suffix.lower()])
            primary = paths[0]
            primary_dest = OUT / sub / key.with_suffix('.md')
            for p in paths:
                suffix = p.suffix.lower()
                is_course_pdf = suffix == '.pdf' and p.name in COURSE_PDF_TRANSCRIPTIONS
                if p is not primary and not is_course_pdf:
                    # Reuse the primary companion Markdown instead of overwriting it.
                    entries.append((p, primary_dest))
                    continue
                dest = primary_dest
                dest.parent.mkdir(parents=True, exist_ok=True)
                text = f'# {p.stem}\n\n归档阅读版。原件内容按实际顺序提取，历史表述保留；当前项目规则见[文档入口](<{link(DOCS/"README.md", dest.parent)}>)。\n\n[原始文件](<{link(p, dest.parent)}>)\n'
                if suffix == '.pdf':
                    pdf = pymupdf.open(p)
                    for i, page in enumerate(pdf):
                        text += f'\n## 第 {i+1} 页\n\n' + page.get_text() + '\n'
                    # Course diagrams remain readable next to extracted text.
                    if is_course_pdf:
                        dest = DOCS/'course/requirements'/p.with_suffix('.md').name
                        images = dest.parent/'images'/p.stem
                        images.mkdir(parents=True, exist_ok=True)
                        text = f'# {p.stem}\n\n课程原件按页转写，原文表述保留。项目选用规则见[统一执行口径](00-课程要求与项目执行口径.md)。[PDF原件](<{link(p,dest.parent)}>)。页图保留图示、表格和原始排版。\n'
                        for i,page in enumerate(pdf):
                            img = images/f'{i+1:03}.png'
                            page.get_pixmap(matrix=pymupdf.Matrix(1.2,1.2)).save(img)
                            text += f'\n## 第 {i+1} 页\n\n'+page.get_text()+f'\n\n![第{i+1}页](<{link(img,dest.parent)}>)\n'
                elif suffix == '.docx':
                    doc = Document(p)
                    from docx.table import Table
                    from docx.text.paragraph import Paragraph
                    for el in doc.element.body:
                        if el.tag.endswith('}p'):
                            para = Paragraph(el, doc)
                            if para.text.strip(): text += '\n'+para.text+'\n'
                        elif el.tag.endswith('}tbl'):
                            table = Table(el,doc)
                            rows = [[c.text.replace('\n',' / ').replace('|','\\|') for c in row.cells] for row in table.rows]
                            for i,row in enumerate(rows):
                                text += '\n| '+' | '.join(row)+' |'
                                if i==0: text += '\n| '+' | '.join(['---']*len(row))+' |'
                            text += '\n'
                    text += '\n图表版式及嵌入图片见原件。\n'
                else:
                    prs=Presentation(p)
                    for i,slide in enumerate(prs.slides):
                        text += f'\n## 幻灯片 {i+1}\n'
                        for shape in slide.shapes:
                            if shape.has_text_frame: text += '\n'+shape.text+'\n'
                            if shape.has_table:
                                for row in shape.table.rows: text += '\n'+' / '.join(c.text for c in row.cells)+'\n'
                        if slide.has_notes_slide:
                            text += '\n讲稿：'+slide.notes_slide.notes_text_frame.text+'\n'
                    text += '\n图示和布局见原始PPT。\n'
                dest.write_text(text,encoding='utf8')
                entries.append((p,dest))
    current_companions = {dest for _, dest in entries}
    for stale in previous_companions - current_companions:
        if stale.resolve().is_relative_to(OUT.resolve()): stale.unlink()
    for p in sorted((DOCS/'course/requirements/pdf').glob('*.pdf')):
        name = p.stem.replace(')(1)', ')')
        md = DOCS/'course/requirements'/(name+'.md')
        if md.exists(): entries.append((p, md))
    archived = sorted((DOCS/'archive/deliverables').glob('*'))
    for fmt in ('docx','pptx','pdf'):
        for p in sorted((DOCS/'course/deliverables/4-architecture'/fmt).glob('*')):
            source=next((DOCS/'dev/architecture').glob(p.name[:2]+'-*.md'), None)
            if source is not None:
                entries.append((p,source))
    index='# 全部归档材料的 Markdown 阅读入口\n\n当前业务和设计请从[文档入口](../../README.md)阅读。本表覆盖保留的Word、PPT和PDF（含 5-component 构件设计材料），包括历史快照；历史材料的原文不会覆盖当前执行口径。架构阶段新增材料见[架构入口](../../dev/architecture/00-阅读入口.md)。\n\n| 原件 | Markdown阅读版 |\n| --- | --- |\n'
    for p,dest in entries:
        index+=f'| [{p.name}](<{link(p,OUT)}>) | [阅读](<{link(dest,OUT)}>) |\n'
    for p in archived:
        index+=f'| [{p.name}](<{link(p,OUT)}>) | 停用旧版，无阅读版 |\n'
    (OUT/'01-全部文档阅读索引.md').write_text(index,encoding='utf8')
    print(f'{len(entries)} archived files mapped to Markdown')

if __name__=='__main__':main()
