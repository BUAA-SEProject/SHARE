"""Apply the 2026-11-17 requirement revisions to the maintained contract JSON files.

The contracts were last produced by build_design_contracts.py plus later archived
finalisers, so that generator no longer reproduces them. This script patches the
current JSON in place and is idempotent. Run validate_design_input.py afterwards.

Changes (see design-input DI21 and DI32, review 2026-11-17):
- DI21: per-object visibility check replaces global snapshot revocation.
- DI32: privacy request, voluntary binding release, multi-portal claim reason.
- Every acceptance case lists all operations it exercises (`operations`).
"""
from pathlib import Path
import json

R = Path(__file__).resolve().parents[1]
C = R / 'docs/dev/design-input/contracts'


def load(name):
    return json.loads((C / name).read_text(encoding='utf8'))


def save(name, data):
    (C / name).write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding='utf-8')


ops_doc = load('operations.json'); ops = ops_doc['operations']; by_id = {o['id']: o for o in ops}
fields = load('fields.json'); responses = load('responses.json'); states = load('states.json')
acc = load('acceptance.json'); cases = acc['cases']; coverage = load('coverage.json')

# DI21 per-object invalidation
for oid in ['search_achievements', 'search_scholars', 'list_scholar_achievements']:
    o = by_id[oid]
    o['exceptions'] = o['exceptions'].replace('410 expired_or_revoked', '410 cursor_expired')
    if '逐页核对' not in o['success']:
        o['success'] += '；每页返回前逐项核对公开状态，移除已下架对象并给出visibility_adjusted与removed_in_page（DI21）'
o = by_id['get_edge_evidence']
for key in ['input_fields', 'required_inputs']:
    if 'public_visibility_version' in o[key]:
        o[key].remove('public_visibility_version')
o['exceptions'] = '410 cursor_expired; 422 invalid'
o['success'] = '返回构成边权的去重论文；逐篇核对公开状态，已下架论文不返回（DI21）'
for oid in ['get_statistics', 'get_collaboration_graph', 'get_shortest_path']:
    o = by_id[oid]
    if '受影响分片' not in o['success']:
        o['success'] += '；仅受下架影响的分片在重建期间返回503，其余照常（DI21）'
if not any('public_visibility_version' in o['input_fields'] for o in ops):
    fields.pop('public_visibility_version', None)
for t in ['AchievementSearchResult', 'ScholarSearchResult']:
    for k in ['visibility_adjusted', 'removed_in_page']:
        if k not in responses['types'][t]:
            responses['types'][t].append(k)
for t in ['StatisticsResult', 'GraphResult']:
    responses['types'][t] = [k for k in responses['types'][t] if k != 'public_visibility_version']
    if 'affected_partitions_rebuilt_at|null' not in responses['types'][t]:
        responses['types'][t].append('affected_partitions_rebuilt_at|null')

# DI32 new operations
def add_op(**kw):
    if kw['id'] in by_id:
        return
    kw.setdefault('mutates', True); kw.setdefault('conditional_inputs', [])
    kw['required_inputs'] = [f for f in kw['input_fields'] if f not in kw.get('optional_inputs', [])]
    kw.setdefault('optional_inputs', [])
    ops.append(kw); by_id[kw['id']] = kw

add_op(id='submit_privacy_request', requirements=['FR08', 'FR16'], use_cases=['UC03', 'UC06'], actor='visitor_or_authenticated',
       input_fields=['scholar_id', 'privacy_request_type', 'contact_email', 'control_channel', 'materials', 'reason'],
       output='PrivacyRequest', rules=['DI32', 'DI18'],
       success='创建submitted异议并通知合格管理员；不立即改变公开内容',
       exceptions='404 scholar_missing; 422 invalid_input; 429 rate')
add_op(id='decide_privacy_request', requirements=['FR08', 'FR15', 'FR16'], use_cases=['UC03', 'UC12'], actor='uninvolved_admin',
       input_fields=['privacy_request_id', 'expected_version', 'decision', 'reason'],
       output='PrivacyRequest', rules=['DI32', 'DI21', 'DI13'],
       success='approve hide_portal使学者hidden并撤销绑定(privacy_hidden)；approve correct_profile写字段级人工值；reject须理由；全部留审计',
       exceptions='403 involved; 409 version_or_state_conflict; 422 invalid_input')
