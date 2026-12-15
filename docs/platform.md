# Platform support

| | Linux (X11, Wayland) | macOS | Windows |
| --- | --- | --- | --- |
| collector, identity, grouping | implemented and measured | none | none |
| village, history, watches, diagnostics | implemented | shared code exists, untested | shared code exists, untested |
| GPU / NVML, battery, PSI, audio | implemented on Linux; NVML needs `--features nvml` | none | none |
| packaging | release build, install script, PKGBUILD | none | none |
| CI | `format`, `check`, `gui`, `audit` on Linux | none | none |

Linux is the only supported platform. The collector, identity evidence and
capability probes are Linux-shaped behind `cfg(target_os)`, and a macOS or
Windows provider would need real process discovery, stable identities, grouping
and measured budgets before anything here could claim support. Nothing in this
repository claims it, and no stub stands in for it: an unknown value is shown as
`--`, and an unverified one as `?`.

## What a port would need

1. A collector that fills `Proc` (id, parent, name, state, uid, age, threads,
   RSS, CPU, I/O) from native APIs, with the same identity rules: pid plus start
   time, never pid alone.
2. Application grouping from a real identity source — bundle identifiers on
   macOS, executable paths and window ownership on Windows.
3. Capability probes that report missing, restricted and unsupported readings
   explicitly rather than guessing.
4. Native CI that builds, tests and packages on those runners, plus measured
   budgets. Linux RSS, Windows working set and macOS memory footprint are three
   different quantities and are never compared directly.
