#!/usr/bin/env bash
# Run the container stack as Podman Quadlet units (deploy/quadlet/) under systemd --user.
# Usage: scripts/quadlet.sh install|up [N] [M]|down|status|logs|reset
#   install   link deploy/ into ~/.config/containers/systemd/imgproc and reload systemd
#   up N M    build/pull images, create secrets, start N API replicas and M workers (2, 2)
#   down      stop every imgproc unit (volumes and secrets kept)
#   status    list imgproc units
#   logs      follow the journal of every imgproc unit
#   reset     down + delete the stack's data volumes
set -euo pipefail

cd "$(dirname "$0")/.."
IMAGE=localhost/image-processor:dev
UNIT_DIR=${XDG_CONFIG_HOME:-$HOME/.config}/containers/systemd
LINK=$UNIT_DIR/imgproc
VOLUMES=(imgproc-stack-pg imgproc-stack-redis imgproc-stack-minio)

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
  sed -n 's/^Image=//p' deploy/quadlet/*.container | sort -u | grep -v '^localhost/' |
    while read -r image; do podman image exists "$image" || podman pull "$image"; done
}

instances() { # unit, count
  local i units=()
  for ((i = 1; i <= $2; i++)); do units+=("$1@$i.service"); done
  printf '%s\n' "${units[@]}"
}

up() {
  local n=${1:-2} m=${2:-2}
  [[ -L $LINK ]] || install
  if podman pod exists imgproc-dev && [[ $(podman pod inspect imgproc-dev --format '{{.State}}') == Running ]]; then
    echo "dev stack holds 127.0.0.1:9000; run scripts/dev-stack.sh down first" >&2; exit 1
  fi
  images
  scripts/stack-secrets.sh create
  # shellcheck disable=SC2046
  sctl start $(instances imgproc-api "$n") $(instances imgproc-worker "$m")
  status
}

down() { sctl stop 'imgproc-*'; echo "stack stopped"; }

status() { sctl list-units --all --no-pager 'imgproc-*'; }

logs() { journalctl --user -f -u 'imgproc-*'; }

reset() { down; podman volume rm -f "${VOLUMES[@]}" >/dev/null; echo "volumes removed"; }

case ${1:-} in
  install) install ;;
  up) shift; up "$@" ;;
  down) down ;;
  status) status ;;
  logs) logs ;;
  reset) reset ;;
  *) echo "usage: $0 install|up [N] [M]|down|status|logs|reset" >&2; exit 2 ;;
esac
