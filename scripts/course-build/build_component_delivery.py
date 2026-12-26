"""Build component-design DOCX/PDF deliverables and package dist/01组-自定义名称8-构件设计成果.zip.

Workflow:
1. Render 6 Markdown documents in docs/dev/component-design/ into
   docs/course/deliverables/5-component/docx/*-自定义名称8.docx (python-docx + Pillow).
2. Export all 6 DOCX files to docs/course/deliverables/5-component/pdf/*.pdf via
   scripts/course-build/export_architecture_pdf.py (headless LibreOffice).
3. Package 6 DOCX + 6 PDF + DDL/OpenSearch/ER/UI prototype/OpenAPI into
   dist/01组-自定义名称8-构件设计成果.zip and validate every member (SHA-256,
   Office ZIP/XML parse, PDF header, JSON parse, PUML/PNG pair), writing
   dist/构件设计成果.validation.json.

Usage:
  python3 scripts/course-build/build_component_delivery.py [--skip-render] [--skip-pdf]
"""
from datetime import date
from pathlib import Path
from urllib.parse import unquote
from xml.etree import ElementTree as ET
import argparse
import hashlib
import io
import json
import re
import sys
import zipfile

from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Inches, Pt, RGBColor
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
SRC_DIR = ROOT / 'docs/dev/component-design'
OUT_BASE = ROOT / 'docs/course/deliverables/5-component'
DOCX_DIR = OUT_BASE / 'docx'
PDF_DIR = OUT_BASE / 'pdf'
DIST_ZIP = ROOT / 'dist/01组-自定义名称8-构件设计成果.zip'
VAL_PATH = ROOT / 'dist/构件设计成果.validation.json'

TEAM_SUFFIX = '-自定义名称8'
BASELINE_VERSION = 'Baseline 3.0'
ARCH_VERSION = 'Architecture 2.0'
SCHEMA_VERSION = 'Schema v2.20'
RELEASE_DATE = '2026-12-26'
VERSION_LABEL = f'{BASELINE_VERSION} / {ARCH_VERSION} / {SCHEMA_VERSION}（{RELEASE_DATE}）'

DOC_STEMS = [
    '01-数据库设计说明书',
    '04-UI设计说明书',
    '06-接口设计说明书',
    '08-组内过程记录',
    '09-AI使用声明',
    '10-其他构件设计说明书',
]

ASSET_ITEMS = [
    (SRC_DIR / '02-数据库DDL-自定义名称8.sql', '02-数据库DDL-自定义名称8.sql'),
    (SRC_DIR / '02-检索索引映射-自定义名称8.json', '02-检索索引映射-自定义名称8.json'),
    (SRC_DIR / '02-检索验收样例-自定义名称8.json', '02-检索验收样例-自定义名称8.json'),
    (SRC_DIR / 'models/03-E-R图-自定义名称8.puml', '03-E-R图-自定义名称8.puml'),
    (SRC_DIR / 'models/03-E-R图-自定义名称8.png', '03-E-R图-自定义名称8.png'),
    (SRC_DIR / '05-UI原型文件-自定义名称8.html', '05-UI原型文件-自定义名称8.html'),
    (SRC_DIR / '07-OpenAPI文档-自定义名称8.json', '07-OpenAPI文档-自定义名称8.json'),
]


def set_font_family(rpr, font_name):
    rfonts = rpr.find(qn('w:rFonts'))
    if rfonts is None:
        rfonts = OxmlElement('w:rFonts')
        rpr.insert(0, rfonts)
    for attr in ('asciiTheme', 'hAnsiTheme', 'eastAsiaTheme', 'cstheme'):
        rfonts.attrib.pop(qn('w:' + attr), None)
    for attr in ('ascii', 'hAnsi', 'eastAsia', 'cs'):
        rfonts.set(qn('w:' + attr), font_name)


def clean_inline(text):
    text = re.sub(r'<br\s*/?>', '\n', text, flags=re.I)
    text = re.sub(r'!?\[([^\]]+)\]\(([^)]+)\)', r'\1', text)
    text = text.replace('**', '').replace('`', '').replace('\\|', '|')
    return text


def add_shading(el_pr, fill_hex):
    shd = OxmlElement('w:shd')
    shd.set(qn('w:val'), 'clear')
    shd.set(qn('w:color'), 'auto')
    shd.set(qn('w:fill'), fill_hex)
    el_pr.append(shd)


