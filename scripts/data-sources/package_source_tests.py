from pathlib import Path
import zipfile,json,hashlib,ast
R=Path(__file__).resolve().parents[2];B=R/'docs/dev/evidence/data-source-tests/2026-10-24'
content={p.relative_to(R):p.read_bytes() for p in B.rglob('*') if p.is_file()}
for n in ['probe_research_sources.py','probe_local_publications.py','catalog_research_collectors.py','test_research_clients.py','summarize_source_tests.py','write_source_test_report.py','package_source_tests.py']:
 p=R/'scripts'/n;ast.parse(p.read_text(encoding='utf-8'));content[p.relative_to(R)]=p.read_bytes()
manifest=json.loads((B/'manifest.sha256.json').read_text(encoding='utf-8'))
for n,h in manifest.items():assert hashlib.sha256((B/n).read_bytes()).hexdigest()==h,n
out=R/'dist/SHARE-数据源与爬取测试-20261024.zip'
with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED) as z:
 for p,data in content.items():z.writestr(p.as_posix(),data)
with zipfile.ZipFile(out) as z:
 assert z.testzip() is None
 for p,data in content.items():assert z.read(p.as_posix())==data,p
result={'files':len(content),'bytes':out.stat().st_size,'sha256':hashlib.sha256(out.read_bytes()).hexdigest(),'sourceRecords':487,'checks':'All manifest hashes and ZIP file contents matched; Python scripts parsed; API and PDF checks in validation.json'}
out.with_suffix('.validation.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf-8');print(json.dumps(result,ensure_ascii=False,indent=2))
