#!/usr/bin/env bash
# 一键初始化 SHARE 演示/答辩实库环境：
# 重置 PostgreSQL + OpenSearch -> 通过真实注册/Mailpit激活/CLI创建管理员与科研人员账号 ->
# 预置 8 学科分类映射与 100 机构映射 -> 通过真实 gen-dataset + enqueue-dataset +
# share-collector + share-projector 完成 487 真实种子 + 10,000 模拟成果全链路入库与投影。
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [ ! -f .env ]; then
  cp .env.example .env
fi
set -a
# shellcheck disable=SC1091
source .env
set +a

PG_USER="${POSTGRES_USER:-share_dev}"
PG_DB="${POSTGRES_DB:-share}"
API_PORT="${API_PORT:-8000}"
API_BASE="http://127.0.0.1:${API_PORT}/api/v1"
MAILPIT_API="http://127.0.0.1:${MAILPIT_UI_PORT:-8025}/api/v1"
OPENSEARCH_BASE="${OPENSEARCH_URL:-http://127.0.0.1:${OPENSEARCH_PORT:-9200}}"
OPENSEARCH_BASE="${OPENSEARCH_BASE%/}"

echo "==> [1/7] Resetting PostgreSQL schema and OpenSearch indices..."
docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -v ON_ERROR_STOP=1 <<'SQL'
DROP SCHEMA public CASCADE;
CREATE SCHEMA public;
GRANT ALL ON SCHEMA public TO CURRENT_USER;
SQL
for migration in infra/postgres/migrations/*.sql; do
  docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -v ON_ERROR_STOP=1 < "$migration" >/dev/null
done

curl -fsS -XDELETE "${OPENSEARCH_BASE}/share_works" >/dev/null || true
curl -fsS -XDELETE "${OPENSEARCH_BASE}/share_scholars" >/dev/null || true
./infra/opensearch/init-index.sh
python3 infra/rustfs/init-buckets.py
curl -fsS -XDELETE "${MAILPIT_API}/messages" >/dev/null || true

echo "==> [2/7] Building backend binaries..."
(cd backend && cargo build --bins)

echo "==> [3/7] Starting temporary share-api to register & activate demo accounts..."
./backend/target/debug/share-api >/tmp/share-bootstrap-api.log 2>&1 &
API_PID=$!
cleanup() {
  for p in "${API_PID:-}" "${COLL_PID:-}" "${PROJ_PID:-}"; do
    if [ -n "$p" ] && kill -0 "$p" 2>/dev/null; then
      kill "$p" 2>/dev/null || true
      wait "$p" 2>/dev/null || true
    fi
  done
}
trap cleanup EXIT

for _ in $(seq 1 30); do
  if curl -fsS "${API_BASE}/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done
curl -fsS "${API_BASE}/health" >/dev/null

register_and_activate() {
  local username="$1"
  local email="$2"
  local password="$3"
  local name="$4"
  curl -fsS -XPOST "${API_BASE}/auth/register" \
    -H "Content-Type: application/json" \
    -d "{\"username\":\"${username}\",\"email\":\"${email}\",\"password\":\"${password}\",\"display_name\":\"${name}\"}" >/dev/null
  # Fetch activation token from Mailpit
  local token=""
  for _ in $(seq 1 20); do
    token=$(python3 - "$MAILPIT_API" "$email" <<'PY'
import json, re, sys, urllib.request
api, email = sys.argv[1], sys.argv[2]
msgs = json.loads(urllib.request.urlopen(f"{api}/messages").read())
for m in msgs.get("messages", []):
    to_addrs = [t.get("Address","").lower() for t in m.get("To", [])]
    if email.lower() in to_addrs:
        detail = json.loads(urllib.request.urlopen(f"{api}/message/{m['ID']}").read())
        text = (detail.get("Text") or "") + " " + (detail.get("HTML") or "")
        match = re.search(r"activation_token=([A-Za-z0-9_-]{16,})", text) or re.search(r"token=([A-Za-z0-9_-]{16,})", text) or re.search(r"激活令牌[：:]\s*([A-Za-z0-9_-]{16,})", text) or re.search(r"\b([A-Za-z0-9_-]{32,64})\b", text)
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
    echo "ERROR: Could not extract activation token for ${email} from Mailpit" >&2
    exit 1
  fi
  curl -fsS -XPOST "${API_BASE}/auth/activate" \
    -H "Content-Type: application/json" \
    -d "{\"activation_token\":\"${token}\"}" >/dev/null
}

register_and_activate "admin" "admin@buaa.edu.cn" "ShareAdmin#2026" "平台管理员"
register_and_activate "researcher" "researcher@buaa.edu.cn" "ShareUser#2026" "北航科研人员"

ADMIN_ID=$(docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -tAc \
  "SELECT public_id FROM accounts WHERE email='admin@buaa.edu.cn'")
./backend/target/debug/set-admin-role \
  --target-account-id "$ADMIN_ID" \
  --operator-id "bootstrap-ops" \
  --role admin \
  --reason "bootstrap local demo admin account" \
  --idempotency-key "bootstrap-admin-role-0001" >/dev/null

kill "$API_PID" 2>/dev/null || true
wait "$API_PID" 2>/dev/null || true
API_PID=""

echo "==> [4/7] Seeding taxonomy (8 topics + mappings) and organizations (100 demo + BUAA)..."
docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -v ON_ERROR_STOP=1 <<'SQL'
INSERT INTO data_sources(source_code, name, acquisition_method, allowed_types, use_basis, mapping_version, status, last_reviewed_at)
VALUES ('demo_simulated', 'demo-supplement-10000-v1', 'file', ARRAY['paper','patent','project','award'], '内部数据集导入', 'dataset-v1', 'enabled', now())
ON CONFLICT (source_code) DO NOTHING;

WITH topic_seed(code, name) AS (
  VALUES
    ('T0', '机器学习'),
    ('T1', '数据管理'),
    ('T2', '网络通信'),
    ('T3', '计算机视觉'),
    ('T4', '自然语言处理'),
    ('T5', '机器人'),
    ('T6', '软件工程'),
    ('T7', '分布式系统')
),
inserted_topics AS (
  INSERT INTO topics(system, system_version, code, name, level, active)
  SELECT 'topic', 'topic-v1', code, name, 'L1', true FROM topic_seed
  ON CONFLICT (system, system_version, code) DO UPDATE SET active = true
  RETURNING id, code
)
INSERT INTO classification_mappings(source_system, source_version, source_code, target_topic_id, target_system_version, status, evidence, approved_at)
SELECT 'share-simulated', 'v1', code, id, 'topic-v1', 'approved',
       jsonb_build_array(jsonb_build_object('mapping_version', 'sim-map-v1', 'note', 'demo bootstrap')),
       now() - interval '1 hour'
FROM inserted_topics;

WITH org_seed AS (
  SELECT g AS idx,
         format('Demo Synthetic University %s', lpad(g::text, 3, '0')) AS cname,
         lower(format('demo synthetic university %s', lpad(g::text, 3, '0'))) AS nname,
         '~etl:org:' || encode(digest(format('["demo_simulated","simulated","demo-org-%s"]', g), 'sha256'), 'hex') AS ext_key
  FROM generate_series(0, 99) AS g
),
inserted_orgs AS (
  INSERT INTO organizations(canonical_name, normalized_name, aliases, country_code, status)
  SELECT cname, nname, ARRAY[cname], 'CN', 'active' FROM org_seed
  RETURNING id, canonical_name
),
src AS (
  SELECT id AS source_id FROM data_sources WHERE source_code = 'demo_simulated'
)
INSERT INTO organization_source_mappings(source_id, external_org_key, organization_id, confirmed, evidence)
SELECT src.source_id, s.ext_key, o.id, true, '[{"source":"demo_bootstrap"}]'::jsonb
FROM org_seed s
JOIN inserted_orgs o ON o.canonical_name = s.cname
CROSS JOIN src
ON CONFLICT (source_id, external_org_key) DO NOTHING;

WITH buaa AS (
  INSERT INTO organizations(canonical_name, normalized_name, aliases, country_code, status)
  VALUES ('北京航空航天大学', '北京航空航天大学', ARRAY['Beihang University', 'BUAA'], 'CN', 'active')
  RETURNING id
),
adm AS (
  SELECT id FROM accounts WHERE email = 'admin@buaa.edu.cn' LIMIT 1
)
INSERT INTO organization_email_domains(organization_id, domain, public_basis, verified_at, verified_by_account_id, status)
SELECT buaa.id, 'buaa.edu.cn', 'https://www.buaa.edu.cn', now(), adm.id, 'active'
FROM buaa, adm
ON CONFLICT (organization_id, domain) DO NOTHING;
SQL

echo "==> [5/7] Generating & enqueuing 487 real seed + 10,000 demo datasets..."
[ -f data/generated/real-seed-487-v1/dataset_manifest.json ] || ./backend/target/debug/gen-dataset --generate-seed
[ -f data/generated/demo-supplement-10000-v1/dataset_manifest.json ] || ./backend/target/debug/gen-dataset --generate-demo
SEED_TASK=$(./backend/target/debug/enqueue-dataset real-seed-487-v1)
DEMO_TASK=$(./backend/target/debug/enqueue-dataset demo-supplement-10000-v1)
echo "Enqueued tasks: seed=${SEED_TASK}, demo=${DEMO_TASK}"

echo "==> [6/7] Running real share-collector until both ingestion tasks complete..."
WORKER_POLL_MS=200 ./backend/target/debug/share-collector >/tmp/share-bootstrap-collector.log 2>&1 &
COLL_PID=$!
for i in $(seq 1 600); do
  STATUS=$(docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -tAc \
    "SELECT count(*) FROM collection_tasks WHERE status NOT IN ('succeeded','failed','stopped')")
  if [ "$STATUS" = "0" ]; then
    break
  fi
  if (( i % 15 == 0 )); then
    PROG=$(docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -tAc \
      "SELECT string_agg(status || ':' || processed_count::text, ', ') FROM collection_tasks")
    echo "  collector progress (${i}s): ${PROG}"
  fi
  sleep 1
done
kill "$COLL_PID" 2>/dev/null || true
wait "$COLL_PID" 2>/dev/null || true
COLL_PID=""

docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -c \
  "SELECT public_id, data_scope, status, processed_count, new_count, updated_count, duplicate_count, quarantined_count FROM collection_tasks ORDER BY created_at;"

echo "==> [7/7] Running real share-projector until OpenSearch & stats projections drain..."
WORKER_POLL_MS=100 ./backend/target/debug/share-projector >/tmp/share-bootstrap-projector.log 2>&1 &
PROJ_PID=$!
for i in $(seq 1 600); do
  REM=$(docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -tAc \
    "SELECT count(*) FROM outbox_consumer_deliveries WHERE status IN ('pending','processing')")
  if [ "$REM" = "0" ]; then
    break
  fi
  if (( i % 10 == 0 )); then
    DETAIL=$(docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -tAc \
      "SELECT string_agg(consumer_name || ':' || status || '=' || c::text, ', ') FROM (SELECT consumer_name, status, count(*) c FROM outbox_consumer_deliveries GROUP BY 1,2 ORDER BY 1,2) t")
    echo "  projector progress (${i}s): remaining=${REM} (${DETAIL})"
  fi
  sleep 1
done
kill "$PROJ_PID" 2>/dev/null || true
wait "$PROJ_PID" 2>/dev/null || true
PROJ_PID=""

curl -fsS -XPOST "${OPENSEARCH_BASE}/share_works,share_scholars/_refresh" >/dev/null

echo "=== FINAL REAL DATA COUNTS ==="
docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -c \
  "SELECT data_scope, type, publication_status, count(*) FROM achievements GROUP BY 1,2,3 ORDER BY 1,2,3;"
docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -c \
  "SELECT data_scope, publication_status, count(*) FROM scholars GROUP BY 1,2 ORDER BY 1,2;"
docker compose exec -T postgres psql -U "$PG_USER" -d "$PG_DB" -c \
  "SELECT consumer_name, status, count(*) FROM outbox_consumer_deliveries GROUP BY 1,2 ORDER BY 1,2;"
echo "OpenSearch share_works count:    $(curl -fsS "${OPENSEARCH_BASE}/share_works/_count")"
echo "OpenSearch share_scholars count: $(curl -fsS "${OPENSEARCH_BASE}/share_scholars/_count")"
echo "Bootstrap completed successfully!"
