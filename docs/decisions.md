# Mochida • build record

Target: an offline, read-only Linux process habitat, not a task killer. Ubuntu 24.04, Linux 6.1, EPYC VM, 4 CPUs, Rust 1.100.1. No physical graphics or audio devices.

* One package, pure domain modules, optional GUI. A latest-value mailbox isolates the event loop from collection. Bounded messages to a separate SQLite owner favor fresh samples over blocking. Use kernel start ticks and boot IDs, not PID alone. See [procfs](https://docs.kernel.org/filesystems/proc.html).
* [winit](https://docs.rs/winit/0.30/winit/application/trait.ApplicationHandler.html) redraw events and [softbuffer](https://docs.rs/softbuffer/0.4/softbuffer/) for X11 and Wayland without a GPU requirement. Integer pixels; deterministic art; use native windows rather than privileged desktop protocols. No pack scripts or archive extraction.
* Acceptance sequence: test malformed counters and churn; stress 10k identities and deep families; exercise restart, retention and replay; validate data-only packs; integrate art, input and optional sound; inspect actual Xvfb and nested Weston output; measure release builds and optimize; run lint, test, audit and packaging checks. Report gaps rather than inferring hardware support.
* Reference goals at ~300 processes, 1280×720: ≤10 MiB headless/40 MiB GUI RSS, ≤0.5% idle/2% active of one CPU, ≤10 MiB stripped, ≤300 ms warm start. Compare sampled CPU time against elapsed time, not machine capacity.

## Refinement decisions

* Aim below 25 MiB GUI RSS. Keep the existing software renderer. A 250 ms scheduling delay dominated a sub-millisecond median paint, so [input scheduling](render.md) changed instead of swapping graphics APIs.
* Store typed evidence beside raw diagnostics. Never synthesize missing v1 evidence. Use jiff and the host zone database for calendar boundaries rather than hand-maintaining DST rules. Preserve old UTC day summaries.
* Keep transitions cosmetic: reset the scene on a seek, honor discontinuities and retain exact observations. Use bounded recent/sample queries. No hierarchy or process action crosses a boot boundary.

## Everyday monitor

* No new Cargo dependencies or mandatory services. Kernel files feed the
  existing sampler; the CLI and GUI share the same typed readings and rules.
  Notifications use an optional fixed-path `notify-send` with a generic
  message and a bounded wait. No executable discovery via shell.
* `comm` is useful search text but not product identity. Trade some coverage
  for lower false-positive grouping and no inspection of command lines,
  home-directory launchers or process environments. A family key is a display
  aid, never authority to act on a process.
* No terminate, kill, stop or resume implementation. Safely identifying a
  target for display does not establish safe signaling or system protection.
  Process management remains read-only.
* History stays at schema 2 with additive, defaulted payloads. Keep personal
  preferences outside history, preserve the Petdex on ordinary clear, and
  require a separate reset for erasing those long-lived discoveries.
