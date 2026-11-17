"""Build two self-contained coursework ZIPs and verify their extracted contents.

Run from any directory: python scripts/archive/package_materials.py
Uses only the standard library. Writes generated packages under dist/.
"""
from pathlib import Path
from urllib.parse import unquote
from xml.etree import ElementTree as ET
from tempfile import TemporaryDirectory
import hashlib
import json
import re
import shutil
import zipfile

ROOT = Path(__file__).resolve().parents[2]
DIST = ROOT / 'dist'
BASE = Path('docs/submission-materials')
DELIVERABLES = Path('docs/deliverables')
DOCX = DELIVERABLES / 'docx'
PPT = DELIVERABLES / 'pptx/slides/01-需求调研与建模汇报-01组-自定义名称8-课堂评审修订版.pptx'
OLD_PPT = DELIVERABLES / 'pptx/slides/01-需求调研与建模汇报-01组-自定义名称8.pptx'
SUFFIX = '-01组-自定义名称8'
RELS = '{http://schemas.openxmlformats.org/package/2006/relationships}Relationship'

def digest(data): return hashlib.sha256(data).hexdigest()
def local_ref(origin, target):
    target=unquote(target.strip('<>').split('#',1)[0])
    if not target or re.match(r'^[A-Za-z][\w+.-]*://',target) or target.startswith('mailto:'):
        return None
    if re.match(r'^(?:[A-Za-z]:[\\/]|[/\\])',target):
        raise ValueError(f'Absolute local reference in {origin}')
    full=(ROOT/origin.parent/target).resolve()
    if not full.is_relative_to(ROOT):
        raise ValueError(f'Reference leaves project: {origin} -> {target}')
    return full.relative_to(ROOT)

def md_refs(origin, data):
    text=data.decode('utf-8-sig')
    refs=[]
    for m in re.finditer(r'!?\[[^\]]*\]\((<[^>]+>|[^)\n]+)\)',text):
        p=local_ref(origin,m.group(1))
        if p: refs.append(p)
    return refs

def office_refs(origin, data):
    from io import BytesIO
    refs=[]
    with zipfile.ZipFile(BytesIO(data)) as z:
        assert z.testzip() is None,origin
        for n in z.namelist():
            if n.endswith('.rels'):
                for el in ET.fromstring(z.read(n)).findall(RELS):
                    if el.get('Type','').endswith('/hyperlink') and el.get('TargetMode')=='External':
                        q=local_ref(origin,el.get('Target',''))
                        if q:refs.append(q)
            if origin.suffix=='.pptx' and re.fullmatch(r'ppt/notesSlides/notesSlide\d+\.xml',n):
                texts=''.join(ET.fromstring(z.read(n)).itertext())
                for target in re.findall(r'\.\./[^，；。\n]*?\.(?:md|json|docx|png|puml)',texts):
                    q=local_ref(origin,target)
                    if q:refs.append(q)
    return refs

