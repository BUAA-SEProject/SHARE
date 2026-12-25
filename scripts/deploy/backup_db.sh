#!/usr/bin/env bash
set -euo pipefail

# DI26 daily PostgreSQL backup script (zero secrets in repo; reads env or defaults).
BACKUP_DIR="${SHARE_BACKUP_DIR:-/home/ubuntu/backups/share}"
RETENTION_DAYS="${SHARE_BACKUP_RETENTION_DAYS:-7}"
PG_CTR="${SHARE_PG_CONTAINER:-$(docker ps --format '{{.Names}}' | grep -i postgres | head -n1 || true)}"
PG_USER="${POSTGRES_USER:-share_dev}"
PG_DB="${POSTGRES_DB:-share}"

if [ -z "${PG_CTR}" ]; then
  echo "ERROR: PostgreSQL container not found" >&2
  exit 1
fi

mkdir -p "${BACKUP_DIR}"
TS="$(date -u +%Y%m%dT%H%M%SZ)"
TMP_FILE="${BACKUP_DIR}/share-${TS}.sql.gz.tmp"
FINAL_FILE="${BACKUP_DIR}/share-${TS}.sql.gz"

echo "==> Starting PostgreSQL backup from ${PG_CTR} (${PG_DB}) to ${FINAL_FILE}"
docker exec "${PG_CTR}" pg_dump -U "${PG_USER}" -d "${PG_DB}" --no-owner --no-privileges \
  | gzip -1 > "${TMP_FILE}"

gzip -t "${TMP_FILE}"
mv "${TMP_FILE}" "${FINAL_FILE}"
SIZE_BYTES="$(wc -c < "${FINAL_FILE}")"
echo "==> Backup verified: ${FINAL_FILE} (${SIZE_BYTES} bytes)"

find "${BACKUP_DIR}" -maxdepth 1 -type f -name 'share-*.sql.gz' -mtime +"${RETENTION_DAYS}" -delete
echo "==> Retained backups in ${BACKUP_DIR} (last ${RETENTION_DAYS} days)"
