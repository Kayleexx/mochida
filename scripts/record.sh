#!/usr/bin/env bash
# Record the village under real churn and check every rendered frame.
#   scripts/record.sh OUT SECONDS
# Runs on an isolated X display with private config; nothing on the live session
# is touched and every child it starts is killed before it returns.
set -u
OUT=${1:?usage: record.sh OUT SECONDS}
SECONDS_TO_RUN=${2:-180}
FR=$OUT/frames
rm -rf "$OUT"; mkdir -p "$FR"
export DISPLAY=:95
unset WAYLAND_DISPLAY
export XDG_CONFIG_HOME=$OUT/cfg XDG_DATA_HOME=$OUT/data
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"
export MOCHIDA_FRAME_TRACE=$OUT/frames.jsonl

Xvfb :95 -screen 0 1280x720x24 >"$OUT/xvfb.log" 2>&1 &
XVFB=$!
sleep 2
"$(dirname "$0")/churn.py" "$((SECONDS_TO_RUN + 10))" >"$OUT/churn.log" 2>&1 &
CHURN=$!
PADS=()
for i in $(seq 1 30); do sleep 900 & PADS+=($!); done
sleep 1

BIN=${MOCHIDA_BIN:-target/release/mochida}
env -u WAYLAND_DISPLAY DISPLAY=:95 "$BIN" >"$OUT/app.log" 2>&1 &
APP=$!
sleep 6
WID=$(xdotool search --pid "$APP" 2>/dev/null | head -1)
[ -z "${WID:-}" ] && { echo "no window"; kill "$APP" "${PADS[@]}" "$XVFB" "$CHURN" 2>/dev/null; exit 1; }
xdotool windowfocus "$WID" 2>/dev/null
press() { xdotool key --window "$WID" --clearmodifiers "$1" 2>/dev/null; }

START_NS=$(date +%s%N)
CAPTURE_FRAMES=${CAPTURE_FRAMES:-1}
N=0
while :; do
  NOW=$(date +%s%N); ELAPSED_MS=$(( (NOW - START_NS) / 1000000 ))
  [ "$ELAPSED_MS" -gt $((SECONDS_TO_RUN * 1000)) ] && break
  case $((ELAPSED_MS / 1000)) in
    12) press o; sleep 1; press 4 ;;
    40) press o; sleep 1; press 3 ;;
    70) press o; sleep 1; press 2 ;;
    100) press e ;;
    130) press b ;;
    160) press Escape ;;
    190) press z ;;
    220) press Escape ;;
    250) press . ;;
    280) press . ;;
  esac
  if [ "$CAPTURE_FRAMES" = 1 ]; then
    import -display :95 -window root "$FR/$(printf 'f%05d.png' "$N")" 2>>"$OUT/grab.log"
  else
    sleep 0.05
  fi
  N=$((N+1))
done
END_NS=$(date +%s%N)

kill "$APP" 2>/dev/null
kill "${PADS[@]}" 2>/dev/null
kill -TERM "$CHURN" 2>/dev/null
wait "$CHURN" 2>/dev/null
kill "$XVFB" 2>/dev/null
sleep 1
# Only the children this script started are stopped; nothing else is touched.
for pid in "${PADS[@]}"; do kill "$pid" 2>/dev/null; done

ELAPSED_MS=$(( (END_NS - START_NS) / 1000000 ))
if [ "$CAPTURE_FRAMES" = 1 ]; then
  FRAMES=$(find "$FR" -name 'f*.png' | wc -l)
  FPS=$(awk -v n="$FRAMES" -v ms="$ELAPSED_MS" 'BEGIN{printf "%.6f", n/(ms/1000)}')
  ffmpeg -loglevel error -y -framerate "$FPS" -i "$FR/f%05d.png" \
    -vf "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p" \
    -c:v libx264 -preset slow -crf 20 -movflags +faststart "$OUT/village.mp4" \
    >>"$OUT/encode.log" 2>&1
  echo "frames=$FRAMES fps=$FPS mp4=$OUT/village.mp4" >"$OUT/summary.txt"
else
  echo "frames=0 mp4=none" >"$OUT/summary.txt"
fi
echo "elapsed_ms=$ELAPSED_MS" >>"$OUT/summary.txt"
if [ -s "$OUT/frames.jsonl" ]; then
  "$(dirname "$0")/continuity.py" "$OUT/frames.jsonl" --json "$OUT/continuity.json" \
    >"$OUT/continuity.txt" 2>&1
  status=$?
else
  echo "no frames were recorded" >"$OUT/continuity.txt"
  status=2
fi
echo "exit=$status" >>"$OUT/summary.txt"
exit "$status"
