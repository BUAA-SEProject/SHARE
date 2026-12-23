"""Apply Baseline 2.2 (2026-12-01) contract reconciliations and gap fixes.

Idempotent patch over docs/dev/design-input/contracts/*.json:
1. Fixes all internal contract gaps (including Codex final-gate P1 findings):
   - process_batch: adds required `batch_seq` for `(task_id, batch_seq)` receipt idempotency.
   - save_organization: adds optional `organization_id` (create=0 without ID, update>=1 with ID)
     and adds optional verified `email_domains` to `OrganizationSpec`.
   - merge_organizations: switches `expected_version` -> `expected_versions` (per-org map).
   - withdraw_privacy_request (#96): supports logged-in requester OR anonymous visitor via `withdraw_token`.
   - get_privacy_request (#97): reviewer/requester read endpoint enforcing conflict-of-interest avoidance.
   - decide_privacy_request: adds optional `patch` (conditionally required for `correct_profile` approval).
   - AchievementPage: replaces stale `public_visibility_version` with C10 scope envelope fields.
   - SessionView: adds `csrf_token` (returned alongside `X-CSRF-Token` header on login/get_session).
2. Aligns Change A (SP03/ADR07 weighted BM25) and Change B (DI20/DI21 index hit count `total`).
3. Adds/updates AC60 covering visitor withdrawal, involved-reviewer read rejection, and `correct_profile` patch.

Run `uv run --with jsonschema python3 scripts/validate_design_input.py` afterwards.
"""
from pathlib import Path
import json

R = Path(__file__).resolve().parents[1]
C = R / 'docs/dev/design-input/contracts'


def load(name):
    return json.loads((C / name).read_text(encoding='utf-8'))


