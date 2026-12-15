# Installing and qualifying on Arch Linux

Everything here is a normal user install: no root, no services, no elevated
privileges for the application itself. Commands assume a clean Arch install
with an X11 or Wayland session.

## 1. Dependencies

    sudo pacman -S --needed base-devel rust cargo python xorg-xwayland \
        libxkbcommon wayland mesa libdrm sqlite ffmpeg

`qualify.py` needs only the standard library. `ffmpeg`, `xorg-xwayland` and `libdrm` are optional: ffmpeg only for the capture
scripts, the others only for the display and GPU probes. NVIDIA NVML support
needs the driver and is compiled in by the `nvml` feature.

## 2. Build and install

    git clone https://github.com/Kayleexx/mochida && cd mochida
    cargo build --release --locked
    ./target/release/mochida doctor --report

With NVML readings:

    cargo build --release --locked --features nvml

Or through the packaging file, which expects a release tarball beside it:

    tar -czf /tmp/mochida-0.1.0.tar.gz --transform 's,^,mochida-0.1.0/,' \
        --exclude target --exclude .git .
    cp packaging/PKGBUILD /tmp && (cd /tmp && makepkg -si)

That builds from the release archive, installs `/usr/bin/mochida`, the desktop
entry and the icon, and keeps configuration in `~/.config/mochida` and history
in `~/.local/share/mochida` (or the `$XDG_*` equivalents).

## 3. Launch

    mochida                 # village, live
    mochida --headless      # collector only, no window
    mochida --companion     # pocket resident
    mochida --low-power     # eco pacing from the start

Native Wayland and X11 both work through winit; to force one:

    WAYLAND_DISPLAY= mochida      # X11 through XWayland or a real X server
    WAYLAND_DISPLAY=wayland-1 mochida

## 4. Checking the machine

    mochida doctor --report     # plain text: capabilities, kernel, display, audio
    ./scripts/qualify.py --out ~/mochida-qualify   # GPU, power, PSI, audio, display probes

What to look at on real hardware:

* **NVML / hybrid GPU**: `mochida doctor --report` lists devices per card. A
  laptop with two GPUs should show both, one idle.
* **Battery and temperature**: `indicators` in the village header, and
  `/sys/class/power_supply` for the raw values.
* **Fractional scaling**: set `GDK_SCALE`/compositor scale to 1.25 or 1.5 and
  confirm the window still lands on whole pixels at `scale = 2..4`.
* **Audio**: `s` toggles effects and ambience; the levels in Preferences must
  move the running worker without restarting it.
* **Notifications**: enable `watch.notify` and trigger a rule; the daemon must
  show it.

## 5. Hardware qualification and a long run

    ./scripts/qualify.py --out ~/mochida-qualify      # non-destructive battery
    ./scripts/soak.py --minutes 1440 --headless       # 24-hour soak, no window

`qualify.py` only reads files and runs the application in private `XDG`
directories against its own `sleep` children; it never signals or renames
anything it does not own. The soak writes a CSV every five seconds and prints a
summary at the end: resident memory first/last, CPU median and maximum, archive
frames, recorded gaps and whether shutdown was clean.

A 24-hour run needs a machine that stays awake:

    systemd-inhibit --what=idle:sleep ./scripts/soak.py --minutes 1440 --headless

Drop `--headless` to soak the rendered village instead, but then run it on a
private display so the harness never types into your session:

    xvfb-run -a -s '-screen 0 1280x720x24' \
        ./scripts/soak.py --minutes 1440 --target 200

Expected on this VM, for comparison: CPU median 2.2%, RSS plateauing at
25,428 KiB after three minutes at 1,280x720 with history enabled, zero gaps.
