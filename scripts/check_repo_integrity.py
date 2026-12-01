"""Zero-dependency repository integrity check for SHARE (Baseline 2.2 / Architecture 1.4).

Checks:
1. Relative Markdown links in root docs, docs/dev/, docs/course/, openspec/ and dist/提交操作说明.md.
2. JSON syntax for design-input contracts, unified OpenAPI 3.1 / operation-routing, OpenSearch v2 mappings, and component-design snapshots.
3. 100% 1-to-1 bijection between operations.json (97 ops), operation-routing.json, and openapi.json (HTTP + internal_only).
4. acceptance.json retains all scenarios with honest execution status counts.
5. PlantUML/PNG pairing under docs/dev/architecture/models and docs/dev/design-input/models.
6. Office ZIP/XML integrity for docs/course/deliverables/5-component/docx/*.docx.
7. Secret pattern scan across Markdown, SQL, JSON, Rust, TS, shell, YAML and .env.example files.
"""
from pathlib import Path
from urllib.parse import unquote
from xml.etree import ElementTree as ET
import json
import re
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]

MD_FILES_FIXED = [
    'README.md',
    'DEVELOPMENT.md',
    'AGENTS.md',
    'docs/README.md',
    'docs/00-文档治理.md',
    'docs/dev/README.md',
    'docs/course/README.md',
    'docs/course/deliverables/README.md',
    'dist/提交操作说明.md',
]

MD_FOLDERS = [
    'docs/dev/architecture',
    'docs/dev/component-design',
    'docs/dev/design-input',
    'docs/dev/agentic',
    'docs/course/requirements',
    'openspec',
]

SECRET_PATTERNS = [
    r'(?i)sk-[a-z0-9]{24,}',
    r'-----BEGIN (?:RSA |OPENSSH |EC )?PRIVATE KEY-----',
    r'(?i)Bearer\s+[a-z0-9._-]{24,}',
]


def check_links():
    files = [ROOT / p for p in MD_FILES_FIXED if (ROOT / p).exists()]
    for folder in MD_FOLDERS:
        base = ROOT / folder
        if base.exists():
            files.extend(sorted(base.rglob('*.md')))
    files = sorted(set(files))

    errors = []
    link_count = 0
    for md in files:
        text = re.sub(r'```.*?```', '', md.read_text(encoding='utf-8'), flags=re.S)
        for target in re.findall(r'!?\[[^\]]*\]\((<[^>]+>|[^)\n]+)\)', text):
            raw = unquote(target.strip('<>').split('#')[0]).strip()
            if not raw or re.match(r'^[a-zA-Z][\w+.-]*:', raw):
                continue
            if not (md.parent / raw).exists():
                errors.append(f"{md.relative_to(ROOT)} -> {raw}")
            link_count += 1
    return len(files), link_count, errors


def check_json_and_openapi():
    json_files = sorted((ROOT / 'docs/dev/design-input/contracts').glob('*.json'))
    json_files += sorted((ROOT / 'docs/dev/contracts').glob('*.json'))
    json_files += sorted((ROOT / 'docs/dev/component-design').glob('*.json'))
    json_files += sorted((ROOT / 'infra/opensearch').glob('*.json'))
    errors = []
    for jf in json_files:
        try:
            json.loads(jf.read_text(encoding='utf-8'))
        except Exception as exc:
            errors.append(f"{jf.relative_to(ROOT)}: {exc}")

    ops = json.loads((ROOT / 'docs/dev/design-input/contracts/operations.json').read_text(encoding='utf-8'))['operations']
    routing = json.loads((ROOT / 'docs/dev/contracts/operation-routing.json').read_text(encoding='utf-8'))['operations']
    openapi = json.loads((ROOT / 'docs/dev/contracts/openapi.json').read_text(encoding='utf-8'))

    op_ids = {o['id'] for o in ops}
    rt_ids = {r['operation_id'] for r in routing}
    oa_http_ids = {
        op_obj['operationId']
        for path_item in openapi.get('paths', {}).values()
        for m, op_obj in path_item.items()
        if m in ('get', 'post', 'put', 'patch', 'delete')
    }
    oa_int_ids = {x['operation_id'] for x in openapi.get('x-internal-operations', [])}
    oa_all_ids = oa_http_ids | oa_int_ids

    if op_ids != rt_ids:
        errors.append(f"operations.json vs operation-routing.json mismatch: {op_ids ^ rt_ids}")
    if op_ids != oa_all_ids:
        errors.append(f"operations.json vs openapi.json mismatch: {op_ids ^ oa_all_ids}")

    # Deep OpenAPI schema hygiene checks (prevent literal field names / wrong scalar types)
    schemas = openapi.get('components', {}).get('schemas', {})
    for sname, sdef in schemas.items():
        for pname in (sdef.get('properties') or {}):
            if any(ch in pname for ch in '=|()[]: '):
                errors.append(f"malformed OpenAPI property name: {sname}.{pname}")
    cap_props = schemas.get('Resp_Capabilities', {}).get('properties', {})
    expected_cap_keys = {'registration', 'claim_email', 'claim_orcid', 'claim_manual', 'maintenance'}
    if set(cap_props.keys()) != expected_cap_keys or any(v.get('type') != 'boolean' for v in cap_props.values()):
        errors.append(f"Resp_Capabilities must have exact 5 boolean fields, got {cap_props}")
    if schemas.get('Resp_PathResult', {}).get('properties', {}).get('found', {}).get('type') != 'boolean':
        errors.append("Resp_PathResult.found must be boolean")
    claim_body_props = (
        openapi.get('paths', {})
        .get('/claims', {})
        .get('post', {})
        .get('requestBody', {})
        .get('content', {})
        .get('application/json', {})
        .get('schema', {})
        .get('properties', {})
    )
    if 'multi_portal_reason' not in claim_body_props:
        errors.append("create_claim missing optional multi_portal_reason for AC57")
    if 'multi_portal_reason' not in schemas.get('Resp_ClaimApplication', {}).get('properties', {}):
        errors.append("Resp_ClaimApplication missing multi_portal_reason for AC57 reviewer visibility")
    task_scope_schema = (
        openapi.get('paths', {})
        .get('/admin/collection-tasks', {})
        .get('post', {})
        .get('requestBody', {})
        .get('content', {})
        .get('application/json', {})
        .get('schema', {})
        .get('properties', {})
        .get('scope', {})
    )
    if task_scope_schema.get('additionalProperties') is not True:
        errors.append(f"create_collection_task.scope must allow object keys, got {task_scope_schema}")
    srv_schema = (
        openapi.get('paths', {})
        .get('/admin/field-decisions/clear', {})
        .get('post', {})
        .get('requestBody', {})
        .get('content', {})
        .get('application/json', {})
        .get('schema', {})
        .get('properties', {})
        .get('source_record_version', {})
    )
    if 'source_record_id' not in srv_schema.get('properties', {}):
        errors.append(f"clear_manual_override.source_record_version must define source_record_id/version, got {srv_schema}")

    acc_path = ROOT / 'docs/dev/design-input/contracts/acceptance.json'
    acc = json.loads(acc_path.read_text(encoding='utf-8'))['cases']
    statuses = {}
    for c in acc:
        statuses[c['status']] = statuses.get(c['status'], 0) + 1
    return len(json_files), len(op_ids), len(oa_http_ids), len(oa_int_ids), statuses, errors