def save(name, data):
    (C / name).write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def main():
    ops_doc = load('operations.json')
    ops = ops_doc['operations']
    by_id = {o['id']: o for o in ops}
    fields = load('fields.json')
    responses = load('responses.json')
    schemas = load('payload-schemas.json')
    acc = load('acceptance.json')
    cases = acc['cases']
    coverage = load('coverage.json')

    # 1. Add missing fields
    fields['organization_id'] = {
        'type': 'string',
        'format': 'uuid',
        'definition': 'DI06/DI14 机构平台 UUID；save_organization 创建时不传且 expected_version=0，更新时必填且 expected_version>=1',
    }
    fields['batch_seq'] = {
        'type': 'integer',
        'minimum': 1,
        'definition': 'DI09/ADR02 采集任务内从 1 递增的批次序号，与 task_id 组成唯一批次回执键',
    }
    fields['withdraw_token'] = {
        'type': 'string',
        'min_length': 16,
        'max_length': 128,
        'definition': 'DI32 匿名访客提交隐私异议后发至其已验证联系邮箱的一次性撤回令牌（已登录发起人可省略）',
    }

    # 2. Extend OrganizationSpec with verified institutional email_domains (P1 #8)
    org_spec = schemas['$defs']['OrganizationSpec']
    org_spec['properties']['email_domains'] = {
        'type': 'array',
        'maxItems': 50,
        'items': {
            'type': 'object',
            'additionalProperties': False,
            'required': ['domain', 'public_basis', 'verified_at', 'status'],
            'properties': {
                'domain': {'type': 'string', 'minLength': 3, 'maxLength': 253},
                'public_basis': {'type': 'string', 'minLength': 1, 'maxLength': 1000},
                'verified_at': {'type': 'string', 'format': 'date-time'},
                'status': {'type': 'string', 'enum': ['active', 'revoked']},
            },
        },
    }

    # 3. Patch process_batch
    pb = by_id['process_batch']
    if 'batch_seq' not in pb['input_fields']:
        pb['input_fields'].insert(2, 'batch_seq')
    if 'batch_seq' not in pb['required_inputs']:
        pb['required_inputs'].insert(2, 'batch_seq')
    pb['success'] = '按 (task_id, batch_seq) 唯一回执原子提交规范数据、来源、计数、进度和发布待办；重投返回原回执'

    # 4. Patch save_organization
    so = by_id['save_organization']
    if 'organization_id' not in so['input_fields']:
        so['input_fields'].insert(0, 'organization_id')
    if 'organization_id' not in so['optional_inputs']:
        so['optional_inputs'].insert(0, 'organization_id')
    so['conditional_inputs'] = ['create expected_version=0 without organization_id; update expected_version>=1 with organization_id']

    # 5. Patch merge_organizations
    mo = by_id['merge_organizations']
    mo['input_fields'] = ['organization_ids', 'survivor_id', 'expected_versions', 'reason']
    mo['required_inputs'] = ['organization_ids', 'survivor_id', 'expected_versions', 'reason']
    mo['optional_inputs'] = []
    mo['conditional_inputs'] = ['expected_versions must contain every UUID in organization_ids']

    # 6. Patch decide_privacy_request
    dpr = by_id['decide_privacy_request']
    if 'patch' not in dpr['input_fields']:
        dpr['input_fields'].append('patch')
    if 'patch' not in dpr['optional_inputs']:
        dpr['optional_inputs'].append('patch')
    dpr['conditional_inputs'] = ['patch required iff decision=approve and privacy_request_type=correct_profile']
    dpr['success'] = (
        'approve hide_portal使学者hidden并撤销绑定(privacy_hidden)；'
        'approve correct_profile按patch写入字段级人工值（不解析reason自由文本）；'
        'reject须理由；全部留审计'
    )

    # 7. Add/update withdraw_privacy_request (#96) supporting logged-in requester OR visitor withdraw_token
    wpr_def = {
        'id': 'withdraw_privacy_request',
        'requirements': ['FR08', 'FR16'],
        'use_cases': ['UC03', 'UC06'],
        'actor': 'requester_or_token_holder',
        'input_fields': ['privacy_request_id', 'expected_version', 'withdraw_token', 'reason'],
        'output': 'PrivacyRequest',
        'rules': ['DI32'],
        'success': '已登录原发起人凭会话或匿名发起人凭联系邮箱一次性withdraw_token将submitted态撤回转withdrawn，终态不可变更并留审计',
        'exceptions': '403 not_requester_or_invalid_token; 404 missing; 409 version_or_state_conflict; 422 invalid_input',
        'mutates': True,
        'required_inputs': ['privacy_request_id', 'expected_version'],
        'optional_inputs': ['withdraw_token', 'reason'],
        'conditional_inputs': ['withdraw_token required iff requester submitted anonymously without account session'],
    }
    if 'withdraw_privacy_request' in by_id:
        by_id['withdraw_privacy_request'].update(wpr_def)
    else:
        ops.append(wpr_def)
        by_id['withdraw_privacy_request'] = wpr_def

    # 8. Add get_privacy_request (#97) for self or uninvolved reviewer reading materials & current version
    gpr_def = {
        'id': 'get_privacy_request',
        'requirements': ['FR08', 'FR16'],
        'use_cases': ['UC03', 'UC06'],
        'actor': 'self_or_uninvolved_reviewer',
        'input_fields': ['privacy_request_id'],
        'output': 'PrivacyRequest',
        'rules': ['DI04', 'DI32'],
        'success': '经身份与回避检查后返回当前版本、状态及审核所需材料；涉事管理员返回403，无权私有读取返回404',
        'exceptions': '401 unauthenticated; 403 involved; 404 missing_or_unauthorized',
        'mutates': False,
        'required_inputs': ['privacy_request_id'],
        'optional_inputs': [],
        'conditional_inputs': [],
    }
    if 'get_privacy_request' in by_id:
        by_id['get_privacy_request'].update(gpr_def)
    else:
        ops.append(gpr_def)
        by_id['get_privacy_request'] = gpr_def

    # 9. Clean duplicated text & align Baseline 2.2 Change A & Change B
    by_id['search_achievements']['success'] = (
        '先过滤后按SP03(2.2)精确DOI/题名置顶与字段加权BM25排序；'
        'total为查询时刻索引命中数，每页返回前逐项核对权威公开状态，移除已下架对象并给出visibility_adjusted与removed_in_page（DI20/DI21）'
    )
    by_id['search_scholars']['success'] = (
        '不同学者ID分行，代表成果为最新2项；total为查询时刻索引命中数，'
        'search_query.mode必填且只能为scholar，不匹配422；每页返回前逐项核对权威公开状态并给出visibility_adjusted与removed_in_page（DI20/DI21）'
    )
    by_id['list_scholar_achievements']['success'] = (
        '仅已确认关联且已发布成果；沿用查询范围；total为查询时刻索引命中数，'
        'search_query.mode必填且只能为achievement，不匹配422；每页返回前逐项核对权威公开状态并给出visibility_adjusted与removed_in_page（DI20/DI21）'
    )
    by_id['get_statistics']['success'] = (
        '返回计数、排名、缺失量、覆盖率、版本和截止日期；受下架影响汇总未刷新完成前返回503 VIEW_REBUILDING，'
        '其余照常；跨维度组合过滤由权威表按成果ID去重兜底（DI21/DI22/ADR05）'
    )
    by_id['get_collaboration_graph']['success'] = (
        '返回最多200展示节点与完整计数；超5000节点或200000边422；下架后逐边核对证据，'
        '受影响预计算汇总重建期间返回503，其余照常（DI21/DI23）'
    )
    by_id['get_shortest_path']['success'] = (
        '在完整过滤子图上确定性BFS返回最短路径及边证据；下架后逐边核对公开状态，不暴露已下架论文（DI21/DI23）'
    )

    # 10. Fix AchievementPage & SessionView response envelopes
    responses['types']['AchievementPage'] = [
        'items:PublicAchievement[]',
        'next_cursor|null',
        'page_size',
        'total(index_or_query_count_at_first_page)',
        'data_scope',
        'real_count',
        'simulated_count',
        'data_version',
        'generated_at',
        'cutoff_at',
        'visibility_adjusted',
        'removed_in_page',
    ]
    if 'csrf_token' not in responses['types']['SessionView']:
        responses['types']['SessionView'].append('csrf_token')

    # 11. Update AC12/AC58/AC60
    by_ac = {c['id']: c for c in cases}
    by_ac['AC12']['then'] = (
        '详情404；旧游标对应页与新查询均逐页核对权威公开状态并移除该对象，给出visibility_adjusted与removed_in_page；'
        'total按索引查询时刻命中数报告且不暴露已下架对象详情；受影响统计/边不返回已下架数据'
    )
    by_ac['AC58']['when'] = '管理员提交 expected_versions 合并两个机构后，更新保留机构并执行检索、统计和旧机构 ID 访问'
    ac60 = {
        'id': 'AC60',
        'requirements': ['FR08', 'FR15', 'FR16'],
        'original_acceptance': ['AT08', 'AT15', 'AT16'],
        'operation': 'withdraw_privacy_request',
        'given': '匿名访客提交的异议A（持一次性withdraw_token）与登录用户提交的correct_profile异议B',
        'when': '他人尝试撤回A；原访客凭withdraw_token撤回A；涉事管理员与合格管理员分别调用get_privacy_request读取B；合格管理员以缺失patch和合法patch分别审批B',
        'then': '他人撤回403；原访客撤回A转withdrawn且不可再审批；涉事管理员读取B返回403，合格管理员可读材料与版本；B缺patch返回422，携合法patch批准后按DI13写入字段级人工值并留审计',
        'status': 'not_executed',
        'operations': ['submit_privacy_request', 'get_privacy_request', 'withdraw_privacy_request', 'decide_privacy_request'],
    }
    if 'AC60' in by_ac:
        by_ac['AC60'].update(ac60)
    else:
        cases.append(ac60)

    ops_doc['version'] = '2.2'
    acc['version'] = '2.2'
    acc['revision'] = '2026-12-01：基线2.2收敛与终审修补（97操作/115字段/60AC）；SP03改精确置顶+加权BM25，DI20明确total为索引查询时刻命中数'

    # 12. Refresh coverage.json
    for fr, entry in coverage['functional'].items():
        entry['operations'] = [o['id'] for o in ops if fr in o['requirements']]
        entry['cases'] = [c['id'] for c in cases if fr in c['requirements']]
    coverage['use_cases'] = {uc: [o['id'] for o in ops if uc in o['use_cases']] for uc in coverage['use_cases']}

    save('operations.json', ops_doc)
    save('fields.json', fields)
    save('responses.json', responses)
    save('payload-schemas.json', schemas)
    save('acceptance.json', acc)
    save('coverage.json', coverage)
    print(f'Patched to Baseline 2.2: {len(ops)} operations, {len(fields)} fields, {len(cases)} acceptance cases')


if __name__ == '__main__':
    main()
