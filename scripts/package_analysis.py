"""Package assignment 3 and verify extracted content and relative links."""
from pathlib import Path
import hashlib,json,re,zipfile,tempfile,sys
from urllib.parse import unquote
from xml.etree import ElementTree as ET
R=Path(__file__).resolve().parents[1]
B=Path('docs/submission-materials/requirements-analysis')
A=Path('docs/ai-runs/2026-10-23-requirements-analysis')
def refs(path,data):
 if path.suffix!='.md':return []
 if path.is_relative_to(Path('docs/data-source-tests/2026-10-24/tools')):
  return []  # Upstream README snapshots resolve links against their GitHub repos.
 out=[]
 # Ignore code fences: raw model output is evidence, not hyperlink instructions.
 text=re.sub(r'```.*?```','',data.decode('utf-8-sig'),flags=re.S)
 for m in re.finditer(r'!?\[[^\]]*\]\((<[^>]+>|[^)\n]+)\)',text):
  target=unquote(m[1].strip('<>').split('#')[0])
  if not target or re.match(r'^[a-zA-Z][\w+.-]*:',target):continue
  p=(R/path.parent/target).resolve()
  if not p.is_relative_to(R):raise ValueError((path,target))
  out.append(p.relative_to(R))
 return out
content={}
for p in (R/B).rglob('*'):
 if p.is_file() and not p.name.startswith('~$'):content[p.relative_to(R)]=p.read_bytes()
source_evidence=R/'docs/data-source-tests/2026-10-24'
if source_evidence.exists():
 for p in source_evidence.rglob('*'):
  if p.is_file():content[p.relative_to(R)]=p.read_bytes()
for n in ['common-prompt.txt','course-requirements.txt','input-manifest.json','additional-input-manifest.json','comparison-decisions.md','README.md','gpt/answer.md','gpt/run.json','deepseek/answer.md','deepseek/run.json','deepseek/prompt.txt']:
 p=A/n;content[p]=(R/p).read_bytes()
for n in ['deepseek/prompt.txt','deepseek/answer.md','deepseek/run.json','adoption.md']:
 p=Path('docs/ai-runs/2026-10-23-report-rewrite')/n
 content[p]=(R/p).read_bytes()
for p in (R/'docs/course-references').glob('*需求分析*.pdf'):content[p.relative_to(R)]=p.read_bytes()
for folder in ['requirements-modeling','requirements-research']:
 for p in (R/'docs/submission-materials'/folder).glob('*.md'):content[p.relative_to(R)]=p.read_bytes()
pending=list(content);seen=set()
while pending:
 p=pending.pop()
 if p in seen:continue
 seen.add(p)
 for ref in refs(p,content[p]):
  if ref not in content:
   assert (R/ref).is_file(),(p,ref)
   assert ref.parts[0]=='docs' or ref==Path('.dsh/review.patch.yml'),ref
   content[ref]=(R/ref).read_bytes();pending.append(ref)
# Include editable historical model sources when corresponding PNGs are linked.
for p in list(content):
 if p.suffix=='.png' and (R/p.with_suffix('.puml')).exists():content[p.with_suffix('.puml')]=(R/p.with_suffix('.puml')).read_bytes()
intro='''# SHARE 作业3需求分析成果

01组 自定义名称8｜需求分析报告于2026年10月24日重写，其余材料保留课前版

从 docs/submission-materials/requirements-analysis/00-阅读入口.md 开始。
该目录包括4份正式Word、1份10页PPT、Markdown源稿、完整模型源与PNG、讲稿和自查清单。
第1组使用GPT，第2组使用DeepSeek；两组原稿、真实调用元数据与取舍记录在docs/ai-runs/2026-10-23-requirements-analysis。
docs下其他目录为有版本依据的支撑材料，不改变10月19日原始历史。保留目录结构以使引用可用。
团队人工确认、课堂评审、课后迭代、平台上传与系统实测仍待开展，不冒充终稿全项通过。
'''
content[Path('README.md')]=intro.encode('utf-8')
manifest={p.as_posix():hashlib.sha256(d).hexdigest() for p,d in sorted(content.items())}
content[Path('manifest.sha256.json')]=json.dumps(manifest,ensure_ascii=False,indent=2).encode('utf-8')
out=R/'dist/01组-自定义名称8-需求分析成果.zip';out.parent.mkdir(exist_ok=True)
with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED) as z:
 for p,d in content.items():z.writestr(p.as_posix(),d)
checks={'archive':out.name,'files':len(content),'hashes':0,'localLinks':0,'officeFiles':0,'umlSources':0,'status':'passed','scope':'artifact structure and content only; no system functional test'}
with tempfile.TemporaryDirectory(prefix='share-analysis-') as t:
 with zipfile.ZipFile(out) as z:
  assert z.testzip() is None;z.extractall(t)
 root=Path(t)
 for p,d in content.items():
  assert (root/p).read_bytes()==d,p
  checks['hashes']+=1
  for ref in refs(p,d):assert (root/ref).is_file(),(p,ref);checks['localLinks']+=1
  if p.suffix in ['.docx','.pptx']:
   with zipfile.ZipFile(root/p) as z:
    assert z.testzip() is None
    for n in z.namelist():
     if n.endswith('.xml'):ET.fromstring(z.read(n))
    if p.suffix=='.pptx' and p.parent==B:assert len([n for n in z.namelist() if re.fullmatch('ppt/slides/slide[0-9]+.xml',n)])==10
   checks['officeFiles']+=1
  if p.suffix=='.puml' and p.is_relative_to(B):
   assert p.with_suffix('.png') in content;checks['umlSources']+=1
 for n in ['01-需求分析报告','07-修改说明与版本记录表','08-AI使用声明','09-提交材料自查清单']:
  assert any(p.parent==B and p.suffix=='.docx' and p.stem.startswith(n) for p in content)
assert not any(p.name in ['session.v4.jsonl.zstd','cordis.patch.yml'] for p in content)
assert A/'deepseek/events.jsonl' not in content and A/'deepseek/stderr.log' not in content
checks['archiveSha256']=hashlib.sha256(out.read_bytes()).hexdigest()
(R/'dist/需求分析成果.validation.json').write_text(json.dumps(checks,ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps(checks,ensure_ascii=False,indent=2))
