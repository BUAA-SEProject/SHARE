"""Package the architecture assignment as the course-required flat deliverable bundle.

Course requirement (架构设计提交要求 第6页): zip named "组号-团队名-架构设计成果.zip",
files named "序号-文件名-团队名". Item 10 (self-check) stays in the repository only.
Packages 4 architecture model pairs (01/03/04/05 .puml/.png) and 7 DOCX/PPTX/PDF
deliverables (6 DOCX + 1 PPTX with backup PDF) under Architecture 2.0 (Baseline 3.0).
"""
from collections import Counter
from datetime import date
from pathlib import Path
from xml.etree import ElementTree as ET
import hashlib
import io
import json
import re
import zipfile

R = Path(__file__).resolve().parents[2]
ARCH_SRC = R / 'docs/dev/architecture'
D = R / 'docs/course/deliverables/4-architecture'
M = R / 'docs/dev/architecture/models'
SUF = '-01组-自定义名称8'
OUT = R / 'dist/01组-自定义名称8-架构设计成果.zip'
VAL = R / 'dist/架构设计材料.validation.json'

DEFAULT_ARCH_VERSION = 'Architecture 2.0'
DEFAULT_BASELINE_VERSION = 'Baseline 3.0'
DEFAULT_RELEASE_DATE = '2026-12-26'

# 4 architecture model pairs (01, 03, 04, 05) + 7 deliverables (6 DOCX + 1 PPTX/PDF)
ITEMS = [
    (D / 'docx' / f'01-架构调研分析报告{SUF}.docx', f'01-软件架构调研分析报告{SUF}.docx'),
    (M / '01-调研系统架构.png', f'01-调研系统架构{SUF}.png'),
    (M / '01-调研系统架构.puml', f'01-调研系统架构{SUF}.puml'),
    (D / 'docx' / f'02-系统架构设计说明书{SUF}.docx', f'02-系统架构设计说明书{SUF}.docx'),
    (M / '03-逻辑架构图.png', f'03-逻辑架构图{SUF}.png'),
    (M / '03-逻辑架构图.puml', f'03-逻辑架构图{SUF}.puml'),
    (M / '04-部署架构图.png', f'04-部署架构拓扑图{SUF}.png'),
    (M / '04-部署架构图.puml', f'04-部署架构拓扑图{SUF}.puml'),
    (M / '05-运行视图.png', f'05-运行视图{SUF}.png'),
    (M / '05-运行视图.puml', f'05-运行视图{SUF}.puml'),
    (D / 'docx' / f'05-架构决策记录ADR{SUF}.docx', f'05-架构决策记录ADR{SUF}.docx'),
    (D / 'pptx' / f'06-架构设计汇报{SUF}.pptx', f'06-汇报PPT{SUF}.pptx'),
    (D / 'pdf' / f'06-架构设计汇报{SUF}.pdf', f'06-汇报PPT{SUF}.pdf'),
    (D / 'docx' / f'07-迭代过程记录{SUF}.docx', f'07-组内过程记录{SUF}.docx'),
    (D / 'docx' / f'08-修改说明与版本记录{SUF}.docx', f'08-修改说明与版本记录表{SUF}.docx'),
    (D / 'docx' / f'09-AI使用声明{SUF}.docx', f'09-AI使用声明{SUF}.docx'),
]


def detect_version_meta():
    """Read Architecture / Baseline version and release date dynamically from docs."""
    arch_version = DEFAULT_ARCH_VERSION
    baseline_version = DEFAULT_BASELINE_VERSION
    release_date = DEFAULT_RELEASE_DATE

    for candidate in (ARCH_SRC / '02-系统架构设计说明书.md', ARCH_SRC / '00-阅读入口.md'):
        if not candidate.exists():
            continue
        head = '\n'.join(candidate.read_text(encoding='utf8').splitlines()[:30])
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

    dt = date.fromisoformat(release_date)
    return {
        'architecture_version': arch_version,
        'baseline_version': baseline_version,
        'release_date': release_date,
        'label': f'{arch_version}（{baseline_version} / {release_date}）',
        'zip_date_time': (dt.year, dt.month, dt.day, 0, 0, 0),
    }


def load_acceptance_summary():
    """Summarize AC verification status honestly from acceptance.json."""
    acc_path = R / 'docs/dev/design-input/contracts/acceptance.json'
    if not acc_path.exists():
        return 'not_executed', {}
    cases = json.loads(acc_path.read_text(encoding='utf8')).get('cases', [])
    counts = dict(sorted(Counter(c.get('status', 'unknown') for c in cases).items()))
    if not cases or all(status == 'not_executed' for status in counts):
        overall = 'not_executed'
    elif counts.get('not_executed', 0) == 0:
        overall = 'executed'
    else:
        overall = 'partially_executed'
    return overall, {'total': len(cases), 'status_counts': counts}