def selected_content(main_folder):
    content={}
    for folder in [BASE,Path('docs/course'),Path('docs/evidence/research-sources'),Path('docs/records/ai-runs/2026-10-19-classroom-iteration')]:
        for p in (ROOT/folder).rglob('*'):
            if not p.is_file() or p.name.startswith('~$'):continue
            rel=p.relative_to(ROOT)
            if rel==OLD_PPT:continue
            if p.suffix=='.docx' and p.is_relative_to(DOCX) and p.parent.name in ('requirements-research','requirements-modeling') and p.parent.name!=main_folder:
                continue
            content[rel]=p.read_bytes()
    for folder in [DOCX/main_folder,DOCX/'shared']:
        for p in (ROOT/folder).glob('*.docx'):
            content[p.relative_to(ROOT)] = p.read_bytes()
    assert PPT.is_file(), PPT
    content[PPT] = (ROOT/PPT).read_bytes()
    for rel in [Path('.dsh/review.patch.yml'),Path('docs/records/reviews/2026-10-19-提交前准备完成记录.md'),Path('docs/records/reviews/2026-10-19-终稿文件验证.json')]:
        assert (ROOT/rel).is_file(),rel
        content[rel]=(ROOT/rel).read_bytes()
    index=BASE/'00-材料索引与使用说明.md'
    text=content[index].decode('utf-8')
    text=text.replace('当前共11份正式Word、六套模型和一份15页PPT。','完整工作区基线共11份正式Word；本包以本次作业及通用Word为主，另一作业的相关内容提供Markdown源稿。六套模型和当前15页PPT均在包内。')
    # Index links to the other assignment resolve to its retained editable source.
    def link_target(m):
        label,target=m.group(1),m.group(2)
        rel=local_ref(index,target)
        if rel and rel not in content and rel.suffix=='.docx':
            source=rel.with_name(rel.stem.removesuffix(SUFFIX)+'.md')
            if source in content:
                target=target.removesuffix('.docx').removesuffix(SUFFIX)+'.md'
                label+='（支撑源稿）'
        return f'[{label}]({target})'
    text=re.sub(r'\[([^\]]+)\]\(([^)]+)\)',link_target,text)
    assignment='作业1 需求调研' if main_folder=='requirements-research' else '作业2 需求建模'
    text=text.replace('# 学术成果分享平台提交材料索引','# '+assignment+'提交材料索引',1)
    content[index]=text.encode('utf-8')
    # Include any remaining linked dependency. Never pull machine configs or old PPT.
    scanned=set()
    while True:
        pending=[p for p in content if p not in scanned]
        if not pending:break
        for p in pending:
            scanned.add(p)
            refs=md_refs(p,content[p]) if p.suffix=='.md' else []
            if p.suffix in ('.docx','.pptx') and p.is_relative_to(BASE):
                refs+=office_refs(p,content[p])
            for q in refs:
                if q not in content:
                    if (ROOT/q).is_dir():
                        continue
                    assert q != OLD_PPT and (q.is_relative_to('docs') or q==Path('.dsh/review.patch.yml')),q
                    assert (ROOT/q).is_file(),(p,q)
                    content[q]=(ROOT/q).read_bytes()
    return content

def check_tree(path):
    local_links=0; office=0
    for p in path.rglob('*'):
        if not p.is_file():continue
        rel=p.relative_to(path);data=p.read_bytes()
        if p.suffix=='.md':
            for ref in md_refs(rel,data):
                if (path/ref).is_dir():
                    continue
                if not (path/ref).exists() and ref.name in ('docx','pdf','pptx'):
                    continue
                assert (path/ref).is_file(),(rel,ref)
                local_links+=1
        if p.suffix in ('.docx','.pptx'):
            from io import BytesIO
            with zipfile.ZipFile(BytesIO(data)) as z:assert z.testzip() is None,rel
            office+=1
            if rel.is_relative_to(BASE):
                for ref in office_refs(rel,data):
                    assert (path/ref).is_file(),(rel,ref)
                    local_links+=1
    return {'relative_references_checked':local_links,'office_packages_checked':office}

