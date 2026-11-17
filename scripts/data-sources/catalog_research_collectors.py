"""Record upstream repository metadata and README snapshots; do not run unreviewed code."""
from pathlib import Path
from datetime import datetime,timezone
import json,time,base64,requests
ROOT=Path(__file__).resolve().parents[2]/'docs/dev/evidence/data-source-tests/2026-10-24/tools';ROOT.mkdir(parents=True,exist_ok=True)
repos=['J535D165/pyalex','sckott/habanero','lukasschwab/arxiv.py','danielnsilva/semanticscholar','scholarly-python-package/scholarly','scrapy/scrapy','zaytoun/scihub.py','wenyalintw/Google-Patents-Scraper','google/patents-public-data','zjnno996/NSFC','ropensci/patentsview']
results=[]
for repo in repos:
 item={'repo':repo,'checked_at':datetime.now(timezone.utc).isoformat(),'url':'https://github.com/'+repo}
 try:
  r=requests.get('https://api.github.com/repos/'+repo,timeout=20);item['status']=r.status_code
  if r.status_code==200:
   j=r.json();item.update({k:j.get(k) for k in ['description','archived','disabled','pushed_at','updated_at','stargazers_count','open_issues_count','default_branch','language']});item['license']=(j.get('license') or {}).get('spdx_id')
   time.sleep(1)
   r=requests.get('https://api.github.com/repos/'+repo+'/readme',timeout=20);item['readme_status']=r.status_code
   if r.status_code==200:
    text=base64.b64decode(r.json()['content']).decode('utf-8',errors='replace');(ROOT/(repo.replace('/','--')+'.md')).write_text(text,encoding='utf-8');item['readme_sha']=r.json().get('sha')
 except Exception as e:item['error']=type(e).__name__+': '+str(e)[:150]
 results.append(item);print(repo,item.get('status'),item.get('license'),item.get('pushed_at'),flush=True);time.sleep(1)
 (ROOT/'repositories.json').write_text(json.dumps(results,ensure_ascii=False,indent=2),encoding='utf-8')