def create_document(doc_title):
    doc = Document()
    sec = doc.sections[0]
    sec.page_width = Inches(8.27)
    sec.page_height = Inches(11.69)
    sec.top_margin = sec.bottom_margin = Inches(0.65)
    sec.left_margin = sec.right_margin = Inches(0.7)

    for style in doc.styles:
        if style.type not in (1, 2):
            continue
        rpr = style.element.get_or_add_rPr()
        if style.name in ('Source Code', 'Macro Text') or 'Code' in style.name:
            continue
        set_font_family(rpr, 'Microsoft YaHei')

    for name, sz in [
        ('Normal', 10),
        ('Title', 20),
        ('Heading 1', 14.5),
        ('Heading 2', 12),
        ('Heading 3', 10.5),
        ('Caption', 9),
    ]:
        st = doc.styles[name]
        st.font.name = 'Microsoft YaHei'
        st.font.size = Pt(sz)
        st.font.color.rgb = RGBColor(0x1F, 0x24, 0x2D)
        set_font_family(st._element.get_or_add_rPr(), 'Microsoft YaHei')

    doc.styles['Normal'].paragraph_format.space_after = Pt(4.5)
    doc.styles['Normal'].paragraph_format.line_spacing = 1.15
    doc.styles['Heading 1'].paragraph_format.space_before = Pt(12)
    doc.styles['Heading 1'].paragraph_format.space_after = Pt(4)
    doc.styles['Heading 2'].paragraph_format.space_before = Pt(9)
    doc.styles['Heading 2'].paragraph_format.space_after = Pt(3)
    doc.styles['Heading 3'].paragraph_format.space_before = Pt(6)
    doc.styles['Heading 3'].paragraph_format.space_after = Pt(2)

    for el in list(doc.styles.element.iter()):
        if el.tag == qn('w:pBdr'):
            el.getparent().remove(el)

    header_p = sec.header.paragraphs[0]
    header_p.clear()
    hrun = header_p.add_run(f'SHARE · 构件与数据设计 · {doc_title}')
    hrun.font.name = 'Microsoft YaHei'
    hrun.font.size = Pt(8.5)
    hrun.font.color.rgb = RGBColor(0x64, 0x70, 0x7D)
    set_font_family(hrun._r.get_or_add_rPr(), 'Microsoft YaHei')

    footer_p = sec.footer.paragraphs[0]
    footer_p.clear()
    frun = footer_p.add_run(f'SHARE · 构件设计成果 · {VERSION_LABEL}  |  第 ')
    frun.font.name = 'Microsoft YaHei'
    frun.font.size = Pt(8.5)
    frun.font.color.rgb = RGBColor(0x64, 0x70, 0x7D)
    set_font_family(frun._r.get_or_add_rPr(), 'Microsoft YaHei')
    fld = OxmlElement('w:fldSimple')
    fld.set(qn('w:instr'), 'PAGE')
    footer_p._p.append(fld)
    frun2 = footer_p.add_run(' 页')
    frun2.font.name = 'Microsoft YaHei'
    frun2.font.size = Pt(8.5)
    frun2.font.color.rgb = RGBColor(0x64, 0x70, 0x7D)
    set_font_family(frun2._r.get_or_add_rPr(), 'Microsoft YaHei')

    doc.core_properties.author = 'SHARE 项目组'
    doc.core_properties.title = doc_title
    doc.core_properties.version = f'{BASELINE_VERSION} / {SCHEMA_VERSION}'
    doc.core_properties.comments = VERSION_LABEL
    return doc


def append_hyperlink(doc, paragraph, label, url):
    hyperlink = OxmlElement('w:hyperlink')
    hyperlink.set(qn('r:id'), doc.part.relate_to(url, RT.HYPERLINK, is_external=True))
    run = OxmlElement('w:r')
    rpr = OxmlElement('w:rPr')
    rstyle = OxmlElement('w:rStyle')
    rstyle.set(qn('w:val'), 'Hyperlink')
    rpr.append(rstyle)
    set_font_family(rpr, 'Microsoft YaHei')
    run.append(rpr)
    content = OxmlElement('w:t')
    content.text = label
    run.append(content)
    hyperlink.append(run)
    paragraph._p.append(hyperlink)