add_op(id='release_binding', requirements=['FR11', 'FR15', 'FR16'], use_cases=['UC09', 'UC12'], actor='active_owner',
       input_fields=['scholar_id', 'expected_binding_version', 'reason'],
       output='OwnershipBinding', rules=['DI32'],
       success='本人active绑定转revoked(released)，立即收回编辑权限，不转移，公开门户保留',
       exceptions='403 not_owner; 409 stale_binding')

new_fields = {
    'privacy_request_type': {'type': 'string', 'enum': ['hide_portal', 'correct_profile', 'other'], 'definition': 'DI32'},
    'contact_email': {'type': 'string', 'format': 'email', 'max_length': 254, 'definition': 'DI32 contact for the requester; not published'},
    'privacy_request_id': {'type': 'string', 'format': 'uuid', 'definition': 'DI32'},
}
for k, v in new_fields.items():
    fields.setdefault(k, v)
responses['types'].setdefault('PrivacyRequest', ['id', 'scholar_id', 'type', 'status', 'decision|null', 'reason|null',
                                                 'materials(self/reviewer only)', 'version', 'created_at'])
responses['types'].setdefault('OwnershipBinding', ['id', 'scholar_id', 'account_id', 'status', 'revoke_reason|null', 'version',
                                                   'created_at', 'revoked_at|null'])
states.setdefault('privacy_request', {'states': ['submitted', 'approved', 'rejected', 'withdrawn'],
                                      'transitions': [['submitted', 'approve', 'approved'], ['submitted', 'reject', 'rejected'],
                                                      ['submitted', 'withdraw', 'withdrawn']]})
if ['active', 'release', 'revoked'] not in states['binding']['transitions']:
    states['binding']['transitions'] += [['active', 'release', 'revoked'], ['active', 'privacy_hide', 'revoked']]
by_id['decide_claim']['success'] = by_id['decide_claim']['success'].split('；第二个门户')[0] + '；第二个门户须有理由并先排除重复实体（DI32）'

# Acceptance: revised texts and new cases
def case(cid):
    return next(c for c in cases if c['id'] == cid)

c = case('AC12')
c['then'] = '详情404；旧游标对应页移除该对象并给出visibility_adjusted与removed_in_page；新查询即使索引未更新也不返回该对象；受影响统计/边不返回旧数据'
c = case('AC33')
c['given'] = '某机构一篇论文下架，相关统计分片尚未重建'
c['then'] = '受影响分片503 VIEW_REBUILDING且不返回旧聚合；未受影响的统计与关系照常返回；60秒内新版本恢复，否则告警'

def add_case(cid, fr, at, operation, given, when, then, operations):
    if any(x['id'] == cid for x in cases):
        return
    cases.append(dict(id=cid, requirements=fr.split(), original_acceptance=at.split(), operation=operation,
                      given=given, when=when, then=then, status='not_executed', operations=operations))

add_case('AC55', 'FR08 FR16', 'AT08 AT16', 'decide_privacy_request', '已绑定门户的学者经机构邮箱核实后提交hide_portal',
         '非涉事管理员批准；绑定所有者和异议人本人尝试审核',
         '本人审核403；批准后学者hidden，检索/门户/人员统计/合作边均不含该学者，成果仍可读但不链接门户；绑定revoked(privacy_hidden)；审计一条',
         ['submit_privacy_request', 'decide_privacy_request'])
add_case('AC56', 'FR11 FR15 FR16', 'AT11 AT15 AT16', 'release_binding', '账号持有active绑定和旧会话',
         '本人主动解除后用旧会话编辑门户，再次申请同一门户',
         '绑定revoked(released)；旧会话编辑403；门户仍公开；再次认领生成新申请并需验证和人工审批',
         ['release_binding', 'edit_portal', 'create_claim'])
add_case('AC57', 'FR09 FR10', 'AT09 AT10', 'decide_claim', '账号已绑定门户A，申请门户B且B疑似A的重复实体',
         '不写理由提交；写理由后管理员审核',
         '缺理由422；管理员判定重复实体时只能要求补充或驳回并转merge_scholars，不产生第二个绑定',
         ['create_claim', 'decide_claim', 'merge_scholars'])
