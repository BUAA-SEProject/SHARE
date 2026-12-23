"""作业3（需求分析）提交包：重新生成 Word，再按课程命名打包并校验。

用法：python scripts/build_analysis_submission.py
需要 python-docx 和 Pillow。课堂幻灯片（2.3课堂版）在幻灯片页面维护，导出 PPTX 和 PDF 后保存为
docs/course/deliverables/3-analysis/06-需求分析汇报-01组-自定义名称8-2.3课堂版.pptx（PDF 同名）
再运行本脚本；缺少该文件时照常打包，但校验结果标记 ppt_included=false。
"""
from pathlib import Path
import hashlib, json, runpy, zipfile, sys

R = Path(__file__).resolve().parents[1]
A = R / 'docs/dev/requirements/3-analysis'
DOCX = R / 'docs/course/deliverables/3-analysis'
PPT = R / 'docs/course/deliverables/3-analysis/06-需求分析汇报-01组-自定义名称8-2.3课堂版.pptx'
TEAM = '01组-自定义名称8'
ZIP = R / 'dist' / f'{TEAM}-需求分析成果.zip'
CHECK = R / 'dist' / '需求分析成果.validation.json'


def render_word():
    src = (R / 'scripts/render_three_stage_docs.py').read_text(encoding='utf-8').split('manifest=[]')[0]
    g = {'__file__': str(R / 'scripts/render_three_stage_docs.py')}
    exec(src, g)
    for name in ['07-修改说明与版本记录表', '08-AI使用声明', '09-提交材料自查清单', '06-课堂讲稿']:
        d = g['document']()
        d.sections[0].footer.paragraphs[0].runs[0].text = 'SHARE · 作业3需求分析 · 课堂材料2.3版  |  '
        g['add'](d, A / f'{name}.md')
        d.save(DOCX / f'{name}-{TEAM}.docx')
    report = DOCX / f'01-需求分析报告-{TEAM}.docx'
    if '--skip-report' not in sys.argv or not report.exists():
        runpy.run_path(str(R / 'scripts/render_rewritten_report.py'), run_name='__main__')


def entries():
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
    if PPT.exists():
        items.append((f'06-需求分析汇报-{TEAM}.pptx', PPT))
    pdf = PPT.with_suffix('.pdf')
    if pdf.exists():
        items.append((f'06-需求分析汇报-{TEAM}.pdf', pdf))
    for src in sorted((m / 'classroom').glob('*.p*')):
        items.append((f'06-课堂图源-{TEAM}/{src.name}', src))
    items.append((f'06-课堂讲稿-{TEAM}.docx', DOCX / f'06-课堂讲稿-{TEAM}.docx'))
    for no, name in [('07', '修改说明与版本记录表'), ('08', 'AI使用声明'), ('09', '提交材料自查清单')]:
        items.append((f'{no}-{name}-{TEAM}.docx', DOCX / f'{no}-{name}-{TEAM}.docx'))
    return items


def readme(ppt):
    lines = [f'# {TEAM} 需求分析成果（作业3）', '', '课堂版2.3，2026年10月27日。报告和完整模型为2.1版。第1组使用GPT，第2组使用DeepSeek。', '',
             '- 01 需求分析报告：业务对象清单、四个类图视图、三张时序图及说明、一致性对照、AI使用说明',
             '- 02 核心业务类图：四个视图和总图，PlantUML源文件（.puml）与导出图（.png）成对提供',
             '- 03—05 三张关键流程时序图：源文件与导出图',
             '- 06 课堂汇报幻灯片（PPTX与PDF）、讲稿和课堂简化图源' + ('' if ppt else '（幻灯片PPTX待导出后补入）'),
             '- 07 修改说明与版本记录表（附录C格式）　08 AI使用声明　09 提交材料自查清单（附录D格式）', '',
             '建模工具为PlantUML；.puml为可编辑源文件。系统尚未实现，验收场景均未执行。课堂意见待10月28日后追加到07。']
    return '\n'.join(lines) + '\n'


def main():
    if '--skip-render' not in sys.argv:
        render_word()
    items = entries()
    missing = [str(p.relative_to(R)) for _, p in items if not p.exists()]
    assert not missing, missing
    ppt = PPT.exists()
    ZIP.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(ZIP, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr(f'00-提交说明-{TEAM}.md', readme(ppt))
        for name, p in items:
            z.write(p, name)
    with zipfile.ZipFile(ZIP) as z:
        assert z.testzip() is None
        for name, p in items:
            assert hashlib.sha256(z.read(name)).hexdigest() == hashlib.sha256(p.read_bytes()).hexdigest(), name
            if name.endswith(('.docx', '.pptx')):
                import io
                assert '[Content_Types].xml' in zipfile.ZipFile(io.BytesIO(z.read(name))).namelist(), name
        names = z.namelist()
    result = {'archive': ZIP.name, 'version': '2.3课堂版', 'files': len(names), 'ppt_included': ppt,
              'sha256': hashlib.sha256(ZIP.read_bytes()).hexdigest(), 'bytes': ZIP.stat().st_size,
              'contents': names, 'status': 'passed' if ppt else 'passed_without_ppt',
              'scope': '文件齐全、哈希一致、Office结构可读；不代表已上传或课堂评审通过'}
    CHECK.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf-8')
    print(json.dumps({k: v for k, v in result.items() if k != 'contents'}, ensure_ascii=False))


if __name__ == '__main__':
    main()