def add_rich_paragraph(doc, raw_text, style=None, left_indent=None):
    p = doc.add_paragraph(style=style) if style else doc.add_paragraph()
    if left_indent is not None:
        p.paragraph_format.left_indent = Inches(left_indent)
    ext_links = list(re.finditer(r'(?<!!)\[([^\]]+)\]\((https?://[^)]+)\)', raw_text))
    if not ext_links:
        p.add_run(clean_inline(raw_text))
        return p
    pos = 0
    for m in ext_links:
        before = raw_text[pos:m.start()]
        if before:
            p.add_run(clean_inline(before))
        append_hyperlink(doc, p, clean_inline(m.group(1)), m.group(2))
        pos = m.end()
    tail = raw_text[pos:]
    if tail:
        p.add_run(clean_inline(tail))
    return p


def add_table(doc, rows):
    if not rows:
        return
    cols = max(len(r) for r in rows)
    table = doc.add_table(rows=1, cols=cols)
    table.style = 'Table Grid'
    for j, row in enumerate(rows):
        cells = table.rows[0].cells if j == 0 else table.add_row().cells
        norm = list(row)
        if len(norm) > cols:
            norm = norm[:cols - 1] + [' | '.join(norm[cols - 1:])]
        elif len(norm) < cols:
            norm.extend([''] * (cols - len(norm)))
        for k, val in enumerate(norm):
            cells[k].text = clean_inline(val)
    table.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:tblHeader'))
    font_pt = 8 if cols >= 5 else 8.5
    for j, row in enumerate(table.rows):
        row._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
        for cell in row.cells:
            if j == 0:
                add_shading(cell._tc.get_or_add_tcPr(), 'EAF0F6')
            for q in cell.paragraphs:
                q.paragraph_format.space_after = Pt(2.5)
                if j == 0:
                    q.paragraph_format.keep_with_next = True
                for r in q.runs:
                    r.font.name = 'Microsoft YaHei'
                    r.font.size = Pt(font_pt)
                    r.bold = (j == 0)
                    set_font_family(r._r.get_or_add_rPr(), 'Microsoft YaHei')


