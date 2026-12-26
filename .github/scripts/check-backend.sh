#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  api) port=8089 ;;
  rmu) port=8090 ;;
  *) echo "Usage: $0 api|rmu" >&2; exit 2 ;;
esac

work=$(mktemp -d)
cleanup() {
  if [[ -n ${emulator_pid:-} ]]; then
    kill "$emulator_pid" 2>/dev/null || true
    wait "$emulator_pid" || true
  fi
  if [[ -f "$work/pg/postmaster.pid" ]]; then
    pg_ctl -D "$work/pg" -m fast -w stop
  fi
  rm -rf "$work"
}
trap cleanup EXIT

export FIRESTORE_EMULATOR_HOST="127.0.0.1:$port"
firestore-emulator --host=127.0.0.1 --port="$port" >"$work/firestore.log" 2>&1 &
emulator_pid=$!
for _ in {1..60}; do
  if ! kill -0 "$emulator_pid" 2>/dev/null; then break; fi
  if grep -q 'Dev App Server is now running' "$work/firestore.log"; then break; fi
  sleep 1
done
if ! grep -q 'Dev App Server is now running' "$work/firestore.log"; then
  cat "$work/firestore.log" >&2
  exit 1
fi

if [[ $1 == api ]]; then
  cd apps/api
  # Use this process's emulator settings and bypass sbt 2's cached test results.
  sbt --server --no-server ";scalafmtCheckAll;testFull"
else
  # Only this job can access the Unix socket inside the private temporary directory.
  initdb -D "$work/pg" -A trust --no-locale -E UTF8 >/dev/null
  pg_ctl -D "$work/pg" -l "$work/postgres.log" -o "-k $work -c listen_addresses=" -w start
  TEST_DATABASE_URL="postgresql://$(id -un)@localhost/postgres?host=$work"
  export TEST_DATABASE_URL
  cd apps/read-model-updater
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  cargo build --locked
  cargo test --locked
fi
