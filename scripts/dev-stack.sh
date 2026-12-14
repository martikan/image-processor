#!/usr/bin/env bash
# Local dev stack: Postgres, Redis, MinIO in one Podman pod.
# Flags map 1:1 to Quadlet keys so M2 can turn them into units.
# Usage: scripts/dev-stack.sh up|down|status|reset
set -euo pipefail

cd "$(dirname "$0")/.."
POD=imgproc-dev
PG_IMAGE=docker.io/library/postgres:18
REDIS_IMAGE=docker.io/library/redis:8
MINIO_IMAGE=docker.io/chainguard/minio:latest  # official minio images no longer public
MC_IMAGE=docker.io/chainguard/minio-client:latest
VOLUMES=(imgproc-pg imgproc-redis imgproc-minio)

load_env() {
  [[ -f .env ]] || { echo "missing .env (cp .env.example .env)" >&2; exit 1; }
  set -a; source .env; set +a
  : "${DB_USERNAME:?}" "${DB_PASSWORD:?}" "${DB_DATABASE:?}"
  : "${AWS_ACCESS_KEY_ID:?}" "${AWS_SECRET_ACCESS_KEY:?}" "${AWS_BUCKET:?}"
}

exists() { podman container exists "$1"; }

wait_for() { # name, command...
  local name=$1; shift
  for _ in $(seq 1 60); do
    if "$@" >/dev/null 2>&1; then echo "$name ready"; return 0; fi
    sleep 1
  done
  echo "$name not ready after 60s" >&2; exit 1
}

up() {
  load_env
  podman pod exists "$POD" || podman pod create --name "$POD" \
    -p 127.0.0.1:5432:5432 -p 127.0.0.1:6379:6379 \
    -p 127.0.0.1:9000:9000 -p 127.0.0.1:9001:9001 >/dev/null

  exists "$POD-pg" || podman run -d --pod "$POD" --name "$POD-pg" \
    -e POSTGRES_USER="$DB_USERNAME" -e POSTGRES_PASSWORD="$DB_PASSWORD" \
    -e POSTGRES_DB="$DB_DATABASE" \
    -v imgproc-pg:/var/lib/postgresql "$PG_IMAGE" >/dev/null

  exists "$POD-redis" || podman run -d --pod "$POD" --name "$POD-redis" \
    -v imgproc-redis:/data "$REDIS_IMAGE" redis-server --appendonly yes >/dev/null

  exists "$POD-minio" || podman run -d --pod "$POD" --name "$POD-minio" \
    -e MINIO_ROOT_USER="$AWS_ACCESS_KEY_ID" -e MINIO_ROOT_PASSWORD="$AWS_SECRET_ACCESS_KEY" \
    -v imgproc-minio:/data:U "$MINIO_IMAGE" server /data --console-address :9001 >/dev/null

  podman pod start "$POD" >/dev/null

  wait_for postgres podman exec "$POD-pg" pg_isready -U "$DB_USERNAME"
  wait_for redis podman exec "$POD-redis" redis-cli ping
  wait_for minio curl -fsS http://127.0.0.1:9000/minio/health/ready

  podman run --rm --pod "$POD" \
    -e MC_HOST_local="http://$AWS_ACCESS_KEY_ID:$AWS_SECRET_ACCESS_KEY@127.0.0.1:9000" \
    "$MC_IMAGE" mb --ignore-existing "local/$AWS_BUCKET" >/dev/null
  echo "bucket $AWS_BUCKET ready (private)"
}

down() { podman pod rm -f "$POD" >/dev/null 2>&1 || true; echo "pod removed"; }

status() { podman pod ps --filter name="$POD"; podman ps --pod --filter pod="$POD"; }

reset() { down; podman volume rm -f "${VOLUMES[@]}" >/dev/null; echo "volumes removed"; }

case "${1:-}" in
  up) up ;; down) down ;; status) status ;; reset) reset ;;
  *) echo "usage: $0 up|down|status|reset" >&2; exit 2 ;;
esac