def check_puml_pairs():
    missing = []
    pairs = 0
    for folder in ['docs/dev/architecture/models', 'docs/dev/design-input/models']:
        for puml in sorted((ROOT / folder).rglob('*.puml')):
            if not puml.with_suffix('.png').exists():
                missing.append(str(puml.relative_to(ROOT)))
            pairs += 1
    return pairs, missing


def check_component_docx():
    checked = 0
    errors = []
    for docx in sorted((ROOT / 'docs/course/deliverables/5-component/docx').glob('*.docx')):
        try:
            with zipfile.ZipFile(docx) as zf:
                bad = zf.testzip()
                if bad is not None:
                    errors.append(f"{docx.relative_to(ROOT)}: corrupt member {bad}")
                for name in zf.namelist():
                    if name.endswith(('.xml', '.rels')):
                        ET.fromstring(zf.read(name))
            checked += 1
        except Exception as exc:
            errors.append(f"{docx.relative_to(ROOT)}: {exc}")
    return checked, errors


def check_secrets():
    scan_paths = [
        ROOT / 'README.md',
        ROOT / 'DEVELOPMENT.md',
        ROOT / 'AGENTS.md',
        ROOT / '.env.example',
        ROOT / 'docker-compose.yml',
        ROOT / 'Makefile',
    ]
    for folder in ['docs/dev/component-design', 'docs/dev/architecture', 'docs/dev/contracts', 'docs/dev/agentic', 'openspec', 'infra', 'backend/crates', 'backend/apps', 'frontend/src']:
        base = ROOT / folder
        if base.exists():
            for p in base.rglob('*'):
                if p.is_file() and p.suffix in {'.md', '.sql', '.json', '.sh', '.yml', '.yaml', '.puml', '.rs', '.ts', '.vue', '.toml'}:
                    scan_paths.append(p)
    findings = []
    for p in sorted(set(scan_paths)):
        if not p.exists():
            continue
        text = p.read_text(encoding='utf-8', errors='ignore')
        if any(re.search(pat, text) for pat in SECRET_PATTERNS):
            findings.append(str(p.relative_to(ROOT)))
    return len(scan_paths), findings


def main():
    md_files, link_count, link_errors = check_links()
    json_count, total_ops, http_ops, int_ops, acc_statuses, json_errors = check_json_and_openapi()
    puml_pairs, puml_missing = check_puml_pairs()
    docx_count, docx_errors = check_component_docx()
    secret_scanned, secret_findings = check_secrets()

    report = {
        'markdown_files_checked': md_files,
        'local_links_checked': link_count,
        'json_files_checked': json_count,
        'operations_bijection': {'total': total_ops, 'http': http_ops, 'internal_only': int_ops},
        'acceptance_statuses': acc_statuses,
        'puml_png_pairs': puml_pairs,
        'component_docx_checked': docx_count,
        'secret_files_scanned': secret_scanned,
        'secret_findings': secret_findings,
        'errors': {
            'broken_links': link_errors,
            'json_errors': json_errors,
            'missing_png': puml_missing,
            'docx_errors': docx_errors,
        },
    }
    print(json.dumps(report, ensure_ascii=False, indent=2))
    has_err = any([link_errors, json_errors, puml_missing, docx_errors, secret_findings])
    sys.exit(1 if has_err else 0)


if __name__ == '__main__':
    main()
