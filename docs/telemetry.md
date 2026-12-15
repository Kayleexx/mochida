# Linux telemetry

See [live comparisons](accuracy.md), [system providers](system.md),
[application identification](identity.md) and [watch conditions](watch.md).
Identity resolution runs on the sampling thread after process reconciliation.
`identity_incomplete` is informational: an unrelated probe failure need not
invalidate a known family. `uncertain_families` lists sorted unique opaque
keys whose earlier members lost attribution while still listed. This includes
PIDs whose stale rows have aged out. `Sample::family_uncertain` checks these
keys or global `enumeration_incomplete`; older frames default to an empty
list and false. No flag certifies that every process has an application name.
An outright enumeration failure returns an error, not a partial sample;
recovery starts a new baseline. `observed_at` is the local monotonic scan
start and is not serialized.

`telemetry::Collector::new(sensitivity, gpu_interval)` creates a synchronous,
read-only collector. Call `sample()` on the sampling worker, not for each frame.
One successful call returns a `Sample` with Unix time in seconds, collection
latency in microseconds, pressure information, observed processes and bounded
events. `parse_stat(&[u8]) -> Option<Proc>` decodes the stat-only fields for
parser benchmarks and fixtures; it does not supply deltas or age.

## Reading a process

Tiering: every scan reads stat. A sleeping/idle process with unchanged identity,
name, state and ticks, without recent disk activity, can reuse its last UID for
up to four seconds between full probes. A stat-only scan uses one direct file
read and reports no disk rate; the next full probe divides by the actual
interval between disk counter reads. Gaps and DRM probes bypass this shortcut.

For a full process probe the collector opens its numeric `/proc` directory, then opens files
relative to that descriptor. An exit can invalidate a read, but a later process
with the same PID cannot supply the missing files through the old descriptor.
These reads still aren't atomic: state and counters can change during a scan.

| Source | Interpretation |
| --- | --- |
| `stat` | PID, comm, state, parent, flags, user + system ticks, thread count, start ticks and RSS pages. `comm` is delimited by the outermost parentheses, not whitespace. Non-UTF-8 bytes, terminal controls and bidirectional formatting characters become replacement characters. |
| `status` | First `Uid` field (real UID), not the owner of a procfs file. |
| `io` | Delta of `read_bytes` plus delta of `write_bytes` per elapsed second. This is kernel storage accounting, not syscall traffic or net physical device throughput. |
| `smaps_rollup` | PSS in bytes for mochida only, when readable. Shared pages count proportionally. |
| `fdinfo` | Optional [DRM engine activity](gpu.md). |

RSS is a kernel estimate of resident pages, converted with the runtime page
size. It includes shared pages, so it isn't uniquely owned memory and summing
rows doesn't measure physical RAM in use. Missing optional fields are `None`,
not zero. Only the identity resolver reads executable links. The collector
never reads command lines or environments. Species are heuristics using
the short comm, kernel thread flag,
zombie state, self PID and confirmed DRM activity. A name match is not evidence
of GPU use or of the identity of an executable.

**CPU is percent of one logical CPU**: `100 × delta(user + system ticks) /
(CLK_TCK × elapsed monotonic seconds)`. Two busy threads may show 200%. This
is not percent of machine capacity; dividing by the number of online CPUs
would give that different interpretation. Tick frequency and page size come
from `rustix::param`. Age uses `CLOCK_BOOTTIME` less process start time.
Sampling is quantized by kernel clock ticks; very short intervals are noisy.
The first reading has no rate. A counter moving backwards invalidates that
rate; missing I/O never carries forward.

## Identity, gaps and retention

The identity is `(boot_id, PID, start ticks)`. An unavailable boot ID marks the
sample degraded and uses a session-local key if no previous ID is known.
A boot change clears identity state. Name changes on the same identity are
reported as renames, not births; an exec preserving the same comm is not
detectable. Parent PID is the observed value, not a persistent foreign key.

The initial discovery is summarized. Later events say *first observed* and
*no longer observed*: a disappearance need not mean an exit. Polling misses
lifetimes and transitions between scans. A PID whose record cannot be read
(`EACCES`, unparsable) retains its last record, marked stale with rates
cleared, for up to three scans; a record that has vanished between enumeration
and read (`ENOENT`) is a departure in that scan, because the entry can only be
gone. Permission restrictions and invalid records are counted separately;
missing optional metrics don't imply a failed scan. A complete enumeration
failure, empty scan, or more than 65,536 PIDs returns an error rather than
synthesizing mass exits. The caller should mark its previous view stale on
error.

