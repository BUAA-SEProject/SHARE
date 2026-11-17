"""Small, reproducible public-source probes; no credentials or challenge bypass.

python scripts/data-sources/probe_research_sources.py --out docs/dev/evidence/data-source-tests/2026-10-24
Run IDs isolate evidence. Each API fetches at most two pages, 5 records each.
"""
from pathlib import Path
from datetime import datetime,timezone
from concurrent.futures import ThreadPoolExecutor,as_completed
from urllib.parse import urljoin
from xml.etree import ElementTree as ET
import argparse,json,time,hashlib,re,threading,subprocess,sys,os
import requests
from bs4 import BeautifulSoup

UA='SHARE-CourseResearch/0.1 (small public metadata availability test)'
lock=threading.Lock()
def now():return datetime.now(timezone.utc).isoformat()
class Probe:
 def __init__(self,root,name):
  self.name=name;self.path=root/name;self.path.mkdir(parents=True,exist_ok=True);self.log=[];self.samples=[];self.note=[];self.last=0
 def fetch(self,label,url,params=None,body=None):
  time.sleep(max(0,1.2-(time.monotonic()-self.last)))
  entry={'label':label,'started_at':now(),'method':'POST' if body is not None else 'GET','url':url,'params':params,'body':body}
  proxy=os.environ.get('SHARE_PROBE_PROXY')
  entry['transport']='explicit configured proxy' if proxy else 'requests default environment'
  (self.path/'pending-request.json').write_text(json.dumps(entry,ensure_ascii=False,indent=2),encoding='utf-8')
  start=time.monotonic()
  try:
   with requests.request(entry['method'],url,params=params,json=body,headers={'User-Agent':UA},proxies={'http':proxy,'https':proxy} if proxy else None,timeout=(10,20),stream=True) as r:
    chunks=[];size=0;truncated=False
    for chunk in r.iter_content(65536):
     chunks.append(chunk);size+=len(chunk)
     if size>8*1024*1024 or time.monotonic()-start>45:truncated=True;break
    data=b''.join(chunks);ct=r.headers.get('Content-Type','')
    ext='.json' if 'json' in ct else '.pdf' if data.startswith(b'%PDF') else '.xml' if 'xml' in ct else '.html'
    dest=self.path/(label+ext);dest.write_bytes(data)
    entry.update(status=r.status_code,final_url=r.url,content_type=ct,bytes=len(data),truncated=truncated,sha256=hashlib.sha256(data).hexdigest(),file=dest.name,headers={k:v for k,v in r.headers.items() if k.lower() in ['retry-after','x-ratelimit-limit','x-ratelimit-remaining','x-rate-limit-limit','x-rate-limit-interval']})
    entry['elapsed_seconds']=round(time.monotonic()-start,3)
    self.log.append(entry);self.last=time.monotonic()
    if r.status_code!=200 or truncated:return None
    if 'json' in ct:
     try:return json.loads(data)
     except ValueError:entry['parse_error']='invalid JSON';return None
    try:return data.decode(r.encoding if r.encoding and r.encoding.lower()!='iso-8859-1' else 'utf-8',errors='replace')
    except Exception:return data.decode('utf-8',errors='replace')
  except Exception as e:
   entry.update(error=type(e).__name__+': '+str(e)[:300],elapsed_seconds=round(time.monotonic()-start,3));self.log.append(entry);self.last=time.monotonic();return None
 def finish(self):
  result={'source':self.name,'requests':self.log,'sample_count':len(self.samples),'samples':self.samples,'notes':self.note}
  (self.path/'result.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf-8')
  with lock:print(self.name,[(x.get('status'),x.get('error','')[:50]) for x in self.log],'records',len(self.samples),flush=True)
  return result