def render_markdown_to_docx(md_path, out_path):
    doc_title = md_path.stem[3:] if len(md_path.stem) > 3 and md_path.stem[2] == '-' else md_path.stem
    doc = create_document(doc_title)
    lines = md_path.read_text(encoding='utf8').splitlines()
    i = 0
    in_code = False
    code_lines = []

    def flush_code():
        nonlocal code_lines
        if not code_lines:
            return
        for idx, cl in enumerate(code_lines):
            q = doc.add_paragraph()
            q.paragraph_format.space_before = Pt(2 if idx == 0 else 0)
            q.paragraph_format.space_after = Pt(4 if idx == len(code_lines) - 1 else 0)
            q.paragraph_format.left_indent = Inches(0.15)
            q.paragraph_format.line_spacing = 1.05
            add_shading(q._p.get_or_add_pPr(), 'F5F7FA')
            r = q.add_run(cl if cl else ' ')
            r.font.name = 'Consolas'
            r.font.size = Pt(8)
            set_font_family(r._r.get_or_add_rPr(), 'Consolas')
        code_lines = []

    while i < len(lines):
        line = lines[i]
        i += 1
        stripped = line.strip()

        if stripped.startswith('```'):
            if in_code:
                flush_code()
                in_code = False
            else:
                in_code = True
                code_lines = []
            continue
        if in_code:
            code_lines.append(line)
            continue

        if stripped.startswith('|'):
            rows = []
            cur = stripped
            while True:
                vals = [v.strip() for v in re.split(r'(?<!\\)\|', cur.strip('|'))]
                if not all(re.fullmatch(r'[-: ]*', v) for v in vals):
                    rows.append(vals)
                if i == len(lines) or not lines[i].strip().startswith('|'):
                    break
                cur = lines[i].strip()
                i += 1
            add_table(doc, rows)
            continue

        m_img = re.fullmatch(r'!\[(.*?)\]\((.*?)\)', stripped)
        if m_img:
            alt_text = clean_inline(m_img.group(1)).strip()
            rel_img = unquote(m_img.group(2).strip('< >'))
            img_path = (md_path.parent / rel_img).resolve()
            assert img_path.is_file(), f'Image not found: {img_path} (from {md_path})'
            with Image.open(img_path) as im:
                w, h = im.size
            width_in = min(6.85, 8.2 * w / max(h, 1))
            if alt_text:
                cap = doc.add_paragraph(alt_text, 'Caption')
                cap.paragraph_format.keep_with_next = True
            doc.add_picture(str(img_path), width=Inches(width_in))
            continue

        m_head = re.match(r'^(#{1,6})\s+(.*)', stripped)
        if m_head:
            level = len(m_head.group(1))
            text = clean_inline(m_head.group(2))
            if level == 1:
                doc.add_paragraph(text, 'Title')
            elif level <= 4:
                doc.add_paragraph(text, f'Heading {level - 1}')
            else:
                p = doc.add_paragraph(text, 'Heading 3')
                for r in p.runs:
                    r.bold = True
            continue

        if not stripped or re.fullmatch(r'[-*_]{3,}', stripped):
            continue

        if stripped.startswith('>'):
            quote_text = re.sub(r'^>\s*', '', stripped)
            q = add_rich_paragraph(doc, quote_text, left_indent=0.2)
            add_shading(q._p.get_or_add_pPr(), 'F7F9FB')
            continue

        m_bullet = re.match(r'^(\s*)[-*+]\s+(.*)', line)
        if m_bullet:
            indent = 0.2 + 0.15 * (len(m_bullet.group(1)) // 2)
            add_rich_paragraph(doc, f'• {m_bullet.group(2)}', left_indent=indent)
            continue

        m_num = re.match(r'^(\s*)(\d+\.)\s+(.*)', line)
        if m_num:
            indent = 0.2 + 0.15 * (len(m_num.group(1)) // 2)
            add_rich_paragraph(doc, f'{m_num.group(2)} {m_num.group(3)}', left_indent=indent)
            continue

        add_rich_paragraph(doc, stripped)

    if in_code:
        flush_code()

    out_path.parent.mkdir(parents=True, exist_ok=True)
    doc.save(out_path)


def check_office_zip(name, data):
    with zipfile.ZipFile(io.BytesIO(data)) as zf:
        bad = zf.testzip()
        assert bad is None, f'{name}: corrupt member {bad}'
        assert '[Content_Types].xml' in zf.namelist(), f'{name}: missing [Content_Types].xml'
        for member in zf.namelist():
            if member.endswith(('.xml', '.rels')):
                ET.fromstring(zf.read(member))


def check_pdf(name, data):
    assert data.startswith(b'%PDF-') and len(data) > 100, f'Invalid PDF: {name}'


def render_all_docx():
    outputs = []
    for stem in DOC_STEMS:
        src = SRC_DIR / f'{stem}.md'
        assert src.is_file(), f'Missing component Markdown source: {src}'
        dest = DOCX_DIR / f'{stem}{TEAM_SUFFIX}.docx'
        render_markdown_to_docx(src, dest)
        outputs.append(dest)
    print(f'Rendered {len(outputs)} component DOCX file(s) -> {DOCX_DIR.relative_to(ROOT)}')
    return outputs


def export_all_pdf(docx_paths):
    if str(HERE) not in sys.path:
        sys.path.insert(0, str(HERE))
    import export_architecture_pdf

    soffice = export_architecture_pdf.find_soffice()
    export_architecture_pdf.convert(soffice, docx_paths, PDF_DIR)
    pdfs = [PDF_DIR / f'{p.stem}.pdf' for p in docx_paths]
    print(f'Exported {len(pdfs)} component PDF file(s) -> {PDF_DIR.relative_to(ROOT)}')
    return pdfs


def package_and_validate():
    entries = []
    for stem in DOC_STEMS:
        docx_name = f'{stem}{TEAM_SUFFIX}.docx'
        pdf_name = f'{stem}{TEAM_SUFFIX}.pdf'
        entries.append((DOCX_DIR / docx_name, docx_name))
        entries.append((PDF_DIR / pdf_name, pdf_name))
    entries.extend(ASSET_ITEMS)

    missing = [str(src.relative_to(ROOT)) for src, _ in entries if not src.is_file()]
    assert not missing, f'Missing files for component package: {missing}'

    dt = date.fromisoformat(RELEASE_DATE)
    zip_dt = (dt.year, dt.month, dt.day, 0, 0, 0)
    DIST_ZIP.parent.mkdir(parents=True, exist_ok=True)
    source_bytes = {arcname: src.read_bytes() for src, arcname in entries}

    with zipfile.ZipFile(DIST_ZIP, 'w', zipfile.ZIP_DEFLATED) as zf:
        for arcname in sorted(source_bytes):
            zf.writestr(zipfile.ZipInfo(arcname, date_time=zip_dt), source_bytes[arcname], zipfile.ZIP_DEFLATED)

    office_checked = 0
    pdf_checked = 0
    json_checked = 0
    file_manifest = []

    with zipfile.ZipFile(DIST_ZIP) as zf:
        assert zf.testzip() is None, f'Corrupt archive: {DIST_ZIP}'
        assert sorted(zf.namelist()) == sorted(source_bytes)
        for arcname in sorted(zf.namelist()):
            data = zf.read(arcname)
            digest = hashlib.sha256(data).hexdigest()
            assert digest == hashlib.sha256(source_bytes[arcname]).hexdigest(), f'SHA mismatch: {arcname}'
            if arcname.endswith('.docx'):
                check_office_zip(arcname, data)
                office_checked += 1
            elif arcname.endswith('.pdf'):
                check_pdf(arcname, data)
                pdf_checked += 1
            elif arcname.endswith('.json'):
                json.loads(data.decode('utf-8'))
                json_checked += 1
            file_manifest.append({'name': arcname, 'bytes': len(data), 'sha256': digest})

    puml_names = sorted(n for n in source_bytes if n.endswith('.puml'))
    for puml in puml_names:
        assert puml[:-5] + '.png' in source_bytes, f'Missing PNG pair for {puml}'
        assert '@enduml' in source_bytes[puml].decode('utf-8'), f'Incomplete PlantUML: {puml}'

    assert office_checked == 6, f'Expected 6 DOCX files, checked {office_checked}'
    assert pdf_checked == 6, f'Expected 6 PDF files, checked {pdf_checked}'
    assert json_checked == 3, f'Expected 3 JSON files, checked {json_checked}'
    assert len(puml_names) == 1, f'Expected 1 ER PlantUML/PNG pair, found {len(puml_names)}'

    zip_sha = hashlib.sha256(DIST_ZIP.read_bytes()).hexdigest()
    result = {
        'date': RELEASE_DATE,
        'version': VERSION_LABEL,
        'baseline_version': BASELINE_VERSION,
        'architecture_version': ARCH_VERSION,
        'schema_version': SCHEMA_VERSION,
        'status': 'passed',
        'package': DIST_ZIP.name,
        'bytes': DIST_ZIP.stat().st_size,
        'sha256': zip_sha,
        'file_count': len(file_manifest),
        'files': [item['name'] for item in file_manifest],
        'file_manifest': file_manifest,
        'office_files_checked': office_checked,
        'pdf_files_checked': pdf_checked,
        'json_files_checked': json_checked,
        'model_pairs': len(puml_names),
        'office_zip_validation': 'passed (all 6 DOCX passed ZIP CRC and XML/RELS parse)',
        'scope': (
            '6 DOCX + 6 PDF + DDL/OpenSearch/ER(puml+png)/UI prototype/OpenAPI; '
            'byte SHA-256 verification, Office ZIP/XML parse, PDF header check, JSON parse, model pair check'
        ),
    }
    VAL_PATH.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf8')
    print(f'{DIST_ZIP.name}: {len(file_manifest)} files, sha256={zip_sha[:12]}...')


def main(argv=None):
    parser = argparse.ArgumentParser(description='Build and package component design deliverables.')
    parser.add_argument('--skip-render', action='store_true', help='Skip DOCX generation from Markdown')
    parser.add_argument('--skip-pdf', action='store_true', help='Skip PDF export via LibreOffice')
    args = parser.parse_args(argv)

    docx_paths = [DOCX_DIR / f'{stem}{TEAM_SUFFIX}.docx' for stem in DOC_STEMS]
    if not args.skip_render:
        docx_paths = render_all_docx()
    if not args.skip_pdf:
        export_all_pdf(docx_paths)
    package_and_validate()


if __name__ == '__main__':
    main()
