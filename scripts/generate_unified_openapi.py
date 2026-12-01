"""Generate unified operation-routing.json and OpenAPI 3.1.0 contract from Baseline 2.2.

Guarantees 100% 1-to-1 bijection between docs/dev/design-input/contracts/operations.json (97 ops),
docs/dev/contracts/operation-routing.json, and docs/dev/contracts/openapi.json.
Preserves all 12 normative claim/dispute routes from 04-认领认证接口与规模验收.md.
Generates real typed JSON Schema properties for all Resp_* response objects (no Record<string, never>).
"""
from pathlib import Path
import json
import re

ROOT = Path(__file__).resolve().parents[1]
CONTRACT_DIR = ROOT / 'docs/dev/design-input/contracts'
OUT_DIR = ROOT / 'docs/dev/contracts'

# Canonical routing table: op_id -> (module, wave, exposure, method, path, auth, idempotent)
ROUTING = {
    # 01-auth-sessions (14 ops)
    'register': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/register', 'public', False),
    'activate_account': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/activate', 'public', False),
    'resend_activation': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/resend-activation', 'public', False),
    'login': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/login', 'public', False),
    'get_session': ('01-auth-sessions', 'wave1', 'http', 'GET', '/auth/session', 'session', False),
    'logout': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/logout', 'session', False),
    'change_password': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/password/change', 'session', True),
    'request_password_reset': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/password/reset-request', 'public', False),
    'confirm_password_reset': ('01-auth-sessions', 'wave1', 'http', 'POST', '/auth/password/reset-confirm', 'public', False),
    'get_capabilities': ('01-auth-sessions', 'wave1', 'http', 'GET', '/capabilities', 'public', False),
    'list_accounts': ('01-auth-sessions', 'wave1', 'http', 'GET', '/admin/accounts', 'admin', False),
    'set_account_status': ('01-auth-sessions', 'wave1', 'http', 'POST', '/admin/accounts/{account_id}/status', 'admin', True),
    'set_admin_role': ('01-auth-sessions', 'wave1', 'internal_only', None, None, 'operator', True),
    'expire_pending_accounts': ('01-auth-sessions', 'wave2', 'internal_only', None, None, 'internal', False),

    # 02-collection-control (10 ops)
    'list_sources': ('02-collection-control', 'wave1', 'http', 'GET', '/admin/sources', 'admin', False),
    'save_source': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/sources', 'admin', True),
    'set_source_status': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/sources/{source_id}/status', 'admin', True),
    'upload_import_file': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/import-files', 'admin', True),
    'preview_import': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/import-previews', 'admin', True),
    'list_collection_tasks': ('02-collection-control', 'wave1', 'http', 'GET', '/admin/collection-tasks', 'admin', False),
    'create_collection_task': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/collection-tasks', 'admin', True),
    'get_collection_task': ('02-collection-control', 'wave1', 'http', 'GET', '/admin/collection-tasks/{task_id}', 'admin', False),
    'stop_collection_task': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/collection-tasks/{task_id}/stop', 'admin', True),
    'resume_collection_task': ('02-collection-control', 'wave1', 'http', 'POST', '/admin/collection-tasks/{task_id}/resume', 'admin', True),

    # 03-etl-pipeline (2 ops)
    'process_batch': ('03-etl-pipeline', 'wave1', 'internal_only', None, None, 'internal', True),
    'create_scholar': ('03-etl-pipeline', 'wave1', 'http', 'POST', '/admin/scholars', 'admin', True),

    # 04-search-projection (5 ops)
    'search_achievements': ('04-search-projection', 'wave1', 'http', 'POST', '/search/achievements', 'public', False),
    'search_scholars': ('04-search-projection', 'wave1', 'http', 'POST', '/search/scholars', 'public', False),
    'get_achievement': ('04-search-projection', 'wave1', 'http', 'GET', '/achievements/{achievement_id}', 'public', False),
    'get_scholar': ('04-search-projection', 'wave1', 'http', 'GET', '/scholars/{scholar_id}', 'public', False),
    'list_scholar_achievements': ('04-search-projection', 'wave1', 'http', 'POST', '/scholars/{scholar_id}/achievements/search', 'public', False),

    # 05-portal-claim (18 ops — preserves all 12 normative routes from 04-认领认证接口与规模验收.md)
    'edit_portal': ('05-portal-claim', 'wave1', 'http', 'PATCH', '/scholars/{scholar_id}/portal', 'owner', True),
    'release_binding': ('05-portal-claim', 'wave1', 'http', 'POST', '/scholars/{scholar_id}/binding/release', 'owner', True),
    'create_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims', 'session', True),
    'list_claims': ('05-portal-claim', 'wave1', 'http', 'GET', '/claims', 'session', False),
    'get_claim': ('05-portal-claim', 'wave1', 'http', 'GET', '/claims/{claim_id}', 'session', False),
    'request_email_challenge': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/email-challenges', 'session', True),
    'verify_email_challenge': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/email-verifications', 'session', True),
    'start_orcid': ('05-portal-claim', 'wave1', 'http', 'GET', '/claims/{claim_id}/orcid/start', 'session', False),
    'complete_orcid': ('05-portal-claim', 'wave1', 'http', 'GET', '/identity/orcid/callback', 'session', False),
    'record_manual_proof': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/manual-control-evidence', 'admin', True),
    'supplement_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/evidence', 'session', True),
    'withdraw_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/withdraw', 'session', True),
    'decide_claim': ('05-portal-claim', 'wave1', 'http', 'POST', '/claims/{claim_id}/decision', 'admin', True),
    'create_ownership_dispute': ('05-portal-claim', 'wave2', 'http', 'POST', '/ownership-disputes', 'session', True),
    'list_disputes': ('05-portal-claim', 'wave2', 'http', 'GET', '/ownership-disputes', 'session', False),
    'get_dispute': ('05-portal-claim', 'wave2', 'http', 'GET', '/ownership-disputes/{dispute_id}', 'session', False),
    'withdraw_ownership_dispute': ('05-portal-claim', 'wave2', 'http', 'POST', '/ownership-disputes/{dispute_id}/withdraw', 'session', True),
    'decide_ownership_dispute': ('05-portal-claim', 'wave2', 'http', 'POST', '/admin/ownership-disputes/{dispute_id}/decision', 'admin', True),

    # 06-governance-taxonomy (39 ops)
    'list_topics': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/topics', 'public', False),
    'search_organizations': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/organizations', 'public', False),
    'save_topic': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/topics', 'admin', True),
    'list_mappings': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/admin/classification-mappings', 'admin', False),
    'save_classification_mapping': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/classification-mappings', 'admin', True),
    'approve_classification_mapping': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/classification-mappings/{mapping_id}/approve', 'admin', True),
    'retire_classification_mapping': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/classification-mappings/{mapping_id}/retire', 'admin', True),
    'reclassify_records': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/reclassification-tasks', 'admin', True),
    'get_reclassification_task': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/admin/reclassification-tasks/{task_id}', 'admin', False),
    'save_organization': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/organizations', 'admin', True),
    'merge_organizations': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/organizations/merge', 'admin', True),
    'list_review_cases': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/admin/review-cases', 'admin', False),
    'get_review_case': ('06-governance-taxonomy', 'wave1', 'http', 'GET', '/review-cases/{case_id}', 'session', False),
    'resolve_review_case': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/review-cases/{case_id}/resolve', 'admin', True),
    'submit_governance_issue': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/governance-issues', 'owner', True),
    'link_contributor': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/contributions/{contribution_id}/link', 'admin', True),
    'set_contribution_status': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/contributions/{contribution_id}/status', 'admin', True),
    'set_publication': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/publications/status', 'admin', True),
    'reject_candidate': ('06-governance-taxonomy', 'wave1', 'http', 'POST', '/admin/candidates/reject', 'admin', True),
    'merge_achievements': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/achievements/merge', 'admin', True),
    'split_achievement': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/achievements/{achievement_id}/split', 'admin', True),
    'merge_scholars': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/scholars/merge', 'admin', True),
    'split_scholar': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/scholars/{scholar_id}/split', 'admin', True),
    'set_manual_override': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/field-decisions/manual', 'admin', True),
    'clear_manual_override': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/field-decisions/clear', 'admin', True),
    'save_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/submissions', 'owner', True),
    'submit_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/submissions/{submission_id}/submit', 'owner', True),
    'withdraw_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/submissions/{submission_id}/withdraw', 'owner', True),
    'decide_submission': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/submissions/{submission_id}/decision', 'admin', True),
    'save_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/corrections', 'owner', True),
    'submit_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/corrections/{correction_id}/submit', 'owner', True),
    'withdraw_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/corrections/{correction_id}/withdraw', 'owner', True),
    'decide_correction': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/corrections/{correction_id}/decision', 'admin', True),
    'list_submissions_and_corrections': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/change-requests', 'session', False),
    'get_submission_or_correction': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/change-requests/{record_type}/{record_id}', 'session', False),
    'submit_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/privacy-requests', 'public', True),
    'get_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'GET', '/privacy-requests/{privacy_request_id}', 'session', False),
    'withdraw_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/privacy-requests/{privacy_request_id}/withdraw', 'public_or_session', True),
    'decide_privacy_request': ('06-governance-taxonomy', 'wave2', 'http', 'POST', '/admin/privacy-requests/{privacy_request_id}/decision', 'admin', True),

    # 07-stats-coauthor (4 ops — Wave 1 priority)
    'get_statistics': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/statistics/query', 'public', False),
    'get_collaboration_graph': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/collaboration/graph', 'public', False),
    'get_shortest_path': ('07-stats-coauthor', 'wave1', 'http', 'POST', '/collaboration/shortest-path', 'public', False),
    'get_edge_evidence': ('07-stats-coauthor', 'wave1', 'http', 'GET', '/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence', 'public', False),

    # 08-audit-ops (5 ops)
    'list_notifications': ('08-audit-ops', 'wave1', 'http', 'GET', '/notifications', 'session', False),
    'read_notification': ('08-audit-ops', 'wave1', 'http', 'POST', '/notifications/{notification_id}/read', 'session', True),
    'list_dead_letters': ('08-audit-ops', 'wave2', 'http', 'GET', '/admin/delivery-dead-letters', 'admin', False),
    'retry_dead_letter': ('08-audit-ops', 'wave2', 'http', 'POST', '/admin/delivery-dead-letters/{delivery_attempt_id}/retry', 'admin', True),
    'query_audit': ('08-audit-ops', 'wave1', 'http', 'GET', '/admin/audit-logs', 'admin', False),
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
        # If target $def is already an array (e.g., FieldPatch), reference directly without double-wrapping!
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


