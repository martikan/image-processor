#!/usr/bin/env bash
# Podman secrets for the app containers (deploy/quadlet/, scripts/container-stack.sh).
# APP_KEY is generated here. Infra credentials belong to the infra (locally the dev stack,
# elsewhere managed services) and are read from the environment:
#   DATABASE_URL, AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY
# Values go to podman over stdin only: never as arguments, never in files.
# Usage: scripts/stack-secrets.sh create|rotate|list
#   create  create the missing secrets, keep existing ones
#   rotate  new APP_KEY, infra secrets replaced from the environment
#   list    show secret names, never values
set -euo pipefail

IMAGE=${IMAGE:-localhost/image-processor:dev}
APP_KEY=imgproc-app-key
DATABASE_URL_SECRET=imgproc-database-url
S3_ACCESS_KEY=imgproc-s3-access-key
S3_SECRET_KEY=imgproc-s3-secret-key
SECRETS=("$APP_KEY" "$DATABASE_URL_SECRET" "$S3_ACCESS_KEY" "$S3_SECRET_KEY")

exists() { podman secret exists "$1"; }

put() { # name, value
  printf %s "$2" | podman secret create --replace "$1" - >/dev/null
  echo "created $1"
}

app_key() {
  podman image exists "$IMAGE" || { echo "missing image $IMAGE (podman build -t $IMAGE .)" >&2; exit 1; }
  podman run --rm "$IMAGE" key:generate --show
}

from_env() { # variable
  [[ -n ${!1:-} ]] || { echo "set $1 (infra credential) in the environment" >&2; exit 1; }
  printf %s "${!1}"
}

generate() { # name
  case $1 in
    "$APP_KEY") app_key ;;
    "$DATABASE_URL_SECRET") from_env DATABASE_URL ;;
    "$S3_ACCESS_KEY") from_env AWS_ACCESS_KEY_ID ;;
    "$S3_SECRET_KEY") from_env AWS_SECRET_ACCESS_KEY ;;
  esac
}

create() {
  local name value
  for name in "${SECRETS[@]}"; do
    exists "$name" && continue
    value=$(generate "$name")
    put "$name" "$value"
  done
}

rotate() {
  local name value
  for name in "${SECRETS[@]}"; do
    value=$(generate "$name")
    put "$name" "$value"
  done
  echo "Secrets replaced. Restart the app units to pick them up." >&2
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
