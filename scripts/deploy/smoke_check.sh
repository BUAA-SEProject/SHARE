#!/usr/bin/env bash
set -euo pipefail

BASE_URL="${1:-https://share.ubaa.top}"
echo "==> Smoke checking ${BASE_URL}"

for attempt in 1 2 3 4 5; do
  if curl -fsS "${BASE_URL}/api/v1/capabilities" | grep -q '"registration"'; then
    break
  fi
  if [ "${attempt}" -eq 5 ]; then
    echo "FAIL: ${BASE_URL}/api/v1/capabilities did not return valid JSON"
    exit 1
  fi
  sleep 2
done
echo "  OK  GET /api/v1/capabilities"

SEARCH_RESP=$(curl -fsS -X POST "${BASE_URL}/api/v1/search/achievements" \
  -H "Content-Type: application/json" \
  -d '{"search_query":{"mode":"achievement","q":"","page_size":5,"data_scope":"real"}}')
echo "${SEARCH_RESP}" | grep -q '"results"' || { echo "FAIL: search response missing results"; exit 1; }
echo "  OK  POST /api/v1/search/achievements"

for route in "/" "/stats" "/coauthor" "/console/login"; do
  code=$(curl -s -o /dev/null -w "%{http_code}" "${BASE_URL}${route}")
  if [ "${code}" != "200" ]; then
    echo "FAIL: GET ${route} returned HTTP ${code}"
    exit 1
  fi
  echo "  OK  GET ${route} (HTTP ${code})"
done

echo "==> All smoke checks passed for ${BASE_URL}"
