# Watches

Watches are off by default. They run on live observations, independently of
the [automatic anomaly detector](telemetry.md#resource-alerts). A watch is a
request to report evidence, not to stop, restart or reprioritize anything.

- **Lifetime** follows one boot ID, PID and start tick, even if the name
  changes. A restarted program or a reused PID does not inherit the watch.
- **Family** follows an application key, not a label or a PID. It sums the
  currently matched members. New workers can raise the total, and shared
  pages can be counted more than once in RSS. These totals are not unique
  physical memory. A family alert has no single process link.
- **Pressure** watches system CPU, memory and I/O stalls separately. It uses
  PSI `some avg10` percentages only, never utilization, weather or a proxy.
  An unavailable PSI file gives no reading.

## Rules

Use **V** (one lifetime) or **Y** (its family) on an inspected process or
selected row. **9** lists current watches. Select a watch to remove it.
**8** offers presets and explicit Save. Edit `[watch]` in version 1 TOML
for arbitrary thresholds. A partial identity scan interrupts family
comparisons, so unprobed or stale rows don't create false disappearances.

The same thresholds apply to every selected target. Up to 32 distinct
`families` and 32 distinct `lifetimes` can be selected. Keys and boot IDs
are nonblank strings of at most 256 bytes without control characters; PIDs
must be positive. Both lists default to empty. `pressure` and `notify` are
independent booleans, both false by default.

| Field | Default | Range | Meaning |
| --- | ---: | ---: | --- |
| `cpu_percent` | 90 | 1–1,000,000 | Percent of one logical CPU, possibly over 100 |
| `rss_mib` | 1024 | 1–1,048,576,000 | Resident memory in MiB |
| `growth_mib` | 128 | 1–1,048,576,000 | RSS increase over the window, in MiB |
| `io_mib` | 32 | 1–1,048,576,000 | Storage reads plus writes in MiB/s |
| `cpu_psi` | 15 | 0.01–100 | CPU stall percentage |
| `mem_psi` | 2 | 0.01–100 | Memory stall percentage |
| `io_psi` | 5 | 0.01–100 | I/O stall percentage |
| `samples` | 4 | 3–60 | Consecutive observations, not seconds |
| `cooldown_secs` | 60 | 10–86,400 | Minimum time between alerts per condition and target |

For example, 90% CPU on four consecutive scans triggers one alert. A fifth
high scan does not repeat it. The reading must drop **below 80% of the
threshold** (72% CPU here) before the condition can trigger again. If a
new streak qualifies during cooldown and stays high, it is reported when
cooldown ends. Slower sampling stretches the observation window.

Growth uses a rolling window of `samples` RSS readings. RSS must never
decrease in the window, rise on at least `ceil(samples / 2)` transitions
and gain at least `growth_mib`. A single jump is insufficient. Growth can
mean normal caching or more workers, not necessarily a leak.

A stale member interrupts the target's measurement streaks. Missing rates
are not zeros: known rates in a family can still establish a lower bound
above threshold, but a partial reading cannot establish recovery. A missing
target triggers **No longer observed** once after a fresh sighting; for a
family this requires the last member to disappear. Losing visibility or
changing classification can look like a disappearance. This is not proof
of exit, and polling can miss short lifetimes altogether.

The engine considers at most one scan per Unix second. A marked gap or
more than 30 seconds between scans clears streaks and disappearance
baselines, preserving cooldowns. A boot change, backwards clock, changed
watch selection or threshold settings, or restart starts a new baseline.
Changing notification delivery alone does not reset detection. Each scan
produces at most 32 alerts, including an omission count if needed. Alert
details can contain process labels and PIDs; protect recordings and exports.

## Optional desktop delivery

With `notify` on, desktop delivery requires `/usr/bin/notify-send` and a
working session notification service. No helper is required for detection.
There is at most **one delivery attempt per 30 seconds**, including failures.
It sends a fixed message asking you to open mochida, never names, PIDs,
thresholds or other sample data. The helper runs directly without a shell;
there is no background daemon or retry queue. It gets a 500 ms response
budget before termination. The desktop may ignore the requested five-second
display duration, suppress a notification or keep it in its history.
Successful delivery to the service does not guarantee a visible popup.

Run `cargo test --locked --lib watch::` for synthetic observations, rule
validation, reset and cooldown cases, bounded bursts and helper failure
tests. These checks do not need or contact a desktop session.
