# Native showcase production

The 0.1.1 showcase was cut from individual Mochida window takes on Arch
Linux. KWin supplied the PipeWire window stream directly. GStreamer passed
the buffers and their timestamps to the RTX 5050's H.264 encoder. The
finished edit uses timestamp-preserving variable-frame-rate video and the
original instrumental *Meadow at Dusk*. Window audio was disabled during
capture, so there is no live sound synchronization in the soundtrack.

## Capture

1. Use a clean Mochida profile with `pace = "smooth"`, adaptive rendering
   enabled and history enabled. Set the window size before recording. Let
   live data accumulate before recording replay and start the capture after
   the welcome card has been dismissed.
2. In OBS on Wayland, choose Window Capture (PipeWire) and select only
   Mochida. Disable global desktop audio and microphone capture. For NVENC,
   test that encoding works before recording. Use separate takes with
   pre-roll and post-roll. Start a separate stream for a resized Pocket.
3. Record the same scene with and without capture. Log application frame
   timestamps with `MOCHIDA_FRAME_TIMING=1` and sample application and
   recorder CPU separately through `/proc/<pid>/stat`. Use compositor
   capture timestamps to measure the result in addition to app submits.

```sh
ffmpeg -v error -f lavfi -i color=s=1280x720:r=30 -t 2 -c:v h264_nvenc -f null -
gst-launch-1.0 -e pipewiresrc target-object="$serial" do-timestamp=false \
  stream-properties=props,node.dont-fallback=true,node.dont-reconnect=true \
  ! video/x-raw ! queue ! videoconvert ! video/x-raw,format=NV12 ! nvh264enc preset=p4 zerolatency=true \
  ! h264parse ! matroskamux ! filesink location=take.mkv
python3 scripts/pacing.py --log frames.log --capture take.mkv
```

The KDE workflow uses the owned window’s UUID to open a screencast node.
Resolve its PipeWire object serial with `pw-dump`. Check that the node was
created by KWin, confirm the recorder links to it and inspect one decoded
frame before collecting takes. OBS can select the same
window through the portal. [KDE window screencasting](https://api.kde.org/legacy/plasma/plasma-workspace/html/classScreencastingRequest.html)

## Edit and inspect

| Take | Visible outcome |
| --- | --- |
| Village | The process count changes as owned children start and stop, and the village changes with it |
| Care | A pet earns a reaction, followed by a placed treat and a ball |
| Residents | An app group changes to processes, search finds a fixture process, details show its live measurements, and Family reveals its parent and child |
| Resources | CPU and RAM selections change the resource chart and consumer list; System Health shows measured pressure and evidence |
| Petdex, Watches and Journal | A star marks a favourite, the watch list contains the selected process lifetime, and Journal filters recorded arrivals |
| Replay | The timeline advances through real observations from the capture session |
| Night, weather, Pocket and Zen | The palette changes, weather can be toggled, Pocket shows changing readings, and Zen clears the full-window controls |

Trim takes with FFmpeg's `trim` and `setpts=PTS-STARTPTS` filters. Crop the
one extra edge row from the full-window capture and preserve source pixels.
For Pocket, use an integer nearest-neighbour enlargement on a dark matte.
Concatenate the takes, use `-fps_mode vfr`, and verify duration and audio after
export. Record edits as take names and time ranges so retakes are replaceable.

```sh
ffprobe -v error -show_streams -show_format -of json mochida-launch.mp4
ffmpeg -v error -i mochida-launch.mp4 -fps_mode passthrough -enc_time_base 1:16000 -f null -
ffmpeg -hide_banner -i mochida-launch.mp4 -vf freezedetect -an -f null -
ffmpeg -hide_banner -i mochida-launch.mp4 -vn -af ebur128=peak=true -f null -
```

Inspect each action and its outcome in the encoded video. Compare long
intervals against the shot list. A static resource panel changes at sample
time and Pocket has its own lower cadence. Moving close-ups should be checked
against the captured timestamps rather than the container's nominal rate.

The export runs 88.599 seconds at 1288×760 with 2,526 video frames and a
48 kHz stereo AAC soundtrack. Motion takes measured 33 / 34 / 34 ms
(p50 / p95 / p99) with zero intervals over 50 ms. Pocket retains its
approximately 8 fps update cadence. The soundtrack measured −20.8 LUFS
integrated and −9.5 dBTP. Both the selected and alternate raw takes were
retained locally under `launch-assets/0.1.1/raw`.

## v0.1.2 production

The launch edit keeps the authored village and uses verified 1920×1080
KWin window takes. Before recording, a disposable pipeline confirmed an
active link to the requested KWin source. The capture specifies video
caps and disables PipeWire source fallback and reconnection. App care
sounds come from a dedicated PipeWire sink monitor and are mixed under
Meadow at Dusk.

Motion cuts use a single captured frame per output frame. Panel holds and
Pocket retain their native presentation intervals on the 30 FPS edit
timeline. The watch scene shows a real CPU watch crossed by a rehearsal
process, with the corresponding Linux desktop notification checked on
D-Bus. The historical take uses observations saved by Mochida during the
recording sessions.

The local `launch-assets/0.1.2` directory retains the approved raw takes,
shot list, score generator and export settings. The separately retained
qualification recording and timing report document the native churn run.

## How the shipped 0.1.2 file was built

The export in `production/export.py` builds all sixteen shots inside one
sixteen-input filter graph. On the reference machine that path did not finish:
NVENC at CQ 18 was still encoding after 25 minutes with 800 MB written, and a
libx264 rewrite of the same graph hit a 30-minute limit. The shipped file was
produced instead by `production/build-film.py`, which encodes each shot from
`shots.json` on its own and then concatenates the pieces, so the work is linear.
It completes in about fifteen seconds.

Verification of the shipped file, taken from the encoded video rather than the
recorder:

| Check | Result |
| --- | --- |
| Container | 1920x1080, 30 fps, 2,216 frames, 73.87 s, 14 MB |
| Audio | AAC 48 kHz stereo, -20.8 LUFS integrated, -9.5 dBTP |
| Static intervals (`freezedetect`, 0.8 s) | 12, all of 0.8-1.5 s, all inside the intended panel holds |
| Frames inspected | village, care popover and its notices, resident card, Resources, System health, Petdex, Journal, Replay, night palette, Pocket, end card |
| Published asset | downloads to the same SHA-256 as the local file, all 2,216 frames present |
