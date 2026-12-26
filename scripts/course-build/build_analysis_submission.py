"""作业3（需求分析）提交包：重新生成 Word，再按课程命名打包并校验。

用法：python3 scripts/course-build/build_analysis_submission.py [--skip-render] [--skip-report]
需要 python-docx 和 Pillow。现行课堂幻灯片（2.3课堂版）保留在
docs/course/deliverables/3-analysis/06-需求分析汇报-01组-自定义名称8-2.3课堂版.pptx（PDF 同名）
以保持打包兼容；缺少该文件时照常打包，但校验结果标记 ppt_included=false。
"""
from datetime import date
from pathlib import Path
from xml.etree import ElementTree as ET
import hashlib
import io
import json
import runpy
import sys
import zipfile

from docx.oxml import OxmlElement
from docx.oxml.ns import qn

R = Path(__file__).resolve().parents[2]
A = R / 'docs/dev/requirements/3-analysis'
DOCX = R / 'docs/course/deliverables/3-analysis'
TEAM = '01组-自定义名称8'
PPT = DOCX / f'06-需求分析汇报-{TEAM}-2.3课堂版.pptx'
ZIP = R / 'dist' / f'{TEAM}-需求分析成果.zip'
CHECK = R / 'dist' / '需求分析成果.validation.json'

BASELINE_VERSION = 'Baseline 3.0'
RELEASE_DATE = '2026-12-26'
VERSION_LABEL = f'{BASELINE_VERSION}（{RELEASE_DATE}）'
SLIDES_VERSION = '2.3课堂版'


def set_footer_with_page(doc, text):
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


def find_slides():
    """Locate presentation PPTX/PDF while preserving 2.3课堂版 compatibility."""
    candidates = [
        PPT,
        DOCX / f'06-需求分析汇报-{TEAM}.pptx',
    ]
    ppt_path = next((p for p in candidates if p.exists()), PPT)
    pdf_path = ppt_path.with_suffix('.pdf')
    if not pdf_path.exists():
        alt_pdf = DOCX / f'06-需求分析汇报-{TEAM}.pdf'
        if alt_pdf.exists():
            pdf_path = alt_pdf
    return ppt_path, pdf_path


def render_word():
    here = Path(__file__).resolve().parent
    render_script = here / 'render_three_stage_docs.py'
    src = render_script.read_text(encoding='utf-8').split('manifest=[]')[0]
    g = {'__file__': str(render_script)}
    exec(compile(src, 'markdown_word_helpers', 'exec'), g)
    DOCX.mkdir(parents=True, exist_ok=True)
    for name in ['07-修改说明与版本记录表', '08-AI使用声明', '09-提交材料自查清单', '06-课堂讲稿']:
        d = g['document']()
        set_footer_with_page(d, f'SHARE · 作业3需求分析 · {VERSION_LABEL}')
        g['add'](d, A / f'{name}.md')
        d.save(DOCX / f'{name}-{TEAM}.docx')
    report = DOCX / f'01-需求分析报告-{TEAM}.docx'
    if '--skip-report' not in sys.argv or not report.exists():
        runpy.run_path(str(here / 'render_rewritten_report.py'), run_name='__main__')


def entries(ppt_path, pdf_path):
    m = A / 'models'
    items = [(f'01-需求分析报告-{TEAM}.docx', DOCX / f'01-需求分析报告-{TEAM}.docx')]
    for view in ['02a-成果类型类图', '02b-认领治理类图', '02c-成果关系类图', '02d-来源采集类图']:
        for ext in ['puml', 'png']:
            items.append((f'02-核心业务类图-{TEAM}/{view}.{ext}', m / f'{view}.{ext}'))
    for ext in ['puml', 'png']:
        items.append((f'02-核心业务类图-{TEAM}/02-核心业务类图-总图.{ext}', A / f'models/detail/02-核心业务类图.{ext}'))
    for no, name in [('03', '数据采集入库时序图'), ('04', '门户认领审核时序图'), ('05', '检索请求处理时序图')]:
        for ext in ['puml', 'png']:
            items.append((f'{no}-{name}-{TEAM}.{ext}', m / f'{no}-{name}.{ext}'))
    if ppt_path.exists():
        items.append((f'06-需求分析汇报-{TEAM}.pptx', ppt_path))
    if pdf_path.exists():
        items.append((f'06-需求分析汇报-{TEAM}.pdf', pdf_path))
    for src in sorted((m / 'classroom').glob('*.p*')):
        items.append((f'06-课堂图源-{TEAM}/{src.name}', src))
    items.append((f'06-课堂讲稿-{TEAM}.docx', DOCX / f'06-课堂讲稿-{TEAM}.docx'))
    for no, name in [('07', '修改说明与版本记录表'), ('08', 'AI使用声明'), ('09', '提交材料自查清单')]:
        items.append((f'{no}-{name}-{TEAM}.docx', DOCX / f'{no}-{name}-{TEAM}.docx'))
    return items


