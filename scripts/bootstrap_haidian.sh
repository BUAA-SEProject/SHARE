#!/usr/bin/env bash
# 默认只补充缺失的基础设施和字典。--reset 会清空数据库、重建索引并清空 Mailpit。
# 如需初始化本地账号，分别设置 SHARE_BOOTSTRAP_ADMIN_PASSWORD 和 SHARE_BOOTSTRAP_RESEARCHER_PASSWORD。
set -euo pipefail

case "$#:${1:-}" in
  0:) readonly reset_requested=false ;;
  1:--reset) readonly reset_requested=true ;;
  *) echo "用法：$0 [--reset]" >&2; exit 2 ;;
esac

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ -f .env ]]; then
  set -a
  source .env
  set +a
fi

PG_USER="${POSTGRES_USER:-share_dev}"
PG_DB="${POSTGRES_DB:-share}"
API_PORT="${API_PORT:-8000}"
API_BASE="http://127.0.0.1:${API_PORT}/api/v1"
MAILPIT_API="http://127.0.0.1:${MAILPIT_UI_PORT:-8025}/api/v1"

if [ -x ./backend/target/release/share-api ] && [ -x ./backend/target/release/set-admin-role ]; then
  BIN_DIR="./backend/target/release"
else
  BIN_DIR="./backend/target/debug"
fi

run_sql() {
  docker compose exec -T postgres psql -X -U "$PG_USER" -d "$PG_DB" -v ON_ERROR_STOP=1 "$@"
}

echo "==> 初始化数据库、检索索引和私有存储桶"
if [[ "$reset_requested" == true ]]; then
  run_sql <<'SQL'
DROP SCHEMA public CASCADE;
CREATE SCHEMA public;
GRANT ALL ON SCHEMA public TO CURRENT_USER;
SQL
  ./infra/opensearch/init-index.sh --recreate >/dev/null
  curl -fsS -X DELETE "${MAILPIT_API}/messages" >/dev/null
else
  ./infra/opensearch/init-index.sh >/dev/null
