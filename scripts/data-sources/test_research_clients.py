from pathlib import Path
import json,time,importlib.metadata,traceback
from datetime import datetime,timezone
root=Path(__file__).resolve().parents[2]/'docs/dev/evidence/data-source-tests/2026-10-24/tools'
out=[]
for name in ['habanero','pyalex','arxiv']:
 r={'package':name,'version':importlib.metadata.version(name),'started_at':datetime.now(timezone.utc).isoformat()};start=time.monotonic()
 try:
  if name=='habanero':
   from habanero import Crossref
   j=Crossref(timeout=20).works(query='software engineering',limit=3)
   r['samples']=[{'id':x['DOI'],'title':x.get('title')} for x in j['message']['items']]
  elif name=='pyalex':
   from pyalex import Works,config
   config.max_retries=0
   j=Works().filter(type='article').search('software engineering').get(per_page=3)
   r['samples']=[{'id':x['id'],'title':x.get('title')} for x in j]
  else:
   import arxiv
   j=arxiv.Client(page_size=3,delay_seconds=3,num_retries=0).results(arxiv.Search(query='cat:cs.SE',max_results=3))
   r['samples']=[{'id':x.entry_id,'title':x.title} for x in j]
  r['status']='passed' if len(r['samples'])==3 else 'unexpected_count'
 except Exception as e:r.update(status='failed',error=type(e).__name__+': '+str(e)[:400])
 r['elapsed_seconds']=round(time.monotonic()-start,3);out.append(r)
 print(name,r['version'],r['status'],len(r.get('samples',[])),flush=True)
 (root/'client-tests.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),encoding='utf-8')
