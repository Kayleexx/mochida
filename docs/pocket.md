# Keep a resident in view

In the live view, select a resident and press **K** to open a separate
`mochida pocket` window. With no selection it uses the last pin or the
mochida mascot. You can keep browsing or minimize the main window. To change
the pin, close the pocket, select another resident and press **K** again.

- Click the pocket to open the resident's profile in the main window.
  During replay the pocket still reads the latest **live** observation;
  clicking it returns to live. The pocket does not follow a reused PID.
  If the resident leaves, the card says **No longer observed**.
- **K**, the pocket's close button or **Esc** in the pocket closes just
  that window. **H** rests or wakes both. Closing the main window quits.
- **C** or `--companion` uses the original compact main window instead.
  Click to restore its previous size. Use this mode if your compositor
  doesn't support the layout you want or the auxiliary surface fails.

CPU is a percentage of one logical CPU and can exceed 100%. `--` is an
unknown rate, not zero. RSS is resident memory, including shared pages.
Stale observations are marked instead of presenting old numbers as current.

## Window manager and power settings

Set `floating = true` in `config.toml` to request always-on-top. X11
window managers can ignore that request, focus changes or size hints.
On native Wayland this is a normal toplevel, not a layer-shell overlay.
Winit's Wayland backend doesn't force stacking, focus or unminimizing:
the inspector opens, but you may need to switch windows yourself.
Neither mode provides absolute placement or click-through.

Both windows use the same event loop, last sample and workers. There is no
second scan, history writer or copy of the village. The pocket requests
336 × 148 physical pixels; its canvas and redraw deadline are independent.
`companion_fps` (1–15) caps ambient frames; low power caps this at 3 and
the adaptive guard at 4. Reduced motion stops idle animation. A pending
redraw, zero size or reported occlusion disarms that window's timer.
The shared sampler slows when both windows are hidden or during **H** rest.
Visibility signals vary by backend; use **H** for an explicit pause in
animation and audio, not to stop sampling.

## Reproduce

Use an isolated Xvfb, never a personal display. The checks send keyboard
and mouse events with `xdotool`. They use temporary XDG directories and
keep local history in that sandbox. `--shot /tmp/pocket.png` optionally captures the X11
mascot card with `scrot`.

```sh
cargo build --release --locked
xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/pocket.py --seconds 25
xvfb-run -a -s '-screen 0 1440x900x24' python3 scripts/pocket.py --wayland
```

The X11 check verifies two distinct windows and unchanged main geometry,
exercises sleep, wake and click, then closes, reopens and tests the compact
fallback. The Weston check runs nested under Xvfb, unsets `DISPLAY` for
mochida and follows the pocket's own `wl_surface` in the protocol trace.
It checks the 8 FPS ceiling with two commits of scheduling tolerance, no
further commits while resting, resumed commits and destruction without
quitting the main window. Neither test uses a
physical display or checks a desktop window manager's stacking policy.

The optional measurement keeps one process running. Each phase warms up
for two seconds, then reads process-wide user + system ticks against
elapsed monotonic time and takes one `smaps_rollup` RSS reading per second.
The main ceiling is 4 FPS, pocket 8 FPS. The current harness runs with recording and the adaptive guard enabled. Xvfb and the
test driver are excluded. This measures short-run overhead, not battery
life or a guaranteed resource budget.

On an Ubuntu 24.04 x86-64 VM with Xvfb, a release build of the pocket
changes on `9b8409b` (before integration, guard and history off for that prototype only)
gave the following consecutive 25-second phases:

| Windows | CPU, % of one core | Median RSS, KiB |
| --- | ---: | ---: |
| Main only | 0.96 | 16,836 |
| Main and pocket | 1.20 | 17,304 |
| Both resting | 0.16 | 17,380 |

The observed difference was **+0.24 percentage points and +468 KiB**.
The phases share an allocator and a growing live trail; this isn't an
isolated allocation count or a benchmark of the complete integrated app.