def package(main_folder,label):
    content=selected_content(main_folder)
    primary=sorted(p for p in content if p.parent==DOCX/main_folder and p.suffix=='.docx')
    common=sorted(p for p in content if p.parent==DOCX/'shared' and p.suffix=='.docx')
    readme=f'# {label}提交说明\n\n01组 自定义名称8，谭火彬班；终稿版本1.6，2026年10月19日。请完整解压本包后阅读。\n\n## 本次作业主文档\n\n'
    readme+='\n'.join(f'- [{p.stem}]({p.as_posix()})' for p in primary)
    readme+='\n\n## 通用材料\n\n'+'\n'.join(f'- [{p.stem}]({p.as_posix()})' for p in common)
    readme+=f'\n\n[当前15页综合PPT]({PPT.as_posix()}) · [材料索引]({(BASE/"00-材料索引与使用说明.md").as_posix()})\n'
    readme+='\n两包共用综合PPT；作业1重点第2—6页，作业2重点第7—12页，第13页为共同AI迭代说明。相关源稿和六套模型随包保留，便于追踪，不混入旧PPT。\n'
    readme+='\n本包只记录材料准备和文件检查，不代填成员签名、访谈答卷、压测结果或他组互评。外部上传仍由团队指定的一名同学执行，按教师最新渠道分别提交作业1和作业2，保留成功回执。\n'
    readme+='\n本包校验信息见[文件清单](文件清单.json)和[校验结果](校验结果.json)。外部来源报告位于docs/evidence/docx/research-sources，仅作为来源证据，不计入本团队撰写的正式Word数量。\n'
    content[Path('00-提交说明-01组-自定义名称8.md')]=readme.encode('utf-8')
    with TemporaryDirectory(prefix='.share-package-',dir=DIST) as temp:
        stage=Path(temp).resolve();assert stage.parent==DIST.resolve()
        for rel,data in content.items():
            p=stage/rel;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(data)
        (stage/'校验结果.json').write_text('{}\n',encoding='utf-8')
        (stage/'文件清单.json').write_text('{}\n',encoding='utf-8')
        checks=check_tree(stage)
        checks.update({'version':'1.6','status':'passed','scope':'本地材料与引用检查，非系统功能验收或外部上传','assignment':label,'primary_word_count':len(primary),'common_word_count':len(common),'ppt_count':sum(p.suffix=='.pptx' for p in content),'models':sum(p.suffix=='.puml' for p in content)})
        assert checks['ppt_count']==1 and checks['models']>=6
        result=json.dumps(checks,ensure_ascii=False,indent=2).encode('utf-8')+b'\n'
        (stage/'校验结果.json').write_bytes(result);content[Path('校验结果.json')]=result
        manifest=[{'path':p.as_posix(),'bytes':len(data),'sha256':digest(data)} for p,data in sorted(content.items())]
        (stage/'文件清单.json').write_text(json.dumps({'version':'1.6','hash':'SHA-256','excludes_self':True,'files':manifest},ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
        target=DIST/f'01组-自定义名称8-{label}成果.zip'
        with zipfile.ZipFile(target,'w',zipfile.ZIP_DEFLATED,compresslevel=9) as z:
            for p in sorted(stage.rglob('*')):
                if p.is_file():z.write(p,p.relative_to(stage).as_posix())
        with TemporaryDirectory(prefix='.share-extract-',dir=DIST) as extracted:
            tree=Path(extracted).resolve();assert tree.parent==DIST.resolve()
            with zipfile.ZipFile(target) as z:
                assert z.testzip() is None
                for info in z.infolist():
                    assert not info.is_dir()
                    assert (tree/info.filename).resolve().is_relative_to(tree)
                z.extractall(tree)
            for entry in manifest:
                q=tree/entry['path'];assert q.stat().st_size==entry['bytes'] and digest(q.read_bytes())==entry['sha256']
            assert len([p for p in tree.rglob('*') if p.is_file()])==len(manifest)+1
            assert check_tree(tree)=={k:checks[k] for k in ['relative_references_checked','office_packages_checked']}
        return {'file':target.name,'bytes':target.stat().st_size,'sha256':digest(target.read_bytes()),'files':len(manifest)+1,'extracted_and_hash_verified':True,**checks}

def main():
    DIST.mkdir(exist_ok=True)
    result=[package('requirements-research','需求调研'),package('requirements-modeling','需求建模')]
    (DIST/'提交包校验.json').write_text(json.dumps({'version':'1.6','packages':result},ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    note='''# 提交操作说明

终稿版本1.6，2026年10月19日。以下两个ZIP已分别构建、解压并核对文件哈希和相对引用：

- [作业1 需求调研成果](01组-自定义名称8-需求调研成果.zip)
- [作业2 需求建模成果](01组-自定义名称8-需求建模成果.zip)
- [校验记录](提交包校验.json)

由团队负责人统筹一名所在班同学，将两个ZIP分别上传到教师指定的作业1、作业2目录。不要把工作区旧PPT或临时文件一起上传；提交后查看接收状态并保存回执。当前课程文件建议10月20日24:00，实际渠道和时限以教师最新通知为准。

人工审查相关记录按双组协作和提交者授权边界如实记录，附录C和D已经随包。两包共享同一份当前综合PPT，解压后通过根目录提交说明进入本次作业的主文档。

他组互评按平台实际分配的对象完成，记录评价团队、评分人、实际日期；按成果完整性40分、调研建模质量40分、展示问答20分评分，附1—2条带具体位置和建议的意见。本地没有他组材料或既有评分，不代造互评结果。此项按教师通知在平台完成，不影响两个本地包已经备齐。

本次未执行外部上传。ZIP准备与校验不等于平台已经接收，也不等于百万数据、接口联调、性能或覆盖率验收已经完成。
'''
    (DIST/'提交操作说明.md').write_text(note,encoding='utf-8')
    print(json.dumps(result,ensure_ascii=False,indent=2))

if __name__=='__main__':main()