def _resolve_named_ref(type_name, payload_defs, resp_names):
    if type_name in payload_defs:
        return {'$ref': f'#/components/schemas/{type_name}'}
    if type_name in resp_names:
        return {'$ref': f'#/components/schemas/Resp_{type_name}'}
    return None


def parse_response_field_schema(raw_expr, payload_defs, resp_names):
    """Parse responses.json field declarations like 'items:PublicAchievement[]', 'found:boolean',
    'kind=detail|merged|split', or 'next_cursor|null' into strict OpenAPI 3.1.0 property schemas."""
    note = ''
    expr = raw_expr.strip()
    m_paren = re.search(r'\(([^)]+)\)$', expr)
    if m_paren:
        note = m_paren.group(1)
        expr = expr[:m_paren.start()].strip()

    nullable = False
    if expr.endswith('|null'):
        nullable = True
        expr = expr[:-5].strip()
    elif '|null' in expr:
        nullable = True
        expr = expr.replace('|null', '').strip()

    # Handle literal/enum shorthand like 'kind=detail|merged|split' or 'status=pending'
    if '=' in expr and ':' not in expr.split('=', 1)[0]:
        name, raw_enum = [p.strip() for p in expr.split('=', 1)]
        enum_vals = [v.strip() for v in raw_enum.split('|') if v.strip()]
        schema = {'type': 'string', 'enum': enum_vals}
        if nullable:
            schema = {'anyOf': [schema, {'type': 'null'}]}
        if note:
            schema['description'] = note
        return name, schema

    type_hint = None
    if ':' in expr:
        name, type_hint = [p.strip() for p in expr.split(':', 1)]
    else:
        name = expr

    # Handle inline tuple/object shorthand like nodes:[id,name,degree] or edges:[source_id,target_id,evidence_total]
    if type_hint and type_hint.startswith('[') and type_hint.endswith(']'):
        inner_keys = [k.strip() for k in type_hint[1:-1].split(',') if k.strip()]
        if not inner_keys:
            item_schema = {'type': 'string', 'format': 'uuid'} if name.endswith('_ids') else {'type': 'string'}
            schema = {'type': 'array', 'items': item_schema}
        else:
            item_props = {}
            for k in inner_keys:
                if k in ('degree', 'weight', 'count', 'version', 'evidence_total'):
                    item_props[k] = {'type': 'integer'}
                elif k in ('id', 'scholar_id', 'source_id', 'target_id'):
                    item_props[k] = {'type': 'string', 'format': 'uuid'}
                else:
                    item_props[k] = {'type': 'string'}
            schema = {
                'type': 'array',
                'items': {
                    'type': 'object',
                    'additionalProperties': False,
                    'required': inner_keys,
                    'properties': item_props,
                },
            }
    elif type_hint and type_hint.endswith('[]'):
        base_t = type_hint[:-2].strip()
        if '|' in base_t:
            variants = [v.strip() for v in base_t.split('|') if v.strip()]
            refs = [_resolve_named_ref(v, payload_defs, resp_names) or {'type': 'object', 'additionalProperties': True} for v in variants]
            schema = {'type': 'array', 'items': {'oneOf': refs}}
        else:
            ref = _resolve_named_ref(base_t, payload_defs, resp_names)
            schema = {'type': 'array', 'items': ref if ref else {'type': 'object', 'additionalProperties': True}}
    elif type_hint:
        if type_hint == 'boolean':
            schema = {'type': 'boolean'}
        elif type_hint == 'integer' or type_hint.startswith('integer'):
            schema = {'type': 'integer'}
            m_ge = re.search(r'>=\s*(-?\d+)', type_hint)
            if m_ge:
                schema['minimum'] = int(m_ge.group(1))
        elif type_hint == 'number':
            schema = {'type': 'number'}
        elif type_hint == 'string':
            schema = {'type': 'string'}
        elif type_hint == 'object':
            schema = {'type': 'object', 'additionalProperties': True}
        elif '|' in type_hint:
            variants = [v.strip() for v in type_hint.split('|') if v.strip()]
            refs = [_resolve_named_ref(v, payload_defs, resp_names) or {'type': 'object', 'additionalProperties': True} for v in variants]
            schema = {'oneOf': refs}
        else:
            ref = _resolve_named_ref(type_hint, payload_defs, resp_names)
            schema = ref if ref else {'type': 'string'}
    else:
        # Infer concrete scalar/array/object type from canonical field naming
        if name in (
            'id', 'scholar_id', 'account_id', 'achievement_id', 'claim_id', 'source_id', 'task_id',
            'parent_id', 'survivor_id', 'replacement_id', 'original_id', 'event_id', 'session_id',
            'organization_id', 'topic_id', 'target_topic_id', 'mapping_id', 'case_id', 'dispute_id',
            'binding_id', 'preview_id', 'file_id', 'notification_id', 'delivery_attempt_id',
            'target_id', 'recipient_id', 'actor_id', 'claimant_id', 'submitter_id',
            'result_achievement_id', 'review_case_id', 'submitted_by', 'uploaded_by',
            'manual_verification_requested_by', 'change_id', 'run_id',
        ):
            schema = {'type': 'string', 'format': 'uuid'}
        elif name.endswith('_ids') or name in ('absorbed_ids', 'replacement_ids', 'ordered_scholar_ids'):
            schema = {'type': 'array', 'items': {'type': 'string', 'format': 'uuid'}}
        elif name.endswith('_at') or name in ('cutoff_at', 'expires_at', 'generated_at', 'checked_at'):
            schema = {'type': 'string', 'format': 'date-time'}
        elif name in (
            'total', 'page_size', 'batch_size', 'version', 'new_version', 'target_version',
            'portal_version', 'evidence_version', 'data_version', 'execution_version',
            'public_visibility_version', 'source_record_version', 'expected_binding_version',
            'before_version', 'after_version', 'real_count', 'simulated_count', 'removed_in_page',
            'total_achievements', 'unknown_year_count', 'unknown_organization_count',
            'total_nodes', 'total_edges', 'hops', 'processed', 'inserted', 'updated', 'duplicated',
            'quarantined', 'skipped_manual', 'failed', 'attempts', 'byte_size', 'size_bytes',
            'total_rows', 'invalid_rows', 'estimated_records', 'retry_after_seconds',
            'statistical_year', 'order',
        ) or name.endswith('_count'):
            schema = {'type': 'integer'}
        elif name in ('keyword_coverage',):
            schema = {'type': 'number'}
        elif name in (
            'visibility_adjusted', 'has_more', 'display_truncated', 'graph_omitted', 'found',
            'published', 'active', 'administrator', 'ownership_conflict', 'stale', 'ok',
            'credential_configured', 'publication_pending', 'views_rebuilding',
            'registration', 'claim_email', 'claim_orcid', 'claim_manual', 'maintenance',
        ):
            schema = {'type': 'boolean'}
        elif name in (
            'aliases', 'roles', 'keywords', 'allowed_types', 'allowed_hosts', 'entrypoints',
            'authors_display', 'source_names', 'missing_fields', 'source_affiliation_and_years',
        ):
            schema = {'type': 'array', 'items': {'type': 'string'}}
        elif name in (
            'items', 'results', 'rows', 'nodes', 'edges', 'candidates', 'materials', 'sample_rows',
            'active_bindings', 'evidence', 'channels', 'contributions', 'organization_relations',
            'classifications', 'source_refs', 'confirmed_scholars', 'source_mappings',
            'organization_roles', 'representative_achievements', 'identifiers', 'patch',
        ):
            schema = {'type': 'array', 'items': {'type': 'object', 'additionalProperties': True}}
        elif name in (
            'applied_filters', 'filters', 'sort_explanation', 'counts', 'quarantine_reason_counts',
            'auxiliary_entity_counts', 'decision_payload', 'proposal', 'details', 'budget',
            'schedule', 'scope', 'type_details', 'achievement_spec', 'field_decisions',
            'field_diff', 'publication_progress', 'error',
        ):
            schema = {'type': 'object', 'additionalProperties': True}
        else:
            schema = {'type': 'string'}

    if nullable:
        schema = {'anyOf': [schema, {'type': 'null'}]}
    if note:
        schema['description'] = note
    return name, schema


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
        for pp in path_params:
            fdef = fields.get(pp, {'type': 'string', 'format': 'uuid'})
            parameters.append({
                'name': pp,
                'in': 'path',
                'required': True,
                'schema': field_to_schema(pp, fdef, payload_defs),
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
                    'schema': field_to_schema(rf, fields[rf], payload_defs),
                })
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
                else ('202' if oid in ('create_collection_task', 'reclassify_records') else '200')
            )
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

    comp_schemas = rewrite_refs(payload_defs)
    comp_schemas['ErrorResponse'] = {
        'type': 'object',
        'additionalProperties': False,
        'required': ['code', 'message', 'request_id', 'retryable'],
        'properties': {
            'code': {'type': 'string'},
            'message': {'type': 'string'},
            'request_id': {'type': 'string'},
            'retryable': {'type': 'boolean'},
            'details': {'type': 'object'},
        },
    }

    resp_names = set(responses.keys())
    for rname, rfields in responses.items():
        if isinstance(rfields, list) and len(rfields) == 1 and ' or ' in rfields[0]:
            # Union type like AchievementDetailOrRedirect
            comp_schemas[f'Resp_{rname}'] = {
                'type': 'object',
                'description': f'Baseline 2.2 union response: {rfields[0]}',
                'additionalProperties': True,
                'properties': {
                    'status': {'type': 'string'},
                    'id': {'type': 'string', 'format': 'uuid'},
                    'replacement_id': {'anyOf': [{'type': 'string', 'format': 'uuid'}, {'type': 'null'}]},
                    'replacement_ids': {'type': 'array', 'items': {'type': 'string', 'format': 'uuid'}},
                },
                'x-share-fields': rfields,
            }
            continue
        props = {}
        req = []
        for raw in rfields:
            if not re.match(r'^[a-zA-Z_][a-zA-Z0-9_]*', raw):
                continue
            fname, fschema = parse_response_field_schema(raw, payload_defs, resp_names)
            props[fname] = fschema
            req.append(fname)
        if not props:
            comp_schemas[f'Resp_{rname}'] = {
                'type': 'object',
                'description': f'Baseline 2.2 response contract for {rname}',
                'additionalProperties': True,
                'x-share-fields': rfields,
            }
        else:
            comp_schemas[f'Resp_{rname}'] = {
                'type': 'object',
                'description': f'Baseline 2.2 response contract for {rname}',
                'additionalProperties': False,
                'required': req,
                'properties': props,
                'x-share-fields': rfields,
            }

    openapi = {
        'openapi': '3.1.0',
        'info': {
            'title': 'SHARE 学术成果分享平台统一 API 契约',
            'version': '2.2.0',
            'description': (
                '基于基线 2.2（SRS/SPEC + DI01—DI32 + 97 项逻辑操作）与架构 1.4（ADR08）生成的唯一权威 HTTP 契约。'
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
        'paths': dict(sorted(paths.items())),
        'x-internal-operations': internal_ops,
    }

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / 'operation-routing.json').write_text(
        json.dumps({
            'version': '2.2.0',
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
    print(f'Generated unified OpenAPI 3.1.0: {len(paths)} paths, {len(routing_records) - len(internal_ops)} HTTP ops, {len(internal_ops)} internal_only ops (total {len(routing_records)})')


if __name__ == '__main__':
    main()
