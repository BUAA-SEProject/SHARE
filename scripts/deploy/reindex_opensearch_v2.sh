#!/usr/bin/env bash
set -euo pipefail

# Zero-downtime-style OpenSearch 2-shard slim index migration + alias cutover.
# Drops 3 dead indexed fields (keywords.raw, confirmed_works.organization_ids,
# confirmed_works.title inverted index) and moves to 2 shards + 5s refresh + async translog.
OS_URL="${OPENSEARCH_URL:-http://127.0.0.1:9200}"
INFRA_DIR="${SHARE_INFRA_DIR:-/home/ubuntu/SHARE/infra/opensearch}"

recreate_and_swap() {
  local alias_name="$1"
  local new_index="${alias_name}_v2"
  local mapping_file="$2"
  local reindex_script="$3"

  echo "==> Checking ${alias_name} -> ${new_index}"
  if curl -fsS "${OS_URL}/_alias/${alias_name}" | grep -q "\"${new_index}\""; then
    echo "    Alias ${alias_name} already points to ${new_index}; skipping."
    return 0
  fi

  local old_count
  old_count="$(curl -fsS "${OS_URL}/${alias_name}/_count" | python3 -c 'import sys,json; print(json.load(sys.stdin)["count"])')"
  echo "    Source ${alias_name} doc count: ${old_count}"

  # Clean any aborted previous run
  curl -sS -X DELETE "${OS_URL}/${new_index}" >/dev/null || true

  # Create v2 index with refresh_interval=-1 for fast reindex
  python3 -c '
import json, sys
cfg = json.load(open(sys.argv[1]))
cfg["settings"]["refresh_interval"] = "-1"
print(json.dumps(cfg))
' "${mapping_file}" | curl -fsS -X PUT "${OS_URL}/${new_index}" -H "Content-Type: application/json" -d @-
  echo ""

  echo "    Reindexing ${alias_name} -> ${new_index} (slices=auto)..."
  local body
  if [ -n "${reindex_script}" ]; then
    body="$(python3 -c 'import json,sys; print(json.dumps({"source":{"index":sys.argv[1],"size":2000},"dest":{"index":sys.argv[2]},"script":{"lang":"painless","source":sys.argv[3]}}))' "${alias_name}" "${new_index}" "${reindex_script}")"
  else
    body="$(python3 -c 'import json,sys; print(json.dumps({"source":{"index":sys.argv[1],"size":2000},"dest":{"index":sys.argv[2]}}))' "${alias_name}" "${new_index}")"
  fi
  curl -fsS -X POST "${OS_URL}/_reindex?slices=auto&refresh=false&wait_for_completion=true" \
    -H "Content-Type: application/json" -d "${body}" | head -c 500
  echo ""

  curl -fsS -X PUT "${OS_URL}/${new_index}/_settings" \
    -H "Content-Type: application/json" \
    -d '{"index":{"refresh_interval":"5s","translog.durability":"async"}}' >/dev/null
  curl -fsS -X POST "${OS_URL}/${new_index}/_refresh" >/dev/null

  local new_count
  new_count="$(curl -fsS "${OS_URL}/${new_index}/_count" | python3 -c 'import sys,json; print(json.load(sys.stdin)["count"])')"
  echo "    Target ${new_index} doc count: ${new_count} (source was ${old_count})"
  if [ "${new_count}" -lt "$(( old_count * 98 / 100 ))" ] && [ "${old_count}" -gt 0 ]; then
    echo "ERROR: doc count mismatch (${new_count} vs ${old_count}); aborting cutover!" >&2
    exit 1
  fi

  echo "    Cutting over ${alias_name} -> alias pointing to ${new_index}..."
  sudo systemctl stop share-projector || true
  curl -fsS -X DELETE "${OS_URL}/${alias_name}" >/dev/null
  curl -fsS -X POST "${OS_URL}/_aliases" \
    -H "Content-Type: application/json" \
    -d "{\"actions\":[{\"add\":{\"index\":\"${new_index}\",\"alias\":\"${alias_name}\",\"is_write_index\":true}}]}" >/dev/null
  sudo systemctl start share-projector || true
  echo "    Cutover complete: ${alias_name} -> ${new_index}"
}

recreate_and_swap "share_works" "${INFRA_DIR}/works-index.json" ""
recreate_and_swap "share_scholars" "${INFRA_DIR}/scholars-index.json" \
  "if (ctx._source.confirmed_works != null) { for (w in ctx._source.confirmed_works) { w.remove('organization_ids'); } }"

echo "==> OpenSearch cluster & index stats after v2 cutover:"
curl -fsS "${OS_URL}/_cat/indices/share_*?v&h=index,pri,docs.count,store.size"
