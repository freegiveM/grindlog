#!/bin/sh
# Install root-owned on the server. authorized_keys forces this command;
# the CI key cannot open a shell or forward ports. Input is a static ELF binary.
set -eu
umask 077
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
set -f
set -- ${SSH_ORIGINAL_COMMAND:-}
test "$#" -eq 2 || exit 64
REV=$1
HASH=$2
case "$REV" in *[!0-9a-f]*|'') exit 64;; esac
case "$HASH" in *[!0-9a-f]*|'') exit 64;; esac
test "${#REV}" -eq 40 || exit 64
test "${#HASH}" -eq 64 || exit 64
ROOT=/opt/grindlog-releases
BIN=/usr/local/bin/grindlog-sync
SERVICE=grindlog-sync
mkdir -p "$ROOT"
exec 9>/run/lock/grindlog-deploy.lock
flock -n 9 || { echo 'Another deployment is running.' >&2; exit 75; }
TMP=$(mktemp -d "$ROOT/.incoming.XXXXXX")
trap 'rm -f "$TMP/grindlog-sync"; rmdir "$TMP" 2>/dev/null || true' EXIT
# Bound writes to 32 MiB, enough for this server without unbounded upload storage.
head -c 33554433 > "$TMP/grindlog-sync"
test "$(wc -c < "$TMP/grindlog-sync")" -le 33554432
printf '%s  %s\n' "$HASH" "$TMP/grindlog-sync" | sha256sum -c -
test "$(od -An -tx1 -N4 "$TMP/grindlog-sync" | tr -d ' \n')" = 7f454c46
chmod 755 "$TMP/grindlog-sync"
"$TMP/grindlog-sync" --version
DEST="$ROOT/$REV-$HASH"
if test ! -d "$DEST"; then mkdir "$DEST"; install -m 755 "$TMP/grindlog-sync" "$DEST/grindlog-sync"; fi
runuser -u grindlog-sync -- sh -c 'umask 077; exec "$1" backup' sh "$BIN"
PREVIOUS="$ROOT/previous-$(date +%Y%m%d-%H%M%S)-$$"
cp -p "$BIN" "$PREVIOUS"
install -m 755 "$DEST/grindlog-sync" "$BIN.next"
mv -f "$BIN.next" "$BIN"
rollback() {
  echo 'Deployment failed; restoring the previous executable. Database backup is preserved.' >&2
  install -m 755 "$PREVIOUS" "$BIN.rollback"
  mv -f "$BIN.rollback" "$BIN"
  systemctl restart "$SERVICE"
  exit 1
}
systemctl restart "$SERVICE" || rollback
tries=0
until curl -fsS --max-time 3 http://127.0.0.1:8787/healthz; do
  tries=$((tries+1)); test "$tries" -lt 10 || rollback; sleep 1
done
systemctl is-active --quiet "$SERVICE" || rollback
printf '%s\n' "$REV" > "$ROOT/DEPLOYED_REVISION"
printf '%s\n' "$HASH" > "$ROOT/DEPLOYED_SHA256"
echo "Deployed revision $REV"
