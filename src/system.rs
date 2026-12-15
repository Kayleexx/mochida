use crate::telemetry::{kib, psi};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    os::unix::fs::MetadataExt,
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct System {
    pub cpu: Option<f32>,
    pub total: Option<u64>,
    pub available: Option<u64>,
    pub swap_total: Option<u64>,
    pub swap_free: Option<u64>,
    pub swap_in: Option<u64>,
    pub swap_out: Option<u64>,
    pub rx: Option<u64>,
    pub tx: Option<u64>,
    pub read: Option<u64>,
    pub write: Option<u64>,
    pub temp: Option<f32>,
    pub battery: Option<f32>,
    pub charging: Option<bool>,
    pub on_battery: Option<bool>,
    pub cpu_psi: Option<f32>,
    pub mem_psi: Option<f32>,
    pub io_psi: Option<f32>,
}

type Pair = (u64, u64);
type Devices = BTreeMap<(u64, u64), Pair>;

#[derive(Default)]
struct Counters {
    cpu: Option<[u64; 8]>,
    swap: Option<Pair>,
    net: Option<Devices>,
    disk: Option<Devices>,
}

#[derive(Default)]
struct Sensors {
    temp: Option<f32>,
    battery: Option<f32>,
    charging: Option<bool>,
    on_battery: Option<bool>,
}

#[derive(Default)]
pub struct Provider {
    last: Option<(Instant, Counters)>,
    sensors: Option<(Instant, Sensors)>,
}

impl Provider {
    pub fn sample(&mut self, reset: bool) -> System {
        self.collect(Path::new("/proc"), Path::new("/sys"), Instant::now(), reset)
    }

    fn collect(&mut self, proc: &Path, sys: &Path, now: Instant, reset: bool) -> System {
        let mut s = memory(proc);
        (s.cpu_psi, s.mem_psi, s.io_psi) = pressure(proc);
        let next = Counters {
            cpu: ticks(proc),
            swap: swap(proc),
            net: devices(&sys.join("class/net"), network),
            disk: devices(&sys.join("block"), disk),
        };
        if !reset
            && let Some((at, prev)) = &self.last
            && let Some(dt) = now.checked_duration_since(*at)
            && !dt.is_zero()
            && dt <= Duration::from_secs(30)
        {
            s.cpu = next.cpu.zip(prev.cpu).and_then(|(a, b)| busy(a, b));
            if let Some((a, b)) = next.swap.zip(prev.swap) {
                let size = rustix::param::page_size() as u64;
                s.swap_in = rate(a.0.checked_sub(b.0), size, dt);
                s.swap_out = rate(a.1.checked_sub(b.1), size, dt);
            }
            (s.rx, s.tx) = rates(&next.net, &prev.net, 1, dt);
            (s.read, s.write) = rates(&next.disk, &prev.disk, 512, dt);
        }
        self.last = Some((now, next));
        if reset
            || self
                .sensors
                .as_ref()
                .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= Duration::from_secs(10))
        {
            let mut sensors = power(sys).unwrap_or_default();
            sensors.temp = temperature(sys);
            self.sensors = Some((now, sensors));
        }
        if let Some((_, sensors)) = &self.sensors {
            s.temp = sensors.temp;
            s.battery = sensors.battery;
            s.charging = sensors.charging;
            s.on_battery = sensors.on_battery;
        }
        s
    }
}

fn ticks(proc: &Path) -> Option<[u64; 8]> {
    let mut text = String::new();
    fs::File::open(proc.join("stat"))
        .ok()?
        .take(512)
        .read_to_string(&mut text)
        .ok()?;
    let mut parts = text.lines().next()?.split_ascii_whitespace();
    if parts.next()? != "cpu" {
        return None;
    }
    let mut counters = [0; 8];
    for n in &mut counters {
        *n = parts.next()?.parse().ok()?;
    }
    Some(counters)
}

fn busy(next: [u64; 8], prev: [u64; 8]) -> Option<f32> {
    let mut all = 0_u64;
    let mut idle = 0;
    for (i, (a, b)) in next.into_iter().zip(prev).enumerate() {
        let delta = a.checked_sub(b)?;
        all = all.checked_add(delta)?;
        if matches!(i, 3 | 4) {
            idle += delta;
        }
    }
    (all != 0).then(|| 100.0 * ((all - idle) as f32 / all as f32))
}

