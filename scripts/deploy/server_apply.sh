#!/usr/bin/env bash
set -euo pipefail

# Runs on the production host to atomically apply a staged SHARE release.
# Usage: server_apply.sh <stage_dir>
STAGE_DIR="${1:?stage_dir required}"
APP_DIR="${SHARE_APP_DIR:-/home/ubuntu/SHARE}"
RELEASE_SHA="${RELEASE_SHA:-manual-$(date -u +%Y%m%d%H%M%S)}"
APPLY_FRONTEND="${APPLY_FRONTEND:-false}"
APPLY_BACKEND="${APPLY_BACKEND:-false}"
APPLY_MIGRATIONS="${APPLY_MIGRATIONS:-false}"

echo "==> Applying SHARE release ${RELEASE_SHA} into ${APP_DIR}"
echo "    frontend=${APPLY_FRONTEND} backend=${APPLY_BACKEND} migrations=${APPLY_MIGRATIONS}"

mkdir -p "${APP_DIR}/.rollback" "${APP_DIR}/infra/postgres/migrations"

if [ "${APPLY_MIGRATIONS}" = "true" ] && [ -d "${STAGE_DIR}/migrations" ]; then
  echo "==> Stopping background workers before SQL migrations to avoid DDL deadlocks"
  sudo systemctl stop share-collector share-projector || true
  echo "==> Syncing SQL migrations and applying incremental (0002+) files"
  cp -f "${STAGE_DIR}"/migrations/*.sql "${APP_DIR}/infra/postgres/migrations/"
  PG_CTR=$(docker ps --format "{{.Names}}" | grep -i postgres | head -n1 || true)
  if [ -n "${PG_CTR}" ]; then
    for sql in "${APP_DIR}"/infra/postgres/migrations/*.sql; do
      base="$(basename "${sql}")"
      if [ "${base}" = "0001_initial_schema.sql" ]; then
        continue
      fi
      echo "    Applying ${base}"
      docker exec -i "${PG_CTR}" psql -U share_dev -d share -v ON_ERROR_STOP=1 < "${sql}"
    done
  else
    echo "WARN: Postgres container not found; skipping SQL migrations"
  fi
  if [ "${APPLY_BACKEND}" != "true" ]; then
    sudo systemctl start share-collector share-projector
  fi
fi

if [ "${APPLY_FRONTEND}" = "true" ] && [ -f "${STAGE_DIR}/frontend-dist.tar.gz" ]; then
  echo "==> Atomically deploying frontend/dist"
  mkdir -p "${APP_DIR}/frontend"
  rm -rf "${APP_DIR}/frontend/dist.next" "${APP_DIR}/.rollback/frontend-dist.prev"
  mkdir -p "${APP_DIR}/frontend/dist.next"
  tar -xzf "${STAGE_DIR}/frontend-dist.tar.gz" -C "${APP_DIR}/frontend/dist.next"
  if [ -d "${APP_DIR}/frontend/dist" ]; then
    mv "${APP_DIR}/frontend/dist" "${APP_DIR}/.rollback/frontend-dist.prev"
  fi
  mv "${APP_DIR}/frontend/dist.next" "${APP_DIR}/frontend/dist"
fi

if [ "${APPLY_BACKEND}" = "true" ] && [ -f "${STAGE_DIR}/backend-bins.tar.gz" ]; then
  echo "==> Installing Rust release binaries and restarting services"
  BIN_DIR="${APP_DIR}/backend/target/release"
  mkdir -p "${BIN_DIR}" "${APP_DIR}/.rollback/bin.prev" "${STAGE_DIR}/bins"
  tar -xzf "${STAGE_DIR}/backend-bins.tar.gz" -C "${STAGE_DIR}/bins"

  for b in share-api share-collector share-projector set-admin-role batch-disambiguate backfill-keywords; do
    if [ -f "${BIN_DIR}/${b}" ]; then
      cp -f "${BIN_DIR}/${b}" "${APP_DIR}/.rollback/bin.prev/${b}"
    fi
  done

  sudo systemctl stop share-api share-collector share-projector
  for b in share-api share-collector share-projector set-admin-role batch-disambiguate backfill-keywords; do
    if [ -f "${STAGE_DIR}/bins/${b}" ]; then
      install -m 0755 "${STAGE_DIR}/bins/${b}" "${BIN_DIR}/${b}"
    fi
  done
  sudo systemctl start share-api share-collector share-projector

  echo "==> Waiting for local share-api readiness"
  for i in $(seq 1 30); do
    if curl -fsS http://127.0.0.1:8000/api/v1/capabilities >/dev/null 2>&1; then
      echo "    share-api ready after ${i}s"
      break
    fi
    if [ "$i" -eq 30 ]; then
      echo "ERROR: share-api failed to become ready in 30s"
      sudo journalctl -u share-api -n 30 --no-pager
      exit 1
    fi
    sleep 1
  done
fi

echo "==> Checking systemd unit health"
for svc in share-api share-collector share-projector nginx; do
  state="$(systemctl is-active "${svc}" || true)"
  echo "    ${svc}: ${state}"
  if [ "${state}" != "active" ]; then
    echo "ERROR: ${svc} is not active"
    exit 1
  fi
done

echo "${RELEASE_SHA} $(date -u +%Y-%m-%dT%H:%M:%SZ)" > "${APP_DIR}/.current_release"
rm -rf "${STAGE_DIR}"
echo "==> Release ${RELEASE_SHA} applied successfully"
