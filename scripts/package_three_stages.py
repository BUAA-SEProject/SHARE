"""Build and reopen a self-contained, hash-verified three-stage handoff."""
from pathlib import Path
from urllib.parse import unquote
from xml.etree import ElementTree as ET
import hashlib,json,re,zipfile,tempfile
R=Path(__file__).resolve().parents[1];content={}
exclude={'events.jsonl','stderr.log','session.v4.jsonl.zstd','before.zip','cordis.patch.yml'}
def add(p):
 assert p.is_relative_to(R)
 if p.is_file() and p.name not in exclude and not p.name.startswith('~$'):content[p.relative_to(R)]=p.read_bytes()
for folder in ['docs/dev/requirements','docs/dev/design-input','docs/course/deliverables','docs/dev/evidence','docs/dev/evidence/data-source-tests/2026-10-24','docs/course/requirements','docs/dev/evidence/research-sources','docs/dev/records/ai-runs/2026-10-24-design-readiness']:
 for p in (R/folder).rglob('*'):add(p)
for name in ['build_design_contracts.py','complete_design_payloads.py','validate_design_input.py','build_analysis_submission.py','render_three_stage_docs.py','render_rewritten_report.py','render_three_stage_office.ps1','inspect_three_stage_render.py','package_three_stages.py','run_deepseek_review.ps1']:
 add(R/'scripts'/name)
add(R/'scripts/README.md')
def references(path,data):
 if path.suffix!='.md' or path.is_relative_to(Path('docs/dev/evidence/data-source-tests/2026-10-24/tools')):return []
 # AI raw output retains its original text; code examples are not live hyperlinks.
 txt=re.sub(r'```.*?```','',data.decode('utf-8-sig'),flags=re.S);res=[]
 for target in re.findall(r'!?\[[^\]]*\]\((<[^>]+>|[^)\n]+)\)',txt):
  target=unquote(target.strip('<>').split('#')[0])
  if not target or re.match(r'^[a-zA-Z][\w+.-]*:',target):continue
  p=(R/path.parent/target).resolve();assert p.is_relative_to(R),(path,target)
  if p.is_dir():
   continue
  assert p.is_file(),(path,target)
  assert p.name not in exclude,(path,target)
  res.append(p.relative_to(R))
 return res
pending=list(content);seen=set()
while pending:
 p=pending.pop()
 if p in seen:continue
 seen.add(p)
 for ref in references(p,content[p]):
  if ref not in content:add(R/ref);pending.append(ref)
for p in list(content):
 if p.suffix=='.png' and (R/p.with_suffix('.puml')).exists():add(R/p.with_suffix('.puml'))
content[Path('README.md')]='''# SHARE 系统设计前完整材料

2026年10月24日，版本2.0。第1组使用GPT，第2组使用DeepSeek。

先读 docs/dev/requirements/00-材料索引与使用说明.md，再读 docs/dev/design-input/00-设计输入与阅读顺序.md。
系统设计输入的 Markdown 是维护来源，Word/PDF/PPT 快照统一位于 docs/course/deliverables。
contracts包含操作、字段、状态、JSON Schema和待执行验收场景。validation.json仅记录文档结构校验。
双组模型审查及采纳记录位于docs/records/ai-runs/2026-10-24-design-readiness。
来源调查原始记录和工具测试在docs/evidence/data-source-tests/2026-10-24。
课堂PPT和历史AI材料是明确标注的旧版本快照，不替代2.0版设计规则。
系统功能、外部配置、性能和恢复验收仍须实施后执行，团队签核及平台上传未预填完成。
保持目录结构以便相对链接生效。manifest.sha256.json核对每个文件内容。
'''.encode('utf8')
manifest={p.as_posix():hashlib.sha256(v).hexdigest() for p,v in sorted(content.items())}
content[Path('manifest.sha256.json')]=json.dumps(manifest,ensure_ascii=False,indent=2).encode('utf8')
out=R/'dist/01组-自定义名称8-系统设计前完整材料.zip';out.parent.mkdir(exist_ok=True)
with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED) as z:
 for p,b in sorted(content.items()):z.writestr(p.as_posix(),b)
checks={'files':len(content),'hashes':0,'local_links':0,'office_files':0,'model_pairs':0}
with tempfile.TemporaryDirectory(prefix='share-three-stages-') as td:
 with zipfile.ZipFile(out) as z:assert z.testzip() is None;z.extractall(td)
 root=Path(td)
 for p,b in content.items():
  assert (root/p).read_bytes()==b,p;checks['hashes']+=1
  for target in references(p,b):assert (root/target).is_file(),(p,target);checks['local_links']+=1
  if p.suffix in ['.docx','.pptx']:
   with zipfile.ZipFile(root/p) as z:
    assert z.testzip() is None
    for n in z.namelist():
     if n.endswith('.xml'):ET.fromstring(z.read(n))
   checks['office_files']+=1
  if p.suffix=='.puml' and p.parts[1]=='dev' and p.parts[2] in ['design-input','requirements']:
   assert p.with_suffix('.png') in content,p;checks['model_pairs']+=1
 assert not any(p.name in exclude for p in content)
 for name in ['operations','fields','responses','states','acceptance','coverage','payload-schemas']:
  json.loads((root/'docs/dev/design-input/contracts'/f'{name}.json').read_text(encoding='utf8'))
checks.update(status='passed',archive=out.name,sha256=hashlib.sha256(out.read_bytes()).hexdigest(),bytes=out.stat().st_size,scope='packaged file integrity, references, Office XML and model pairs; no application test')
(R/'dist/系统设计前完整材料.validation.json').write_text(json.dumps(checks,ensure_ascii=False,indent=2),encoding='utf8')
print(json.dumps(checks,ensure_ascii=False,indent=2))

