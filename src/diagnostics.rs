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
                "Total {} minus available {}. RSS includes shared pages. Memory pressure: {}.",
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
        v.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        v.into_iter()
            .take(n)
            .map(|(p, x)| {
                let metric = match self {
                    Self::Cpu => format!("{x:.1}% of one core"),
                    Self::Ram => format!("{} RSS", bytes(p.rss)),
                    Self::Disk => rate(p.io),
                    _ => format!("{:.2} ms DRM / poll", x / 1e6),
                };
                Finding {
                    text: format!("{}  #{}   {}", p.display_name(), p.id.pid, metric),
                    id: Some(p.id),
                }
            })
            .collect()
    }
}

pub fn explain(s: &Sample, recent: &[&Sample]) -> Vec<Finding> {
    let h = &s.system;
    let mut result = Vec::new();
    let note = |text| Finding { text, id: None };
    let mut pressure = Vec::new();
    for (label, v, threshold) in [
        ("CPU", h.cpu_psi, 20.),
        ("memory", h.mem_psi, 5.),
        ("I/O", h.io_psi, 10.),
    ] {
        if let Some(x) = v
            && x >= threshold
        {
            pressure.push(format!("{label} {x:.1}%"))
        }
    }
    result.push(note(if s.has_gap() {
        "Sampling gap. Only point-in-time readings are reliable.".into()
    } else if pressure.is_empty() {
        "No clear cause established. Busy programs alone do not prove a slowdown.".into()
    } else {
        format!(
            "Elevated 10-second wait pressure: {}. Check consumers below.",
            pressure.join(", ")
        )
    }));
    result.push(note(format!(
        "CPU {}   Available RAM {}   Swap in {}   Out {}",
        percent(h.cpu),
        h.available.map_or_else(|| "Unavailable".into(), bytes),
        rate(h.swap_in),
        rate(h.swap_out)
    )));
    result.push(note(format!(
        "Disk read {}   Write {}   GPU {}",
        rate(h.read),
        rate(h.write),
        percent(Resource::Gpu.value(s))
    )));
    if h.cpu_psi.is_none() || h.mem_psi.is_none() || h.io_psi.is_none() {
        result.push(note(
            "Some pressure readings are unavailable; diagnosis is limited.".into(),
        ))
    }
    if let (Some(a), Some(t)) = (h.available, h.total)
        && a < t / 10
    {
        result.push(note(
            "Less than 10% of RAM available. Check paging and memory pressure.".into(),
        ))
    }
    for frame in recent.iter().rev().copied().take(24) {
        if frame.boot != s.boot || frame.time > s.time {
            break;
        }
        if let Some((id, delta)) = frame.activity.iter().find_map(|a| match a.evidence {
            Evidence::Growth { from, to } => Some((a.id?, to.checked_sub(from)?)),
            _ => None,
        }) && let Some(p) = s.procs.iter().find(|p| p.id == id && !p.stale)
        {
            result.push(Finding {
                text: format!(
                    "{} grew by {} RSS over eight samples; not proof of a leak.",
                    p.name,
                    bytes(delta)
                ),
                id: Some(id),
            });
            break;
        }
        if frame.has_gap() {
            break;
        }
    }
    for r in [Resource::Cpu, Resource::Ram, Resource::Disk, Resource::Gpu] {
        result.extend(r.consumers(s, 1))
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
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
