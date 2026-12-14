#!/usr/bin/env bash
# Run the app (migrate, API replicas, workers) as Podman Quadlet units (deploy/quadlet/)
# under systemd --user. Infra is not a unit: locally it is the dev stack pod on network
# `imgproc` (scripts/dev-stack.sh stack), elsewhere managed services set in deploy/stack.env.
# Usage: scripts/quadlet.sh install|up [N] [M]|down|status|logs
#   install   link deploy/ into ~/.config/containers/systemd/imgproc and reload systemd
#   up N M    install, dev stack, images, secrets, then N API replicas and M workers (2, 2)
#   down      stop every imgproc unit (dev stack and secrets kept)
#   status    list imgproc units
#   logs      follow the journal of every imgproc unit
set -euo pipefail

cd "$(dirname "$0")/.."
IMAGE=localhost/image-processor:dev
UNIT_DIR=${XDG_CONFIG_HOME:-$HOME/.config}/containers/systemd
LINK=$UNIT_DIR/imgproc

sctl() { systemctl --user "$@"; }

install() {
  mkdir -p "$UNIT_DIR"
  # Link deploy/, not deploy/quadlet/: units reach ../stack.env both via the link and via the target.
  ln -sfn "$PWD/deploy" "$LINK"
  sctl daemon-reload
  echo "units linked at $LINK"
}

images() {
  podman image exists "$IMAGE" || podman build -t "$IMAGE" .
  # Pull here, not in systemd: a first pull can outlast the unit start timeout.
  sed -n 's/^Image=//p' deploy/quadlet/*.container | sort -u | while read -r image; do
    [[ $image == localhost/* ]] || podman image exists "$image" || podman pull "$image"
  done
}

instances() { # unit, count
  local i units=()
  for ((i = 1; i <= $2; i++)); do units+=("$1@$i.service"); done
  printf '%s\n' "${units[@]}"
}

secrets() { # infra credentials from the dev stack's .env, as seen from network `imgproc`
  (
    set -a; source .env; set +a
    DATABASE_URL="postgres://$DB_USERNAME:$DB_PASSWORD@postgres:5432/$DB_DATABASE"
    scripts/stack-secrets.sh create
  )
}

up() {
  local n=${1:-2} m=${2:-2}
  install  # also picks up edited units
  scripts/dev-stack.sh stack
  images
  secrets
  # shellcheck disable=SC2046
  sctl start $(instances imgproc-api "$n") $(instances imgproc-worker "$m")
  status
}

down() { sctl stop 'imgproc-*'; echo "stack stopped"; }

status() { sctl list-units --all --no-pager 'imgproc-*'; }

logs() { journalctl --user -f -u 'imgproc-*'; }

case ${1:-} in
  install) install ;;
  up) shift; up "$@" ;;
  down) down ;;
  status) status ;;
  logs) logs ;;
  *) echo "usage: $0 install|up [N] [M]|down|status|logs" >&2; exit 2 ;;
esac