def readme(ppt_included):
    lines = [
        f'# {TEAM} 需求分析成果（作业3）',
        '',
        f'{VERSION_LABEL}。课堂汇报幻灯片保留 {SLIDES_VERSION} 兼容归档（PPTX 与 PDF）；第1组使用 GPT，第2组使用 DeepSeek。',
        '',
        '- 01 需求分析报告：业务对象清单、四个类图视图、三张时序图及说明、一致性对照、AI使用说明',
        '- 02 核心业务类图：四个视图和总图，PlantUML源文件（.puml）与导出图（.png）成对提供',
        '- 03—05 三张关键流程时序图：源文件与导出图',
        '- 06 课堂汇报幻灯片（PPTX与PDF）、讲稿和课堂简化图源' + ('' if ppt_included else '（幻灯片PPTX待导出后补入）'),
        '- 07 修改说明与版本记录表（附录C格式）　08 AI使用声明　09 提交材料自查清单（附录D格式）',
        '',
        '建模工具为 PlantUML；.puml 为可编辑源文件。全栈实现与自动化测试已完成，正式终验与人工签核状态以基线验收清单为准。',
    ]
    return '\n'.join(lines) + '\n'


def check_office(name, data):
    with zipfile.ZipFile(io.BytesIO(data)) as zf:
        assert zf.testzip() is None, name
        assert '[Content_Types].xml' in zf.namelist(), name
        for member in zf.namelist():
            if member.endswith(('.xml', '.rels')):
                ET.fromstring(zf.read(member))


def main():
    if '--skip-render' not in sys.argv:
        render_word()
    ppt_path, pdf_path = find_slides()
    items = entries(ppt_path, pdf_path)
    missing = [str(p.relative_to(R)) for _, p in items if not p.exists()]
    assert not missing, missing
    ppt_included = ppt_path.exists()
    pdf_included = pdf_path.exists()

    dt = date.fromisoformat(RELEASE_DATE)
    zip_dt = (dt.year, dt.month, dt.day, 0, 0, 0)
    ZIP.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(ZIP, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr(zipfile.ZipInfo(f'00-提交说明-{TEAM}.md', date_time=zip_dt),
                   readme(ppt_included).encode('utf-8'), zipfile.ZIP_DEFLATED)
        for name, p in items:
            z.writestr(zipfile.ZipInfo(name, date_time=zip_dt), p.read_bytes(), zipfile.ZIP_DEFLATED)

    office_checked = 0
    pdf_checked = 0
    with zipfile.ZipFile(ZIP) as z:
        assert z.testzip() is None
        for name, p in items:
            data = z.read(name)
            assert hashlib.sha256(data).hexdigest() == hashlib.sha256(p.read_bytes()).hexdigest(), name
            if name.endswith(('.docx', '.pptx')):
                check_office(name, data)
                office_checked += 1
            elif name.endswith('.pdf'):
                assert data.startswith(b'%PDF-') and len(data) > 100, name
                pdf_checked += 1
        names = z.namelist()

    result = {
        'archive': ZIP.name,
        'date': RELEASE_DATE,
        'version': VERSION_LABEL,
        'baseline_version': BASELINE_VERSION,
        'slides_version': SLIDES_VERSION,
        'files': len(names),
        'office_files_checked': office_checked,
        'pdf_files_checked': pdf_checked,
        'ppt_included': ppt_included,
        'pdf_included': pdf_included,
        'sha256': hashlib.sha256(ZIP.read_bytes()).hexdigest(),
        'bytes': ZIP.stat().st_size,
        'contents': names,
        'status': 'passed' if ppt_included else 'passed_without_ppt',
        'scope': '文件齐全、哈希一致、Office XML与PDF头可读；不代表已上传或课堂评审通过',
    }
    CHECK.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf-8')
    print(json.dumps({k: v for k, v in result.items() if k != 'contents'}, ensure_ascii=False))


if __name__ == '__main__':
    main()
