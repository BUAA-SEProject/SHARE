"""Test institution HTML tables and one official prize PDF."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from urllib.parse import urljoin
from urllib.robotparser import RobotFileParser
import json,re
from bs4 import BeautifulSoup
from probe_research_sources import Probe
ROOT=Path(__file__).resolve().parents[2]/'docs/dev/evidence/data-source-tests/2026-10-24/round3'
sources={
'ahpu_projects':'https://www.ahpu.edu.cn/glgcxy/2026/0528/c1652a271448/page.htm',
'nju_projects':'https://nubs.nju.edu.cn/8956/listm.htm',
'xhu_patents':'https://hkht.xhu.edu.cn/_t868/6a/92/c10567a223890/page.htm',
'dicp_patents':'https://105.dicp.ac.cn/yjcg/zlxx.htm',
'nhri_patents':'https://hlha.nhri.cn/kygz/kycg/fmzl/art/2021/art_5dd60b6762da4f12800e4ff72ef3588f.html',
'cie_pdf':'https://www.cie.org.cn/static/upload/file/20260126/1769413358189994.pdf'}
def worker(item):
 name,url=item;p=Probe(ROOT,name)
 try:
  robots=p.fetch('robots',urljoin(url,'/robots.txt'))
  if isinstance(robots,str) and 'user-agent' in robots.lower():
   rp=RobotFileParser();rp.parse(robots.splitlines())
   if not rp.can_fetch('SHARE-CourseResearch',url):p.note.append('robots disallow; skipped');return p.finish()
  text=p.fetch('document',url)
  if name=='cie_pdf' and (p.path/'document.pdf').exists():
   import pymupdf
   d=pymupdf.open(p.path/'document.pdf');out='\n'.join(f'第{i+1}页\n'+page.get_text() for i,page in enumerate(d))
   (p.path/'extracted.txt').write_text(out,encoding='utf-8')
   tables=[]
   for i,page in enumerate(d):
    for tab in page.find_tables().tables:
     for row in tab.extract():tables.append({'page':i+1,'cells':row})
   (p.path/'tables.json').write_text(json.dumps(tables,ensure_ascii=False,indent=2),encoding='utf-8')
   for i in [0,2]:
    if i<len(d):d[i].get_pixmap(matrix=pymupdf.Matrix(1.2,1.2)).save(str(p.path/f'page-{i+1}.png'))
   p.note.append({'pages':len(d),'table_rows':len(tables),'status':'PDF parsed; category/header handling needed before counting awards'})
  elif isinstance(text,str):
   soup=BeautifulSoup(text,'html.parser');allrows=[]
   for tr in soup.find_all('tr'):
    if tr.find('tr'):continue
    cells=[c.get_text(' ',strip=True) for c in tr.find_all(['td','th'],recursive=False)]
    if len(cells)>=3:allrows.append(cells)
   (p.path/'table-rows.json').write_text(json.dumps(allrows,ensure_ascii=False,indent=2),encoding='utf-8')
   for row in allrows:
    text=' '.join(row)
    if ('projects' in name and re.search(r'\b[12789]\d{7}\b',text)) or ('patents' in name and re.search(r'CN\s*\d{8,9}\s*[ABU]|\b20\d{10}\.[0-9Xx]',text)):
     p.samples.append({'cells':row,'source_url':url})
   p.note.append({'title':soup.title.get_text(strip=True) if soup.title else None,'total_table_rows':len(allrows)})
 except Exception as e:p.note.append(type(e).__name__+': '+str(e)[:200])
 return p.finish()
if __name__=='__main__':
 ROOT.mkdir(parents=True,exist_ok=True)
 with ThreadPoolExecutor(max_workers=3) as ex:res=list(ex.map(worker,sources.items()))
 (ROOT/'results.json').write_text(json.dumps(res,ensure_ascii=False,indent=2),encoding='utf-8')
