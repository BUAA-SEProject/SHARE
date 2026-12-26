"""从基线 3.0 生成 138 项操作的路由表和 OpenAPI 3.1.0 契约。"""
from pathlib import Path
import json
import re

ROOT = Path(__file__).resolve().parents[1]
CONTRACT_DIR = ROOT / 'docs/dev/design-input/contracts'
OUT_DIR = ROOT / 'docs/dev/contracts'

VERSION = "3.0.0"

# 操作编号对应模块、阶段、暴露方式、方法、路径、权限与幂等键要求。
ROUTING = {
    'register': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/register', 'public', False),
    'activate_account': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/activate', 'public', False),
    'resend_activation': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/resend-activation', 'public', False),
    'login': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/login', 'public', False),
    'get_session': ('01-auth-sessions', 'wave1', 'http', 'GET', '/auth/session', 'session', False),
    'logout': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/logout', 'session', False),
    'change_password': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/password/change', 'session', True),
    'request_password_reset': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/password/reset-request', 'public', False),
    'confirm_password_reset': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/password/reset-confirm', 'public', False),
    'set_account_status': ('01-auth-sessions', 'wave1', 'http', 'POST', '/admin/accounts/{account_id}/status', 'admin', True),
    'set_admin_role': ('01-auth-sessions', 'wave1', 'internal_only', None, None, 'operator', True),
    'get_capabilities': ('01-auth-sessions', 'wave1', 'http', 'GET', '/capabilities', 'public', False),
    'list_accounts': ('01-auth-sessions', 'wave1', 'http', 'GET', '/admin/accounts', 'admin', False),
    'expire_pending_accounts': ('01-auth-sessions', 'wave2', 'internal_only', None, None, 'internal', False),
    'set_account_role': ('01-auth-sessions', 'wave1', 'http', 'POST', '/admin/accounts/{account_id}/role', 'admin', True),
    'list_sources': ('02-collection-control', 'wave1', 'http', 'GET', '/admin/sources', 'admin', False),
    'save_source': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/sources', 'admin', True),
    'set_source_status': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/sources/{source_id}/status', 'admin', True),
    'preview_import': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/import-previews', 'admin', True),
    'create_collection_task': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/collection-tasks', 'admin', True),
    'get_collection_task': ('02-collection-control', 'wave1', 'http', 'GET', '/admin/collection-tasks/{task_id}', 'admin', False),
    'stop_collection_task': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/collection-tasks/{task_id}/stop', 'admin', True),
    'resume_collection_task': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/collection-tasks/{task_id}/resume', 'admin', True),
    'list_collection_tasks': ('02-collection-control', 'wave1', 'http', 'GET', '/admin/collection-tasks', 'admin', False),
    'upload_import_file': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/import-files', 'admin', True),
    'get_source': ('02-collection-control', 'wave2', 'http', 'GET', '/admin/sources/{source_id}', 'admin', False),
    'get_collection_task_records': ('02-collection-control', 'wave2', 'http', 'GET', '/admin/collection-tasks/{task_id}/records', 'admin', False),
    'create_scholar': ('03-etl-pipeline', 'wave1', 'http', 'POST', '/admin/scholars', 'admin', True),
    'lookup_collection_entities': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/collection/lookup', 'admin', False),
    'estimate_collection_scope': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/admin/collection/estimate', 'admin', False),
    'ai_extract_awards': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/admin/ai/extract-awards', 'admin', False),
    'ai_list_scholar_candidates': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/ai/scholar-candidates', 'admin', False),
    'ai_disambiguate_scholars': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/admin/ai/disambiguate-scholars', 'admin', False),
    'ai_dismiss_candidate': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/admin/ai/dismiss-candidate', 'admin', False),
    'list_ai_governance_runs': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/ai/runs', 'admin', False),
    'get_ai_governance_run': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/ai/runs/{run_id}', 'admin', False),
    'list_ai_governance_run_items': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/ai/runs/{run_id}/items', 'admin', False),
    'get_ai_governance_overview': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/ai/governance/overview', 'admin', False),
    'update_ai_governance_policy': ('03-etl-pipeline', 'wave2', 'http', 'PUT', '/admin/ai/governance/policy', 'admin', False),
    'trigger_ai_governance_sweep': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/admin/ai/governance/sweep', 'admin', False),
    'list_ai_governance_cases': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/ai/governance/cases', 'admin', False),
    'decide_ai_governance_case': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/admin/ai/governance/cases/{case_id}/decide', 'admin', False),
    'list_ai_governance_decisions': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/admin/ai/governance/decisions', 'admin', False),
    'undo_ai_governance_decision': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/admin/ai/governance/decisions/{decision_id}/undo', 'admin', False),
    'list_suggested_contributions': ('03-etl-pipeline', 'wave2', 'http', 'GET', '/portal/suggested-contributions', 'session', False),
    'respond_suggested_contribution': ('03-etl-pipeline', 'wave2', 'http', 'POST', '/portal/suggested-contributions/{case_id}/respond', 'session', False),
    'search_achievements': ('04-search-projection', 'wave1', 'http', 'POST', '/search/achievements', 'public', False),
    'search_scholars': ('04-search-projection', 'wave1', 'http', 'POST', '/search/scholars', 'public', False),
    'get_achievement': ('04-search-projection', 'wave1', 'http', 'GET', '/achievements/{achievement_id}', 'public', False),
    'get_scholar': ('04-search-projection', 'wave1', 'http', 'GET', '/scholars/{scholar_id}', 'public', False),
    'list_scholar_achievements': ('04-search-projection', 'wave1', 'http', 'POST', '/scholars/{scholar_id}/achievements/search', 'public', False),
    'edit_portal': ('05-portal-claim', 'wave1', 'http', 'PATCH', '/scholars/{scholar_id}/portal', 'owner', True),
    'create_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims', 'session', True),
    'get_claim': ('05-portal-claim', 'wave1', 'http', 'GET', '/claims/{claim_id}', 'session', False),
    'list_claims': ('05-portal-claim', 'wave1', 'http', 'GET', '/claims', 'session', False),
    'request_email_challenge': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/email-challenges', 'session', True),
    'verify_email_challenge': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/email-verifications', 'session', True),
    'start_orcid': ('05-portal-claim', 'wave1', 'http', 'GET', '/claims/{claim_id}/orcid/start', 'session', False),
    'complete_orcid': ('05-portal-claim', 'wave1', 'http', 'GET', '/identity/orcid/callback', 'session', False),
    'record_manual_proof': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/manual-control-evidence', 'admin', True),
    'supplement_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/evidence', 'session', True),
    'withdraw_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/withdraw', 'session', True),
    'decide_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/decision', 'admin', True),
    'create_ownership_dispute': ('05-portal-claim', 'wave2', 'http', 'POST', '/ownership-disputes', 'session', True),
    'withdraw_ownership_dispute': ('05-portal-claim', 'wave2', 'http', 'POST', '/ownership-disputes/{dispute_id}/withdraw', 'session', True),
    'decide_ownership_dispute': ('05-portal-claim', 'wave2', 'http', 'POST', '/admin/ownership-disputes/{dispute_id}/decision', 'admin', True),
    'list_disputes': ('05-portal-claim', 'wave2', 'http', 'GET', '/ownership-disputes', 'session', False),
    'get_dispute': ('05-portal-claim', 'wave2', 'http', 'GET', '/ownership-disputes/{dispute_id}', 'session', False),
    'release_binding': ('05-portal-claim', 'wave1', 'http', 'POST', '/scholars/{scholar_id}/binding/release', 'owner', True),
    'get_scholar_portal': ('05-portal-claim', 'wave1', 'http', 'GET', '/scholars/{scholar_id}/portal', 'owner', False),
    'get_scholar_binding_status': ('05-portal-claim', 'wave1', 'http', 'GET', '/scholars/{scholar_id}/binding-status', 'session', False),
    'list_review_cases': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/admin/review-cases', 'admin', False),
    'resolve_review_case': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/review-cases/{case_id}/resolve', 'admin', True),
    'link_contributor': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/contributions/{contribution_id}/link', 'admin', True),
    'save_topic': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/topics', 'admin', True),
    'save_classification_mapping': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/classification-mappings', 'admin', True),
    'approve_classification_mapping': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/classification-mappings/{mapping_id}/approve', 'admin', True),
    'reclassify_records': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/reclassification-tasks', 'admin', True),
    'save_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/submissions', 'owner', True),
    'submit_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/submissions/{submission_id}/submit', 'owner', True),
    'withdraw_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/submissions/{submission_id}/withdraw', 'owner', True),
    'decide_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/submissions/{submission_id}/decision', 'admin', True),
    'save_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/corrections', 'owner', True),
    'submit_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/corrections/{correction_id}/submit', 'owner', True),
    'withdraw_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/corrections/{correction_id}/withdraw', 'owner', True),
    'decide_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/corrections/{correction_id}/decision', 'admin', True),
    'get_submission_or_correction': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/change-requests/{record_type}/{record_id}', 'session', False),
    'list_submissions_and_corrections': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/change-requests', 'session', False),
    'set_publication': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/publications/status', 'admin', True),
    'merge_achievements': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/achievements/merge', 'admin', True),
    'split_achievement': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/achievements/{achievement_id}/split', 'admin', True),
    'merge_scholars': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/scholars/merge', 'admin', True),
    'split_scholar': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/scholars/{scholar_id}/split', 'admin', True),
    'clear_manual_override': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/field-decisions/clear', 'admin', True),
    'list_topics': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/topics', 'public', False),
    'search_organizations': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/organizations', 'public', False),
    'get_review_case': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/review-cases/{case_id}', 'session', False),
    'list_mappings': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/admin/classification-mappings', 'admin', False),
    'get_reclassification_task': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/admin/reclassification-tasks/{task_id}', 'admin', False),
    'set_manual_override': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/field-decisions/manual', 'admin', True),
    'reject_candidate': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/candidates/reject', 'admin', True),
    'set_contribution_status': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/contributions/{contribution_id}/status', 'admin', True),
    'retire_classification_mapping': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/classification-mappings/{mapping_id}/retire', 'admin', True),
    'submit_governance_issue': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/governance-issues', 'owner', True),
    'save_organization': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/organizations', 'admin', True),
    'merge_organizations': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/organizations/merge', 'admin', True),
    'submit_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/privacy-requests', 'public', True),
    'decide_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/privacy-requests/{privacy_request_id}/decision', 'admin', True),
    'withdraw_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/privacy-requests/{privacy_request_id}/withdraw', 'public_or_session', True),
    'get_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/privacy-requests/{privacy_request_id}', 'session', False),
    'get_correction_target': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/correction-targets/{target_type}/{target_id}', 'session', False),
    'get_admin_entity_context': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/admin/entities/{entity_type}/{entity_id}', 'admin', False),
    'get_admin_organization': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/admin/organizations/{org_id}', 'admin', False),
    'list_admin_privacy_requests': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/admin/privacy-requests', 'admin', False),
    'batch_link_contributions': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/contributions/batch-link', 'admin', True),
    'get_statistics': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/statistics/query', 'public', False),
    'get_collaboration_graph': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/collaboration/graph', 'public', False),
    'get_shortest_path': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/collaboration/shortest-path', 'public', False),
    'get_edge_evidence': ('07-stats-coauthor', 'wave1', 'http', 'GET', '/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence', 'public', False),
    'get_scholar_collaboration': ('07-stats-coauthor', 'wave2', 'http', 'GET', '/collaboration/scholars/{scholar_id}', 'public', False),
    'find_direct_collaboration_path': ('07-stats-coauthor', 'wave2', 'http', 'POST', '/collaboration/path-direct', 'public', False),
    'get_collaboration_overview': ('07-stats-coauthor', 'wave2', 'http', 'GET', '/collaboration/overview', 'public', False),
    'get_collaboration_teams': ('07-stats-coauthor', 'wave2', 'http', 'GET', '/collaboration/teams', 'public', False),
    'get_collaboration_team_detail': ('07-stats-coauthor', 'wave2', 'http', 'GET', '/collaboration/teams/{team_id}', 'public', False),
    'get_collaboration_team_edge_evidence': ('07-stats-coauthor', 'wave2', 'http', 'GET', '/collaboration/team-edges/{source_team_id}/{target_team_id}/evidence', 'public', False),
    'get_keyword_insights': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/statistics/keyword-insights', 'public', False),
    'get_public_home_overview': ('07-stats-coauthor', 'wave1', 'http', 'GET', '/public/home-overview', 'public', False),
    'find_collaboration_path': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/collaboration/path', 'public', False),
    'list_notifications': ('08-audit-ops', 'wave1', 'http', 'GET', '/notifications', 'session', False),
    'read_notification': ('08-audit-ops', 'wave1', 'http', 'POST', '/notifications/{notification_id}/read', 'session', True),
    'retry_dead_letter': ('08-audit-ops', 'wave2', 'http', 'POST', '/admin/delivery-dead-letters/{delivery_attempt_id}/retry', 'admin', True),
    'query_audit': ('08-audit-ops', 'wave1', 'http', 'GET', '/admin/audit-logs', 'admin', False),
    'list_dead_letters': ('08-audit-ops', 'wave2', 'http', 'GET', '/admin/delivery-dead-letters', 'admin', False),
    'get_admin_overview': ('08-audit-ops', 'wave2', 'http', 'GET', '/admin/overview', 'admin', False),
    'list_admin_inbox': ('08-audit-ops', 'wave1', 'http', 'GET', '/admin/inbox', 'admin', False),
    'get_audit_log': ('08-audit-ops', 'wave1', 'http', 'GET', '/admin/audit-logs/{audit_id}', 'admin', False),
    'generate_benchmark_dataset': ('08-audit-ops', 'wave2', 'internal_only', None, None, 'operator', False),
    'get_health': ('08-audit-ops', 'wave1', 'http', 'GET', '/health', 'public', False),
}

