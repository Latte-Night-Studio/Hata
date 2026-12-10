#!/bin/sh
# Drive the editor on a private virtual KWin screen: start it, then carry out steps read from
# a file, without touching the desktop you work on. KDE only (kwin_wayland with Xwayland,
# spectacle, xdotool). The editor runs as an X11 client of the private Xwayland, so clicks go
# to it through XTEST there and nowhere else.
#
#   scripts/virtual-drive.sh <steps-file> [-- editor arguments]
#
# Steps, one a line: `sleep SECONDS`, `click X Y` (screen pixels), `wheel X Y N` (N notches
# down, negative up), `key KEYS…` (xdotool key names), `type TEXT`, `shot FILE.png`. The steps file may be a FIFO, to give steps one by one
# after looking at the shots; the session ends when it closes. The editor
# binary is target/debug/hata or $HATA_BIN; its environment is yours (so XDG_DATA_HOME and the
# like can point it at a test folder). Everything started here is stopped at the end.
#
# KWin asks before an X11 client may inject input. The private session reads its own KWin
# settings, which allow it without asking; your real settings are not touched.
#
# The program gets an empty XDG_RUNTIME_DIR of its own: with WAYLAND_DISPLAY unset, libwayland
# falls back to `wayland-0` there, which in your runtime folder is your real desktop (SDL did
# exactly that: Minecraft 26.3 opened its window on the real screen). Here it finds no socket
# and the program uses the private X11 display.
set -eu
steps=$(realpath "$1"); shift
[ "${1:-}" = "--" ] && shift
root=$(dirname "$0")/..
bin=$(realpath "${HATA_BIN:-$root/target/debug/hata}")
socket="hata-drive-$$"
envfile=$(mktemp)
kwin_config=$(mktemp -d)
printf '[Xwayland]\nXwaylandEisNoPrompt=true\n' > "$kwin_config/kwinrc"
# The editor's arguments go into the launcher: KWin would start each of its own as a program.
args=""
for a in "$@"; do args="$args '$(printf %s "$a" | sed "s/'/'\\\\''/g")'"; done
export bin steps socket envfile kwin_config args
export WAYLAND_DISPLAY="$socket"
unset DISPLAY
exec dbus-run-session -- sh -c '
  # KWin starts the launcher once Xwayland is up, with DISPLAY set to it.
  launcher=$(mktemp)
  app_runtime=$(mktemp -d)
  chmod 700 "$app_runtime"
  cat > "$launcher" <<EOF
#!/bin/sh
echo "\$DISPLAY" > "$envfile"
exec env -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$app_runtime" SDL_VIDEODRIVER=x11 "$bin" $args
EOF
  chmod +x "$launcher"
  env -u WAYLAND_DISPLAY -u DISPLAY XDG_CONFIG_HOME="$kwin_config" kwin_wayland --virtual \
    --xwayland --width=1440 --height=900 --socket="$socket" --no-lockscreen \
    --no-global-shortcuts "$launcher" >/dev/null 2>&1 &
  kwin=$!
  i=0; while [ ! -s "$envfile" ] && [ $i -lt 200 ]; do sleep 0.1; i=$((i+1)); done
  display=$(cat "$envfile")
  [ -n "$display" ] || { echo "Xwayland did not start" >&2; kill $kwin; exit 1; }
  while read -r verb rest; do
    set -- $rest; a=${1:-}; b=${2:-}; c=${3:-}
    case "$verb" in
      key) DISPLAY="$display" xdotool key --delay 80 $rest ;;
      type) DISPLAY="$display" xdotool type --delay 40 "$rest" ;;
      sleep) sleep "$a" ;;
      click) DISPLAY="$display" xdotool mousemove "$a" "$b" sleep 0.2 click 1 ;;
      wheel) button=5; n=$c
             if [ "$n" -lt 0 ]; then button=4; n=$((-n)); fi
             DISPLAY="$display" xdotool mousemove "$a" "$b" sleep 0.2 click --repeat "$n" --delay 60 "$button" ;;
      shot) WAYLAND_DISPLAY="$socket" spectacle -b -n -f -o "$(realpath -m "$a")" >/dev/null 2>&1 \
              && echo "shot $a" || echo "spectacle failed for $a" >&2 ;;
      ""|"#"*) ;;
      *) echo "unknown step: $verb" >&2 ;;
    esac
  done < "$steps"
  pkill -P $kwin 2>/dev/null || true
  kill $kwin 2>/dev/null || true
  i=0; while kill -0 $kwin 2>/dev/null && [ $i -lt 30 ]; do sleep 0.1; i=$((i+1)); done
  kill -9 $kwin 2>/dev/null || true
  rm -f "$launcher" "$envfile"; rm -rf "$kwin_config" "$app_runtime"
  # Services the private bus started outlive it: stop exactly those whose environment names
  # this bus, and nothing else.
  for p in $(pgrep -u "$(id -u)"); do
    [ "$p" = "$$" ] && continue
    if tr "\0" "\n" 2>/dev/null < /proc/$p/environ \
        | grep -qxF "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS"; then
      kill "$p" 2>/dev/null || true
    fi
  done
' sh
