use crate::model::{Evidence, Id, Proc, Sample};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Cpu,
    Ram,
    Swap,
    Disk,
    Network,
    Gpu,
    Battery,
    Temp,
}
pub const RESOURCES: [Resource; 8] = [
    Resource::Cpu,
    Resource::Ram,
    Resource::Swap,
    Resource::Disk,
    Resource::Network,
    Resource::Gpu,
    Resource::Battery,
    Resource::Temp,
];
#[derive(Debug)]
pub struct Finding {
    pub text: String,
    pub id: Option<Id>,
}

pub fn bytes(n: u64) -> String {
    let (unit, d) = if n >= 1 << 30 {
        ("GiB", 1 << 30)
    } else if n >= 1 << 20 {
        ("MiB", 1 << 20)
    } else if n >= 1024 {
        ("KiB", 1024)
    } else {
        return format!("{n} B");
    };
    format!("{:.1} {unit}", n as f64 / d as f64)
}
fn rate(n: Option<u64>) -> String {
    n.map_or_else(|| "Unavailable".into(), |v| format!("{}/s", bytes(v)))
}
fn percent(n: Option<f32>) -> String {
    n.map_or_else(|| "Unavailable".into(), |v| format!("{v:.1}%"))
}
fn used(total: Option<u64>, avail: Option<u64>) -> Option<u64> {
    total?.checked_sub(avail?)
}
fn pair(a: Option<u64>, b: Option<u64>) -> Option<f32> {
    Some(a?.checked_add(b?)? as f32)
}
impl Resource {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Ram => "RAM",
            Self::Swap => "Swap",
            Self::Disk => "Disk",
            Self::Network => "Network",
            Self::Gpu => "GPU",
            Self::Battery => "Battery",
            Self::Temp => "Temp",
        }
    }
    pub fn parse(label: &str) -> Option<Self> {
        RESOURCES
            .into_iter()
            .find(|r| r.name().eq_ignore_ascii_case(label))
    }
    pub fn value(self, s: &Sample) -> Option<f32> {
        let h = &s.system;
        match self {
            Self::Cpu => h.cpu,
            Self::Ram => Some(used(h.total, h.available)? as f32),
            Self::Swap => Some(used(h.swap_total, h.swap_free)? as f32),
            Self::Disk => pair(h.read, h.write),
            Self::Network => pair(h.rx, h.tx),
            Self::Gpu => s
                .devices
                .iter()
                .filter_map(|d| d.busy_percent)
                .max()
                .map(|n| n as f32),
            Self::Battery => h.battery,
            Self::Temp => h.temp,
        }
    }
    pub fn format(self, v: Option<f32>) -> String {
        let Some(v) = v else {
            return "Unavailable".into();
        };
        match self {
            Self::Ram | Self::Swap => bytes(v as u64),
            Self::Disk | Self::Network => rate(Some(v as u64)),
            Self::Temp => format!("{v:.1} C"),
            _ => percent(Some(v)),
        }
    }
    pub fn details(self, s: &Sample) -> String {
        let h = &s.system;
        let size = |x: Option<u64>| x.map_or_else(|| "Unavailable".into(), bytes);
        match self {
            Self::Cpu => format!(
                "All logical CPUs combined, not one core. CPU wait pressure (10 s): {}.",
                percent(h.cpu_psi)
            ),
            Self::Ram => format!(
                "Total {} minus available {}. Memory can include shared pages. Memory pressure: {}.",
                size(h.total),
                size(h.available),
                percent(h.mem_psi)
            ),
            Self::Swap => format!(
                "Total {}, free {}. Paging in {}, out {}. Occupancy alone is not pressure.",
                size(h.swap_total),
                size(h.swap_free),
                rate(h.swap_in),
                rate(h.swap_out)
            ),
            Self::Disk => format!(
                "Read {} + write {}. I/O pressure: {}. Process storage counters differ from device traffic.",
                rate(h.read),
                rate(h.write),
                percent(h.io_psi)
            ),
            Self::Network => format!(
                "Receive {} + transmit {}. Interface totals, not Internet speed or per-process traffic.",
                rate(h.rx),
                rate(h.tx)
            ),
            Self::Gpu => {
                let mut v =
                    "Busiest reported device. DRM process time is a separate counter.".to_string();
                if s.devices.is_empty() {
                    v.push_str(" No NVML device readings.")
                }
                for gpu in s.devices.iter().take(3) {
                    v.push_str(&format!(
                        " GPU {} VRAM: {} of {}.",
                        gpu.index,
                        size(gpu.used_bytes),
                        size(gpu.total_bytes)
                    ))
                }
                v
            }
            Self::Battery => format!(
                "Power source: {}. Charging: {}. Energy remaining / full, or capacity for a single pack.",
                match h.on_battery {
                    Some(true) => "battery",
                    Some(false) => "external",
                    None => "unknown",
                },
                match h.charging {
                    Some(true) => "yes",
                    Some(false) => "no",
                    None => "unknown",
                }
            ),
            Self::Temp => {
                "Kernel sensor in degrees Celsius. No estimate is shown without a supported sensor."
                    .into()
            }
        }
    }
    pub fn consumers(self, s: &Sample, n: usize) -> Vec<Finding> {
        self.ranked(s, n)
            .map(|(p, metric)| Finding {
                text: format!("{}  #{}   {}", p.display_name(), p.id.pid, metric),
                id: Some(p.id),
            })
            .collect()
    }
    fn ranked(self, s: &Sample, n: usize) -> impl Iterator<Item = (&Proc, String)> {
        let mut v: Vec<(&Proc, f64)> = s
            .procs
            .iter()
            .filter(|p| !p.stale)
            .filter_map(|p| {
                let value = match self {
                    Self::Cpu => p.cpu? as f64,
                    Self::Ram => p.rss as f64,
                    Self::Disk => p.io? as f64,
                    Self::Gpu => p.gpu? as f64,
                    _ => return None,
                };
                (value > 0.).then_some((p, value))
            })
            .collect();
        v.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.id.cmp(&b.0.id)));
        v.into_iter().take(n).map(move |(p, x)| {
            let metric = match self {
                Self::Cpu => format!("{x:.1}% of one core"),
                Self::Ram => format!("{} of memory", bytes(p.rss)),
                Self::Disk => rate(p.io),
                _ => format!("{:.2} ms DRM / poll", x / 1e6),
            };
            (p, metric)
        })
    }
}