def run(root,name):
 p=Probe(root,name)
 try:
  if name=='openalex':
   params={'filter':'type:article','search':'software engineering','per-page':5,'cursor':'*'}
   for i in range(2):
    j=p.fetch(f'page{i+1}','https://api.openalex.org/works',params)
    if not isinstance(j,dict):break
    for x in j.get('results',[]):
     p.samples.append({'id':x['id'],'title':x.get('title'),'doi':x.get('doi'),'year':x.get('publication_year'),'type':x.get('type'),'authors':[{'name':a['author'].get('display_name'),'id':a['author'].get('id'),'orcid':a['author'].get('orcid'),'institutions':[z.get('display_name') for z in a.get('institutions',[])]} for a in x.get('authorships',[])],'topics':[t.get('display_name') for t in x.get('topics',[])],'keywords':[t.get('display_name') for t in x.get('keywords',[])],'open_access':x.get('open_access')})
    cursor=j.get('meta',{}).get('next_cursor')
    if not cursor:break
    params={**params,'cursor':cursor}
  elif name=='crossref':
   params={'query':'software engineering','filter':'type:journal-article','rows':5,'cursor':'*'}
   for i in range(2):
    j=p.fetch(f'page{i+1}','https://api.crossref.org/works',params)
    if not isinstance(j,dict):break
    for x in j.get('message',{}).get('items',[]):
     p.samples.append({'id':x.get('DOI'),'title':x.get('title'),'type':x.get('type'),'date':x.get('published'),'authors':[{k:a.get(k) for k in ['given','family','ORCID','affiliation']} for a in x.get('author',[])],'publisher':x.get('publisher'),'license':x.get('license'),'links':x.get('link')})
    cursor=j.get('message',{}).get('next-cursor')
    if not cursor:break
    params={**params,'cursor':cursor}
  elif name=='dblp':
   for i in range(2):
    j=p.fetch(f'page{i+1}','https://dblp.org/search/publ/api',{'q':'software engineering','format':'json','h':5,'f':i*5})
    if not isinstance(j,dict):break
    p.samples.extend([x.get('info',{}) for x in j.get('result',{}).get('hits',{}).get('hit',[])])
  elif name=='europepmc':
   params={'query':'TITLE:"machine learning"','format':'json','resultType':'core','pageSize':5,'cursorMark':'*'}
   for i in range(2):
    j=p.fetch(f'page{i+1}','https://www.ebi.ac.uk/europepmc/webservices/rest/search',params)
    if not isinstance(j,dict):break
    for x in j.get('resultList',{}).get('result',[]):p.samples.append({k:x.get(k) for k in ['id','source','doi','title','pubYear','authorList','journalInfo','isOpenAccess','fullTextUrlList','grantsList']})
    params={**params,'cursorMark':j.get('nextCursorMark')}
    if not params['cursorMark']:break
  elif name=='arxiv':
   for i in range(2):
    text=p.fetch(f'page{i+1}','https://export.arxiv.org/api/query',{'search_query':'cat:cs.SE','start':i*5,'max_results':5,'sortBy':'submittedDate','sortOrder':'descending'})
    if not isinstance(text,str):break
    tree=ET.fromstring(text);ns={'a':'http://www.w3.org/2005/Atom'}
    for x in tree.findall('a:entry',ns):p.samples.append({'id':x.findtext('a:id',namespaces=ns),'title':x.findtext('a:title',namespaces=ns),'published':x.findtext('a:published',namespaces=ns),'authors':[a.findtext('a:name',namespaces=ns) for a in x.findall('a:author',ns)]})
    time.sleep(3)
  elif name=='semanticscholar':
   j=p.fetch('page1','https://api.semanticscholar.org/graph/v1/paper/search',{'query':'software engineering','limit':5,'fields':'title,year,authors,externalIds,openAccessPdf'})
   if isinstance(j,dict):p.samples=j.get('data',[])
  elif name=='nsf':
   for i in range(2):
    j=p.fetch(f'page{i+1}','https://api.nsf.gov/services/v1/awards.json',{'keyword':'software','rpp':5,'offset':1+i*5,'printFields':'id,title,startDate,expDate,awardeeName,piFirstName,piLastName,fundsObligatedAmt'})
    if not isinstance(j,dict):break
    p.samples.extend(j.get('response',{}).get('award',[]))
   p.note.append('NSF award means research grant, mapped to project, not scientific prize.')
  elif name=='nih':
   for i in range(2):
    j=p.fetch(f'page{i+1}','https://api.reporter.nih.gov/v2/projects/search',body={'criteria':{'fiscal_years':[2025],'advanced_text_search':{'operator':'and','search_field':'projecttitle','search_text':'machine learning'}},'offset':i*5,'limit':5})
    if not isinstance(j,dict):break
    p.samples.extend([{k:x.get(k) for k in ['appl_id','project_num','core_project_num','project_title','fiscal_year','project_start_date','project_end_date','organization','principal_investigators']} for x in j.get('results',[])])
  elif name=='nobel':
   for i in range(2):
    j=p.fetch(f'page{i+1}','https://api.nobelprize.org/2.1/nobelPrizes',{'nobelPrizeCategory':'phy','limit':5,'offset':i*5})
    if not isinstance(j,dict):break
    p.samples.extend(j.get('nobelPrizes',[]))
  elif name=='patentsview':
   j=p.fetch('page1','https://search.patentsview.org/api/v1/patent/',{'q':json.dumps({'_gte':{'patent_date':'2025-01-01'}}),'f':json.dumps(['patent_id','patent_title','patent_date']),'o':json.dumps({'size':5})})
   if isinstance(j,dict):p.samples=j.get('patents',[])
  else:
   urls={'google_patent':'https://patents.google.com/patent/US10123456B2/en','nsfc':'https://kd.nsfc.cn/','most_award':'https://www.most.gov.cn/cxfw/kjjlcx/kjjl2023/202406/t20240624_191174.html','cie_award':'https://www.cie.org.cn/list_43/15597.html','scihub':'https://sci-hub.ru/','cnipa':'https://pss-system.cponline.cnipa.gov.cn/'}
   url=urls[name]
   robots=p.fetch('robots',urljoin(url,'/robots.txt'))
   if isinstance(robots,str) and 'user-agent' in robots.lower():
    from urllib.robotparser import RobotFileParser
    rp=RobotFileParser();rp.parse(robots.splitlines())
    if not rp.can_fetch(UA,url):p.note.append('robots.txt disallows requested path; skipped page');return p.finish()
   text=p.fetch('page1',url)
   if isinstance(text,str):
    soup=BeautifulSoup(text,'html.parser')
    if name=='google_patent':
     def metas(k):return [x.get('content',x.get_text(' ',strip=True)) for x in soup.select(f'[name="{k}"], [itemprop="{k}"]')]
     rec={k:metas(k) for k in ['DC.title','DC.date','citation_pdf_url','inventor','assigneeOriginal','publicationNumber','applicationNumber','priorityDate','filingDate','publicationDate']}
     if rec['DC.title'] and rec['publicationNumber']:p.samples.append(rec)
    elif name=='most_award':
     for tr in soup.find_all('tr'):
      vals=[x.get_text(' ',strip=True) for x in tr.find_all(['td','th'])]
      if len(vals)>=4 and re.search(r'J-\d', ' '.join(vals)):p.samples.append({'cells':vals,'source_url':url,'award_year':2023,'award_system':'国家科学技术进步奖','status':'正式授奖'})
    elif name=='cie_award':
     links=[{'title':a.get_text(' ',strip=True),'url':urljoin(url,a['href'])} for a in soup.find_all('a',href=True) if '.pdf' in a['href'].lower()]
     p.note.extend(links)
    else:p.note.append({'page_title':soup.title.get_text() if soup.title else None,'landing_only':True})
 except Exception as e:p.note.append('parser failure: '+type(e).__name__+': '+str(e)[:200])
 return p.finish()

