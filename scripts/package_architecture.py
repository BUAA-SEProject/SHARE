"""Package the architecture assignment as the nine flat items required by the course.

Course requirement (架构设计提交要求 第6页): zip named "组号-团队名-架构设计成果.zip",
files named "序号-文件名-团队名". Item 10 (self-check) stays in the repository only.
"""
from pathlib import Path
from datetime import date
import hashlib, io, json, zipfile
from xml.etree import ElementTree as ET

R = Path(__file__).resolve().parents[1]
D = R / 'docs/course/deliverables/4-architecture'
M = R / 'docs/dev/architecture/models'
SUF = '-01组-自定义名称8'
OUT = R / 'dist/01组-自定义名称8-架构设计成果.zip'

ITEMS = [
    (D / 'docx' / f'01-架构调研分析报告{SUF}.docx', f'01-软件架构调研分析报告{SUF}.docx'),
    (D / 'docx' / f'02-系统架构设计说明书{SUF}.docx', f'02-系统架构设计说明书{SUF}.docx'),
    (M / '03-逻辑架构图.png', f'03-逻辑架构图{SUF}.png'),
    (M / '03-逻辑架构图.puml', f'03-逻辑架构图{SUF}.puml'),
    (M / '04-部署架构图.png', f'04-部署架构拓扑图{SUF}.png'),
    (M / '04-部署架构图.puml', f'04-部署架构拓扑图{SUF}.puml'),
    (D / 'docx' / f'05-架构决策记录ADR{SUF}.docx', f'05-架构决策记录ADR{SUF}.docx'),
    (D / 'pptx' / f'06-架构设计汇报{SUF}.pptx', f'06-汇报PPT{SUF}.pptx'),
    (D / 'pdf' / f'06-架构设计汇报{SUF}.pdf', f'06-汇报PPT{SUF}.pdf'),
    (D / 'docx' / f'07-迭代过程记录{SUF}.docx', f'07-组内过程记录{SUF}.docx'),
    (D / 'docx' / f'08-修改说明与版本记录{SUF}.docx', f'08-修改说明与版本记录表{SUF}.docx'),
    (D / 'docx' / f'09-AI使用声明{SUF}.docx', f'09-AI使用声明{SUF}.docx'),
]

README = f"""# 架构设计成果（01组 自定义名称8）

版本1.3，{date.today().isoformat()}。按课程架构提交要求第6页的9项材料平铺命名：

| 序号 | 材料 | 文件 |
| --- | --- | --- |
| 01 | 软件架构调研分析报告 | 01-软件架构调研分析报告{SUF}.docx |
| 02 | 系统架构设计说明书 | 02-系统架构设计说明书{SUF}.docx |
| 03 | 逻辑架构图 | 03-逻辑架构图{SUF}.png 与同名 .puml 源文件 |
| 04 | 部署架构拓扑图 | 04-部署架构拓扑图{SUF}.png 与同名 .puml 源文件 |
| 05 | 架构决策记录 ADR | 05-架构决策记录ADR{SUF}.docx |
| 06 | 汇报 PPT | 06-汇报PPT{SUF}.pptx（PDF 为备用） |
| 07 | 组内过程记录 | 07-组内过程记录{SUF}.docx |
| 08 | 修改说明与版本记录表 | 08-修改说明与版本记录表{SUF}.docx |
| 09 | AI 使用声明 | 09-AI使用声明{SUF}.docx |

部署图不绑定特定云厂商、架构图使用 PlantUML，均已经教师同意。系统验收状态为 not_executed。
"""


def check_office(name, data):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        assert z.testzip() is None, name
        for n in z.namelist():
            if n.endswith(('.xml', '.rels')):
                ET.fromstring(z.read(n))


def main():
    files = {'00-提交说明' + SUF + '.md': README.encode('utf8')}
    for src, name in ITEMS:
        assert src.is_file(), src
        files[name] = src.read_bytes()
    OUT.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(OUT, 'w', zipfile.ZIP_DEFLATED) as z:
        for name, data in files.items():
            z.writestr(zipfile.ZipInfo(name, date_time=(2026, 11, 17, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)
    office = 0
    with zipfile.ZipFile(OUT) as z:
        assert sorted(z.namelist()) == sorted(files)
        for name in z.namelist():
            data = z.read(name)
            assert hashlib.sha256(data).digest() == hashlib.sha256(files[name]).digest(), name
            if name.endswith(('.docx', '.pptx')):
                check_office(name, data); office += 1
    puml = [n for n in files if n.endswith('.puml')]
    assert all(n[:-5] + '.png' in files for n in puml)
    result = {'date': date.today().isoformat(), 'version': 'architecture 1.3', 'status': 'passed',
              'package': OUT.name, 'sha256': hashlib.sha256(OUT.read_bytes()).hexdigest(),
              'files': sorted(files), 'office_files_checked': office, 'model_pairs': len(puml),
              'scope': 'nine course items, flat naming, byte comparison, Office XML parse, model source/PNG pairs',
              'system_acceptance': 'not_executed'}
    (R / 'dist/架构设计材料.validation.json').write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf8')
    print(f'{OUT.name}: {len(files)} files')


if __name__ == '__main__':
    main()
