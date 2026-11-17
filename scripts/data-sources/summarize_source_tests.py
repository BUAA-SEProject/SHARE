"""Normalize saved probe evidence without making network requests."""
from pathlib import Path
from collections import Counter
from bs4 import BeautifulSoup
import json,re,hashlib
R=Path(__file__).resolve().parents[2];B=R/'docs/dev/evidence/data-source-tests/2026-10-24'
records=[];stats={}
def read(p):return json.loads(p.read_text(encoding='utf-8'))
def add(source,kind,sid,title,**kw):
 if isinstance(title,list):title=title[0] if title else None
 if isinstance(title,str):title=' '.join(title.split())
 if not sid or not title:return
 records.append({'source':source,'kind':kind,'source_record_id':str(sid),'title':title,**kw})
for name in ['openalex','crossref','arxiv','europepmc','nsf','nih','nobel']:
 j=read(B/'round1'/name/'result.json');ids=[]
 for x in j['samples']:
  if name in ['openalex','crossref','arxiv']:
   add(name,'paper',x.get('id'),x.get('title'),authors=x.get('authors',[]),source_fields=x)
   ids.append(x.get('id'))
  elif name=='europepmc':
   sid=x['source']+':'+x['id'];ids.append(sid);add(name,'paper',sid,x.get('title'),authors=(x.get('authorList') or {}).get('author',[]),source_fields=x)
  elif name=='nsf':
   ids.append(x.get('id'));add(name,'project',x.get('id'),x.get('title'),funder='NSF',persons=[(x.get('piFirstName','')+' '+x.get('piLastName','')).strip()],organization=x.get('awardeeName'),source_fields=x)
  elif name=='nih':
   ids.append(x.get('appl_id'));add(name,'project',x.get('appl_id'),x.get('project_title'),funder='NIH',source_fields=x)
  else:
   sid=str(x.get('awardYear'))+':'+(x.get('category') or {}).get('en','');ids.append(sid);add(name,'award',sid,(x.get('categoryFullName') or {}).get('en'),award_year=x.get('awardYear'),source_fields=x)
 stats[name]={'records':len(j['samples']),'unique_ids':len(set(ids)),'page_http':[a.get('status') for a in j['requests']],'duplicate_ids':len(ids)-len(set(ids))}

for name in ['nju_projects','ahpu_projects','dicp_patents','nhri_patents']:
 j=read(B/'round3'/name/'result.json')
 source_samples=j['samples']
 if name=='dicp_patents':
  source_samples=[{'cells':r,'source_url':'https://105.dicp.ac.cn/yjcg/zlxx.htm'} for r in read(B/'round3'/name/'table-rows.json') if len(r)==7 and r[0].strip().isdigit()]
 for x in source_samples:
  c=x['cells']
  if name=='nju_projects':add(name,'project',c[0],c[1],project_type=c[2],persons=[c[3]],start_date=c[4],organization='南京大学（校方公开名单）',source_url=x['source_url'])
  elif name=='ahpu_projects':add(name,'project',c[0],c[1],persons=[c[2]],project_type=c[3],start_year=c[4],organization='安徽工程大学（校方公开名单）',source_url=x['source_url'])
  elif name=='dicp_patents' and len(c)==7:
   add(name,'patent',c[4],c[1],persons_raw=c[2],application_date=c[3],application_number_raw=c[4],grant_date=c[5],publication_number_raw=c[6],source_url=x['source_url'],review='确认完整申请号、授权公告号及类型后可归一化；未验证当前法律状态')
  elif name=='nhri_patents' and len(c)==5:
   add(name,'patent','row-'+c[0]+':'+c[4],c[1],persons_raw=c[2],grant_date=c[3],publication_number_raw=c[4],source_url=x['source_url'],application_number_raw=None,review='缺申请号，只作为待关联来源记录；人员姓名尾部数字保留待核对；来源ID仅标识本次名单行，不能当作规范成果ID')
 stats[name]={'initial_candidates':len(j['samples']),'normalized_source_records':sum(r['source']==name for r in records)}
 if name=='dicp_patents':stats[name]['parser_note']='Reparsed cached table: accept X check digits; retain all 59 seven-column grant rows; 2 publication numbers lack kind codes (rows 85,84). Six-column rows excluded.'
 if name=='nhri_patents':
  nums=Counter(x['cells'][4] for x in source_samples)
  stats[name]['duplicate_publication_numbers']={n:c for n,c in nums.items() if c>1}