def build_readme(meta):
    return f"""# 架构设计成果（01组 自定义名称8）

{meta['label']}。按课程架构提交要求第 6 页的 9 项材料平铺命名（含 4 份架构模型对与 7 份 DOCX/PPTX/PDF 交付物；10 号提交自查仅留存仓库不入包）：

| 序号 | 材料 | 文件 |
| --- | --- | --- |
| 01 | 软件架构调研分析报告与调研系统架构图 | 01-软件架构调研分析报告{SUF}.docx、01-调研系统架构{SUF}.png/.puml |
| 02 | 系统架构设计说明书与运行视图 | 02-系统架构设计说明书{SUF}.docx、05-运行视图{SUF}.png/.puml |
| 03 | 逻辑架构图 | 03-逻辑架构图{SUF}.png 与同名 .puml 源文件 |
| 04 | 部署架构拓扑图 | 04-部署架构拓扑图{SUF}.png 与同名 .puml 源文件 |
| 05 | 架构决策记录 ADR（ADR01—ADR13） | 05-架构决策记录ADR{SUF}.docx |
| 06 | 汇报 PPT | 06-汇报PPT{SUF}.pptx（06-汇报PPT{SUF}.pdf 为备用） |
| 07 | 组内过程记录 | 07-组内过程记录{SUF}.docx |
| 08 | 修改说明与版本记录表 | 08-修改说明与版本记录表{SUF}.docx |
| 09 | AI 使用声明 | 09-AI使用声明{SUF}.docx |

部署图不绑定特定云厂商、架构图使用 PlantUML，均已经教师同意。代码库已完成 Workspace 自动化测试、全量迁移与生产冒烟验证；百万级 30 分钟 CR02 稳态终验与人工最终签核状态以验收基线记录为准。
"""


def check_office(name, data):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        assert z.testzip() is None, name
        for n in z.namelist():
            if n.endswith(('.xml', '.rels')):
                ET.fromstring(z.read(n))


def check_pdf(name, data):
    assert data.startswith(b'%PDF-') and len(data) > 100, f'Invalid PDF: {name}'


def main():
    meta = detect_version_meta()
    readme_text = build_readme(meta)
    files = {f'00-提交说明{SUF}.md': readme_text.encode('utf8')}
    for src, name in ITEMS:
        assert src.is_file(), f'Missing source file: {src}'
        files[name] = src.read_bytes()

    OUT.parent.mkdir(parents=True, exist_ok=True)
    zip_dt = meta['zip_date_time']
    with zipfile.ZipFile(OUT, 'w', zipfile.ZIP_DEFLATED) as z:
        for name in sorted(files):
            z.writestr(zipfile.ZipInfo(name, date_time=zip_dt), files[name], zipfile.ZIP_DEFLATED)

    office = 0
    pdfs = 0
    with zipfile.ZipFile(OUT) as z:
        assert z.testzip() is None, f'Corrupt archive: {OUT}'
        assert sorted(z.namelist()) == sorted(files)
        for name in z.namelist():
            data = z.read(name)
            assert hashlib.sha256(data).digest() == hashlib.sha256(files[name]).digest(), name
            if name.endswith(('.docx', '.pptx')):
                check_office(name, data)
                office += 1
            elif name.endswith('.pdf'):
                check_pdf(name, data)
                pdfs += 1

    puml = sorted(n for n in files if n.endswith('.puml'))
    assert len(puml) == 4, f'Expected 4 model pairs, found {len(puml)}: {puml}'
    for name in puml:
        assert name[:-5] + '.png' in files, f'Missing PNG pair for {name}'
        assert '@enduml' in files[name].decode('utf8'), f'Incomplete PlantUML: {name}'
    assert office == 7, f'Expected 7 Office files (6 DOCX + 1 PPTX), found {office}'
    assert pdfs == 1, f'Expected 1 backup PDF (06-汇报PPT), found {pdfs}'

    system_acceptance, acceptance_summary = load_acceptance_summary()
    result = {
        'date': meta['release_date'],
        'version': meta['label'],
        'architecture_version': meta['architecture_version'],
        'baseline_version': meta['baseline_version'],
        'status': 'passed',
        'package': OUT.name,
        'bytes': OUT.stat().st_size,
        'sha256': hashlib.sha256(OUT.read_bytes()).hexdigest(),
        'file_count': len(files),
        'files': sorted(files),
        'office_files_checked': office,
        'pdf_files_checked': pdfs,
        'model_pairs': len(puml),
        'model_pair_names': [n[:-5] for n in puml],
        'scope': (
            'nine course items (4 architecture model pairs 01/03/04/05 + '
            '7 DOCX/PPTX deliverables with PPTX backup PDF), flat naming, '
            'byte SHA-256 comparison, Office XML parse, PDF header check, model source/PNG pairs'
        ),
        'acceptance_summary': acceptance_summary,
        'system_acceptance': system_acceptance,
    }
    VAL.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf8')
    print(f"{OUT.name}: {len(files)} files ({meta['label']})")


if __name__ == '__main__':
    main()
