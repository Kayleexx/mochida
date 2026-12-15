# GPU attribution

The Resources panel reports the busiest available NVML device and shows used
VRAM per device when reported. Residents' DRM column is **milliseconds in
the last probe interval**, not percent or memory. A counter regression resets
the baseline, and cached NVML contexts are filtered against current lifetimes.
The namespace check is deliberately conservative; a missing reading isn't zero.

The optional provider uses Linux DRM client accounting in
`/proc/<pid>/fdinfo/<fd>`. It does not load a driver library, invoke vendor
utilities, open GPU devices or require elevated privileges. Set the GPU
interval to zero to disable it. Nonzero intervals are seconds, checked on
each process scan; the actual period is rounded up to a scan boundary.

| Interface | Supported by this collector | Verification |
| --- | --- | --- |
| AMD amdgpu with `drm-engine-*` nanosecond counters | Per-process aggregate engine time delta | Format-level tests only; no physical AMD GPU tested |
| Intel i915 or other DRM drivers exposing the same fields | Same, including multiple PCI devices | Synthetic i915 records, no hardware validation |
| Clients exposing only cycles, capacity or memory counters | Unavailable | Unsupported-record tests |
| NVIDIA proprietary NVML | Optional `--features nvml`: device utilization and memory; graphics and compute context lists with memory if available | No hardware; missing-library fallback and identity filter tested |
| Missing `/dev/dri`, denied procfs access, disabled DRM probing | DRM unavailable | Disabled path tested |

Enable NVML only when the NVML driver and procfs share a PID namespace (ordinary non-container Linux). The optional safe wrapper dynamically loads the driver. A PID must have the same start tick before and after the query. Unsupported queries are null, not idle. Devices use driver indices, limited to 64, not permanent IDs. `devices` in JSON reports the last poll. A context or memory charge is **not** proof of execution; don't sum graphics and compute memory, which can overlap. No per-process SM utilization, MIG instance breakdown or power readings. Test on a supported machine using `cargo run --release --features nvml -- doctor` and `--headless --no-history --samples 12` while running a known graphics or compute workload.

The value is **nanoseconds of engine work between two GPU probes**, not a
percentage or a fresh increment on each CPU sample. It is held until the
next GPU probe. Concurrent engines or devices can accumulate more time than
wall-clock elapsed time. The DRM provider does not expose global load, VRAM, per-PID
memory, or separate graphics and compute rates. Neither global utilization
nor the name of a program is used to infer per-process GPU activity.

For each driver, optional PCI address and client ID, repeated descriptors are
deduplicated. A client seen in multiple processes in a scan is excluded as
ambiguous. Matching engines on the same observed process identity contribute
only nonnegative deltas. The first observation, an owner change, a gap or no
comparable counters yields `None`; `Some(0)` requires real unchanged
counters. A nonzero delta is evidence of activity on an observed client,
not proof that a specific thread submitted all the work.

Probing is best effort. Each pass checks at most 8,192 descriptors overall
and 258 directory entries per PID, reads at most 16 KiB of usable text per
descriptor and ignores unreadable or unsupported records. High descriptor
counts, restricted or hidden owners, counter resets and clients that exist
only between probes can cause undercounting or ambiguous ownership. An
unreported PCI address relies on driver-wide client ID uniqueness. Do not
sum samples or use these observations for billing.
