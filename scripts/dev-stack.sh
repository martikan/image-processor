#!/usr/bin/env bash
# Local dev stack: Postgres, Redis, MinIO in one Podman pod, plus the app (API + worker).
# The pod also joins network `imgproc` as postgres/redis/minio, so the app units in
# deploy/quadlet/ use it as their infra (in a real deployment that is managed services).
# Usage: scripts/dev-stack.sh up|stack|down|status|logs|reset
#   up      containers + build + migrate + worker + API (waits for /up)
#   stack   containers only (used by scripts/e2e.sh)
#   down    stop API + worker, remove the pod (data volumes kept)
#   logs    follow API and worker logs
#   reset   down + delete data volumes
set -euo pipefail

cd "$(dirname "$0")/.."
POD=imgproc-dev
NETWORK=imgproc
SUBNET=10.89.20.0/24  # same as deploy/quadlet/imgproc.network
PG_IMAGE=docker.io/library/postgres:18
REDIS_IMAGE=docker.io/library/redis:8
MINIO_IMAGE=docker.io/chainguard/minio:latest  # official minio images no longer public
MC_IMAGE=docker.io/chainguard/minio-client:latest
VOLUMES=(imgproc-pg imgproc-redis imgproc-minio)
RUN=.run
BIN=target/debug/image-processor
URL=http://127.0.0.1:8000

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

stack() {
  load_env
  podman network exists "$NETWORK" || podman network create --subnet "$SUBNET" "$NETWORK" >/dev/null
  podman pod exists "$POD" || podman pod create --name "$POD" \
    --network "$NETWORK:alias=postgres,alias=redis,alias=minio" \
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

running() { [[ -f "$RUN/$1.pid" ]] && kill -0 "$(cat "$RUN/$1.pid")" 2>/dev/null; }

start() { # name, command args...
  local name=$1; shift
  if running "$name"; then echo "$name already running (pid $(cat "$RUN/$name.pid"))"; return; fi
  "$BIN" "$@" >"$RUN/$name.log" 2>&1 &
  echo $! >"$RUN/$name.pid"
  echo "$name started (pid $!, log $RUN/$name.log)"
}

stop() {
  local name=$1
  if running "$name"; then kill "$(cat "$RUN/$name.pid")"; echo "$name stopped"; fi
  rm -f "$RUN/$name.pid"
}

up() {
  stack
  mkdir -p "$RUN"
  if ! running serve && curl -fs -o /dev/null "$URL/up"; then
    echo "something else already serves $URL; stop it first" >&2; exit 1
  fi
  cargo build --quiet
  "$BIN" migrate
  start worker queue:work
  start serve serve
  for _ in $(seq 1 60); do
    curl -fs -o /dev/null "$URL/up" && { echo "API up at $URL"; return; }
    running serve || break
    sleep 0.5
  done
  echo "API did not start; last log lines:" >&2; tail -20 "$RUN/serve.log" >&2; exit 1
}

down() {
  stop serve
  stop worker
  podman pod rm -f "$POD" >/dev/null 2>&1 || true
  echo "pod removed"
}

status() {
  podman pod ps --filter name="$POD"
  podman ps --pod --filter pod="$POD"
  for name in serve worker; do
    if running "$name"; then echo "$name: running (pid $(cat "$RUN/$name.pid"))"; else echo "$name: stopped"; fi
  done
}

logs() { tail -F "$RUN/serve.log" "$RUN/worker.log"; }

reset() { down; podman volume rm -f "${VOLUMES[@]}" >/dev/null; echo "volumes removed"; }

case "${1:-}" in
  up) up ;; stack) stack ;; down) down ;; status) status ;; logs) logs ;; reset) reset ;;
  *) echo "usage: $0 up|stack|down|status|logs|reset" >&2; exit 2 ;;
esac