if __name__=='__main__':
 ap=argparse.ArgumentParser();ap.add_argument('--out',required=True);ap.add_argument('--sources',nargs='*');ap.add_argument('--worker');args=ap.parse_args()
 root=Path(args.out);root.mkdir(parents=True,exist_ok=True)
 if args.worker:
  run(root,args.worker);sys.exit(0)
 names=args.sources or ['openalex','crossref','dblp','europepmc','arxiv','semanticscholar','nsf','nih','nobel','patentsview','google_patent','nsfc','most_award','cie_award','scihub','cnipa']
 results=[]
 def bounded(n):
  try:
   cp=subprocess.run([sys.executable,__file__,'--out',str(root),'--worker',n],capture_output=True,timeout=100)
   if cp.stdout:print(cp.stdout.decode('utf-8',errors='replace').strip(),flush=True)
   p=root/n/'result.json'
   if p.exists():return json.loads(p.read_text(encoding='utf-8'))
   raise RuntimeError(cp.stderr.decode('utf-8',errors='replace')[:200])
  except Exception as e:
   p=root/n;p.mkdir(exist_ok=True);j={'source':n,'sample_count':0,'samples':[],'requests':[],'notes':[f'Worker stopped: {type(e).__name__}: {str(e)[:200]}']}
   (p/'result.json').write_text(json.dumps(j,ensure_ascii=False,indent=2),encoding='utf-8');print(n,j['notes'],flush=True);return j
 with ThreadPoolExecutor(max_workers=3) as ex:
  jobs=[ex.submit(bounded,n) for n in names]
  for f in as_completed(jobs):results.append(f.result())
 (root/'results.json').write_text(json.dumps(results,ensure_ascii=False,indent=2),encoding='utf-8')
