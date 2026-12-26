"""Build architecture snapshots from maintained Markdown and PlantUML exports."""
from pathlib import Path
from datetime import date
import json
import re
import sys

from docx.opc.constants import RELATIONSHIP_TYPE as RT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
B = ROOT / 'docs/dev/architecture'
OUT = ROOT / 'docs/course/deliverables'
SUFFIX = '-01组-自定义名称8'

DEFAULT_ARCH_VERSION = 'Architecture 2.0'
DEFAULT_BASELINE_VERSION = 'Baseline 3.0'
DEFAULT_RELEASE_DATE = '2026-12-26'


def detect_version_meta():
    """Detect Architecture / Baseline version and release date from maintained Markdown."""
    arch_version = DEFAULT_ARCH_VERSION
    baseline_version = DEFAULT_BASELINE_VERSION
    release_date = DEFAULT_RELEASE_DATE

    for candidate in (B / '02-系统架构设计说明书.md', B / '00-阅读入口.md'):
        if not candidate.exists():
            continue
        text = candidate.read_text(encoding='utf8')
        head = '\n'.join(text.splitlines()[:30])
        m_arch = re.search(r'\b(Architecture\s+\d+\.\d+)\b', head)
        if m_arch:
            arch_version = m_arch.group(1)
        m_base = re.search(r'\b(Baseline\s+\d+\.\d+)\b', head)
        if m_base:
            baseline_version = m_base.group(1)
        m_date_cn = re.search(r'(\d{4})年(\d{1,2})月(\d{1,2})日', head)
        m_date_iso = re.search(r'\b(\d{4}-\d{2}-\d{2})\b', head)
        if m_date_cn:
            y, mo, da = map(int, m_date_cn.groups())
            release_date = date(y, mo, da).isoformat()
        elif m_date_iso:
            release_date = m_date_iso.group(1)
        break

    label = f'{arch_version}（{baseline_version} / {release_date}）'
    return {
        'architecture_version': arch_version,
        'baseline_version': baseline_version,
        'release_date': release_date,
        'label': label,
    }


def set_footer_with_page(doc, text):
    """Replace section footer text while preserving the dynamic Word PAGE field."""
    footer_p = doc.sections[0].footer.paragraphs[0]
    footer_p.clear()
    run = footer_p.add_run(f'{text}  |  ')
    run.font.name = 'Microsoft YaHei'
    rpr = run._r.get_or_add_rPr()
    rfonts = rpr.find(qn('w:rFonts'))
    if rfonts is None:
        rfonts = OxmlElement('w:rFonts')
        rpr.insert(0, rfonts)
    for attr in ('ascii', 'hAnsi', 'eastAsia', 'cs'):
        rfonts.set(qn('w:' + attr), 'Microsoft YaHei')
    fld = OxmlElement('w:fldSimple')
    fld.set(qn('w:instr'), 'PAGE')
    footer_p._p.append(fld)


def normalize_fonts(doc):
    """Strip Calibri theme font references so Word/LibreOffice renders Microsoft YaHei."""
    for style in doc.styles:
        if style.type not in (1, 2):
            continue
        rpr = style.element.get_or_add_rPr()
        fonts = rpr.find(qn('w:rFonts'))
        if fonts is None:
            fonts = OxmlElement('w:rFonts')
            rpr.insert(0, fonts)
        for attr in ('asciiTheme', 'hAnsiTheme', 'eastAsiaTheme', 'cstheme'):
            fonts.attrib.pop(qn('w:' + attr), None)
        if style.name in ('Source Code', 'Macro Text') or 'Code' in style.name:
            continue
        for attr in ('ascii', 'hAnsi', 'eastAsia', 'cs'):
            fonts.set(qn('w:' + attr), 'Microsoft YaHei')


def build():
    meta = detect_version_meta()
    render_script = HERE / 'render_three_stage_docs.py'
    namespace = {'__file__': str(render_script)}
    source = render_script.read_text(encoding='utf8').split('manifest=[]')[0]
    exec(compile(source, 'markdown_word_helpers', 'exec'), namespace)

    manifest = []
    for p in sorted(B.glob('*.md')):
        if p.name[:2] not in ('01', '02', '05', '07', '08', '09', '10'):
            continue
        doc = namespace['document']()
        normalize_fonts(doc)
        set_footer_with_page(doc, f"SHARE · 架构设计 · {meta['label']}")
        namespace['add'](doc, p)
        md_text = p.read_text(encoding='utf8')
        for label, url in re.findall(r'(?<!!)\[([^\]]+)\]\((https?://[^)]+)\)', md_text):
            for paragraph in doc.paragraphs:
                if label not in paragraph.text:
                    continue
                before, after = paragraph.text.split(label, 1)
                paragraph.clear()
                paragraph.add_run(before)
                hyperlink = OxmlElement('w:hyperlink')
                hyperlink.set(qn('r:id'), doc.part.relate_to(url, RT.HYPERLINK, is_external=True))
                run = OxmlElement('w:r')
                props = OxmlElement('w:rPr')
                style = OxmlElement('w:rStyle')
                style.set(qn('w:val'), 'Hyperlink')
                props.append(style)
                run.append(props)
                content = OxmlElement('w:t')
                content.text = label
                run.append(content)
                hyperlink.append(run)
                paragraph._p.append(hyperlink)
                paragraph.add_run(after)
                break
        doc.core_properties.author = 'SHARE 项目组'
        doc.core_properties.title = p.stem[3:]
        doc.core_properties.version = meta['architecture_version']
        doc.core_properties.comments = meta['label']
        dest = OUT / '4-architecture/docx' / (p.stem + SUFFIX + '.docx')
        dest.parent.mkdir(parents=True, exist_ok=True)
        doc.save(dest)
        manifest.append({
            'source': str(p.relative_to(ROOT)),
            'output': str(dest.relative_to(ROOT)),
        })

    if str(HERE) not in sys.path:
        sys.path.insert(0, str(HERE))
    from architecture_slides import build_slides

    slides_src = B / '06-架构设计汇报.md'
    slides_dest = OUT / '4-architecture/pptx' / ('06-架构设计汇报' + SUFFIX + '.pptx')
    build_slides(slides_src, slides_dest)
    manifest.append({
        'source': str(slides_src.relative_to(ROOT)),
        'output': str(slides_dest.relative_to(ROOT)),
    })

    artifacts_path = ROOT / 'tmp/architecture/artifacts.json'
    artifacts_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        'version': meta['label'],
        'architecture_version': meta['architecture_version'],
        'baseline_version': meta['baseline_version'],
        'release_date': meta['release_date'],
        'artifacts': manifest,
    }
    artifacts_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding='utf8')
    print(f"Built {len(manifest)} Office files ({meta['label']})")


if __name__ == '__main__':
    build()