j=read(B/'round1/most_award/result.json')
for x in j['samples']:
 c=x['cells'];add('most_award','award','2023:国家科技进步奖:'+c[1],c[2],award_year=2023,award_category='国家科学技术进步奖',project_code=c[1],persons_raw=c[3],organizations_raw=c[4],nominator=c[5],source_url=x['source_url'],status='正式授奖')
stats['most_award']={'records':len(j['samples']),'unique_codes':len({x['cells'][1] for x in j['samples']})}

rows=read(B/'round3/cie_pdf/tables.json');level=None;cats=Counter();levels=Counter()
for x in rows:
 c=x['cells'];first=(c[0] or '').strip()
 if first in ['一等奖','二等奖','三等奖']:level=first;continue
 if x['page']<3 or not first.isdigit() or len(c)!=6:continue
 cat=(c[1] or '').replace('\n','')+'奖';cats[cat]+=1;levels[level]+=1
 add('cie_award','award',f'2025:{cat}:{level}:{first}',(c[2] or '').replace('\n',''),award_year=2025,award_category=cat,grade=level,persons_raw=(c[3] or '').replace('\n',''),organizations_raw=(c[4] or '').replace('\n','') or None,nominator=(c[5] or '').replace('\n',''),source_page=x['page'],source_url='https://www.cie.org.cn/static/upload/file/20260126/1769413358189994.pdf',status='正式授奖')
assert dict(cats)=={'自然科学奖':24,'技术发明奖':30,'科技进步奖':115},cats
assert dict(levels)=={'一等奖':40,'二等奖':54,'三等奖':75},levels
stats['cie_award']={'project_awards':sum(cats.values()),'excluded_personal_awards':18,'categories':dict(cats),'grades':dict(levels),'missing_separate_organization_column':sum(r['source']=='cie_award' and not r.get('organizations_raw') for r in records)}

for folder in ['google_patent','google_patent_cn']:
 p=B/'proxy-check'/folder/'page1.html';s=BeautifulSoup(p.read_text(encoding='utf-8'),'html.parser')
 def meta(n,scheme=None):
  a={'name':n}
  if scheme:a['scheme']=scheme
  return [x.get('content','').strip() for x in s.find_all('meta',attrs=a)]
 def prop(k):
  x=s.select_one(f'[itemprop="{k}"]');return x.get('content',x.get_text(' ',strip=True)) if x else None
 add('google_patents','patent',prop('publicationNumber'),meta('DC.title'),application_number_raw=prop('applicationNumber'),publication_number_raw=prop('publicationNumber'),persons=meta('DC.contributor','inventor'),assignees=meta('DC.contributor','assignee'),filing_date=meta('DC.date','dateSubmitted'),grant_publication_date=meta('DC.date','issue'),source_url=read(B/'proxy-check'/folder/'result.json')['requests'][-1]['final_url'],review='已取得授权公开文本元数据；当前法律状态未单独核验，申请号后缀保留待按国家规则规范化')
stats['google_patents']={'valid_detail_pages':2,'network':'Windows configured proxy 127.0.0.1:7897','parser_correction':'Use DC.title; page has no inventionTitle itemprop. Reparsed saved responses without repeating the requests.'}

(B/'normalized-records.jsonl').write_text('\n'.join(json.dumps(r,ensure_ascii=False) for r in records)+'\n',encoding='utf-8')
counts=Counter(r['source'] for r in records);kind=Counter(r['kind'] for r in records)
audit={'normalized_source_records':len(records),'by_source':dict(counts),'by_kind':dict(kind),'checks':stats,'scope':'Source-level records; not a cross-source deduplicated production database. Records with missing application IDs remain pending.'}
(B/'validation.json').write_text(json.dumps(audit,ensure_ascii=False,indent=2),encoding='utf-8')
files=[p for p in B.rglob('*') if p.is_file() and p.name!='manifest.sha256.json']
(B/'manifest.sha256.json').write_text(json.dumps({str(p.relative_to(B)):hashlib.sha256(p.read_bytes()).hexdigest() for p in files},ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps({'counts':dict(counts),'kinds':dict(kind),'total':len(records),'CIE':stats['cie_award']},ensure_ascii=False,indent=2))
