#!/usr/bin/env bash
# End-to-end: dev stack + migrate + API + worker, then the ignored e2e tests.
set -euo pipefail
cd "$(dirname "$0")/.."

RUN=$(mktemp -d)
cleanup() {
  for pid in "$RUN"/*.pid; do [[ -f $pid ]] && kill "$(cat "$pid")" 2>/dev/null || true; done
  echo "logs kept in $RUN"
}
trap cleanup EXIT

scripts/dev-stack.sh stack
cargo build --quiet
BIN=target/debug/image-processor
$BIN migrate --force

$BIN serve >"$RUN/serve.log" 2>&1 & echo $! >"$RUN/serve.pid"
$BIN queue:work --concurrency=2 >"$RUN/worker.log" 2>&1 & echo $! >"$RUN/worker.pid"

URL="${APP_URL:-http://127.0.0.1:8000}"
for _ in $(seq 1 60); do curl -fsS -o /dev/null "$URL/up" && break; sleep 0.5; done
curl -fsS -o /dev/null "$URL/up" || { echo "API did not start"; cat "$RUN/serve.log"; exit 1; }

cargo nextest run --run-ignored only --test e2e_test