The next good scan after failure, a pause over 30 seconds, a nonpositive
interval or a discrepancy of 250 ms or more between monotonic and boot-time
elapsed clocks restarts rate, weather and anomaly baselines. The collector
records a gap rather than synthesizing transitions across it. Each scan emits
at most 64 strings including an omission count if needed. Alerts take
precedence over routine changes. The legacy `events` strings use numeric
`PID:start` keys and never interpolate process names.

## Activity journal

`Sample.activity` captures the same bounded observations at their source;
the journal never infers facts from `events` text. Each `Activity` has Unix
`time` in seconds, `category`, `severity` and typed `evidence`. For a process,
`id` holds PID and start ticks, `name` is the observed short name, and the
enclosing sample supplies `boot`. Departures use the **previous** record, even
when another process has already taken the PID. System events have no `id`.
Activity names and old names are bounded, stripped of controls and directional
formatting, and redacted if they contain path separators. Names can still
identify a person or project; handle recordings and exports accordingly.

CPU evidence is percent of one logical CPU. RSS and storage use bytes and
bytes per second respectively, converted to MiB for display. Sustained CPU
and storage warnings carry both the observed minimum and the trigger floor;
CPU also records the earlier median. Weather transitions include the measured
indicator and value when available. A warning is an observation, not a
diagnosis. A missing record does not establish that a program exited.

`gap` is the number of observations missed by recording before this frame.
`Sample::has_gap()` also recognizes a typed collector `Discontinuity`, which
is independent of recording loss. Empty `activity` and zero `gap` are omitted
in JSON and default on read. Older frames therefore keep their raw events
without acquiring invented identities, metrics or continuity markers.

`activity::Feed` keeps at most 150 stories, newest first. It groups more than
three arrivals or departures in a scan, groups repeated observations of the
same short name and direction within a 15-second window, suppresses routine running/sleeping
changes, and filters duplicate stories. Ordinary CPU and RSS jumps are limited
to one per metric and identity per ten seconds; this does not suppress sustained
warnings. Identical diagnostics, unreadable counts and omission notices have a
30-second cooldown. Grouped stories have no single process target. These display
rules do not alter the stored measurements or raw events.

## Weather

Where possible, use `some avg10` from `/proc/pressure/{cpu,memory,io}`.
These are percentages of time when at least one task was stalled, **not**
percent utilization. The dominant smoothed ratio to threshold drives weather:

| Weather | Threshold | Fallback when that PSI file is missing |
| --- | --- | --- |
| Wind | CPU 15% | One-minute load / online CPUs ≥ 1.25. Load can include blocked tasks; this is a proxy. |
| Fog | Memory 2% | `MemAvailable` ≤ 5% of `MemTotal`. Score falls to zero at 10% available. |
| Rain | I/O 5% | None. |
| Clear | No measured indicator over threshold | Does not imply unobserved resources are healthy. |
| Unknown | No usable indicators | No invented pressure or temperature. |

The first reading seeds an exponential average; each update gives the new
reading 35% weight. Hold pressure down to a score of 0.6. A normal change
requires two consecutive matching candidates and ten seconds in the prior
state. Loss of the active source or recovery from Unknown takes effect
immediately. `reason` identifies a measured indicator and its raw value;
the smoothed decision can lag that value.

## Resource alerts

Sensitivity 0 disables alerts, 1 is normal, 2 halves the numeric thresholds
below. Ordinary lifecycle/resource events and weather continue independently.
Ignore processes younger than 15 seconds and keep eight points per identity,
at least a second apart. Emit on entry into a condition, not every update.

- CPU: all four recent values at least 60 percentage points above the median
  of the preceding four valid values.
- Storage: all four recent values at least 32 MiB/s.
- Possible RSS growth: at least 64 MiB **and** 20% growth over eight points,
  at least five increases and no decreases. This may be legitimate work or
  caching; it is not a diagnosis of a leak.
- Churn: at least 16 disappearances of recently seen processes (last observed
  age below ten seconds) across four scans, with some in every scan.

These thresholds are heuristics. Large builds, asset loading and browser
workers can legitimately trigger them. Alert strings include the evidence.
Tests cover hostile stat data, an owned child, synthetic procfs races and
PID reuse, discontinuities, hysteresis, detection and 10,000-task churn.