def field_to_schema(fname, fdef, payload_defs):
    if fname == 'expected_versions':
        return {
            'type': 'object',
            'minProperties': 1,
            'additionalProperties': {'type': 'integer', 'minimum': 1},
            'description': fdef.get('definition', 'UUID -> current integer version map'),
        }
    if fname == 'source_record_version':
        return {
            'type': 'object',
            'additionalProperties': False,
            'required': ['source_record_id', 'version'],
            'properties': {
                'source_record_id': {'type': 'string', 'format': 'uuid'},
                'version': {'type': 'integer', 'minimum': 1},
            },
            'description': fdef.get('definition', 'source_record_id:uuid and version:integer>=1'),
        }
    if 'schema' in fdef:
        ref_name = fdef['schema'].split('/')[-1]
        ref_def = payload_defs.get(ref_name, {})
        # 数组定义直接引用，避免多包一层。
        if fdef.get('type') == 'array' and ref_def.get('type') != 'array':
            return {'type': 'array', 'items': {'$ref': f'#/components/schemas/{ref_name}'}}
        return {'$ref': f'#/components/schemas/{ref_name}'}
    if 'items_schema' in fdef:
        ref_name = fdef['items_schema'].split('/')[-1]
        s = {'type': 'array', 'items': {'$ref': f'#/components/schemas/{ref_name}'}}
        if 'min_items' in fdef:
            s['minItems'] = fdef['min_items']
        if 'max_items' in fdef:
            s['maxItems'] = fdef['max_items']
        return s
    t = fdef.get('type', 'string')
    if t == 'array':
        item_t = fdef.get('items', 'string')
        item_schema = {'type': 'string', 'format': 'uuid'} if item_t == 'uuid' else {'type': 'string'}
        s = {'type': 'array', 'items': item_schema}
        if 'min_items' in fdef:
            s['minItems'] = fdef['min_items']
        if 'max_items' in fdef:
            s['maxItems'] = fdef['max_items']
        return s
    s = {'type': t if t in ('string', 'integer', 'number', 'boolean', 'object') else 'string'}
    if s['type'] == 'object':
        s['additionalProperties'] = True
    for k_src, k_dst in [('format', 'format'), ('enum', 'enum'), ('minimum', 'minimum'), ('maximum', 'maximum'),
                         ('min_length', 'minLength'), ('max_length', 'maxLength')]:
        if k_src in fdef:
            s[k_dst] = fdef[k_src]
    if 'definition' in fdef:
        s['description'] = fdef['definition']
    return s