pub(crate) struct Assessment {
    pub conclusion: String,
    pub confidence: &'static str,
    pub advice: &'static str,
}

pub(crate) fn assess(s: &Sample) -> Assessment {
    let h = &s.system;
    let mut pressure = Vec::new();
    let cpu = h.cpu_psi.filter(|&v| v >= 20.);
    let memory = h.mem_psi.filter(|&v| v >= 5.);
    let io = h.io_psi.filter(|&v| v >= 10.);
    for (label, v) in [("CPU", cpu), ("memory", memory), ("I/O", io)] {
        if let Some(x) = v {
            pressure.push(format!("{label} {x:.1}%"))
        }
    }
    let gap = s.has_gap();
    let partial = h.cpu_psi.is_none() || h.mem_psi.is_none() || h.io_psi.is_none();
    let low_ram = matches!((h.available, h.total), (Some(a), Some(t)) if a < t / 10);
    let conclusion = if gap {
        "Sampling gap. Only point-in-time readings are reliable.".into()
    } else if pressure.is_empty() {
        "No clear cause established.".into()
    } else {
        format!("Elevated waits (10s): {}", pressure.join(", "))
    };
    let confidence = if gap {
        "low - missing samples"
    } else if partial {
        "limited - incomplete pressure data"
    } else if s.degraded {
        "limited - incomplete process scan"
    } else if pressure.is_empty() {
        "low - no elevated 10s pressure"
    } else {
        "strong for waits, not for their cause"
    };
    let advice = if gap {
        "Compare consecutive samples before interpreting rates."
    } else if low_ram {
        "Under 10% RAM available. Check paging and memory waits."
    } else if memory.is_some() {
        "Check paging and large residents. Memory can include shared pages."
    } else if io.is_some() {
        "Compare disk traffic with task I/O. The counters differ."
    } else if !pressure.is_empty() {
        "Check whether busy tasks and CPU waits persist together."
    } else {
        "Busy programs alone do not prove a slowdown."
    };
    Assessment {
        conclusion,
        confidence,
        advice,
    }
}

