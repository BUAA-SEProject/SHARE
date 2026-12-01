#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OPENSEARCH_URL="${OPENSEARCH_URL:-http://127.0.0.1:9200}"
WORKS_INDEX="${OPENSEARCH_WORKS_INDEX:-share_works}"
SCHOLARS_INDEX="${OPENSEARCH_SCHOLARS_INDEX:-share_scholars}"
WORKS_MAPPING="$ROOT_DIR/infra/opensearch/works-index.json"
SCHOLARS_MAPPING="$ROOT_DIR/infra/opensearch/scholars-index.json"

usage() {
  cat <<'EOF'
Usage:
  ./infra/opensearch/init-index.sh              Create share_works and share_scholars indices if absent
  ./infra/opensearch/init-index.sh --recreate   Delete and recreate both v2 indices
  ./infra/opensearch/init-index.sh --verify     Run OpenSearch v2 search & PIT prototype verification
EOF
}

check_health() {
  if ! curl -fsS "$OPENSEARCH_URL/_cluster/health" >/dev/null; then
    echo "OpenSearch is not reachable at $OPENSEARCH_URL" >&2
    exit 1
  fi
}

create_index() {
  local idx="$1"
  local mapping="$2"
  local recreate="${3:-false}"

  if curl -fsS -I "$OPENSEARCH_URL/$idx" >/dev/null 2>&1; then
    if [[ "$recreate" == "true" ]]; then
      echo "Deleting existing index: $idx"
      curl -fsS -X DELETE "$OPENSEARCH_URL/$idx" >/dev/null
    else
      echo "Index already exists: $idx (pass --recreate to rebuild)"
      return 0
    fi
  fi

  echo "Creating index: $idx"
  curl -fsS -X PUT "$OPENSEARCH_URL/$idx" \
    -H 'Content-Type: application/json' \
    --data-binary "@$mapping" >/dev/null
  echo "Created index: $idx"
}

case "${1:-}" in
  "" )
    check_health
    create_index "$WORKS_INDEX" "$WORKS_MAPPING" false
    create_index "$SCHOLARS_INDEX" "$SCHOLARS_MAPPING" false
    ;;
  "--recreate" )
    check_health
    create_index "$WORKS_INDEX" "$WORKS_MAPPING" true
    create_index "$SCHOLARS_INDEX" "$SCHOLARS_MAPPING" true
    ;;
  "--verify" )
    check_health
    python3 "$ROOT_DIR/infra/opensearch/verify-search-v2.py"
    ;;
  "-h"|"--help" )
    usage
    ;;
  * )
    usage >&2
    exit 2
    ;;
esac
