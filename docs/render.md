# When does a frame appear?

The CPU guard can put **250 ms** between frames. In the original event loop,
switching panels 50 ms after the previous frame meant waiting roughly 200 ms
for the next one. The drawing itself took less than a millisecond at the median
on the test VM.

## Scheduling

- Ambient animation and sample updates keep the existing limits: `fps` in a
  busy world, at most 7 normally, at most 4 under the adaptive guard, at
  most 6 in low power, or `companion_fps` in pocket mode. Static views
  don't animate on a timer.
- An input event can bring the next frame forward. The scheduler coalesces
  input up to 30 Hz, independently of the ambient ceilings. There's no
  high-rate tail after the interaction. Hover motion within the same set
  of hit targets doesn't request extra frames; dragging still pans.
- While winit has a redraw outstanding, there's no frame timer. A native
  redraw also satisfies outstanding input and sample changes. After presenting,
  the next deadline is relative to that frame, not the old animation clock.
- Rest (`H`) shows a still screen. Backend-reported occlusion and zero-sized
  surfaces suspend drawing. These states mute audio and retain the slower
  polling and sampling paths. Not every desktop reports occlusion.
- Pocket mode remembers the previous physical content size and requests it
  on return. Window managers may override the request; this does not force
  global placement or change maximization.

## Reproduce

Use a release build. In addition to the [usual GUI test tools](reproduce.md),
install `python3-xlib` (or `python-xlib` 0.33 in a virtual environment).
Use an **isolated Xvfb** because the probe focuses a window and sends input.
The script uses temporary XDG directories and turns recording off.

```sh
cargo build --release --locked
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/latency.py --check
xvfb-run -a -s '-screen 0 1280x720x24' python3 scripts/latency.py --ambient
```

For a baseline use `--bin /path/to/old/mochida`, omitting `--check`.
The probe sets `fps = 4` to reproduce the guarded cadence without depending
on host CPU load or waiting for hysteresis. This is not a test of the
guard's activation threshold.

**Input.** After warmup, alternate Setup and Log 40 times using XTEST.
Wait 50 ms after each observed update before sending the next key. Measure
monotonic time from issuing the key to XDamage on the application window.
These panels have no ambient animation; the 20-second sampling interval
keeps periodic updates out of the measurement. The probe rejects unexpected
idle updates and checks rest/wake. `--check` additionally requires p95 at
most 100 ms and exercises 903×575 → pocket → click to restore. XDamage is a
server-side update, not a physical display timestamp or a pixel comparison.
Inputs immediately following a frame can still wait up to one 30 Hz slot
before rendering, plus backend delays.

**Ambient.** Leave the world untouched at 4 FPS with one-second sampling.
`MOCHIDA_TIMING` reports the first 100 frames from drawing through the
softbuffer present call. After one warmup second, measure process user
and system ticks over 26 seconds, excluding Xvfb and the harness.

## Local comparison

Ubuntu 24.04 x86-64 VM, rustc 1.100.1, default release features, Xvfb
1280×720. This comparison isolates the event-loop change against `13d8d85`,
before integrating other UI work.

| Measurement | Before | With input scheduling |
|---|---:|---:|
| Key → damage, p50 / p95 (ms) | 200.14 / 200.71 | 1.53 / 1.77 |
| Ambient frame, p50 / p95 (µs) | 764 / 940 | 778 / 1008 |
| Ambient frames/s | 4.0 | 4.0 |
| CPU, % of one core | 0.92 | 0.96 |
| Observed process count at end | 104 | 104 |

These are short runs. The CPU difference is one process clock tick in
26 seconds, not evidence of a trend. The latency difference came from scheduling, not
pixel throughput. Full-buffer presentation remains in place: this test
doesn't justify adding per-buffer damage history or row comparisons.
A separate Xvfb smoke test counted 8, 0 and 7 XDamage updates in one-second
windows before, during and after fully covering the world with an opaque
window. This checks visible output, not CPU use or audio while obscured.
The nested Weston smoke test checks native Wayland commits and keyboard
input; the latency figures above are X11 only.