pub(crate) const PSI: &str = "Waiting time: how long tasks waited on disk or CPU in the last 10s, not how busy the machine was (PSI).";

/// One row of the health panel: the figure a person scans for, then the
/// qualifier that names its unit and what it is measuring.
pub(crate) struct Reading {
    pub label: &'static str,
    pub figure: String,
    pub detail: String,
}

fn figure(n: Option<u64>) -> String {
    n.map_or_else(|| "--".into(), bytes)
}

fn per_second(n: Option<u64>) -> String {
    n.map_or_else(|| "--".into(), |v| format!("{}/s", bytes(v)))
}

fn gauge(n: Option<f32>) -> String {
    n.map_or_else(|| "--".into(), |v| format!("{v:.1}%"))
}

impl Reading {
    fn new(label: &'static str, figure: Option<String>, detail: Option<String>, why: &str) -> Self {
        match (figure, detail) {
            (Some(figure), Some(detail)) => Self {
                label,
                figure,
                detail,
            },
            _ => Self {
                label,
                figure: "--".into(),
                detail: why.into(),
            },
        }
    }
}

/// The panel's rows. A missing counter shows `--` and says why it is missing
/// rather than standing in a zero that would read as a measurement.
pub(crate) fn table(s: &Sample) -> [Reading; 5] {
    let h = &s.system;
    let gpu = s.devices.iter().max_by_key(|d| d.busy_percent);
    [
        Reading::new(
            "CPU",
            h.cpu.map(|v| gauge(Some(v))),
            Some(format!(
                "used across all kernel CPUs   wait {}",
                gauge(h.cpu_psi)
            )),
            "This kernel does not report CPU time.",
        ),
        Reading::new(
            "RAM",
            h.available.map(bytes),
            h.total
                .map(|total| format!("available of {}   wait {}", bytes(total), gauge(h.mem_psi))),
            "No available-memory reading in /proc/meminfo.",
        ),
        Reading::new(
            "Swap",
            used(h.swap_total, h.swap_free).map(bytes),
            Some(format!(
                "used   in {}   out {}",
                per_second(h.swap_in),
                per_second(h.swap_out)
            )),
            "This kernel reports no swap counters.",
        ),
        Reading::new(
            "Disk",
            h.read.map(|v| format!("{}/s", bytes(v))),
            h.write
                .map(|write| format!("read   write {}/s   wait {}", bytes(write), gauge(h.io_psi))),
            "This kernel reports no block-device counters.",
        ),
        Reading::new(
            "GPU",
            gpu.and_then(|d| d.busy_percent).map(|v| format!("{v}%")),
            gpu.map(|d| {
                format!(
                    "busy   VRAM {} of {}",
                    figure(d.used_bytes),
                    figure(d.total_bytes)
                )
            }),
            if cfg!(feature = "nvml") {
                "No NVML device answered. Task DRM time is a separate reading."
            } else {
                "Built without the nvml feature, so there is no device reader."
            },
        ),
    ]
}

