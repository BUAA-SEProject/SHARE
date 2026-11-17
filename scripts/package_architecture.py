"""Package architecture deliverables and their selected reference baseline."""
from pathlib import Path
from urllib.parse import unquote
import re,json,zipfile,hashlib,io
from xml.etree import ElementTree as ET

R=Path(__file__).resolve().parents[1]
B=R/'docs/dev/architecture'
LINK=re.compile(r'(!?)\[([^\]]*)\]\((<[^>]+>|[^)\n]+)\)')

def refs(p,text):
    for m in LINK.finditer(re.sub(r'```.*?```','',text,flags=re.S)):
        target=unquote(m[3].strip('<>').split('#')[0])
        if target and not re.match(r'^[a-zA-Z][\w+.-]*:',target):yield m,(p.parent/target).resolve()

def main():
    content={}
    folders=['docs/dev/architecture','docs/dev/design-input','docs/course/requirements',
             'docs/course/deliverables/4-architecture/docx','docs/course/deliverables/4-architecture/pptx','docs/course/deliverables/4-architecture/pdf']
    for folder in folders:
        for p in (R/folder).rglob('*'):
            if p.is_file():content[p.relative_to(R).as_posix()]=p.read_bytes()
    for name in ['01-SRS.md','02-SPEC.md','04-认领认证接口与规模验收.md']:
        p=R/'docs/dev/requirements/2-modeling'/name;content[p.relative_to(R).as_posix()]=p.read_bytes()
    for p in (R/'docs/course/requirements/pdf').glob('*.pdf'):content[p.relative_to(R).as_posix()]=p.read_bytes()
    # The package is an architecture snapshot; references to historical project
    # records remain readable path labels without dangling hyperlinks.
    outside=[]
    for name,data in list(content.items()):
        if not name.endswith('.md'):continue
        p=R/name;text=data.decode('utf-8-sig')
        def replace(m):
            target=unquote(m[3].strip('<>').split('#')[0])
            if not target or re.match(r'^[a-zA-Z][\w+.-]*:',target):return m[0]
            resolved=(p.parent/target).resolve()
            key=resolved.relative_to(R).as_posix() if resolved.is_relative_to(R) else ''
            if key in content:return m[0]
            outside.append({'source':name,'reference':key or target})
            return m[2]+'（项目归档：'+(key or target)+'）'
        content[name]=LINK.sub(replace,text).encode('utf8')
    content['README.md']='''# SHARE 架构设计课前材料

2026年11月17日，版本1.2。第1组使用GPT，第2组使用DeepSeek。

先读 [架构入口](docs/dev/architecture/00-阅读入口.md)。Word、PPT、PDF按格式保存在docs/course/deliverables/4-architecture中，Markdown与PlantUML为维护来源。

本包含架构成果、课程资料与设计输入。指向历史项目记录的引用在包内显示归档路径，完整链接保留在工作区。referenced-project-records.json列出包外记录。原始模型回答保存在项目docs/dev/records/ai-runs中，不作为提交报告正文。

团队签核、课堂反馈、互评及平台提交待完成。系统验收为not_executed。课程原文的工具条款与当前执行口径分别保存。
'''.encode('utf8')
    content['referenced-project-records.json']=json.dumps(outside,ensure_ascii=False,indent=2).encode('utf8')
    manifest={name:hashlib.sha256(data).hexdigest() for name,data in content.items()}
    content['manifest.sha256.json']=json.dumps(manifest,ensure_ascii=False,indent=2).encode('utf8')
    output=R/'dist/01组-自定义名称8-架构设计成果.zip'
    with zipfile.ZipFile(output,'w',zipfile.ZIP_DEFLATED) as z:
        for name,data in sorted(content.items()):z.writestr(name,data)
    checks={'files':len(content),'links':0,'office':0,'model_pairs':0,'verified_bytes':0}
    with zipfile.ZipFile(output) as z:
        assert z.testzip() is None
        for name,data in content.items():
            assert z.read(name)==data;checks['verified_bytes']+=1
            if name.endswith('.md'):
                for _,target in refs(R/name,data.decode('utf8')):
                    assert target.relative_to(R).as_posix() in content,(name,target);checks['links']+=1
            if name.endswith(('.docx','.pptx')):
                with zipfile.ZipFile(io.BytesIO(data)) as office:
                    assert office.testzip() is None
                    for part in office.namelist():
                        if part.endswith(('.xml','.rels')):ET.fromstring(office.read(part))
                checks['office']+=1
            if name.endswith('.puml'):
                assert name[:-5]+'.png' in content,name;checks['model_pairs']+=1
    result={'date':__import__('datetime').date.today().isoformat(),'version':'architecture 1.2','status':'passed','checks':checks,'scope':'architecture package, included references, Office XML, model pairs, relative links and byte comparison','outside_references':len(outside),'system_acceptance':'not_executed'}
    (R/'dist/架构设计材料.validation.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf8')
    print(json.dumps(result,ensure_ascii=False))

if __name__=='__main__':main()
