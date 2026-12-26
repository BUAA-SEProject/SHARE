"""SHARE 基线 3.0 / 架构 2.0（Baseline 3.0 / Architecture 2.0）完整性检查。

检查本地链接、JSON、138 项操作与 Rust 路由、验收状态、模型配图、
课程文档 ZIP/XML 结构和敏感信息。仅依赖 Python 标准库。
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
    r'(?i)\bsk-[a-z0-9]{24,}',
    r'-----BEGIN (?:RSA |OPENSSH |EC )?PRIVATE KEY-----',
    r'(?i)\bBearer[ \t]+[a-z0-9._-]{24,}',
]
PLACEHOLDER = re.compile(r'(?i)(?:sk-|Bearer\s+)(?:x+|0+|(?:example|placeholder|redacted|dummy|test|token|[._-])+)$')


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


HTTP_METHODS = {'get', 'post', 'put', 'patch', 'delete', 'head', 'options', 'trace'}
# 字符串内部的括号和注释不参与配对，保留普通路径字面量供后续解析。
RUST_TOKENS = re.compile(
    r"'(?:\\.|[^'\\])'|"
    r'//[^\n]*|/\*.*?\*/|r(?P<hashes>#+)".*?"(?P=hashes)|"(?:\\.|[^"\\])*"|'
    r'#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]|\.route\s*\(|[(){};]|[^\s,(){};"/.#\']+|.',
    re.S,
)


def rust_routes(source):
    """跳过测试项，按配对括号提取 Axum 调用，支持方法链和嵌套 layer。"""
    tokens = iter(match.group() for match in RUST_TOKENS.finditer(source)
                  if not match.group().startswith(('//', '/*')))
    for token in tokens:
        if token.startswith('#') and 'cfg' in token:
            for item in tokens:
                if item == ';':
                    break
                if item == '{':
                    depth = 1
                    for part in tokens:
                        depth += (part == '{') - (part == '}')
                        if not depth:
                            break
                    break
        elif token.startswith('.route'):
            args = []
            depth = 1
            for part in tokens:
                depth += (part == '(' or part.startswith('.route')) - (part == ')')
                if not depth:
                    break
                args.append(part)
            match = re.fullmatch(r'\s*"(/[^"]*)"\s*,.*', ''.join(args), re.S)
            if depth or not match:
                raise ValueError('无法解析 .route() 的路径或括号')
            path = match.group(1)
            verbs = []
            depth = 0
            for part in args:
                if part == '(':
                    depth += 1
                elif part == ')':
                    depth -= 1
                elif not depth and part.split('::')[-1] in HTTP_METHODS:
                    verbs.append(part.split('::')[-1])
            if not verbs:
                raise ValueError(f'无法识别 {path} 的 HTTP 方法')
            for method in verbs:
                yield method.upper(), path


def check_rust_routes(openapi, routing):
    errors = []
    actual = {}
    for folder in ('backend/apps', 'backend/crates'):
        for file in sorted((ROOT / folder).glob('*/src/**/*.rs')):
            if 'tests' in file.parts or file.stem == 'tests' or file.stem.endswith('_tests'):
                continue
            source = file.read_text(encoding='utf-8')
            if '.route' not in source:
                continue
            try:
                for key in rust_routes(source):
                    if key in actual:
                        errors.append(f'重复注册 {key}，见 {file.relative_to(ROOT)} 和 {actual[key]}')
                    actual[key] = file.relative_to(ROOT)
            except ValueError as exc:
                errors.append(f'{file.relative_to(ROOT)} {exc}')
    expected = {(method.upper(), path): op['operationId']
                for path, methods in openapi['paths'].items()
                for method, op in methods.items() if method in HTTP_METHODS}
    for key in sorted(actual.keys() - expected.keys()):
        errors.append(f'OpenAPI 缺少 {key}，见 {actual[key]}')
    for key in sorted(expected.keys() - actual.keys()):
        errors.append(f'Rust 缺少 {key}，对应 {expected[key]}')
    for route in routing:
        if route['exposure'] == 'http':
            key = route['method'], route['path'].removeprefix('/api/v1')
            if expected.get(key) != route['operation_id'] or not route['path'].startswith('/api/v1/'):
                errors.append(f"路由表与 OpenAPI 不符 {route['operation_id']}")
    if openapi['servers'][0]['url'] != '/api/v1':
        errors.append('OpenAPI 基础路径应为 /api/v1')
    if len(expected) != 135:
        errors.append(f'应有 135 个 HTTP 方法与路径组合，实际为 {len(expected)}')
    return len(actual), errors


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
    manifest = json.loads((ROOT / 'docs/dev/contracts/operation-routing.json').read_text(encoding='utf-8'))
    routing = manifest['operations']
    openapi = json.loads((ROOT / 'docs/dev/contracts/openapi.json').read_text(encoding='utf-8'))

    if openapi['openapi'] != '3.1.0' or openapi['info']['version'] != '3.0.0' or manifest['version'] != '3.0.0':
        errors.append('统一契约版本与基线 3.0 不符')
    for key, expected in [('total_operations', 138), ('http_operations', 135), ('internal_only_operations', 3)]:
        if manifest[key] != expected:
            errors.append(f'路由表 {key} 应为 {expected}')
    op_ids = {o['id'] for o in ops}
    rt_ids = {r['operation_id'] for r in routing}
    oa_http_ids = {
        op_obj['operationId']
        for path_item in openapi.get('paths', {}).values()
        for m, op_obj in path_item.items()
        if m in HTTP_METHODS
    }
    oa_int_ids = {x['operation_id'] for x in openapi.get('x-internal-operations', [])}
    oa_all_ids = oa_http_ids | oa_int_ids

    if not (len(op_ids) == len(ops) == len(rt_ids) == len(routing) == 138
            and len(oa_http_ids) == 135 and len(openapi['x-internal-operations']) == 3
            and oa_int_ids == {'set_admin_role', 'expire_pending_accounts', 'generate_benchmark_dataset'}):
        errors.append('操作编号重复或基线 3.0 的操作数量与内部操作清单不符')
    rust_count, route_errors = check_rust_routes(openapi, routing)
    errors.extend(route_errors)
    if op_ids != rt_ids:
        errors.append(f"operations.json vs operation-routing.json mismatch: {op_ids ^ rt_ids}")
    if op_ids != oa_all_ids:
        errors.append(f"operations.json vs openapi.json mismatch: {op_ids ^ oa_all_ids}")

    # 防止字段表达式误作属性名，校验关键类型及引用。
    schemas = openapi.get('components', {}).get('schemas', {})
    for ref in re.findall(r'"\$ref":\s*"([^"]+)"', json.dumps(openapi)):
        if not ref.startswith('#/components/schemas/') or ref.split('/')[-1] not in schemas:
            errors.append(f'无法解析 OpenAPI 模式引用 {ref}')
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
    return len(json_files), len(op_ids), len(oa_http_ids), len(oa_int_ids), rust_count, statuses, errors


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
    for folder in ['docs/dev/component-design', 'docs/dev/architecture', 'docs/dev/contracts', 'docs/dev/agentic', 'openspec', 'infra', 'backend/crates', 'backend/apps', 'frontend/src', 'scripts', '.github', 'docs/dev/design-input']:
        base = ROOT / folder
        if base.exists():
            for p in base.rglob('*'):
                if p.is_file() and p.suffix in {'.md', '.sql', '.json', '.sh', '.yml', '.yaml', '.puml', '.rs', '.ts', '.vue', '.toml', '.py', '.ps1', '.js', '.mjs'}:
                    scan_paths.append(p)
    findings = []
    for p in sorted(set(scan_paths)):
        if not p.exists():
            continue
        text = p.read_text(encoding='utf-8', errors='ignore')
        if any(not PLACEHOLDER.fullmatch(match.group())
               for pattern in SECRET_PATTERNS for match in re.finditer(pattern, text)):
            findings.append(str(p.relative_to(ROOT)))
    return len(scan_paths), findings


def main():
    md_files, link_count, link_errors = check_links()
    json_count, total_ops, http_ops, int_ops, rust_count, acc_statuses, json_errors = check_json_and_openapi()
    puml_pairs, puml_missing = check_puml_pairs()
    docx_count, docx_errors = check_component_docx()
    secret_scanned, secret_findings = check_secrets()

    report = {
        'markdown_files_checked': md_files,
        'local_links_checked': link_count,
        'json_files_checked': json_count,
        'operations_bijection': {'total': total_ops, 'http': http_ops, 'internal_only': int_ops},
        'rust_http_routes': rust_count,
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