fi
schema_ready=$(run_sql -Atc "SELECT to_regclass('public.data_sources') IS NOT NULL")
if [[ "$schema_ready" == f ]]; then
  for migration in infra/postgres/migrations/*.sql; do
    run_sql < "$migration" >/dev/null
  done
fi
python3 infra/rustfs/init-buckets.py >/dev/null

API_PID=""
cleanup() {
  if [ -n "${API_PID:-}" ] && kill -0 "$API_PID" 2>/dev/null; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

ensure_api() {
  if [[ ! -x "${BIN_DIR}/share-api" || ! -x "${BIN_DIR}/set-admin-role" ]]; then
    (cd backend && cargo build --locked --bin share-api --bin set-admin-role)
  fi
  if ! curl -fsS "${API_BASE}/capabilities" >/dev/null 2>&1; then
    "${BIN_DIR}/share-api" >/dev/null 2>&1 &
    API_PID=$!
    for _ in $(seq 1 40); do
      if curl -fsS "${API_BASE}/capabilities" >/dev/null 2>&1; then
        return
      fi
      sleep 0.5
    done
    echo "本地 API 未就绪" >&2
    exit 1
  fi
}

register_and_activate() {
  local username="$1"
  local email="$2"
  local password="$3"
  local name="$4"
  if [[ -z "$password" ]]; then
    return
  fi
  local exists
  exists=$(run_sql -Atc "SELECT EXISTS (SELECT 1 FROM accounts WHERE email_normalized='$email' OR username_lower='$username')")
  if [[ "$exists" == t ]]; then
    return
  fi
  ensure_api
  printf '%s' "$password" | python3 -c '
import json, sys
print(json.dumps(dict(username=sys.argv[1], email=sys.argv[2], display_name=sys.argv[3], password=sys.stdin.read())))
' "$username" "$email" "$name" | curl -fsS -X POST "${API_BASE}/auth/register" \
    -H "Content-Type: application/json" --data-binary @- >/dev/null
  local token=""
  for _ in $(seq 1 25); do
    token=$(python3 - "$MAILPIT_API" "$email" <<'PY'
import json, re, sys, urllib.request
api, email = sys.argv[1], sys.argv[2]
msgs = json.loads(urllib.request.urlopen(f"{api}/messages").read())
for m in msgs.get("messages", []):
    to_addrs = [t.get("Address","").lower() for t in m.get("To", [])]
    if email.lower() in to_addrs:
        detail = json.loads(urllib.request.urlopen(f"{api}/message/{m['ID']}").read())
        text = (detail.get("Text") or "") + " " + (detail.get("HTML") or "")
        match = (
            re.search(r"activation_token=([A-Za-z0-9_-]{16,})", text)
            or re.search(r"token=([A-Za-z0-9_-]{16,})", text)
            or re.search(r"激活令牌[：:]\s*([A-Za-z0-9_-]{16,})", text)
            or re.search(r"\b([A-Za-z0-9_-]{32,64})\b", text)
        )
        if match:
            print(match.group(1))
            sys.exit(0)
PY
    )
    if [ -n "$token" ]; then
      break
    fi
    sleep 0.3
  done
  if [ -z "$token" ]; then
    echo "未从 Mailpit 取得本地账号激活信息" >&2
    exit 1
  fi
  printf '{"activation_token":"%s"}' "$token" | curl -fsS -X POST "${API_BASE}/auth/activate" \
    -H "Content-Type: application/json" --data-binary @- >/dev/null
  if [[ "$username" == admin ]]; then
    local admin_id
    admin_id=$(run_sql -Atc "SELECT public_id FROM accounts WHERE email_normalized='$email' AND username_lower='admin' AND status='active'")
    "${BIN_DIR}/set-admin-role" \
      --target-account-id "$admin_id" \
      --operator-id "bootstrap-share" \
      --role admin \
      --reason "初始化本地平台管理员" \
      --idempotency-key "bootstrap-share-admin-0001" >/dev/null
  fi
}

register_and_activate "admin" "admin@buaa.edu.cn" "${SHARE_BOOTSTRAP_ADMIN_PASSWORD:-}" "平台管理员"
register_and_activate "researcher" "researcher@buaa.edu.cn" "${SHARE_BOOTSTRAP_RESEARCHER_PASSWORD:-}" "科研人员"

echo "==> 补充数据源、学科和机构字典"
run_sql <<'SQL'
BEGIN;
-- 1. 保留已有来源配置及启停状态。
INSERT INTO data_sources(
  source_code, name, acquisition_method, allowed_types, entrypoints, allowed_hosts,
  use_basis, credential_ref, budget, mapping_version, schedule, status, last_reviewed_at
)
VALUES
  (
    'openalex',
    'OpenAlex 学术论文库',
    'api',
    ARRAY['paper'],
    ARRAY['https://api.openalex.org/works'],
    ARRAY['api.openalex.org'],
    'OpenAlex CC0 公开学术元数据 API',
    'env:OPENALEX_API_KEY',
    '{"requests_per_minute":60,"daily_requests":10000,"timeout_seconds":30}'::jsonb,
    'v1',
    '{}'::jsonb,
    'enabled',
    now()
  ),
  (
    'openalex_awards',
    'OpenAlex 科研项目库',
    'api',
    ARRAY['project'],
    ARRAY['https://api.openalex.org/awards'],
    ARRAY['api.openalex.org'],
    'OpenAlex CC0 公开科研资助项目 API',
    'env:OPENALEX_API_KEY',
    '{"requests_per_minute":60,"daily_requests":10000,"timeout_seconds":30}'::jsonb,
    'v1',
    '{}'::jsonb,
    'enabled',
    now()
  ),
  (
    'lens_patents',
    'The Lens 专利数据库',
    'api',
    ARRAY['patent'],
    ARRAY['https://api.lens.org/patent/search'],
    ARRAY['api.lens.org'],
    'The Lens 学术研究非商业专利 API',
    'env:LENS_API_KEY',
    '{"requests_per_minute":9,"daily_requests":1000,"timeout_seconds":30}'::jsonb,
    'v1',
    '{}'::jsonb,
    'enabled',
    now()
  ),
  (
    'haidian_public_files',
    '官方公开文件导入源',
    'file',
    ARRAY['award','paper','patent','project'],
    ARRAY[]::text[],
    ARRAY[]::text[],
    '官方公开文件，按来源授权范围导入并经人工预览确认',
    NULL,
    '{"requests_per_minute":60,"daily_requests":1000,"timeout_seconds":30}'::jsonb,
    'v1',
    '{}'::jsonb,
    'enabled',
    now()
  )
ON CONFLICT (source_code) DO UPDATE
SET name=EXCLUDED.name, version=data_sources.version+1, updated_at=now()
WHERE data_sources.source_code='haidian_public_files' AND data_sources.version=1 AND data_sources.name LIKE '____官方获奖公报';

-- 2. OpenAlex 一级学科与中文学科映射。
WITH oa_fields(field_num, code, name) AS (
  VALUES
    ('11', 'OA-11', '农业与生物科学'),
    ('12', 'OA-12', '艺术与人文科学'),
    ('13', 'OA-13', '生物化学与分子生物学'),
    ('14', 'OA-14', '商业与管理学'),
    ('15', 'OA-15', '化学工程'),
    ('16', 'OA-16', '化学'),
    ('17', 'OA-17', '计算机科学'),
    ('18', 'OA-18', '决策科学'),
    ('19', 'OA-19', '地球与行星科学'),
    ('20', 'OA-20', '经济学与金融学'),
    ('21', 'OA-21', '能源科学'),
    ('22', 'OA-22', '工程学'),
    ('23', 'OA-23', '环境科学'),
    ('24', 'OA-24', '免疫学与微生物学'),
    ('25', 'OA-25', '材料科学'),
    ('26', 'OA-26', '数学'),
    ('27', 'OA-27', '医学'),
    ('28', 'OA-28', '神经科学'),
    ('29', 'OA-29', '护理学'),
    ('30', 'OA-30', '药学与毒理学'),
    ('31', 'OA-31', '物理学与天文学'),
    ('32', 'OA-32', '心理学'),
    ('33', 'OA-33', '社会科学'),
    ('34', 'OA-34', '兽医学'),
    ('35', 'OA-35', '口腔医学'),
    ('36', 'OA-36', '健康科学')
),
inserted_topics AS (
  INSERT INTO topics(system, system_version, code, name, level, active)
  SELECT 'topic', 'topic-v1', code, name, 'L1', true FROM oa_fields
  ON CONFLICT (system, system_version, code) DO NOTHING
  RETURNING id, code
), available_topics AS (
  SELECT id, code FROM inserted_topics
  UNION ALL
  SELECT id, code FROM topics WHERE system = 'topic' AND system_version = 'topic-v1' AND active
)
INSERT INTO classification_mappings(
  source_system, source_version, source_code, target_topic_id, target_system_version,
  status, evidence, approved_at
)
SELECT
  'openalex-field', 'v1', f.field_num, t.id, 'topic-v1',
  'approved',
  jsonb_build_array(jsonb_build_object('mapping_version', 'v1', 'source', 'OpenAlex L1 Fields')),
  now() - interval '1 day'
FROM oa_fields f
JOIN available_topics t ON t.code = f.code
WHERE NOT EXISTS (
  SELECT 1 FROM classification_mappings m
  WHERE m.source_system='openalex-field' AND m.source_version='v1'
    AND m.source_code=f.field_num AND m.target_system_version='topic-v1'
)
ON CONFLICT DO NOTHING;

-- 3. 机构名称、别名和 OpenAlex 机构编号。
WITH org_seed(canonical_name, aliases, oa_id, country_code) AS (
  VALUES
    ('北京航空航天大学', ARRAY['Beihang University', 'BUAA', '北京航空学院', 'UNIV BEIHANG'], 'https://openalex.org/I82880672', 'CN'),
    ('清华大学', ARRAY['Tsinghua University', 'THU', 'UNIV TSINGHUA'], 'https://openalex.org/I99065089', 'CN'),
    ('北京大学', ARRAY['Peking University', 'PKU', 'UNIV PEKING'], 'https://openalex.org/I20231570', 'CN'),
    ('北京理工大学', ARRAY['Beijing Institute of Technology', 'BIT', 'UNIV BEIJING INST TECH'], 'https://openalex.org/I125839683', 'CN'),
    ('北京邮电大学', ARRAY['Beijing University of Posts and Telecommunications', 'BUPT', 'UNIV BEIJING POSTS & TELECOMM'], 'https://openalex.org/I139759216', 'CN'),
    ('中国科学院', ARRAY['Chinese Academy of Sciences', 'CAS'], 'https://openalex.org/I19820366', 'CN'),
    ('中国科学院大学', ARRAY['University of Chinese Academy of Sciences', 'UCAS'], 'https://openalex.org/I4210165038', 'CN'),
    ('浙江大学', ARRAY['Zhejiang University', 'ZJU'], 'https://openalex.org/I76130692', 'CN'),
    ('上海交通大学', ARRAY['Shanghai Jiao Tong University', 'SJTU'], 'https://openalex.org/I183067930', 'CN'),
    ('复旦大学', ARRAY['Fudan University'], 'https://openalex.org/I24943067', 'CN'),
    ('中国科学技术大学', ARRAY['University of Science and Technology of China', 'USTC'], 'https://openalex.org/I126520041', 'CN'),
    ('哈尔滨工业大学', ARRAY['Harbin Institute of Technology', 'HIT'], 'https://openalex.org/I204983213', 'CN'),
    ('南京大学', ARRAY['Nanjing University', 'NJU'], 'https://openalex.org/I881766915', 'CN'),
    ('北京师范大学', ARRAY['Beijing Normal University', 'BNU'], 'https://openalex.org/I25254941', 'CN'),
    ('中国人民大学', ARRAY['Renmin University of China', 'RUC'], 'https://openalex.org/I78988378', 'CN'),
    ('西安交通大学', ARRAY['Xi''an Jiaotong University', 'XJTU'], 'https://openalex.org/I87445476', 'CN'),
    ('华中科技大学', ARRAY['Huazhong University of Science and Technology', 'HUST'], 'https://openalex.org/I47720641', 'CN'),
    ('西北工业大学', ARRAY['Northwestern Polytechnical University', 'NPU'], 'https://openalex.org/I17145004', 'CN'),
    ('北京交通大学', ARRAY['Beijing Jiaotong University', 'BJTU'], 'https://openalex.org/I21193070', 'CN'),
    ('中国农业大学', ARRAY['China Agricultural University', 'CAU'], 'https://openalex.org/I52158045', 'CN'),
    ('北京科技大学', ARRAY['University of Science and Technology Beijing', 'USTB'], 'https://openalex.org/I92403157', 'CN'),
    ('北京工业大学', ARRAY['Beijing University of Technology', 'BJUT'], 'https://openalex.org/I37796252', 'CN'),
    ('南开大学', ARRAY['Nankai University'], 'https://openalex.org/I205237279', 'CN'),
    ('天津大学', ARRAY['Tianjin University'], 'https://openalex.org/I162868743', 'CN'),
    ('中山大学', ARRAY['Sun Yat-sen University', 'SYSU'], 'https://openalex.org/I157773358', 'CN'),
    ('武汉大学', ARRAY['Wuhan University', 'WHU'], 'https://openalex.org/I37461747', 'CN'),
    ('鹏城实验室', ARRAY['Peng Cheng Laboratory', 'PCL'], 'https://openalex.org/I4210113496', 'CN'),
    ('东南大学', ARRAY['Southeast University', 'SEU'], 'https://openalex.org/I76569877', 'CN'),
    ('新加坡国立大学', ARRAY['National University of Singapore', 'NUS'], 'https://openalex.org/I165932596', 'SG'),
    ('南洋理工大学', ARRAY['Nanyang Technological University', 'NTU'], 'https://openalex.org/I172675005', 'SG')
),
inserted_orgs AS (
  INSERT INTO organizations(canonical_name, normalized_name, aliases, country_code, status)
  SELECT canonical_name, lower(canonical_name), aliases, country_code, 'active'
  FROM org_seed s
  WHERE NOT EXISTS (SELECT 1 FROM organizations o WHERE o.canonical_name=s.canonical_name)
  RETURNING id, canonical_name
),
available_orgs AS (
  SELECT id, canonical_name FROM inserted_orgs
  UNION ALL
  SELECT min(id), canonical_name FROM organizations WHERE status='active'
  GROUP BY canonical_name HAVING count(*)=1
),
oa_sources AS (
  SELECT id AS source_id FROM data_sources WHERE source_code IN ('openalex', 'openalex_awards')
)
INSERT INTO organization_source_mappings(source_id, external_org_key, organization_id, confirmed, evidence)
SELECT src.source_id, s.oa_id, o.id, true, '[{"source":"bootstrap_share","basis":"OpenAlex Institution ID"}]'::jsonb
FROM org_seed s
JOIN available_orgs o ON o.canonical_name = s.canonical_name
CROSS JOIN oa_sources src
ON CONFLICT (source_id, external_org_key) DO NOTHING;

-- 4. Lens 专利与官方公开文件导入源机构名称变体。
WITH lens_variants(canonical_name, variant) AS (
  VALUES
    ('北京航空航天大学', '北京航空航天大学'),
    ('北京航空航天大学', '北京航空航天大学（CN）'),
    ('北京航空航天大学', '北京航空学院'),
    ('北京航空航天大学', 'Beihang University'),
    ('北京航空航天大学', 'UNIV BEIHANG'),
    ('北京航空航天大学', 'UNIV BEIJING AERONAUTICS'),
    ('北京航空航天大学', 'BEIJING UNIV AERONAUTICS'),
    ('清华大学', '清华大学'),
    ('清华大学', '清华大学（CN）'),
    ('清华大学', 'Tsinghua University'),
    ('清华大学', 'UNIV TSINGHUA'),
    ('北京大学', '北京大学'),
    ('北京大学', '北京大学（CN）'),
    ('北京大学', 'Peking University'),
    ('北京大学', 'UNIV PEKING'),
    ('北京理工大学', '北京理工大学'),
    ('北京理工大学', '北京理工大学（CN）'),
    ('北京理工大学', 'Beijing Institute of Technology'),
    ('北京理工大学', 'UNIV BEIJING INST TECH'),
    ('北京邮电大学', '北京邮电大学'),
    ('北京邮电大学', '北京邮电大学（CN）'),
    ('北京邮电大学', 'Beijing University of Posts and Telecommunications'),
    ('北京邮电大学', 'UNIV BEIJING POSTS & TELECOMM')
),
name_sources AS (
  SELECT id AS source_id FROM data_sources WHERE source_code IN ('lens_patents', 'haidian_public_files')
)
INSERT INTO organization_source_mappings(source_id, external_org_key, organization_id, confirmed, evidence)
SELECT src.source_id, v.variant, o.id, true, '[{"source":"bootstrap_share","basis":"Exact Chinese/English institution name mapping"}]'::jsonb
FROM lens_variants v
JOIN (SELECT min(id) AS id, canonical_name FROM organizations WHERE status='active'
      GROUP BY canonical_name HAVING count(*)=1) o ON o.canonical_name = v.canonical_name
CROSS JOIN name_sources src
ON CONFLICT (source_id, external_org_key) DO NOTHING;

-- 文件导入源同时映射其余已建档核心合作高校的中文规范名。
WITH file_src AS (
  SELECT id AS source_id FROM data_sources WHERE source_code = 'haidian_public_files' LIMIT 1
)
INSERT INTO organization_source_mappings(source_id, external_org_key, organization_id, confirmed, evidence)
SELECT file_src.source_id, o.canonical_name, o.id, true, '[{"source":"bootstrap_share","basis":"Canonical organization name mapping for official files"}]'::jsonb
FROM (SELECT min(id) AS id, canonical_name FROM organizations WHERE status='active'
      GROUP BY canonical_name HAVING count(*)=1) o
CROSS JOIN file_src
ON CONFLICT (source_id, external_org_key) DO NOTHING;

-- 5. 已核验的学术邮箱域名。
WITH domain_seed(canonical_name, domain, basis) AS (
  VALUES
    ('北京航空航天大学', 'buaa.edu.cn', 'https://www.buaa.edu.cn'),
    ('清华大学', 'tsinghua.edu.cn', 'https://www.tsinghua.edu.cn'),
    ('北京大学', 'pku.edu.cn', 'https://www.pku.edu.cn'),
    ('北京理工大学', 'bit.edu.cn', 'https://www.bit.edu.cn'),
    ('北京邮电大学', 'bupt.edu.cn', 'https://www.bupt.edu.cn')
)
INSERT INTO organization_email_domains(organization_id, domain, public_basis, verified_at, verified_by_account_id, status)
SELECT o.id, d.domain, d.basis, now(),
       (SELECT id FROM accounts WHERE username_lower='admin' AND is_admin AND status='active'), 'active'
FROM domain_seed d
JOIN (SELECT min(id) AS id, canonical_name FROM organizations WHERE status='active'
      GROUP BY canonical_name HAVING count(*)=1) o ON o.canonical_name = d.canonical_name
ON CONFLICT DO NOTHING;
COMMIT;
SQL

echo "==> 当前来源和字典规模"
docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -c \
  "SELECT source_code, name, acquisition_method, status, mapping_version FROM data_sources ORDER BY id;"
docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -c \
  "SELECT (SELECT count(*) FROM topics) AS topics, (SELECT count(*) FROM classification_mappings) AS class_maps, (SELECT count(*) FROM organizations) AS orgs, (SELECT count(*) FROM organization_source_mappings) AS org_maps, (SELECT count(*) FROM achievements) AS achievements;"
echo "SHARE 初始化完成。"
