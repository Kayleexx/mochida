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

## Release hardening

* A vanished `/proc/<pid>/stat` record is a departure, while an unreadable one
  is unresolved. `ENOENT` between enumeration and read can only mean the entry
  is gone, so it no longer produces an "unobservable" diagnostic or holds the
  row for three scans; `EACCES` and malformed records keep the earlier
  conservative retention. The collector exposes a test-only error override so
  the restricted path is exercised without depending on file permissions.
* Bound the SQLite page cache to 1 MiB and reuse decode, encode and gzip
  scratch buffers. The 8 MiB default cache and a fresh 1 MB JSON buffer per
  recorded frame were both measurable resident growth, not leaks; bounding them
  is a documented memory/IO trade, not an allocator trick.
* Serialise preference writes with an advisory `flock` and re-read the revision
  under it. External editors do not participate in the lock, so the remaining
  race is small and always fails loudly instead of overwriting newer values.
  Comment preservation stays out of scope and is documented.
* Report capabilities as detected, degraded, unavailable, unsupported or
  unverified. A device node is not proof that a value is trustworthy, and
  cloud verification is not hardware verification. `doctor --report` therefore
  contains no process names, paths, command lines, machine identifiers or
  user names.
* Keep replay speed reachable while inspecting the past: `V` means speed in
  history and lifetime watch only on live data. Reset the watch hysteresis
  band only below 80% of the threshold, and document it rather than promising a
  re-arm that the code never implemented.
* Long-run and hardware claims stay separated: `scripts/soak.py` produces the
  bounded soak ladder, `scripts/qualify.py` produces the machine-local
  comparison report, and neither is presented as evidence for the other.

## Living village

* Cosmetic behaviour is a pure, deterministic function of a stable seed, a
  personality and the latest observation. No clock inside, no allocation per
  frame, no platform code, so the same layer can be reused by a macOS or
  Windows port and tested without a window.
* Movement reuses the walkable points the placement code already had instead of
  introducing a navigation mesh, and it is clamped to one segment so a paused
  window cannot teleport a resident. A telemetry update carries cosmetic state
  forward: sampling never resets a walk or a routine.
* Routines are chosen from what is already measured (busy, storage, compute,
  sleeping, waiting, stopped, zombie). The words shown are decorative; the
  technical views keep the kernel's own terms.
* Interaction is explicit. Inspection is the default, the pet tool needs its
  own switch, and every cosmetic action is refused in replay rather than
  invented. Treats, toys, hearts and gatherings are bounded and expiring, and
  there is no hunger, currency, streak or penalty to keep up with.
