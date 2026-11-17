"""Check traceability, schemas, states and representative valid/invalid payloads."""
from pathlib import Path
import json,re,copy
from jsonschema import Draft202012Validator,FormatChecker
R=Path(__file__).resolve().parents[1]; D=R/'docs/dev/design-input'; C=D/'contracts'
def read(n):return json.loads((C/n).read_text(encoding='utf8'))
ops=read('operations.json')['operations']; fields=read('fields.json'); responses=read('responses.json')['types']; cases=read('acceptance.json')['cases']; states=read('states.json'); schema=read('payload-schemas.json')
ids=[o['id'] for o in ops];assert len(ids)==len(set(ids))
rules=set(re.findall(r'^## (DI\d+)\b','\n'.join(p.read_text(encoding='utf8') for p in D.glob('*.md')),re.M))
for o in ops:
 assert set(o['input_fields'])<=set(fields),o['id']
 assert set(o['required_inputs']).isdisjoint(o['optional_inputs']),o['id']
 assert set(o['input_fields'])==set(o['required_inputs'])|set(o['optional_inputs']),o['id']
 assert o['output'] in responses,o['id']
 assert set(o['rules'])<=rules,(o['id'],o['rules'])
for family,total,key in [('FR',16,'requirements'),('UC',12,'use_cases')]:
 assert {f'{family}{n:02}' for n in range(1,total+1)}=={x for o in ops for x in o[key]}
for n in range(1,17):assert any(f'FR{n:02}' in c['requirements'] for c in cases)
for c in cases:assert c['operation'] in ids and c['status']=='not_executed'
for c in cases:assert set(c.get('operations',[c['operation']]))<=set(ids),c['id']
covered={x for c in cases for x in c.get('operations',[c['operation']])}
assert not [o['id'] for o in ops if o['mutates'] and o['id'] not in covered],[o['id'] for o in ops if o['mutates'] and o['id'] not in covered]
for n,s in states.items():
 for a,event,b in s['transitions']:assert a in s['states'] and b in s['states'],(n,a,b)
assert ['已提交','manual_verified_complete','待审核'] in states['claim']['transitions']
for k,v in fields.items():
 for attr in ['schema','items_schema']:
  if attr in v:assert v[attr].split('/')[-1] in schema['$defs'],(k,v[attr])
Draft202012Validator.check_schema(schema)
uid='11111111-1111-4111-8111-111111111111'; uid2='22222222-2222-4222-8222-222222222222'
e=[{'kind':'public_url','url':'https://example.org/evidence','explanation':'公开记录'}]
positive={
 'PaperDetails':dict(type='paper',paper_kind='article',doi=None,venue=None,published_on=None,abstract=None,open_access_url=None),
 'PatentDetails':dict(type='patent',office='CN',application_number='202010000001.X',publication_numbers=['CN100000001B'],patent_kind='invention',applied_on=None,granted_on='2026-01-01',grant_evidence_url='https://example.org/patent',legal_status=None),
 'ProjectDetails':dict(type='project',funder='资助机构',approval_number='2026-001',program=None,start_on=None,end_on=None,status='unknown',amount=None,currency=None),
 'AwardDetails':dict(type='award',award_system='项目奖',award_year=2026,category='技术发明',grade=None,official_entry_id='2026-1',announcement_url='https://example.org/award'),
 'InstitutionRankingRow':dict(kind='institution_ranking',organization_id=uid,name='机构',role='affiliation',count=2,rank=1),
 'TopicDistributionRow':dict(kind='topic_distribution',topic_id=None,name='未分类',system='topic',system_version='topic-v1',count=2),
 'KeywordTrendRow':dict(kind='keyword_trend',keyword='系统',year=2026,count=2,year_total=10,keyword_coverage=.2,rank=1),
 'ReviewDecisionPayload':dict(decision='link',target_type='scholar',target_id=uid,target_version=1),
 'ValueChoice':dict(kind='manual',value='人工题名',evidence=e),
 'ImportPreviewRow':dict(locator='line:1',raw_fields={'unknown_source_column':'原样保留'},mapped_fields=None,issues=[dict(code='MISSING_ID',field='application_number',message='缺申请号',severity='error')],disposition='quarantine'),
 'SearchQuery':dict(mode='scholar',q='软件',page_size=20,data_scope='real'),
 'GovernanceProposal':dict(kind='person_relation',contribution_id=uid,expected_version=1,action='unlink',proposed_scholar_id=None,evidence=e),
 'PublicScholar':dict(id=uid,name='张某',aliases=[],biography='',topic_ids=[],claim_state='unclaimed',public_updated_at='2026-10-24T00:00:00Z')}
checks=[]
def validate(name,payload):return list(Draft202012Validator({**schema,'$ref':'#/$defs/'+name},format_checker=FormatChecker()).iter_errors(payload))
for n,p in positive.items():
 assert not validate(n,p),(n,[e.message for e in validate(n,p)]);checks.append({'schema':n,'kind':'valid','passed':True})
 bad=copy.deepcopy(p);bad['unexpected_private_field']='must reject';assert validate(n,bad),n;checks.append({'schema':n,'kind':'unknown_field_rejected','passed':True})
for n,p in [('ReviewDecisionPayload',{'decision':'link','target_type':'scholar'}),('InstitutionRankingRow',{**positive['InstitutionRankingRow'],'rank':0}),('PaperDetails',{**positive['PaperDetails'],'type':'patent'}),('PublicScholar',{**positive['PublicScholar'],'account_id':uid}),('ValueChoice',{'kind':'manual','value':'无依据'})]:
 assert validate(n,p),n;checks.append({'schema':n,'kind':'invalid_rejected','passed':True})
assert 'items:PublicAchievement[]' in responses['AchievementPage']
assert not validate('FieldChoices',{})
assert validate('SearchQuery',{'q':'软件'})
assert any('proposal:GovernanceProposal' in x for x in responses['ReviewCase'])
assert any('PublicScholar' in x for x in responses['ScholarDetailOrRedirect'])
for p in D.rglob('*.md'):
 for link in re.findall(r'!?\[[^\]]*\]\(([^)]+)\)',p.read_text(encoding='utf8')):
  target=link.split('#')[0]
  if target and not re.match(r'^[a-z]+:',target):assert (p.parent/target).is_file(),(p,target)
result={'status':'passed','operations':len(ops),'fields':len(fields),'rules':len(rules),'functional_requirements':16,'use_cases':12,'acceptance_scenarios':len(cases),'schemas':len(schema['$defs']),'schema_examples':len(checks),'scenario_execution':'not_executed; requirements only','checks':checks}
(D/'validation.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf8')
print(json.dumps({k:v for k,v in result.items() if k!='checks'},ensure_ascii=False))
