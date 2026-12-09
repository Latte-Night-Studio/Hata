#!/bin/sh
# Start the editor on a private virtual KWin screen and save a screenshot of it, without
# touching the desktop you work on. KDE only (kwin_wayland, spectacle).
#
#   scripts/virtual-shot.sh <out.png> [seconds] [-- editor arguments]
#
# The editor binary is target/debug/hata or $HATA_BIN (build it first). It runs for `seconds` (default 6)
# before the shot, then everything started here is stopped.
set -eu
out=$(realpath -m "$1"); shift
wait_s=6
if [ $# -gt 0 ] && [ "$1" != "--" ]; then wait_s=$1; shift; fi
[ "${1:-}" = "--" ] && shift
root=$(dirname "$0")/..
bin=$(realpath "${HATA_BIN:-$root/target/debug/hata}")
socket="hata-shot-$$"
export bin out wait_s socket
# Whatever the private bus starts must not reach the real desktop.
export WAYLAND_DISPLAY="$socket"
unset DISPLAY
exec dbus-run-session -- sh -c '
  env -u WAYLAND_DISPLAY -u DISPLAY kwin_wayland --virtual --width=1440 --height=900 --socket="$socket" \
    --no-lockscreen --no-global-shortcuts >/dev/null 2>&1 &
  kwin=$!
  i=0; while [ ! -S "$XDG_RUNTIME_DIR/$socket" ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done
  WAYLAND_DISPLAY="$socket" "$bin" "$@" &
  app=$!
  sleep "$wait_s"
  WAYLAND_DISPLAY="$socket" spectacle -b -n -f -o "$out" >/dev/null 2>&1 || echo "spectacle failed" >&2
  alive=no; kill -0 $app 2>/dev/null && alive=yes
  kill $app $kwin 2>/dev/null || true
  # Bounded: a bare wait can hang on whatever the private session started.
  i=0
  while { kill -0 $app 2>/dev/null || kill -0 $kwin 2>/dev/null; } && [ $i -lt 30 ]; do
    sleep 0.1; i=$((i+1))
  done
  kill -9 $app $kwin 2>/dev/null || true
  # Services the private bus started (portals, secret store) outlive it: stop exactly those
  # whose environment names this bus, and nothing else.
  for p in $(pgrep -u "$(id -u)"); do
    [ "$p" = "$$" ] && continue
    if tr "\0" "\n" 2>/dev/null < /proc/$p/environ \
        | grep -qxF "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS"; then
      kill "$p" 2>/dev/null || true
    fi
  done
  echo "{\"shot\":\"$out\",\"app_alive_at_shot\":\"$alive\"}"
' sh "$@"