fn memory(proc: &Path) -> System {
    let mut s = System::default();
    if let Ok(data) = fs::read(proc.join("meminfo")) {
        s.total = kib(&data, b"MemTotal:").filter(|&n| n > 0);
        s.available =
            kib(&data, b"MemAvailable:").filter(|&n| s.total.is_none_or(|total| n <= total));
        s.swap_total = kib(&data, b"SwapTotal:");
        s.swap_free =
            kib(&data, b"SwapFree:").filter(|&n| s.swap_total.is_none_or(|total| n <= total));
    }
    s
}

fn pressure(proc: &Path) -> (Option<f32>, Option<f32>, Option<f32>) {
    let read = |file| psi(&fs::read_to_string(proc.join(file)).ok()?);
    (
        read("pressure/cpu"),
        read("pressure/memory"),
        read("pressure/io"),
    )
}

fn swap(proc: &Path) -> Option<Pair> {
    let text = fs::read_to_string(proc.join("vmstat")).ok()?;
    let pages = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key))?
            .trim()
            .parse()
            .ok()
    };
    Some((pages("pswpin ")?, pages("pswpout ")?))
}

fn number(dir: &Path, name: &str) -> Option<u64> {
    fs::read_to_string(dir.join(name)).ok()?.trim().parse().ok()
}

fn devices(root: &Path, read: fn(&Path) -> Option<(u64, Pair)>) -> Option<Devices> {
    let mut counts = Devices::new();
    for (index, entry) in fs::read_dir(root).ok()?.enumerate() {
        if index >= 512 {
            return None;
        }
        let dir = entry.ok()?.path();
        if !dir.join("device").try_exists().ok()? {
            continue;
        }
        let inode = fs::metadata(&dir).ok()?.ino();
        let (id, pair) = read(&dir)?;
        if fs::metadata(&dir).ok()?.ino() != inode || counts.insert((inode, id), pair).is_some() {
            return None;
        }
    }
    (!counts.is_empty()).then_some(counts)
}

fn network(dir: &Path) -> Option<(u64, Pair)> {
    Some((
        number(dir, "ifindex")?,
        (
            number(dir, "statistics/rx_bytes")?,
            number(dir, "statistics/tx_bytes")?,
        ),
    ))
}

fn disk(dir: &Path) -> Option<(u64, Pair)> {
    let sequence = if dir.join("diskseq").try_exists().ok()? {
        number(dir, "diskseq")?
    } else {
        0
    };
    let text = fs::read_to_string(dir.join("stat")).ok()?;
    let mut fields = text.split_ascii_whitespace();
    Some((
        sequence,
        (fields.nth(2)?.parse().ok()?, fields.nth(3)?.parse().ok()?),
    ))
}

fn rate(delta: Option<u64>, unit: u64, dt: Duration) -> Option<u64> {
    let bytes = u128::from(delta?) * u128::from(unit);
    bytes
        .checked_mul(1_000_000_000)?
        .checked_div(dt.as_nanos())?
        .try_into()
        .ok()
}

fn rates(
    next: &Option<Devices>,
    prev: &Option<Devices>,
    unit: u64,
    dt: Duration,
) -> (Option<u64>, Option<u64>) {
    let Some((next, prev)) = next.as_ref().zip(prev.as_ref()) else {
        return (None, None);
    };
    if next.len() != prev.len() {
        return (None, None);
    }
    let mut input = Some(0_u64);
    let mut output = Some(0_u64);
    for (id, (a, b)) in next {
        let Some((x, y)) = prev.get(id) else {
            return (None, None);
        };
        input = input.and_then(|n| n.checked_add(a.checked_sub(*x)?));
        output = output.and_then(|n| n.checked_add(b.checked_sub(*y)?));
    }
    (rate(input, unit, dt), rate(output, unit, dt))
}

fn attribute(dir: &Path, name: &str) -> Option<String> {
    Some(fs::read_to_string(dir.join(name)).ok()?.trim().to_owned())
}

