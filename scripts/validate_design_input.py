"""检查规则引用、验收证据、状态转换和载荷正反例。"""
import argparse
import json
from pathlib import Path
import re

from jsonschema import Draft202012Validator, FormatChecker

R = Path(__file__).resolve().parents[1]
D = R / 'docs/dev/design-input'
C = D / 'contracts'


def read(name):
    return json.loads((C / name).read_text(encoding='utf-8'))


def execution_counts(scenarios):
    counts = dict.fromkeys(('not_executed', 'module_verified', 'integrated_verified', 'prod_verified'), 0)
    for case in scenarios:
        status = case['status']
        assert status in counts, (case['id'], status)
        if status != 'not_executed':
            ref = case.get('evidence_ref')
            assert isinstance(ref, str) and ref.strip(), (case['id'], '缺少 evidence_ref')
        counts[status] += 1
    return counts


ops = read('operations.json')['operations']
fields = read('fields.json')
responses = read('responses.json')['types']
cases = read('acceptance.json')['cases']
states = read('states.json')
schema = read('payload-schemas.json')
coverage = read('coverage.json')
definitions = schema['$defs']
ids = {o['id'] for o in ops}
assert len(ids) == len(ops) == 138
assert [c['id'] for c in cases] == [f'AC{n:02}' for n in range(1, 72)]
rules = {rule for p in D.glob('*.md')
         for rule in re.findall(r'^##\s+(DI\d+)\b', p.read_text(encoding='utf-8'), re.M)}
for o in ops:
    inputs = set(o['input_fields'])
    assert inputs <= fields.keys(), o['id']
    assert set(o['required_inputs']).isdisjoint(o['optional_inputs']), o['id']
    assert inputs == set(o['required_inputs']) | set(o['optional_inputs']), o['id']
    assert o['output'] in responses, o['id']
    if 'body_schema' in o:
        assert o['body_schema'] in definitions, o['id']
    assert set(o.get('parameter_schemas', {})) <= inputs, o['id']
    assert set(o['rules']) <= rules, (o['id'], set(o['rules']) - rules)

for name, declarations in responses.items():
    definition = definitions['Resp_' + name]
    if '$ref' in definition:
        definition = definitions[definition['$ref'].split('/')[-1]]
    if 'properties' in definition:
        assert {field.split(':')[0] for field in declarations} == definition['properties'].keys(), name

for family, total, key, index in [('FR', 16, 'requirements', 'functional'), ('UC', 12, 'use_cases', 'use_cases')]:
    expected = {f'{family}{n:02}' for n in range(1, total + 1)}
    assert expected == coverage[index].keys() == {x for o in ops for x in o[key]}, family
for key, group in coverage['functional'].items():
    assert set(group['operations']) == {o['id'] for o in ops if key in o['requirements']}, key
    assert group['cases'] and set(group['cases']) == {c['id'] for c in cases if key in c['requirements']}, key
for key, group in coverage['use_cases'].items():
    assert set(group) == {o['id'] for o in ops if key in o['use_cases']}, key

statuses = execution_counts(cases)
covered = set()
for c in cases:
    operations = set(c.get('operations', [c['operation']]))
    assert c['operation'] in operations and operations <= ids, c['id']
    covered.update(operations)
uncovered = {o['id'] for o in ops if o['mutates']} - covered
assert not uncovered, uncovered
for name, machine in states.items():
    for start, event, end in machine['transitions']:
        assert start in machine['states'] and end in machine['states'], (name, start, end)
assert ['已提交', 'manual_verified_complete', '待审核'] in states['claim']['transitions']
for key, field in fields.items():
    for attr in ['schema', 'items_schema']:
        if attr in field:
            assert field[attr].split('/')[-1] in definitions, (key, field[attr])
Draft202012Validator.check_schema(schema)