def main():
    ops = json.loads((CONTRACT_DIR / 'operations.json').read_text(encoding='utf-8'))['operations']
    fields = json.loads((CONTRACT_DIR / 'fields.json').read_text(encoding='utf-8'))
    responses = json.loads((CONTRACT_DIR / 'responses.json').read_text(encoding='utf-8'))['types']
    payload_defs = json.loads((CONTRACT_DIR / 'payload-schemas.json').read_text(encoding='utf-8'))['$defs']

    op_ids = {o['id'] for o in ops}
    routing_ids = set(ROUTING.keys())
    missing = sorted(op_ids - routing_ids)
    extra = sorted(routing_ids - op_ids)
    assert not missing and not extra, f'Mismatch: missing={missing}, extra={extra}'

    assert len(ops) == len(op_ids) == 138
    seen_endpoints = {}
    routing_records = []
    paths = {}
    internal_ops = []

    for o in ops:
        oid = o['id']
        module, wave, exposure, method, path, auth, idempotent = ROUTING[oid]
        rec = {
            'operation_id': oid,
            'module': module,
            'wave': wave,
            'exposure': exposure,
            'method': method,
            'path': f'/api/v1{path}' if path else None,
            'auth': auth,
            'idempotent': idempotent,
            'mutates': o['mutates'],
            'actor': o['actor'],
            'output': o['output'],
            'requirements': o['requirements'],
            'use_cases': o['use_cases'],
            'rules': o['rules'],
        }
        routing_records.append(rec)

        if exposure == 'internal_only':
            internal_ops.append(rec)
            continue

        key = (method, path)
        assert key not in seen_endpoints, f'Duplicate endpoint {key}: {seen_endpoints[key]} vs {oid}'
        seen_endpoints[key] = oid

        path_params = re.findall(r'\{([^}]+)\}', path)
        parameters = []
        parameter_schemas = o.get('parameter_schemas', {})
        for pp in path_params:
            fdef = fields.get(pp, {'type': 'string', 'format': 'uuid'})
            parameters.append({
                'name': pp,
                'in': 'path',
                'required': True,
                'schema': parameter_schemas.get(pp) or field_to_schema(pp, fdef, payload_defs),
            })

        if idempotent:
            parameters.append({
                'name': 'Idempotency-Key',
                'in': 'header',
                'required': True,
                'description': '24小时幂等键（DI17：16–128个可见ASCII字符；作用域=操作者+操作+目标ID+键）',
                'schema': {
                    'type': 'string',
                    'minLength': 16,
                    'maxLength': 128,
                    'pattern': '^[\\x21-\\x7E]{16,128}$',
                },
            })

        remaining = [f for f in o['input_fields'] if f not in path_params]
        request_body = None
        if oid == 'upload_import_file':
            request_body = {
                'required': True,
                'content': {
                    'multipart/form-data': {
                        'schema': {
                            'type': 'object',
                            'additionalProperties': False,
                            'required': ['file_bytes', 'declared_format'],
                            'properties': {
                                'file_bytes': {'type': 'string', 'format': 'binary', 'description': '实际上传文件字节（≤20MiB）'},
                                'declared_format': {'type': 'string', 'enum': ['jsonl', 'pdf']},
                            },
                        }
                    }
                },
            }
        elif method in ('GET', 'DELETE'):
            for rf in remaining:
                parameters.append({
                    'name': rf,
                    'in': 'query',
                    'required': rf in o['required_inputs'],
                    'schema': parameter_schemas.get(rf) or field_to_schema(rf, fields[rf], payload_defs),
                })
        elif 'body_schema' in o:
            body = payload_defs[o['body_schema']]
            if o['body_schema'] == 'KeywordInsightsQuery':
                body = {'$ref': '#/$defs/KeywordInsightsQuery'}
            request_body = {
                'required': o.get('body_required', True),
                'content': {'application/json': {'schema': body}},
            }
        elif remaining:
            props = {rf: field_to_schema(rf, fields[rf], payload_defs) for rf in remaining}
            req_list = [rf for rf in remaining if rf in o['required_inputs']]
            body_schema = {
                'type': 'object',
                'additionalProperties': False,
                'properties': props,
            }
            if req_list:
                body_schema['required'] = req_list
            request_body = {
                'required': bool(req_list),
                'content': {'application/json': {'schema': body_schema}},
            }

        if auth == 'public':
            security = []
        elif auth == 'public_or_session':
            security = [{}, {'sessionCookie': [], 'csrfHeader': []}]
        elif method != 'GET':
            security = [{'sessionCookie': [], 'csrfHeader': []}]
        else:
            security = [{'sessionCookie': []}]

        base_headers = {
            'X-Request-Id': {'required': True, 'schema': {'type': 'string'}},
            'Cache-Control': {'required': True, 'schema': {'type': 'string', 'enum': ['no-store']}},
        }
        if oid in ('login', 'get_session'):
            base_headers['X-CSRF-Token'] = {
                'required': True,
                'description': '同源写请求须在 X-CSRF-Token 请求头回传该值（同步包含在 SessionView.csrf_token）',
                'schema': {'type': 'string', 'minLength': 16},
            }

        if oid in ('start_orcid', 'complete_orcid'):
            loc_desc = (
                '302 重定向至 ORCID 官方授权页' if oid == 'start_orcid'
                else '302 重定向至不含 code/state 的同源认领结果页（如 /console/claims/{claim_id}?orcid=verified）'
            )
            resp_obj = {
                '302': {
                    'description': loc_desc,
                    'headers': {
                        **base_headers,
                        'Location': {'required': True, 'schema': {'type': 'string', 'format': 'uri'}},
                    },
                },
                'default': {
                    'description': o['exceptions'],
                    'content': {'application/json': {'schema': {'$ref': '#/components/schemas/ErrorResponse'}}},
                },
            }
        else:
            success_code = (
                '201' if oid in ('register', 'create_claim', 'create_ownership_dispute', 'create_scholar', 'submit_privacy_request', 'upload_import_file')
                else ('202' if oid == 'create_collection_task' else '200')
            )
            success_code = o.get('success_status', success_code)
            resp_obj = {
                success_code: {
                    'description': o['success'],
                    'headers': base_headers,
                    'content': {
                        'application/json': {
                            'schema': {'$ref': f"#/components/schemas/Resp_{o['output']}"}
                        }
                    },
                },
                'default': {
                    'description': o['exceptions'],
                    'content': {
                        'application/json': {
                            'schema': {'$ref': '#/components/schemas/ErrorResponse'}
                        }
                    },
                },
            }

        for code in o.get('error_statuses', []):
            if oid == 'undo_ai_governance_decision' and code == '409':
                resp_obj[code] = {
                    'description': '存在后续依赖，撤销事务已回滚。',
                    'content': {'application/json': {'schema': {'$ref': '#/components/schemas/AiUndoConflict'}}},
                }
            elif code in o.get('text_errors', []):
                # Axum 的 Path 和 Query 提取失败时直接返回文本。
                content = {'text/plain': {'schema': {'type': 'string'}}}
                if 'body_schema' in o and oid != 'trigger_ai_governance_sweep':
                    content.update(resp_obj['default']['content'])
                resp_obj[code] = {'description': '参数或 JSON 格式错误', 'content': content}
            else:
                resp_obj[code] = resp_obj['default']

        op_obj = {
            'operationId': oid,
            'tags': [module],
            'summary': f"{oid} ({wave})",
            'description': f"{o['success']}\n\n规则：{', '.join(o['rules'])}；异常：{o['exceptions']}",
            'x-share-module': module,
            'x-share-wave': wave,
            'x-share-rules': o['rules'],
            'x-share-requirements': o['requirements'],
            'security': security,
            'responses': resp_obj,
        }
        if parameters:
            op_obj['parameters'] = parameters
        if request_body:
            op_obj['requestBody'] = request_body

        paths.setdefault(path, {})[method.lower()] = op_obj

    def rewrite_refs(obj):
        if isinstance(obj, dict):
            return {
                k: (v.replace('#/$defs/', '#/components/schemas/') if k == '$ref' and isinstance(v, str) else rewrite_refs(v))
                for k, v in obj.items()
            }
        if isinstance(obj, list):
            return [rewrite_refs(x) for x in obj]
        return obj

    assert len(paths) > 0 and len(seen_endpoints) == 135 and len(internal_ops) == 3
    comp_schemas = rewrite_refs(payload_defs)
    for name, declarations in responses.items():
        comp_schemas['Resp_' + name]['x-share-fields'] = declarations

    openapi = {
        'openapi': '3.1.0',
        'info': {
            'title': 'SHARE 学术成果分享平台统一 API 契约',
            'version': VERSION,
            'description': (
                '基线 3.0 与架构 2.0，DI01—DI36，共 135 项 HTTP 操作和 3 项内部操作。'
                '统一采用公开小写 UUID 标识、PostgreSQL 服务端 Cookie 会话 + CSRF Token（由 login/get_session 返回 X-CSRF-Token 头与 csrf_token 字段）、'
                '24 小时 Idempotency-Key（16–128 可见 ASCII）与严格未知字段拒绝。'
            ),
        },
        'servers': [{'url': '/api/v1', 'description': '同源 API 前缀'}],
        'components': {
            'securitySchemes': {
                'sessionCookie': {'type': 'apiKey', 'in': 'cookie', 'name': 'share_session'},
                'csrfHeader': {'type': 'apiKey', 'in': 'header', 'name': 'X-CSRF-Token'},
            },
            'schemas': comp_schemas,
        },
        'paths': rewrite_refs(dict(sorted(paths.items()))),
        'x-internal-operations': internal_ops,
    }

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / 'operation-routing.json').write_text(
        json.dumps({
            'version': VERSION,
            'total_operations': len(routing_records),
            'http_operations': len(routing_records) - len(internal_ops),
            'internal_only_operations': len(internal_ops),
            'operations': routing_records,
        }, ensure_ascii=False, indent=2) + '\n',
        encoding='utf-8',
    )
    (OUT_DIR / 'openapi.json').write_text(
        json.dumps(openapi, ensure_ascii=False, indent=2) + '\n',
        encoding='utf-8',
    )
    print(f'生成 OpenAPI 3.1.0，共 {len(paths)} 条路径、{len(seen_endpoints)} 项 HTTP 操作和 {len(internal_ops)} 项内部操作')


if __name__ == '__main__':
    main()
