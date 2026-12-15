#!/usr/bin/env bash
# Record the real window on the real desktop, and nothing else.
#   scripts/native.sh OUT SECONDS [BIN]
# Uses a private configuration so the recording touches no history or settings,
# and captures only the window this script started.
set -u
OUT=${1:?usage: native.sh OUT SECONDS [BIN]}
RUN=${2:-120}
BIN=${3:-target/release/mochida}
mkdir -p "$OUT"
export DISPLAY=${DISPLAY:-:0}
unset WAYLAND_DISPLAY
export XDG_CONFIG_HOME=$OUT/cfg XDG_DATA_HOME=$OUT/data
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"
export MOCHIDA_FRAME_TRACE=$OUT/frames.jsonl
: >"$OUT/frames.jsonl"

env -u WAYLAND_DISPLAY "$BIN" >"$OUT/app.log" 2>&1 &
APP=$!
sleep 6
WID=$(xdotool search --pid "$APP" 2>/dev/null | tail -1)
if [ -z "${WID:-}" ]; then echo "no window" >"$OUT/summary.txt"; kill "$APP" 2>/dev/null; exit 1; fi
eval "$(xdotool getwindowgeometry --shell "$WID")"
echo "window ${WIDTH}x${HEIGHT}+${X}+${Y}" >"$OUT/summary.txt"
xdotool windowactivate "$WID" 2>/dev/null
xdotool windowfocus "$WID" 2>/dev/null

ffmpeg -loglevel error -y -f x11grab -window_id "$WID" -framerate 30 -draw_mouse 0 \
  -i "$DISPLAY" -t "$RUN" -c:v libx264 -preset ultrafast -crf 18 -pix_fmt yuv420p \
  "$OUT/native.mp4" >>"$OUT/ffmpeg.log" 2>&1 &
REC=$!

press() { xdotool key --window "$WID" --clearmodifiers "$1" 2>/dev/null; }
click() { xdotool mousemove --window "$WID" "$1" "$2" click 1 2>/dev/null; }

sleep 2
for step in $(seq 0 $((RUN / 10))); do
  sleep 10
  case $step in
    1) press o; sleep 1; press 4 ;;              # bell
    3) press o; sleep 1; press 3 ;;              # ball
    5) press o; sleep 1; press 2 ;;              # treat
    7) press e; sleep 4; press b; sleep 2; press Escape ;;
    9) press z; sleep 3; press Escape ;;         # health
    11) press 8; sleep 3; press Escape ;;        # preferences: presets
    13) press .; sleep 3; press . ;;             # zen
    15) xdotool windowsize "$WID" 1100 660; sleep 3; xdotool windowsize "$WID" 1280 720 ;;
    17) press r; sleep 4; press Escape ;;        # replay
  esac
done
wait "$REC" 2>/dev/null
kill "$APP" 2>/dev/null
sleep 1
echo "recorded $(ls -l "$OUT/native.mp4" | awk '{print $5}') bytes" >>"$OUT/summary.txt"
"$(dirname "$0")/continuity.py" "$OUT/frames.jsonl" --json "$OUT/continuity.json" \
  >"$OUT/continuity.txt" 2>&1
status=$?
echo "continuity_exit=$status" >>"$OUT/summary.txt"
exit "$status"