add_case('AC58', 'FR04 FR12 FR16', 'AT04 AT12 AT16', 'merge_organizations', '两个机构实体指同一单位，各有论文',
         '管理员合并后检索、统计并访问旧机构ID',
         '旧ID重定向到保留ID；机构过滤与排名按合并后计数且同一成果只计1；历史映射可追溯',
         ['search_organizations', 'save_organization', 'merge_organizations', 'get_statistics'])
add_case('AC59', 'FR01 FR09', 'AT01 AT09', 'get_capabilities', 'SMTP与ORCID均未配置',
         '读取能力、注册、发起ORCID认领',
         'capabilities显示邮箱与ORCID渠道关闭、人工渠道开放；注册503 CHANNEL_UNAVAILABLE且不留半成品账号；start_orcid 503',
         ['get_capabilities', 'register', 'start_orcid'])

extra = {
    'AC01': ['register', 'activate_account', 'resend_activation', 'login', 'logout', 'get_session'],
    'AC02': ['set_account_status', 'list_accounts', 'edit_portal'],
    'AC03': ['request_password_reset', 'confirm_password_reset', 'change_password'],
    'AC07': ['stop_collection_task', 'resume_collection_task', 'get_collection_task', 'list_collection_tasks'],
    'AC09': ['create_scholar', 'link_contributor', 'search_scholars'],
    'AC10': ['save_topic', 'list_topics', 'save_classification_mapping', 'approve_classification_mapping', 'list_mappings',
             'reclassify_records', 'get_reclassification_task'],
    'AC13': ['search_scholars', 'get_scholar', 'list_scholar_achievements'],
    'AC14': ['create_claim', 'get_claim', 'list_claims'],
    'AC15': ['supplement_claim', 'start_orcid', 'complete_orcid', 'edit_portal'],
    'AC16': ['request_email_challenge', 'verify_email_challenge', 'decide_claim'],
    'AC19': ['save_submission', 'submit_submission', 'withdraw_submission', 'decide_submission',
             'list_submissions_and_corrections', 'get_submission_or_correction'],
    'AC25': ['create_ownership_dispute', 'withdraw_ownership_dispute', 'list_disputes', 'get_dispute', 'decide_ownership_dispute'],
    'AC28': ['get_shortest_path', 'get_edge_evidence'],
    'AC29': ['get_shortest_path', 'get_collaboration_graph'],
    'AC30': ['retry_dead_letter', 'list_dead_letters', 'list_notifications', 'read_notification'],
    'AC37': ['resolve_review_case', 'list_review_cases', 'get_review_case'],
    'AC38': ['set_manual_override', 'clear_manual_override'],
    'AC40': ['upload_import_file', 'preview_import', 'create_collection_task'],
    'AC48': ['save_correction', 'submit_correction', 'withdraw_correction'],
    'AC49': ['submit_governance_issue', 'resolve_review_case', 'set_contribution_status'],
    'AC54': ['save_source', 'set_source_status', 'list_sources'],
}
for c in cases:
    ops_list = list(dict.fromkeys([c['operation']] + c.get('operations', []) + extra.get(c['id'], [])))
    c['operations'] = ops_list
acc['version'] = '2.1'
acc['revision'] = '2026-11-17：AC12/AC33按DI21按对象失效修订；新增AC55—AC59；每个场景列出operations'

# coverage
for fr, entry in coverage['functional'].items():
    entry['operations'] = [o['id'] for o in ops if fr in o['requirements']]
    entry['cases'] = [c['id'] for c in cases if fr in c['requirements']]
coverage['use_cases'] = {uc: [o['id'] for o in ops if uc in o['use_cases']] for uc in coverage['use_cases']}
ops_doc['version'] = '2.1'
save('operations.json', ops_doc); save('fields.json', fields); save('responses.json', responses)
save('states.json', states); save('acceptance.json', acc); save('coverage.json', coverage)
print(f'{len(ops)} operations, {len(cases)} acceptance cases')