pub(crate) fn readings(s: &Sample) -> [(&'static str, String); 5] {
    let h = &s.system;
    let size = |n: Option<u64>| n.map_or_else(|| "Unavailable".into(), bytes);
    let gpu = s.devices.iter().max_by_key(|d| d.busy_percent);
    [
        (
            "CPU",
            format!(
                "{} across all kernel CPUs  PSI {}",
                percent(h.cpu),
                percent(h.cpu_psi)
            ),
        ),
        (
            "RAM",
            format!(
                "Available {} of {}  PSI {}",
                size(h.available),
                size(h.total),
                percent(h.mem_psi)
            ),
        ),
        (
            "Swap",
            format!(
                "In {}  Out {}  Used {}",
                rate(h.swap_in),
                rate(h.swap_out),
                size(used(h.swap_total, h.swap_free))
            ),
        ),
        (
            "Disk",
            format!(
                "Read {}  Write {}  I/O PSI {}",
                rate(h.read),
                rate(h.write),
                percent(h.io_psi)
            ),
        ),
        (
            "GPU",
            gpu.map_or_else(
                || "Device readings unavailable. Task DRM time is separate.".into(),
                |d| {
                    format!(
                        "NVML #{} {}  VRAM {} of {}",
                        d.index,
                        percent(d.busy_percent.map(|v| v as f32)),
                        size(d.used_bytes),
                        size(d.total_bytes)
                    )
                },
            ),
        ),
    ]
}

pub fn explain(s: &Sample, recent: &[&Sample]) -> Vec<Finding> {
    let a = assess(s);
    let note = |text| Finding { text, id: None };
    let mut result = vec![
        note(a.conclusion),
        note(format!("Confidence: {}", a.confidence)),
        note(a.advice.into()),
        note(PSI.into()),
    ];
    for (label, text) in readings(s) {
        result.push(note(format!("{label}: {text}")));
    }
    result.push(note(
        "Top visible tasks by resource, not proven causes. Memory may include shared pages.".into(),
    ));
    let start = result.len();
    for r in [Resource::Cpu, Resource::Ram, Resource::Disk, Resource::Gpu] {
        let count = if r == Resource::Cpu { 2 } else { 1 };
        for (p, metric) in r.ranked(s, count) {
            result.push(Finding {
                text: format!(
                    "{:<6} {:<22} #{}  {}",
                    r.name(),
                    metric,
                    p.id.pid,
                    p.display_name()
                ),
                id: Some(p.id),
            });
        }
    }
    for frame in recent.iter().rev().copied().take(24) {
        if frame.boot != s.boot || frame.time > s.time || frame.has_gap() || s.has_gap() {
            break;
        }
        if let Some((id, delta)) = frame.activity.iter().find_map(|a| match a.evidence {
            Evidence::Growth { from, to } => Some((a.id?, to.checked_sub(from)?)),
            _ => None,
        }) && let Some(p) = s.procs.iter().find(|p| p.id == id && !p.stale)
        {
            result.push(Finding {
                text: format!(
                    "Growth +{} memory in 8 samples  #{}  {}",
                    bytes(delta),
                    p.id.pid,
                    p.display_name()
                ),
                id: Some(id),
            });
            break;
        }
    }
    if result.len() == start {
        result.push(note("No positive task readings available.".into()));
    }
    result
}

/// Shared clock for correlating frame diagnostics with the collector.
pub(crate) fn monotonic_us() -> i64 {
    let at = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    at.tv_sec * 1_000_000 + at.tv_nsec / 1_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Activity, Device};

    #[test]
    fn measured_stalls_not_usage_drive_the_conclusion() {
        let mut s = Sample::default();
        s.system.cpu = Some(99.);
        s.system.available = Some(1 << 29);
        s.system.total = Some(8 << 30);
        s.system.swap_out = Some(1 << 20);
        s.system.read = Some(1 << 30);
        s.system.cpu_psi = Some(0.);
        s.system.mem_psi = Some(0.);
        let a = assess(&s);
        assert!(a.conclusion.starts_with("No clear cause"));
        assert!(a.advice.contains("10%"));
        assert!(a.confidence.contains("limited"));
        s.system.io_psi = Some(10.);
        s.system.mem_psi = Some(5.);
        let a = assess(&s);
        assert!(a.conclusion.contains("memory 5.0%, I/O 10.0%"));
        assert!(!a.conclusion.contains("CPU"));
        assert!(a.confidence.contains("not for their cause"));
        let lines = readings(&s);
        assert!(lines[0].1.contains("99.0% across all kernel CPUs"));
        assert!(lines[1].1.contains("Available 512.0 MiB"));
        assert!(lines[2].1.contains("In Unavailable  Out 1.0 MiB/s"));
        assert!(lines[3].1.contains("Write Unavailable  I/O PSI 10.0%"));
        assert!(lines[4].1.contains("unavailable"));
        s.gap = 1;
        assert!(assess(&s).conclusion.contains("Sampling gap"));
    }

    #[test]
    fn the_panel_names_units_and_says_why_a_counter_is_missing() {
        let mut s = Sample::default();
        s.system.cpu = Some(7.25);
        s.system.available = Some(3 << 30);
        s.system.total = Some(8 << 30);
        let rows = table(&s);
        assert_eq!(rows[0].label, "CPU");
        assert_eq!(rows[0].figure, "7.2%");
        assert!(rows[0].detail.contains("wait --"));
        assert_eq!(rows[1].figure, "3.0 GiB");
        assert!(rows[1].detail.contains("of 8.0 GiB"));
        // Every counter this sample does not carry reads as absent, not as 0.
        for row in &rows[2..] {
            assert_eq!(row.figure, "--", "{} invented a value", row.label);
            assert_ne!(row.detail, "--");
            assert!(!row.detail.is_empty());
        }
        assert!(
            rows[4].detail.contains("NVML") || rows[4].detail.contains("nvml feature"),
            "{}",
            rows[4].detail
        );
    }

    #[test]
    fn the_gpu_row_says_whether_the_reader_or_the_device_is_missing() {
        let s = Sample::default();
        let rows = table(&s);
        assert_eq!(rows[4].label, "GPU");
        assert_eq!(rows[4].figure, "--");
        if cfg!(feature = "nvml") {
            assert!(rows[4].detail.contains("NVML"));
        } else {
            assert!(rows[4].detail.contains("nvml feature"));
        }
        // A device reading is shown with the same units nvidia-smi reports.
        let s = Sample {
            devices: vec![crate::model::Device {
                index: 0,
                busy_percent: Some(7),
                used_bytes: Some(2 << 30),
                total_bytes: Some(8 << 30),
                compute: None,
                graphics: None,
            }],
            ..Sample::default()
        };
        let rows = table(&s);
        assert_eq!(rows[4].figure, "7%");
        assert!(rows[4].detail.contains("2.0 GiB of 8.0 GiB"));
    }

    #[test]
    fn task_counters_keep_their_own_units_and_lifetimes() {
        let id = Id { pid: 5, start: 99 };
        let p = Proc {
            id,
            cpu: Some(230.),
            gpu: Some(1_500_000),
            ..Default::default()
        };
        let mut s = Sample {
            activity: vec![Activity::new(
                0,
                Some(&p),
                Evidence::Growth { from: 0, to: 1024 },
            )],
            procs: vec![p],
            devices: vec![Device {
                index: 2,
                busy_percent: Some(90),
                used_bytes: Some(1 << 30),
                total_bytes: Some(4 << 30),
                compute: None,
                graphics: None,
            }],
            ..Default::default()
        };
        let report = explain(&s, &[&s]);
        let tasks: Vec<_> = report.iter().filter(|f| f.id == Some(id)).collect();
        assert!(tasks[0].text.contains("230.0% of one core"));
        assert!(tasks[1].text.contains("1.50 ms DRM / poll"));
        assert!(tasks[2].text.contains("+1.0 KiB memory"));
        assert!(
            report
                .iter()
                .any(|f| f.id.is_none() && f.text.contains("90.0%  VRAM 1.0 GiB of 4.0 GiB"))
        );
        s.procs[0].id.start += 1;
        assert!(
            !explain(&s, &[&s])
                .iter()
                .any(|f| f.text.starts_with("Growth"))
        );
    }
    #[test]
    fn absent_counters_are_not_zero() {
        let mut s = Sample::default();
        for r in RESOURCES {
            assert!(r.value(&s).is_none())
        }
        assert!(explain(&s, &[])[0].text.contains("No clear cause"));
        s.system.total = Some(3);
        s.system.available = Some(4);
        assert_eq!(Resource::Ram.value(&s), None);
        s.system.cpu = Some(99.);
        assert!(explain(&s, &[])[0].text.contains("No clear cause"));
        s.system.cpu_psi = Some(33.);
        assert!(explain(&s, &[])[0].text.contains("33.0%"));
    }
    #[test]
    fn no_inferred_network_or_stale_blame() {
        let s = Sample {
            procs: vec![
                Proc {
                    cpu: Some(80.),
                    stale: true,
                    ..Default::default()
                },
                Proc {
                    cpu: Some(1.),
                    rss: 99,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(Resource::Cpu.consumers(&s, 5).len(), 1);
        assert!(Resource::Network.consumers(&s, 5).is_empty())
    }
}
