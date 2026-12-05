#!/bin/sh
# Run on the server with a local sync/ checkout or uploaded source bundle.
# Back up data, build first, atomically swap the executable, then health-check.
set -eu
SOURCE=${1:?Usage: update-server.sh /absolute/path/to/sync}
BIN=${GRINDLOG_SYNC_BIN:-/usr/local/bin/grindlog-sync}
SERVICE=${GRINDLOG_SYNC_SERVICE:-grindlog-sync}
HEALTH=${GRINDLOG_SYNC_HEALTH:-http://127.0.0.1:8787/healthz}
STAMP=$(date +%Y%m%d-%H%M%S)

test "$(id -u)" = 0 || { echo 'Run as root.' >&2; exit 1; }
test -f "$SOURCE/Cargo.toml"
cd "$SOURCE"
cargo build --locked --release -p grindlog-sync-server
test -x target/release/grindlog-sync
runuser -u grindlog-sync -- sh -c 'umask 077; exec "$1" backup' sh "$BIN"
cp -p "$BIN" "$BIN.previous-$STAMP"
install -m 755 target/release/grindlog-sync "$BIN.next"
mv -f "$BIN.next" "$BIN"

rollback() {
  echo 'Health check failed; restoring previous executable.' >&2
  install -m 755 "$BIN.previous-$STAMP" "$BIN.rollback"
  mv -f "$BIN.rollback" "$BIN"
  systemctl restart "$SERVICE"
  exit 1
}
systemctl restart "$SERVICE" || rollback
tries=0
until curl -fsS --max-time 3 "$HEALTH"; do
  tries=$((tries + 1))
  test "$tries" -lt 10 || rollback
  sleep 1
done
systemctl is-active --quiet "$SERVICE" || rollback
echo "Updated. Previous executable: $BIN.previous-$STAMP"