fn power(sys: &Path) -> Option<Sensors> {
    let mut packs = 0;
    let mut capacity = None;
    let mut energy = Some((0_u128, 0_u128));
    let mut charging = Some(false);
    let mut discharging = false;
    let mut ac = None;
    let mut unknown_supply = false;
    for (i, entry) in fs::read_dir(sys.join("class/power_supply"))
        .ok()?
        .enumerate()
    {
        if i >= 64 {
            return None;
        }
        let dir = entry.ok()?.path();
        if (dir.join("scope").try_exists().ok()? && attribute(&dir, "scope")? == "Device")
            || (dir.join("present").try_exists().ok()? && number(&dir, "present")? == 0)
        {
            continue;
        }
        match attribute(&dir, "type")?.as_str() {
            "Battery" => {
                packs += 1;
                capacity = number(&dir, "capacity").filter(|&v| v <= 100);
                energy = energy.and_then(|(sum, limit)| {
                    let full = number(&dir, "energy_full").filter(|v| *v > 0)?;
                    let now = number(&dir, "energy_now").filter(|v| *v <= full)?;
                    Some((sum + u128::from(now), limit + u128::from(full)))
                });
                match attribute(&dir, "status").as_deref() {
                    Some("Charging") => charging = Some(true),
                    Some("Discharging") => discharging = true,
                    Some("Full" | "Not charging") => {}
                    _ if charging != Some(true) => charging = None,
                    _ => {}
                }
            }
            "Mains" | "USB" | "USB_C" | "USB_PD" | "USB_PD_DRP" | "Wireless" => {
                if let Some(value @ 0..=1) = number(&dir, "online") {
                    ac = Some(ac == Some(true) || value == 1);
                } else {
                    unknown_supply = true;
                }
            }
            _ => {}
        }
    }
    let mut sensors = Sensors::default();
    if packs > 0 {
        sensors.battery = energy
            .map(|(sum, limit)| 100. * sum as f32 / limit as f32)
            .or_else(|| {
                if packs == 1 {
                    capacity.map(|v| v as f32)
                } else {
                    None
                }
            });
        sensors.charging = charging;
    }
    sensors.on_battery = if ac == Some(true) || charging == Some(true) {
        Some(false)
    } else if discharging || (packs > 0 && !unknown_supply && ac == Some(false)) {
        Some(true)
    } else {
        None
    };
    Some(sensors)
}

