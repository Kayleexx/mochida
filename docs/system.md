# System readings

`Sample.system` contains machine-wide gauges, not totals of the visible
processes. The sampling worker reads Linux kernel files directly, without a
daemon, shell, elevated privileges or network connections. A container can
expose the host's memory or CPU but only a subset of its devices. These are
not cgroup limits. No device names or addresses are saved in `System`.
Global GPU readings are separate; see [GPU support](gpu.md).

| JSON field | Meaning and source |
| --- | --- |
| `cpu` | Percent of **all** logical CPUs, 0–100. Delta of the first eight aggregate `/proc/stat` CPU fields, excluding idle and iowait from the busy portion. Steal counts as unavailable capacity. Guest fields already included in user/nice are not added again. Unlike [process CPU](telemetry.md), this cannot exceed 100%. |
| `total`, `available` | RAM in bytes from `MemTotal` and `MemAvailable` in `/proc/meminfo` (kernel kB × 1024). Available includes an estimate of reclaimable memory; it isn't `MemFree`. |
| `swap_total`, `swap_free` | `SwapTotal` and `SwapFree`, same units. A reported zero total means no configured swap. |
| `swap_in`, `swap_out` | Bytes/s, from changes in `pswpin` and `pswpout` in `/proc/vmstat`, multiplied by the runtime page size. Includes compressed swap; not necessarily disk traffic. |
| `rx`, `tx` | Bytes/s received and sent, from `statistics/{rx,tx}_bytes` under `/sys/class/net`. Device-backed interfaces only, excluding loopback and software layers such as bridges, tunnels and veth. A virtual-only namespace can have no reading. Not per-process or internet-only traffic. |
| `read`, `write` | Bytes/s at device-backed whole disks in `/sys/block`, not filesystem usage. `stat` fields 3 and 7 use **512-byte sectors**, even on 4 KiB drives. No partition traversal; requiring a `device` link skips loop, RAM and software layers such as dm and md. Hardware RAID and virtual machines expose the disks seen by the kernel, not necessarily individual drives. |
| `cpu_psi`, `mem_psi`, `io_psi` | `/proc/pressure/{cpu,memory,io}` `some avg10`, percent of time with at least one stalled task over the kernel's 10 s averaging window. No substitution of load, memory usage or weather proxies. |
| `temp` | Hottest valid CPU/package or SoC thermal zone in °C. Falls back to `temp1_input` on known CPU hwmon drivers (`coretemp`, `k10temp`, `zenpower`, `cpu_thermal`). Millidegrees converted to degrees; values outside −40…150 °C rejected. This is not necessarily a core temperature or a throttling threshold. |
| `battery`, `charging`, `on_battery` | System battery energy percent (sum `energy_now` / sum `energy_full`, with `capacity` fallback only for a single pack), any pack charging and power source from `/sys/class/power_supply`. Ignore device-scoped packs. An online supply or charging means external power. Discharging or a present pack with all recognized supplies offline indicates battery power. Full or idle alone does not prove AC. |

Missing or unsupported fields are `null`, not idle. Fields omitted in old
recordings default to unknown. Current gauges need no baseline. Rates use
actual elapsed monotonic time, truncated to whole bytes/s. The first scan,
collector reset, nonpositive interval or interval over 30 seconds yields no
deltas. A failed probe breaks its baseline. Devices are matched by sysfs
inode and interface index or disk sequence number (inode alone on older
kernels without `diskseq`). A changed set invalidates that class for the
interval. Counters are checked for regression **before** adding devices, so
growth elsewhere cannot mask a reset. Kernel reads aren't atomic; very short
intervals are noisy and changes between scans can be missed.

Power and temperature update on the first scan, on reset and on the first
scan at least ten seconds after their last poll. A failed refresh replaces
the cached result, not a permanent last-known value. Each network/disk scan
allows 512 directory entries and power allows 64; exceeding a limit drops
that reading. The temperature probe checks at most 128 thermal entries and
32 hwmon entries. These counts don't guarantee a kernel read latency bound.

## Checks

```sh
cargo test --locked --lib system::tests
cargo test --release --locked --no-default-features --lib system::tests::host_measurements -- --ignored --nocapture
```

The first command uses synthetic procfs/sysfs trees, including missing data,
counter resets, hotplug, cache expiration and unavailable sensors. The
second reads live aggregate counters for one second and times 100 unpaced
calls per probe. No process list, history or graphical session is needed.
