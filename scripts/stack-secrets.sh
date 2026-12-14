#!/usr/bin/env bash
# Podman secrets for the container stack (deploy/quadlet/, scripts/container-stack.sh).
# Values go to podman over stdin only: never as arguments, never in files.
# Usage: scripts/stack-secrets.sh create|rotate|list
#   create  create the missing secrets, keep existing ones
#   rotate  replace every secret with a new value (see the note it prints)
#   list    show secret names, never values
set -euo pipefail

IMAGE=${IMAGE:-localhost/image-processor:dev}
APP_KEY=imgproc-app-key
DB_PASSWORD=imgproc-db-password
DATABASE_URL=imgproc-database-url
S3_ACCESS_KEY=imgproc-s3-access-key
S3_SECRET_KEY=imgproc-s3-secret-key
MC_HOST=imgproc-mc-host  # MC_HOST_local for the bucket container (its image has no shell)
SECRETS=("$APP_KEY" "$DB_PASSWORD" "$DATABASE_URL" "$S3_ACCESS_KEY" "$S3_SECRET_KEY" "$MC_HOST")

exists() { podman secret exists "$1"; }

put() { # name, value
  printf %s "$2" | podman secret create --replace "$1" - >/dev/null
  echo "created $1"
}

value() { podman secret inspect --showsecret --format '{{.SecretData}}' "$1"; }

app_key() {
  podman image exists "$IMAGE" || { echo "missing image $IMAGE (podman build -t $IMAGE .)" >&2; exit 1; }
  podman run --rm "$IMAGE" key:generate --show
}

generate() { # name
  case $1 in
    "$APP_KEY") app_key ;;
    "$DB_PASSWORD") openssl rand -hex 24 ;;
    "$DATABASE_URL") printf 'postgres://app:%s@postgres:5432/image_processor' "$(value "$DB_PASSWORD")" ;;
    "$S3_ACCESS_KEY") openssl rand -hex 10 ;;
    "$S3_SECRET_KEY") openssl rand -hex 20 ;;
    "$MC_HOST") printf 'http://%s:%s@minio:9000' "$(value "$S3_ACCESS_KEY")" "$(value "$S3_SECRET_KEY")" ;;
  esac
}

create() {
  for name in "${SECRETS[@]}"; do
    exists "$name" || put "$name" "$(generate "$name")"
  done
}

rotate() {
  for name in "${SECRETS[@]}"; do put "$name" "$(generate "$name")"; done
  cat >&2 <<'EOF'
Secrets rotated. Restart every stack container to pick them up.
Postgres reads its password only when the data volume is first created:
either reset the volume or run ALTER ROLE app PASSWORD '...' before restarting.
EOF
}

list() {
  for name in "${SECRETS[@]}"; do
    if exists "$name"; then echo "$name"; else echo "$name (missing)"; fi
  done
}

case ${1:-} in
  create) create ;;
  rotate) rotate ;;
  list) list ;;
  *) echo "usage: $0 create|rotate|list" >&2; exit 1 ;;
esac