fn temperature(sys: &Path) -> Option<f32> {
    let mut hottest = None;
    let probe = |file| {
        let value: i32 = fs::read_to_string(file).ok()?.trim().parse().ok()?;
        (-40_000..=150_000).contains(&value).then_some(value)
    };
    if let Ok(entries) = fs::read_dir(sys.join("class/thermal")) {
        for entry in entries.take(128).flatten() {
            let dir = entry.path();
            if entry
                .file_name()
                .as_encoded_bytes()
                .starts_with(b"thermal_zone")
                && matches!(
                    attribute(&dir, "type").as_deref(),
                    Some(
                        "x86_pkg_temp"
                            | "cpu-thermal"
                            | "cpu_thermal"
                            | "cpu-thermal-zone"
                            | "soc_thermal"
                    )
                )
            {
                hottest = hottest.max(probe(dir.join("temp")));
            }
        }
    }
    if hottest.is_none()
        && let Ok(entries) = fs::read_dir(sys.join("class/hwmon"))
    {
        for entry in entries.take(32).flatten() {
            let dir = entry.path();
            if matches!(
                attribute(&dir, "name").as_deref(),
                Some("coretemp" | "k10temp" | "zenpower" | "cpu_thermal")
            ) {
                hottest = hottest.max(probe(dir.join("temp1_input")));
            }
        }
    }
    hottest.map(|n| n as f32 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{hint::black_box, io};

    fn fixture(root: &Path, values: &[(&str, &str)]) -> io::Result<()> {
        for (name, text) in values {
            let file = root.join(name);
            if let Some(dir) = file.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(file, text)?;
        }
        Ok(())
    }

    #[test]
    fn system_gauges_and_interval_rates() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fixture(
            root,
            &[
                ("stat", "cpu 100 10 8 4 2 0 0 0 100 20\ncpu0 1 2"),
                (
                    "meminfo",
                    "MemTotal: 256 kB\nMemAvailable: 30 kB\nSwapTotal: 32 kB\nSwapFree: 4 kB",
                ),
                ("pressure/cpu", "some avg10=12.40\nfull avg10=0"),
                ("pressure/memory", "some avg10=0.00"),
                ("pressure/io", "some avg10=inf"),
                ("vmstat", "pswpin 12\npswpout 4"),
                ("block/vda/device/present", "1"),
                ("block/vda/stat", "0 0 100 0 0 0 1000 0"),
                ("block/vda/diskseq", "7"),
                ("block/vda/vda1/stat", "invalid"),
                ("block/dm-0/stat", "invalid"),
                ("block/loop0/stat", "invalid"),
                ("class/net/eth0/device/present", "1"),
                ("class/net/eth0/ifindex", "2"),
                ("class/net/eth0/statistics/rx_bytes", "12"),
                ("class/net/eth0/statistics/tx_bytes", "21"),
                ("class/net/lo/ifindex", "1"),
                ("class/net/bridge/ifindex", "12"),
            ],
        )?;
        let mut provider = Provider::default();
        let now = Instant::now();
        let mut sample = |seconds, reset| {
            provider.collect(root, root, now + Duration::from_secs(seconds), reset)
        };
        let first = sample(0, false);
        assert_eq!(
            (first.total, first.available),
            (Some(256 * 1024), Some(30 * 1024))
        );
        assert_eq!(
            (first.swap_total, first.swap_free),
            (Some(32 * 1024), Some(4096))
        );
        assert_eq!(
            (first.cpu_psi, first.mem_psi, first.io_psi),
            (Some(12.4), Some(0.), None)
        );
        assert_eq!(
            (first.cpu, first.read, first.rx, first.swap_in),
            (None, None, None, None)
        );
        fixture(
            root,
            &[
                ("stat", "cpu 119 10 9 74 12 0 0 0 119 20"),
                ("vmstat", "pswpin 16\npswpout 4"),
                ("block/vda/stat", "0 0 104 0 0 0 1010 0"),
                ("class/net/eth0/statistics/rx_bytes", "42"),
                ("class/net/eth0/statistics/tx_bytes", "71"),
            ],
        )?;
        let second = sample(2, false);
        assert_eq!(second.cpu, Some(20.));
        assert_eq!(
            (second.swap_in, second.swap_out),
            (Some(2 * rustix::param::page_size() as u64), Some(0))
        );
        assert_eq!((second.read, second.write), (Some(1024), Some(2560)));
        assert_eq!((second.rx, second.tx), (Some(15), Some(25)));
        fixture(
            root,
            &[
                ("class/net/eth0/ifindex", "3"),
                ("block/vda/diskseq", "8"),
                ("vmstat", "pswpin 1\npswpout 5"),
                ("stat", "cpu 118 10 99 74 12 0 0 0"),
            ],
        )?;
        let churn = sample(3, false);
        assert_eq!(
            (churn.cpu, churn.rx, churn.write, churn.swap_in),
            (None, None, None, None)
        );
        assert_eq!(sample(4, false).rx, Some(0));
        assert_eq!(sample(5, true).rx, None);
        assert_eq!(sample(5, false).read, None);
        assert_eq!(sample(36, false).read, None);
        fs::remove_file(root.join("class/net/eth0/statistics/rx_bytes"))?;
        assert_eq!(sample(37, false).tx, None);
        fixture(root, &[("class/net/eth0/statistics/rx_bytes", "999")])?;
        assert_eq!(sample(38, false).rx, None);
        Ok(())
    }

    #[test]
    fn device_resets_cannot_hide_behind_another_devices_increase() {
        let old = Some(Devices::from([((1, 1), (36, 9)), ((2, 2), (10, 17))]));
        let new = Some(Devices::from([((1, 1), (2, 24)), ((2, 2), (86, 31))]));
        assert_eq!(
            rates(&new, &old, 1, Duration::from_secs(1)),
            (None, Some(29))
        );
        let hotplug = Some(Devices::from([((1, 1), (36, 9))]));
        assert_eq!(
            rates(&new, &hotplug, 1, Duration::from_secs(1)),
            (None, None)
        );
    }

    #[test]
    fn unequal_batteries_require_a_common_energy_unit() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fixture(
            root,
            &[
                ("class/power_supply/a/type", "Battery"),
                ("class/power_supply/a/capacity", "100"),
                ("class/power_supply/b/type", "Battery"),
                ("class/power_supply/b/capacity", "0"),
            ],
        )?;
        assert!(power(root).and_then(|v| v.battery).is_none());
        fixture(
            root,
            &[
                ("class/power_supply/a/energy_now", "10"),
                ("class/power_supply/a/energy_full", "10"),
                ("class/power_supply/b/energy_now", "0"),
                ("class/power_supply/b/energy_full", "90"),
            ],
        )?;
        assert_eq!(power(root).and_then(|v| v.battery), Some(10.));
        Ok(())
    }
    #[test]
    fn sensor_cache_refresh_and_missing_values() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fixture(
            root,
            &[
                ("class/power_supply/BAT0/type", "Battery"),
                ("class/power_supply/BAT0/status", "Discharging"),
                ("class/power_supply/BAT0/capacity", "64"),
                ("class/power_supply/mouse/type", "Battery"),
                ("class/power_supply/mouse/scope", "Device"),
                ("class/power_supply/AC/type", "Mains"),
                ("class/power_supply/AC/online", "0"),
                ("class/thermal/thermal_zone0/type", "x86_pkg_temp"),
                ("class/thermal/thermal_zone0/temp", "42800"),
                ("class/thermal/thermal_zone1/type", "gpu"),
                ("class/thermal/thermal_zone1/temp", "84000"),
            ],
        )?;
        let mut provider = Provider::default();
        let now = Instant::now();
        let mut sample =
            |seconds| provider.collect(root, root, now + Duration::from_secs(seconds), false);
        let first = sample(0);
        assert_eq!(
            (first.battery, first.on_battery, first.charging),
            (Some(64.), Some(true), Some(false))
        );
        assert_eq!(first.temp, Some(42.8));
        fixture(
            root,
            &[
                ("class/power_supply/AC/online", "1"),
                ("class/power_supply/BAT0/status", "Charging"),
                ("class/power_supply/BAT0/capacity", "101"),
                ("class/thermal/thermal_zone0/temp", "-999999"),
                ("class/hwmon/hwmon1/name", "k10temp"),
                ("class/hwmon/hwmon1/temp1_input", "53400"),
            ],
        )?;
        assert_eq!(sample(9).on_battery, Some(true));
        let fresh = sample(10);
        assert_eq!(
            (fresh.battery, fresh.on_battery, fresh.charging),
            (None, Some(false), Some(true))
        );
        assert_eq!(fresh.temp, Some(53.4));
        fixture(root, &[("class/power_supply/BAT0/present", "0")])?;
        let unplugged = sample(20);
        assert_eq!(
            (unplugged.battery, unplugged.on_battery, unplugged.charging),
            (None, Some(false), None)
        );
        fs::remove_dir_all(root.join("class"))?;
        let gone = sample(31);
        assert_eq!(
            (gone.temp, gone.on_battery, gone.charging),
            (None, None, None)
        );
        Ok(())
    }

    #[test]
    fn invalid_values_and_legacy_fields() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        fixture(
            tmp.path(),
            &[
                (
                    "meminfo",
                    "MemTotal: 9 MB\nMemAvailable: 18446744073709551615 kB\nSwapTotal: 0 kB\nSwapFree: 1 kB",
                ),
                ("stat", "cpu 1 2 3"),
            ],
        )?;
        let s = memory(tmp.path());
        assert_eq!(
            (s.total, s.available, s.swap_total, s.swap_free),
            (None, None, Some(0), None)
        );
        assert_eq!(ticks(tmp.path()), None);
        assert_eq!(busy([u64::MAX; 8], [0; 8]), None);
        assert_eq!(rate(Some(u64::MAX), 512, Duration::from_nanos(1)), None);
        assert_eq!(serde_json::from_str::<System>("{}")?.cpu, None);
        Ok(())
    }

    #[test]
    #[ignore = "read-only live measurements; run with --release --ignored --nocapture"]
    fn host_measurements() -> io::Result<()> {
        fn bench<T>(name: &str, mut f: impl FnMut() -> T) {
            let mut times = [0_u128; 100];
            for t in &mut times {
                let at = Instant::now();
                black_box(f());
                *t = at.elapsed().as_nanos();
            }
            times.sort_unstable();
            println!("{name}: {} / {} ns", times[50], times[95]);
        }
        let proc = Path::new("/proc");
        let sys = Path::new("/sys");
        let mut provider = Provider::default();
        let baseline = ticks(proc);
        provider.sample(true);
        std::thread::sleep(Duration::from_secs(1));
        let s = provider.sample(false);
        println!("{}", serde_json::to_string(&s)?);
        println!("cpu ticks: {baseline:?} -> {:?}", ticks(proc));
        bench("cpu", || ticks(proc));
        bench("memory", || memory(proc));
        bench("swap", || swap(proc));
        bench("psi", || pressure(proc));
        bench("network", || devices(&sys.join("class/net"), network));
        bench("disk", || devices(&sys.join("block"), disk));
        bench("power", || power(sys));
        bench("temperature", || temperature(sys));
        bench("combined, cached sensors", || provider.sample(false));
        Ok(())
    }
}