uid='11111111-1111-4111-8111-111111111111'; uid2='22222222-2222-4222-8222-222222222222'
e=[{'kind':'public_url','url':'https://example.org/evidence','explanation':'公开记录'}]
positive={
 'AiGovernancePolicy':dict(auto_enabled=True,auto_link_min_confidence=.9,auto_merge_min_confidence=.95,daily_token_limit=0,daily_cost_limit_fen=100,max_concurrency=48),
 'AiCaseDecision':dict(action='link',target_scholar_id=uid),
 'AiSweepRequest':{},
 'AiUndoRequest':dict(add_exclusion=True,reason=None),
 'AiUndoConflict':dict(code='UNDO_CONFLICT',message='存在后续依赖',conflicts=['冲突']),
 'Resp_AiUndoResult':dict(undo_decision_id=uid,restored_contributions=1,restored_scholars=[uid],affected_achievements=[]),
 'Resp_AiDecisionResult':dict(state='awaiting_evidence'),
 'Resp_AiAppliedDecision':dict(state='resolved',decision_id=uid,linked=2),
 'SuggestionResponse':dict(action='reject',scholar_id=None),
 'GraphQuery':dict(data_scope='mixed',data_version='1'),
 'PathRequest':dict(source_scholar_id=uid,target_scholar_id=uid2,graph_query={}),
 'DirectPathRequest':dict(from_scholar_id=uid,to_scholar_id=uid2,max_hops=None),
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

checks = []


def validate(name, payload):
    validator = Draft202012Validator({**schema, '$ref': '#/$defs/' + name}, format_checker=FormatChecker())
    return list(validator.iter_errors(payload))


for n, p in positive.items():
    errors = validate(n, p)
    assert not errors, (n, [e.message for e in errors])
    checks.append({'schema': n, 'kind': 'valid', 'passed': True})
    assert validate(n, {**p, 'unexpected_private_field': True}), n
    checks.append({'schema': n, 'kind': 'unknown_field_rejected', 'passed': True})

for n,p in [
 ('AiCaseDecision',{'action':'link'}),
 ('AiCaseDecision',{'action':'link','target_scholar_id':None}),
 ('AiGovernancePolicy',{**positive['AiGovernancePolicy'],'max_concurrency':49}),
 ('AiUndoRequest',{}),('SuggestionResponse',{'action':'defer'}),
 ('Resp_AiDecisionResult',{'state':'resolved'}),
 ('Resp_AiAppliedDecision',{**positive['Resp_AiAppliedDecision'],'linked':True}),
 ('GraphQuery',{'year_from':None}),('GraphQuery',{'data_version':'01'}),
 ('GraphQuery',{'topic_ids':[uid]*21}),
 ('DirectPathRequest',{**positive['DirectPathRequest'],'max_hops':7}),
 ('ReviewDecisionPayload',{'decision':'link','target_type':'scholar'}),('InstitutionRankingRow',{**positive['InstitutionRankingRow'],'rank':0}),('PaperDetails',{**positive['PaperDetails'],'type':'patent'}),('PublicScholar',{**positive['PublicScholar'],'account_id':uid}),('ValueChoice',{'kind':'manual','value':'无依据'})]:
    assert validate(n, p), n
    checks.append({'schema': n, 'kind': 'invalid_rejected', 'passed': True})
assert 'items:PublicAchievement[]' in responses['AchievementPage']
assert not validate('FieldChoices',{})
assert validate('SearchQuery',{'q':'软件'})
assert any('proposal:GovernanceProposal' in x for x in responses['ReviewCase'])
assert any('PublicScholar' in x for x in responses['ScholarDetailOrRedirect'])
for p in D.rglob('*.md'):
    for link in re.findall(r'!?\[[^\]]*\]\(([^)]+)\)', p.read_text(encoding='utf-8')):
        target = link.split('#')[0]
        if target and not re.match(r'^[a-z]+:', target):
            assert (p.parent / target).is_file(), (p, target)

result = {
    'status': 'passed',
    'operations': len(ops),
    'fields': len(fields),
    'rules': len(rules),
    'functional_requirements': len(coverage['functional']),
    'use_cases': len(coverage['use_cases']),
    'acceptance_scenarios': len(cases),
    'schemas': len(definitions),
    'schema_examples': len(checks),
    'scenario_execution': statuses,
    'checks': checks,
}
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--no-write', action='store_true', help='仅输出检查汇总，保留现有验证文件')
if not parser.parse_args().no_write:
    (D/'validation.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf8')
print(json.dumps({k:v for k,v in result.items() if k!='checks'},ensure_ascii=False))
