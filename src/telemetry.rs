use crate::{gpu::Gpu, model::*};
use rustix::{
    fs::{Mode, OFlags, fstat, openat},
    param::{clock_ticks_per_second, page_size},
    time::{ClockId, clock_gettime},
};
use std::{
    collections::HashMap,
    ffi::CStr,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MIB: u64 = 1024 * 1024;
const EVENT_LIMIT: usize = 64;
/// A resident at least this large is one a reader is likely to inspect, so its
/// proportional memory is worth a `smaps_rollup` read.
const PSS_MIN: u64 = 128 * 1024 * 1024;
/// Reads per sample, whatever the machine holds: this is the whole cost bound.
/// How many large residents get a proportional-memory reading in one sample.
const PSS_CAP: u32 = 8;
/// Proportional memory needs `smaps_rollup`, which costs 4-15 ms for a large
/// browser on a busy machine. Reading it every sample dominated the whole
/// sampler, so it is read on its own cadence: every eighth scan covers the
/// eight largest residents, and the value in between is the last reading.
const PSS_EVERY: u64 = 12;
const GAP: Duration = Duration::from_secs(30);
const MAX_TASKS: usize = 65_536;

#[derive(Default)]
struct Observation {
    proc: Proc,
    ticks: u64,
    disk: Option<(u64, u64)>,
    disk_at: Option<Instant>,
    at: Option<Instant>,
}

/// Decode a Linux stat record. Start is in clock ticks; RSS is in bytes.
/// Age, deltas and metadata outside the stat file require a collector.
pub fn parse_stat(bytes: &[u8]) -> Option<Proc> {
    decode_as(bytes, Some(std::process::id())).map(|o| o.proc)
}

fn decode(bytes: &[u8]) -> Option<Observation> {
    decode_as(bytes, None)
}

fn decode_as(bytes: &[u8], self_pid: Option<u32>) -> Option<Observation> {
    let open = bytes.iter().position(|b| *b == b'(')?;
    let close = bytes.iter().rposition(|b| *b == b')')?;
    let pid = str::from_utf8(bytes.get(..open)?)
        .ok()?
        .strip_suffix(' ')?
        .parse::<u32>()
        .ok()?;
    if pid == 0 || bytes.get(close + 1) != Some(&b' ') {
        return None;
    }
    let raw = bytes.get(open + 1..close)?;
    let mut fields = str::from_utf8(bytes.get(close + 2..)?)
        .ok()?
        .split_ascii_whitespace();
    let state = match fields.next()?.as_bytes() {
        [s] if b"RSDZTtXxKWPI".contains(s) => char::from(*s),
        _ => return None,
    };
    let parent = fields.next()?.parse().ok()?;
    let flags = fields.nth(4)?.parse::<u64>().ok()?;
    let user = fields.nth(4)?.parse::<u64>().ok()?;
    let ticks = user.checked_add(fields.next()?.parse().ok()?)?;
    let threads = fields.nth(4)?.parse().ok()?;
    let start = fields.nth(1)?.parse().ok()?;
    let rss = fields
        .nth(1)?
        .parse::<u64>()
        .ok()?
        .checked_mul(page_size() as u64)?;
    let mut name = String::from_utf8_lossy(raw).into_owned();
    if name.chars().any(unsafe_char) {
        name = name
            .chars()
            .map(|ch| if unsafe_char(ch) { '�' } else { ch })
            .collect();
    }
    let kind = classify(&name, state, self_pid == Some(pid), flags);
    Some(Observation {
        proc: Proc {
            id: Id { pid, start },
            parent,
            name,
            state,
            threads,
            rss,
            kind,
            ..Proc::default()
        },
        ticks,
        disk: None,
        disk_at: None,
        at: None,
    })
}

fn unsafe_char(ch: char) -> bool {
    ch.is_control()
        || matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn classify(name: &str, state: char, is_self: bool, flags: u64) -> u8 {
    if state == 'Z' {
        return 6;
    }
    if is_self {
        return 7;
    }
    if flags & 0x0020_0000 != 0 {
        return 5;
    }
    match name {
        "cargo" | "rustc" | "gcc" | "g++" | "cc1" | "cc1plus" | "make" | "ninja" | "cmake"
        | "ld" | "ld.lld" | "go" | "javac" => 1,
        "firefox" | "chrome" | "chromium" | "brave" | "Web Content" | "Isolated Web Co"
        | "code" | "alacritty" | "kitty" => 3,
        "blender" | "ffmpeg" | "llama-server" | "ollama" | "octave" => 4,
        "dbus-broker" | "cron" | "pipewire" | "wireplumber" | "sshd" | "httpd" | "dockerd"
        | "containerd" | "udevd" | "cupsd" => 2,
        _ if name.starts_with("clang") => 1,
        _ if name.starts_with("systemd") || name.ends_with("-daemon") => 2,
        _ => 0,
    }
}

pub(crate) fn process_dir(path: &Path) -> io::Result<File> {
    Ok(File::from(rustix::fs::open(
        path,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?))
}

fn proc_record(mut file: File, buf: &mut Vec<u8>) -> io::Result<&[u8]> {
    buf.resize(1024, 0);
    let n = file.read(buf)?;
    buf.truncate(n);
    if n == 1024 || !buf.ends_with(b"\n") {
        file.take(65537 - n as u64).read_to_end(buf)?;
        if buf.len() > 65536 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(buf)
}

fn read_at<'a>(dir: &File, name: &CStr, buf: &'a mut Vec<u8>) -> io::Result<&'a [u8]> {
    let fd = openat(dir, name, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())?;
    if name == c"stat" || name == c"io" {
        return proc_record(File::from(fd), buf);
    }
    buf.clear();
    File::from(fd).take(65537).read_to_end(buf)?;
    if buf.len() > 65536 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(buf)
}

fn number(data: &[u8], label: &[u8], unit: &[u8]) -> Option<u64> {
    let value = data
        .split(|b| *b == b'\n')
        .find_map(|line| line.strip_prefix(label))?;
    let mut parts = value
        .split(u8::is_ascii_whitespace)
        .filter(|s| !s.is_empty());
    let n = str::from_utf8(parts.next()?).ok()?.parse().ok()?;
    if !unit.is_empty() && parts.next()? != unit {
        return None;
    }
    Some(n)
}

pub(crate) fn kib(data: &[u8], label: &[u8]) -> Option<u64> {
    number(data, label, b"kB")?.checked_mul(1024)
}

fn observe(
    path: &Path,
    pid: u32,
    self_pid: Option<u32>,
    buf: &mut Vec<u8>,
    gpu: Option<&mut Gpu>,
    pss: bool,
) -> io::Result<Observation> {
    let dir = process_dir(path)?;
    let at = Instant::now();
    let mut o = decode_as(read_at(&dir, c"stat", buf)?, self_pid)
        .filter(|o| o.proc.id.pid == pid)
        .ok_or(io::ErrorKind::InvalidData)?;
    o.at = Some(at);
    // `Uid:` carries the real user, which is the one a reader expects; the
    // owner of the process directory is only the effective user, and root for a
    // non-dumpable process such as a setuid helper. The directory is therefore
    // a fallback for a record whose status cannot be read.
    o.proc.uid = read_at(&dir, c"status", buf)
        .ok()
        .and_then(|b| number(b, b"Uid:", b""))
        .and_then(|n| n.try_into().ok())
        .or_else(|| fstat(&dir).ok().map(|meta| meta.st_uid));
    o.disk_at = Some(Instant::now());
    o.disk = read_at(&dir, c"io", buf).ok().and_then(|b| {
        Some((
            number(b, b"read_bytes:", b"")?,
            number(b, b"write_bytes:", b"")?,
        ))
    });
    // Proportional memory costs a separate read of `smaps_rollup`, so it is
    // read for this program itself and for the large residents a reader
    // actually inspects, always within a fixed budget per sample.
    if o.proc.kind == 7 || pss {
        o.proc.pss = read_at(&dir, c"smaps_rollup", buf)
            .ok()
            .and_then(|b| kib(b, b"Pss:"));
    }
    if let Some(gpu) = gpu {
        gpu.observe(&dir, o.proc.id);
    }
    Ok(o)
}

fn rates(o: &mut Observation, prev: &Observation, elapsed: Duration, hz: u64) {
    let elapsed =
        o.at.zip(prev.at)
            .map_or(elapsed, |(now, last)| now.saturating_duration_since(last));
    if elapsed.is_zero() || elapsed > GAP || hz == 0 || o.proc.id != prev.proc.id || prev.proc.stale
    {
        return;
    }
    let seconds = elapsed.as_secs_f64();
    o.proc.cpu = o
        .ticks
        .checked_sub(prev.ticks)
        .map(|ticks| (100.0 * ticks as f64 / hz as f64 / seconds) as f32);
    let disk_time = o
        .disk_at
        .zip(prev.disk_at)
        .map_or(elapsed, |(now, last)| now.saturating_duration_since(last));
    if disk_time.is_zero() || disk_time > GAP {
        return;
    }
    o.proc.io = o.disk.zip(prev.disk).and_then(|((r, w), (pr, pw))| {
        let bytes = r.checked_sub(pr)?.checked_add(w.checked_sub(pw)?)?;
        Some((bytes as f64 / disk_time.as_secs_f64()) as u64)
    });
}

#[derive(Default)]
struct Events {
    time: u64,
    activity: Vec<Activity>,
    items: Vec<String>,
    alerts: Vec<String>,
    omitted: usize,
}

impl Events {
    fn add(&mut self, p: Option<&Proc>, evidence: Evidence, text: impl FnOnce() -> String) {
        if self.items.len() + self.alerts.len() < EVENT_LIMIT - 1 {
            self.activity
                .insert(self.items.len(), Activity::new(self.time, p, evidence));
            self.items.push(text());
        } else {
            self.omitted += 1;
        }
    }

    fn alert(&mut self, p: Option<&Proc>, evidence: Evidence, text: impl FnOnce() -> String) {
        if self.items.len() + self.alerts.len() == EVENT_LIMIT - 1 {
            self.omitted += 1;
            if self.items.is_empty()
                || (self.items.len() == 1
                    && matches!(self.activity[0].evidence, Evidence::Discontinuity))
            {
                return;
            }
            self.items.pop();
            self.activity.remove(self.items.len());
        }
        self.activity.push(Activity::new(self.time, p, evidence));
        self.alerts.push(text());
    }

    fn finish(&mut self) -> Vec<String> {
        self.items.append(&mut self.alerts);
        if self.omitted > 0 {
            self.activity.push(Activity::new(
                self.time,
                None,
                Evidence::Omitted(self.omitted),
            ));
            self.items
                .push(format!("{} additional events omitted", self.omitted));
        }
        std::mem::take(&mut self.items)
    }
}

fn label(id: Id) -> String {
    format!("{}:{}", id.pid, id.start)
}

fn changes(before: &Proc, after: &Proc, events: &mut Events) {
    let key = || label(after.id);
    if before.name != after.name {
        events.add(Some(after), Evidence::Renamed(before.name.clone()), || {
            format!("renamed {}", key())
        });
    }
    if before.parent != after.parent {
        events.add(
            Some(after),
            Evidence::Parent {
                from: before.parent,
                to: after.parent,
            },
            || format!("parent {} {} -> {}", key(), before.parent, after.parent),
        );
    }
    if before.kind != after.kind {
        events.add(
            Some(after),
            Evidence::Species {
                from: before.kind,
                to: after.kind,
            },
            || format!("class {} {} -> {}", key(), before.kind, after.kind),
        );
    }
    if before.state != after.state {
        events.add(
            Some(after),
            Evidence::State {
                from: before.state,
                to: after.state,
            },
            || format!("state {} {} -> {}", key(), before.state, after.state),
        );
    }
    if before.rss.abs_diff(after.rss) >= 64 * MIB {
        events.add(
            Some(after),
            Evidence::Rss {
                from: before.rss,
                to: after.rss,
            },
            || {
                format!(
                    "resource {} RSS {} -> {} MiB",
                    key(),
                    before.rss / MIB,
                    after.rss / MIB
                )
            },
        );
    }
    if let Some((a, b)) = before.cpu.zip(after.cpu)
        && (a - b).abs() >= 75.0
    {
        events.add(Some(after), Evidence::Cpu { from: a, to: b }, || {
            format!("resource {} CPU {a:.0} -> {b:.0}% core", key())
        });
    }
}

#[derive(Clone, Copy, Default)]
struct Point {
    rss: u64,
    cpu: Option<f32>,
    io: Option<u64>,
}

#[derive(Default)]
struct Detector {
    points: [Point; 8],
    count: usize,
    last: Option<Instant>,
    latched: [bool; 3],
}

impl Detector {
    fn push(&mut self, p: &Proc, now: Instant, sensitivity: f32, events: &mut Events) {
        if sensitivity <= 0.0
            || p.age < 15
            || self
                .last
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(1))
        {
            return;
        }
        self.last = Some(now);
        self.points.rotate_left(1);
        self.points[7] = Point {
            rss: p.rss,
            cpu: p.cpu,
            io: p.io,
        };
        self.count = (self.count + 1).min(8);
        if self.count < 8 {
            return;
        }
        let (baseline, recent) = self.points.split_at(4);
        let mut cpu = [0.0; 4];
        let available = baseline.iter().zip(&mut cpu).all(|(pt, dst)| {
            if let Some(c) = pt.cpu {
                *dst = c;
                true
            } else {
                false
            }
        });
        cpu.sort_by(f32::total_cmp);
        let median = (cpu[1] + cpu[2]) / 2.0;
        let floor = median + 60.0 / sensitivity;
        let spike = available && recent.iter().all(|pt| pt.cpu.is_some_and(|v| v >= floor));
        let initial = self.points[0].rss;
        let growth = p.rss.saturating_sub(initial);
        let growing = growth >= (64.0 * MIB as f32 / sensitivity) as u64
            && growth >= initial / 5
            && self
                .points
                .windows(2)
                .all(|pair| pair[1].rss >= pair[0].rss)
            && self
                .points
                .windows(2)
                .filter(|pair| pair[1].rss > pair[0].rss)
                .count()
                >= 5;
        let bandwidth = (32.0 * MIB as f32 / sensitivity) as u64;
        let busy = recent
            .iter()
            .all(|pt| pt.io.is_some_and(|v| v >= bandwidth));
        if spike && !self.latched[0] {
            let minimum = recent
                .iter()
                .filter_map(|p| p.cpu)
                .reduce(f32::min)
                .unwrap_or(floor);
            events.alert(
                Some(p),
                Evidence::SustainedCpu {
                    median,
                    floor,
                    minimum,
                },
                || {
                    format!(
                        "alert {} CPU >= {floor:.1}% core for 4 samples; prior median {median:.1}%",
                        label(p.id)
                    )
                },
            );
        }
        if growing && !self.latched[1] {
            events.alert(
                Some(p),
                Evidence::Growth {
                    from: initial,
                    to: p.rss,
                },
                || {
                    format!(
                        "alert {} possible RSS growth +{} MiB over 8 samples",
                        label(p.id),
                        growth / MIB
                    )
                },
            );
        }
        if busy && !self.latched[2] {
            let minimum = recent
                .iter()
                .filter_map(|p| p.io)
                .min()
                .unwrap_or(bandwidth);
            events.alert(
                Some(p),
                Evidence::Storage {
                    floor: bandwidth,
                    minimum,
                },
                || {
                    format!(
                        "alert {} IO >= {} MiB/s for 4 samples",
                        label(p.id),
                        bandwidth / MIB
                    )
                },
            );
        }
        self.latched = [spike, growing, busy];
    }
}

#[derive(Default)]
struct Churn {
    counts: [usize; 4],
    active: bool,
}

impl Churn {
    fn push(&mut self, exits: usize, sensitivity: f32, events: &mut Events) {
        if sensitivity <= 0.0 {
            return;
        }
        self.counts.rotate_left(1);
        self.counts[3] = exits;
        let total = self.counts.iter().sum::<usize>();
        let high = total as f32 >= 16.0 / sensitivity && self.counts.iter().all(|&n| n > 0);
        if high && !self.active {
            events.alert(None, Evidence::Churn(total), || {
                format!("alert churn {total} short-lived disappearances over 4 samples")
            });
        }
        self.active = high;
    }
}

pub(crate) fn psi(text: &str) -> Option<f32> {
    let some = text.lines().find_map(|line| line.strip_prefix("some "))?;
    let value = some
        .split_ascii_whitespace()
        .find_map(|field| field.strip_prefix("avg10="))?
        .parse()
        .ok()?;
    (0.0..=100.0).contains(&value).then_some(value)
}

#[derive(Clone, Copy)]
struct Signal {
    ratio: f32,
    source: &'static str,
    value: f32,
}

impl Signal {
    fn new(value: f32, threshold: f32, source: &'static str) -> Self {
        Self {
            ratio: value / threshold,
            source,
            value,
        }
    }
}

fn health(root: &Path) -> [Option<Signal>; 3] {
    let pressure = |path, limit, source| {
        let value = psi(&fs::read_to_string(root.join(path)).ok()?)?;
        Some(Signal::new(value, limit, source))
    };
    let cpu = pressure("pressure/cpu", 15.0, "CPU PSI some avg10 %").or_else(|| {
        let load: f32 = fs::read_to_string(root.join("loadavg"))
            .ok()?
            .split_ascii_whitespace()
            .next()?
            .parse()
            .ok()?;
        let online = fs::read_to_string(root.join("stat"))
            .ok()?
            .lines()
            .filter(|line| {
                line.strip_prefix("cpu")
                    .is_some_and(|s| s.as_bytes().first().is_some_and(u8::is_ascii_digit))
            })
            .count();
        (load.is_finite() && load >= 0.0 && online > 0)
            .then(|| Signal::new(load / online as f32, 1.25, "load1/CPU proxy"))
    });
    let mem = pressure("pressure/memory", 2.0, "memory PSI some avg10 %").or_else(|| {
        let info = fs::read(root.join("meminfo")).ok()?;
        let available = kib(&info, b"MemAvailable:")?;
        let total = kib(&info, b"MemTotal:")?;
        (total > 0 && available <= total).then(|| {
            let value = 100.0 * available as f32 / total as f32;
            Signal {
                value,
                ratio: ((10.0 - value) / 5.0).max(0.0),
                source: "memory available % proxy",
            }
        })
    });
    [
        cpu,
        mem,
        pressure("pressure/io", 5.0, "IO PSI some avg10 %"),
    ]
}

const SKIES: [&str; 5] = ["Wind", "Fog", "Rain", "Clear", "Unknown"];

#[derive(Default)]
struct Weather {
    scores: [Option<f32>; 3],
    sources: [Option<&'static str>; 3],
    current: Option<usize>,
    changed: Option<Instant>,
    candidate: Option<usize>,
}

impl Weather {
    fn update(
        &mut self,
        now: Instant,
        input: [Option<Signal>; 3],
        events: &mut Events,
    ) -> (String, String) {
        let sources = input.map(|signal| signal.map(|s| s.source));
        let missing = self
            .current
            .is_some_and(|i| i < 3 && sources[i] != self.sources[i]);
        if self
            .candidate
            .is_some_and(|i| i < 3 && sources[i] != self.sources[i])
        {
            self.candidate = None;
        }
        for (i, signal) in input.iter().enumerate() {
            let old = self.scores[i].filter(|_| sources[i] == self.sources[i]);
            self.scores[i] = signal.map(|s| old.map_or(s.ratio, |v| v * 0.65 + s.ratio * 0.35));
        }
        self.sources = sources;
        let peak = self
            .scores
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.map(|value| (i, value)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let retained = self.current.filter(|&i| {
            !missing
                && self
                    .scores
                    .get(i)
                    .copied()
                    .flatten()
                    .is_some_and(|v| v >= 0.6)
        });
        let next = match peak {
            None => 4,
            Some((i, score)) if score >= 1.0 => i,
            _ => retained.unwrap_or(3),
        };
        let can_switch = self.candidate == Some(next)
            && self
                .changed
                .is_some_and(|t| now.duration_since(t).as_secs() >= 10);
        self.candidate = Some(next);
        let previous = self.current;
        if self.current != Some(next)
            && (self.current.is_none()
                || self.current == Some(4)
                || missing
                || next == 4
                || can_switch)
        {
            self.current = Some(next);
            self.changed = Some(now);
        }
        let sky = self.current.unwrap_or(4);
        let primary = input
            .get(sky)
            .copied()
            .flatten()
            .or_else(|| peak.and_then(|(i, _)| input[i]));
        if let Some(old) = previous
            && old != sky
        {
            events.add(
                None,
                Evidence::Weather {
                    from: SKIES[old].into(),
                    to: SKIES[sky].into(),
                    reading: primary.map(|s| (s.source.into(), s.value)),
                },
                || format!("weather {} -> {}", SKIES[old], SKIES[sky]),
            );
        }
        let why = match primary {
            None => "No system pressure indicators available".to_owned(),
            Some(s) => {
                let status = if next != sky {
                    "holding"
                } else if sky == 3 {
                    "below threshold"
                } else {
                    "pressure"
                };
                format!("{} {:.2} ({status})", s.source, s.value)
            }
        };
        (SKIES[sky].to_owned(), why)
    }
}

#[derive(Default)]
struct Track {
    observed: Observation,
    detector: Detector,
    misses: u8,
}

#[derive(Clone, Copy)]
struct Clock {
    now: Instant,
    since_boot: Duration,
}

impl Clock {
    fn read() -> io::Result<Self> {
        let boot = clock_gettime(ClockId::Boottime);
        let seconds = u64::try_from(boot.tv_sec).map_err(io::Error::other)?;
        let nanos = u32::try_from(boot.tv_nsec).map_err(io::Error::other)?;
        Ok(Self {
            now: Instant::now(),
            since_boot: Duration::new(seconds, nanos),
        })
    }

    fn interval(self, previous: Self) -> Option<Duration> {
        let elapsed = self.now.checked_duration_since(previous.now)?;
        let uptime = self.since_boot.checked_sub(previous.since_boot)?;
        (!elapsed.is_zero()
            && elapsed <= GAP
            && elapsed.abs_diff(uptime) < Duration::from_millis(250))
        .then_some(elapsed)
    }

    fn age(self, start: u64, hz: u64) -> u64 {
        let hz = u128::from(hz);
        let elapsed = self
            .since_boot
            .as_nanos()
            .saturating_mul(hz)
            .saturating_sub(u128::from(start) * 1_000_000_000);
        elapsed.checked_div(hz * 1_000_000_000).unwrap_or_default() as u64
    }
}

fn enumerate(root: &Path) -> io::Result<Vec<u32>> {
    let mut ids = Vec::new();
    for item in fs::read_dir(root)? {
        let name = item?.file_name();
        if let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok())
            && pid > 0
        {
            if ids.len() >= MAX_TASKS {
                return Err(io::Error::other(
                    "procfs process limit exceeded; refusing partial enumeration",
                ));
            }
            ids.push(pid);
        }
    }
    if ids.is_empty() {
        return Err(io::Error::other("procfs enumeration returned no processes"));
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn boot_id(root: &Path) -> Option<String> {
    let value = fs::read_to_string(root.join("sys/kernel/random/boot_id")).ok()?;
    let value = value.trim();
    if value.len() != 36
        || !value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    Some(value.to_owned())
}

#[derive(Default)]
struct Scan {
    live: Vec<Observation>,
    missing: HashMap<u32, io::ErrorKind>,
    restricted: usize,
    malformed: usize,
}

impl Scan {
    fn read(
        root: &Path,
        ids: Vec<u32>,
        gpu: &mut Gpu,
        due: bool,
        scans: u64,
        previous: Option<&HashMap<u32, Track>>,
        #[cfg(test)] forced: &HashMap<u32, io::ErrorKind>,
    ) -> io::Result<Self> {
        let mut scan = Self {
            live: Vec::with_capacity(ids.len()),
            ..Self::default()
        };
        let mut scratch = Vec::with_capacity(4096);
        let mut file = PathBuf::with_capacity(128);
        let mut pss_left = if scans.is_multiple_of(PSS_EVERY) {
            PSS_CAP
        } else {
            0
        };
        let mut pidbuf = String::with_capacity(12);
        let self_pid = fs::read_link(root.join("self"))
            .ok()
            .and_then(|target| target.to_str()?.parse::<u32>().ok());
        for pid in ids {
            pidbuf.clear();
            use std::fmt::Write as _;
            let _ = write!(pidbuf, "{pid}");
            let path = root.join(&pidbuf);
            #[cfg(test)]
            if let Some(kind) = forced.get(&pid) {
                match kind {
                    io::ErrorKind::PermissionDenied => scan.restricted += 1,
                    io::ErrorKind::NotFound => (),
                    _ => scan.malformed += 1,
                }
                scan.missing.insert(pid, *kind);
                continue;
            }
            // A large resident whose proportional memory is due takes the full
            // path: the idle shortcut cannot read `smaps_rollup`, so its PSS
            // would otherwise drop to unavailable whenever it fell asleep.
            let large = previous
                .and_then(|map| map.get(&pid))
                .is_some_and(|o| o.observed.proc.rss >= PSS_MIN);
            let pss = large && pss_left > 0;
            let probe_gpu = due
                && gpu.wants(Id {
                    pid,
                    start: previous
                        .and_then(|map| map.get(&pid))
                        .map_or(0, |o| o.observed.proc.id.start),
                });
            if Some(pid) != self_pid
                && !probe_gpu
                && !pss
                && let Some(old) = previous.and_then(|map| map.get(&pid))
                && let Some(mut light) = idle_stat(&path, &mut file, &old.observed, &mut scratch)
            {
                if light.proc.pss.is_none() {
                    light.proc.pss = old.observed.proc.pss;
                }
                scan.live.push(light);
                continue;
            }
            if pss {
                pss_left -= 1
            }

            match observe(
                &path,
                pid,
                self_pid,
                &mut scratch,
                probe_gpu.then_some(&mut *gpu),
                pss,
            ) {
                // A skipped proportional-memory scan keeps the last reading for
                // the same process identity; a new process starts without one.
                Ok(mut o) => {
                    if o.proc.pss.is_none()
                        && let Some(old) = previous.and_then(|map| map.get(&pid))
                        && old.observed.proc.id == o.proc.id
                    {
                        o.proc.pss = old.observed.proc.pss;
                    }
                    scan.live.push(o)
                }
                Err(error) => match error.kind() {
                    io::ErrorKind::PermissionDenied => {
                        scan.restricted += 1;
                        scan.missing.insert(pid, error.kind());
                    }
                    io::ErrorKind::NotFound => (),
                    _ => {
                        scan.malformed += 1;
                        scan.missing.insert(pid, error.kind());
                    }
                },
            }
        }
        if scan.live.is_empty() {
            return Err(io::Error::other(
                "no readable process records; preserving previous observations",
            ));
        }
        if due {
            gpu.finish();
        }
        Ok(scan)
    }
}

fn idle_stat(
    path: &Path,
    file: &mut PathBuf,
    old: &Observation,
    buf: &mut Vec<u8>,
) -> Option<Observation> {
    if old.proc.stale
        || old.proc.kind == 7
        || !matches!(old.proc.state, 'S' | 'I')
        || old.proc.io > Some(0)
        || old.disk_at?.elapsed() >= Duration::from_secs(4)
    {
        return None;
    }
    let now = Instant::now();
    file.clear();
    file.push(path);
    file.push("stat");
    let mut o = decode(proc_record(File::open(&*file).ok()?, buf).ok()?)?;
    if o.proc.id != old.proc.id
        || o.ticks != old.ticks
        || o.proc.name != old.proc.name
        || o.proc.state != old.proc.state
    {
        return None;
    }
    o.proc.uid = old.proc.uid;
    o.at = Some(now);
    o.disk = old.disk;
    o.disk_at = old.disk_at;
    Some(o)
}

pub struct Collector {
    identity: crate::identity::Resolver,
    system: crate::system::Provider,
    root: PathBuf,
    boot: String,
    previous: HashMap<u32, Track>,
    last: Option<Clock>,
    degraded: bool,
    failed: bool,
    sensitivity: f32,
    weather: Weather,
    churn: Churn,
    gpu: Gpu,
    /// Samples taken so far, so optional reads can keep their own cadence.
    scans: u64,
    #[cfg(feature = "nvml")]
    nvml: crate::nvml::Provider,
    #[cfg(test)]
    forced: HashMap<u32, io::ErrorKind>,
}

impl Collector {
    /// Sensitivity is zero for disabled alerts, one for normal, two for sensitive.
    /// The DRM interval is in seconds; zero skips GPU probing entirely.
    pub fn new(sensitivity: f32, gpu_interval: u64) -> Self {
        Self {
            root: PathBuf::from("/proc"),
            identity: Default::default(),
            system: Default::default(),
            boot: String::new(),
            previous: HashMap::new(),
            last: None,
            degraded: false,
            failed: false,
            sensitivity: if sensitivity.is_finite() {
                sensitivity.clamp(0.0, 2.0)
            } else {
                0.0
            },
            weather: Weather::default(),
            churn: Churn::default(),
            gpu: Gpu::new(gpu_interval),
            #[cfg(feature = "nvml")]
            nvml: Default::default(),
            #[cfg(test)]
            forced: HashMap::new(),
            scans: 0,
        }
    }

    /// Complete scan failures preserve lifecycle state and invalidate rate baselines.
    pub fn sample(&mut self) -> io::Result<Sample> {
        let result = self.collect();
        self.failed = result.is_err();
        result
    }

    fn collect(&mut self) -> io::Result<Sample> {
        let clock = Clock::read()?;
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?;
        let ids = enumerate(&self.root)?;
        let ids_len = ids.len();
        let boot = boot_id(&self.root);
        let unknown_boot = boot.is_none();
        let boot = boot.unwrap_or_else(|| {
            if self.boot.is_empty() {
                format!("session-{}-{}", std::process::id(), wall.as_nanos())
            } else {
                self.boot.clone()
            }
        });
        let changed_boot = !self.boot.is_empty() && boot != self.boot;
        let elapsed = self
            .last
            .and_then(|last| clock.interval(last))
            .filter(|_| !self.failed && !changed_boot);
        let due = self.gpu.begin(clock.now, elapsed.is_none());
        self.scans = self.scans.wrapping_add(1);
        if due {
            self.gpu.plan(ids_len);
        }
        let scan = Scan::read(
            &self.root,
            ids,
            &mut self.gpu,
            due,
            self.scans,
            elapsed.map(|_| &self.previous),
            #[cfg(test)]
            &self.forced,
        )?;
        let collected = clock.now.elapsed().as_micros();
        let mut events = Events {
            time: wall.as_secs(),
            ..Events::default()
        };
        if changed_boot {
            self.previous.clear();
        }
        if elapsed.is_none() {
            if self.last.is_some() || self.failed {
                events.add(None, Evidence::Discontinuity, || {
                    "observation gap".to_owned()
                });
            }
            self.weather = Weather::default();
            self.churn = Churn::default();
        }
        let (weather, reason) = self
            .weather
            .update(clock.now, health(&self.root), &mut events);
        let degraded =
            unknown_boot || scan.restricted > 0 || scan.malformed > 0 || weather == "Unknown";
        if self.degraded != degraded || self.failed {
            events.add(
                None,
                if degraded {
                    Evidence::Degraded
                } else {
                    Evidence::Recovered
                },
                || {
                    if degraded {
                        "collection degraded"
                    } else {
                        "collection recovered"
                    }
                    .to_owned()
                },
            );
        }
        if scan.restricted + scan.malformed > 0 {
            events.add(
                None,
                Evidence::Unreadable {
                    restricted: scan.restricted,
                    invalid: scan.malformed,
                },
                || {
                    format!(
                        "unreadable: {} restricted, {} invalid or failed",
                        scan.restricted, scan.malformed
                    )
                },
            );
        }
        let mut unreadable: Vec<_> = scan.missing.keys().copied().collect();
        unreadable.sort_unstable();
        let procs = self.reconcile(scan, clock, elapsed, &mut events);
        self.last = Some(clock);
        self.boot.clone_from(&boot);
        self.degraded = degraded;
        let mut sample = Sample {
            observed_at: Some(clock.now),
            clock_break: false,
            unreadable_pids: Vec::new(),
            identity_incomplete: !unreadable.is_empty(),
            enumeration_incomplete: false,
            uncertain_families: Vec::new(),
            system: if self.root == Path::new("/proc") {
                self.system.sample(elapsed.is_none())
            } else {
                Default::default()
            },
            watches: vec![],
            #[cfg(feature = "nvml")]
            devices: self.nvml.sample(due, &procs),
            #[cfg(not(feature = "nvml"))]
            devices: vec![],
            boot,
            time: wall.as_secs(),
            procs,
            weather,
            reason,
            events: events.finish(),
            activity: events.activity,
            gap: 0,
            degraded,
            latency_us: 0,
        };
        let identity_start = std::env::var_os("MOCHIDA_TIMING")
            .is_some()
            .then(Instant::now);
        self.identity
            .resolve_scan(&self.root, &mut sample, &unreadable);
        sample.unreadable_pids = unreadable;
        sample.latency_us = clock
            .now
            .elapsed()
            .as_micros()
            .try_into()
            .unwrap_or(u64::MAX);
        if let Some(start) = identity_start {
            eprintln!(
                "sample: {} procs, collect {} us, identity {} us, total {} us",
                sample.procs.len(),
                collected,
                start.elapsed().as_micros(),
                sample.latency_us
            );
        }
        if std::env::var_os("MOCHIDA_FRAME_TIMING").is_some() {
            eprintln!(
                "collector us end={} work={}",
                crate::diagnostics::monotonic_us(),
                sample.latency_us
            );
        }
        Ok(sample)
    }

    fn reconcile(
        &mut self,
        scan: Scan,
        clock: Clock,
        elapsed: Option<Duration>,
        events: &mut Events,
    ) -> Vec<Proc> {
        let mut next = HashMap::with_capacity(scan.live.len());
        let mut rows = Vec::with_capacity(scan.live.len());
        let hz = clock_ticks_per_second();
        if self.previous.is_empty() {
            events.add(None, Evidence::Discovered(scan.live.len()), || {
                format!("discovered {} processes", scan.live.len())
            });
        }
        let mut short = 0;
        for mut current in scan.live {
            let id = current.proc.id;
            current.proc.age = clock.age(id.start, hz);
            current.proc.gpu = self.gpu.delta(id);
            if current.proc.gpu.is_some_and(|v| v > 0) && !matches!(current.proc.kind, 5..=7) {
                current.proc.kind = 4;
            }
            let mut detector = Detector::default();
            let prev = self.previous.remove(&id.pid);
            match prev {
                Some(old) if old.observed.proc.id == id => {
                    if let Some(dt) = elapsed
                        && old.misses == 0
                    {
                        rates(&mut current, &old.observed, dt, hz);
                        detector = old.detector;
                        changes(&old.observed.proc, &current.proc, events);
                    } else if elapsed.is_some() && old.misses > 0 {
                        events.add(Some(&current.proc), Evidence::VisibleAgain, || {
                            format!("observable again {}", label(id))
                        });
                    }
                }
                old if elapsed.is_some() => {
                    if let Some(old) = old {
                        events.add(Some(&old.observed.proc), Evidence::LastSeen, || {
                            format!("no longer observed {}", label(old.observed.proc.id))
                        });
                        short +=
                            usize::from(old.observed.proc.age < 10 && !old.observed.proc.stale);
                    }
                    events.add(Some(&current.proc), Evidence::FirstSeen, || {
                        format!("first observed {}", label(id))
                    });
                }
                _ => (),
            }
            detector.push(&current.proc, clock.now, self.sensitivity, events);
            rows.push(current.proc.clone());
            next.insert(
                id.pid,
                Track {
                    observed: current,
                    detector,
                    misses: 0,
                },
            );
        }
        for (pid, mut track) in self.previous.drain() {
            let p = &mut track.observed.proc;
            if let Some(error) = scan.missing.get(&pid)
                && track.misses < 3
            {
                if track.misses == 0 && elapsed.is_some() {
                    let status = if *error == io::ErrorKind::PermissionDenied {
                        "restricted"
                    } else {
                        "unobservable"
                    };
                    events.add(
                        Some(p),
                        Evidence::Missing {
                            restricted: *error == io::ErrorKind::PermissionDenied,
                        },
                        || format!("{status} {}", label(p.id)),
                    );
                }
                track.misses += 1;
                p.stale = true;
                p.cpu = None;
                p.io = None;
                p.gpu = None;
                rows.push(p.clone());
                next.insert(pid, track);
            } else if elapsed.is_some() {
                events.add(Some(p), Evidence::LastSeen, || {
                    format!("no longer observed {}", label(p.id))
                });
                short += usize::from(p.age < 10 && !p.stale);
            }
        }
        if !scan.missing.is_empty() {
            rows.sort_unstable_by_key(|p| p.id);
        }
        self.gpu.retain_visible(|id| {
            next.get(&id.pid)
                .is_some_and(|track| track.misses == 0 && track.observed.proc.id == id)
        });
        self.previous = next;
        self.churn.push(short, self.sensitivity, events);
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_identity_uses_proc_mount_not_callers_pid() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let local = std::process::id();
        let mounted = local + 1;
        for pid in [local, mounted] {
            let row = root.join(pid.to_string());
            fs::create_dir(&row)?;
            fs::write(row.join("stat"), stat(pid, 1, 'S', "example"))?;
            fs::write(row.join("smaps_rollup"), "Pss: 17 kB\n")?;
        }
        std::os::unix::fs::symlink(mounted.to_string(), root.join("self"))?;
        let mut c = Collector::new(0.0, 0);
        c.root = root.to_owned();
        for _ in 0..2 {
            let sample = c.sample()?;
            assert_eq!((sample.procs[0].kind, sample.procs[0].pss), (0, None));
            // The fixture writes no `Uid:` line, so the reading comes from the
            // owner of the process directory, whichever runner this is.
            assert!(sample.procs[0].uid.is_some());
            assert_eq!(
                (sample.procs[1].kind, sample.procs[1].pss),
                (7, Some(17 * 1024))
            );
        }
        Ok(())
    }

    #[test]
    fn pressure_does_not_blend_unrelated_proxy_and_psi_sources() {
        let mut w = Weather::default();
        let now = Instant::now();
        let mut events = Events::default();
        let mut update = |seconds, signal| {
            w.update(
                now + Duration::from_secs(seconds),
                [Some(signal), None, None],
                &mut events,
            )
        };
        assert_eq!(update(0, Signal::new(90.0, 15.0, "PSI")).0, "Wind");
        let (sky, reason) = update(1, Signal::new(1.0, 1.25, "proxy"));
        assert_eq!(sky, "Clear");
        assert!(reason.contains("proxy"));
        assert_eq!(update(11, Signal::new(2.0, 1.25, "proxy")).0, "Clear");
        assert_eq!(update(12, Signal::new(45.0, 15.0, "PSI")).0, "Clear");
        assert_eq!(update(13, Signal::new(45.0, 15.0, "PSI")).0, "Wind");
    }

    #[test]
    fn gaps_never_imply_visibility_transitions() -> io::Result<()> {
        let mut c = Collector::new(0.0, 0);
        let clock = Clock::read()?;
        let live = || -> io::Result<Scan> {
            Ok(Scan {
                live: vec![
                    decode(stat(44, 2, 'S', "example").as_bytes())
                        .ok_or(io::ErrorKind::InvalidData)?,
                ],
                ..Scan::default()
            })
        };
        let mut events = Events::default();
        c.reconcile(live()?, clock, None, &mut events);
        let missing = Scan {
            missing: HashMap::from([(44, io::ErrorKind::PermissionDenied)]),
            ..Scan::default()
        };
        assert!(c.reconcile(missing, clock, None, &mut events)[0].stale);
        assert_eq!(c.reconcile(live()?, clock, None, &mut events)[0].cpu, None);
        assert!(!events.activity.iter().any(|a| matches!(
            a.evidence,
            Evidence::Missing { .. } | Evidence::VisibleAgain
        )));
        Ok(())
    }

    #[test]
    fn disk_rates_use_last_actual_read_even_after_stat_only_probes() {
        let now = Instant::now();
        let old = Observation {
            disk: Some((10, 30)),
            disk_at: Some(now),
            at: Some(now + Duration::from_secs(3)),
            ..Observation::default()
        };
        let mut next = Observation {
            disk: Some((110, 330)),
            disk_at: Some(now + Duration::from_secs(4)),
            at: Some(now + Duration::from_secs(4)),
            ticks: 25,
            ..Observation::default()
        };
        rates(&mut next, &old, Duration::from_secs(1), 100);
        assert_eq!((next.proc.cpu, next.proc.io), (Some(25.0), Some(100)));
    }

    #[test]
    fn discontinuity_is_recorded_at_recovery_without_inventing_lifecycle() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut collector = Collector::new(0.0, 0);
        collector.root = dir.path().to_owned();
        let row = dir.path().join("52");
        fs::create_dir(&row)?;
        fs::write(row.join("stat"), stat(52, 2, 'S', "old"))?;
        assert!(!collector.sample()?.has_gap());
        fs::remove_file(row.join("stat"))?;
        assert!(collector.sample().is_err());
        fs::write(row.join("stat"), stat(52, 4, 'R', "replacement"))?;
        let sample = collector.sample()?;
        assert!(sample.has_gap());
        assert_eq!(sample.gap, 0);
        assert!(
            sample
                .activity
                .iter()
                .any(|a| a.evidence == Evidence::Discontinuity
                    && a.time == sample.time
                    && a.id.is_none())
        );
        assert!(
            !sample
                .activity
                .iter()
                .any(|a| matches!(a.evidence, Evidence::LastSeen | Evidence::FirstSeen))
        );
        assert_eq!(sample.procs[0].cpu, None);
        Ok(())
    }

    #[test]
    fn typed_departure_keeps_last_observed_name_across_pid_reuse() -> io::Result<()> {
        let mut collector = Collector::new(0.0, 0);
        let clock = Clock::read()?;
        let mut events = Events {
            time: 1234,
            ..Events::default()
        };
        let scan = |name: &str, start: u64| Scan {
            live: vec![Observation {
                proc: Proc {
                    id: Id { pid: 51, start },
                    name: name.into(),
                    ..Proc::default()
                },
                ..Observation::default()
            }],
            ..Scan::default()
        };
        collector.reconcile(scan("old", 3), clock, None, &mut Events::default());
        collector.reconcile(
            scan("new", 4),
            clock,
            Some(Duration::from_secs(1)),
            &mut events,
        );
        assert_eq!(
            events.finish(),
            ["no longer observed 51:3", "first observed 51:4"]
        );
        assert_eq!(events.activity.len(), 2);
        let departure = &events.activity[0];
        assert_eq!(departure.id, Some(Id { pid: 51, start: 3 }));
        assert_eq!(departure.time, 1234);
        assert_eq!(departure.name, "old");
        assert_eq!(departure.category, Category::Departure);
        assert_eq!(events.activity[1].name, "new");
        assert_eq!(events.activity[1].id, Some(Id { pid: 51, start: 4 }));
        Ok(())
    }

    #[test]
    fn evidence_and_legacy_events_share_budget_and_priority() {
        let mut events = Events::default();
        for _ in 0..100 {
            events.add(None, Evidence::Degraded, || "collection degraded".into());
        }
        let now = Instant::now();
        let mut detector = Detector::default();
        for i in 0..8 {
            let proc = Proc {
                name: "renderer".into(),
                age: 60,
                cpu: Some(if i < 4 { 8.0 } else { 80.0 + i as f32 }),
                io: Some((50 + i) * MIB),
                rss: (120 + i * 10) * MIB,
                ..Proc::default()
            };
            detector.push(&proc, now + Duration::from_secs(i), 1.0, &mut events);
        }
        let raw = events.finish();
        assert_eq!(raw.len(), EVENT_LIMIT);
        assert_eq!(raw.len(), events.activity.len());
        let alerts = &events.activity[60..63];
        assert!(
            alerts
                .iter()
                .all(|a| a.name == "renderer" && a.severity == Severity::Warning)
        );
        assert_eq!(
            alerts[0].evidence,
            Evidence::SustainedCpu {
                median: 8.0,
                floor: 68.0,
                minimum: 84.0
            }
        );
        assert_eq!(
            alerts[1].evidence,
            Evidence::Growth {
                from: 120 * MIB,
                to: 190 * MIB
            }
        );
        assert_eq!(
            alerts[2].evidence,
            Evidence::Storage {
                floor: 32 * MIB,
                minimum: 54 * MIB
            }
        );
        assert_eq!(events.activity[63].evidence, Evidence::Omitted(40));
        assert_eq!(raw[63], "40 additional events omitted");
    }

    fn stat(pid: u32, start: u64, state: char, name: &str) -> String {
        format!(
            "{pid} ({name}) {state} 42 5 6 7 -1 0 10 11 12 13 1000 45 16 17 20 -1 3 21 {start} 123456 12 25\n"
        )
    }

    #[test]
    fn stat_handles_parens_binary_and_state() -> io::Result<()> {
        let mut bytes = stat(999999, 222, 'S', "a)( b))\n*\u{202e}").into_bytes();
        bytes
            .iter_mut()
            .filter(|b| **b == b'*')
            .for_each(|b| *b = 255);
        let o = decode(&bytes).ok_or(io::ErrorKind::InvalidData)?;
        assert_eq!(o.proc.name, "a)( b))���");
        assert_eq!(o.proc.state, 'S');
        assert_eq!(o.proc.parent, 42);
        assert_eq!(o.proc.threads, 3);
        assert_eq!(o.proc.id.start, 222);
        assert_eq!(o.proc.rss, 12 * page_size() as u64);
        assert_eq!(o.ticks, 1045);
        for state in "RSDZTtXxKWPI".chars() {
            let p = parse_stat(stat(999999, 222, state, "chrome").as_bytes())
                .ok_or(io::ErrorKind::InvalidData)?;
            assert_eq!(p.state, state);
            assert_eq!(p.kind, if state == 'Z' { 6 } else { 3 });
        }
        Ok(())
    }

    #[test]
    fn malformed_input_never_yields_partial_metrics() {
        let valid = stat(23, 100, 'D', "example");
        for invalid in [
            valid.replace("123456 12", "123456 -1"),
            valid.replace("123456 12", "123456 18446744073709551615"),
            valid.replace("1000 45", "18446744073709551615 5"),
            valid.replace(" D ", " DD "),
            valid.replace(" D ", " ? "),
            valid.replace("(", ""),
            valid.replace(")", ""),
            "1 ) (".to_owned(),
        ] {
            assert!(parse_stat(invalid.as_bytes()).is_none());
        }
        for end in 0..valid.len() {
            let _ = parse_stat(&valid.as_bytes()[..end]);
        }
        let mut seed = 0x1234u32;
        let mut data = [0u8; 512];
        for _ in 0..1000 {
            for byte in &mut data {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *byte = (seed >> 24) as u8;
            }
            let _ = parse_stat(&data);
        }
        assert_eq!(kib(b"Pss: 42 kB", b"Pss:"), Some(43008));
        assert_eq!(kib(b"Pss: 42 MB", b"Pss:"), None);
        assert_eq!(kib(b"Pss: 18446744073709551615 kB", b"Pss:"), None);
    }

    #[test]
    fn counter_rates_and_discontinuities() {
        let baseline = Observation {
            ticks: 100,
            disk: Some((1000, 2000)),
            ..Observation::default()
        };
        let next = || Observation {
            ticks: 600,
            disk: Some((1500, 2500)),
            ..Observation::default()
        };
        let mut o = next();
        rates(&mut o, &baseline, Duration::from_secs(2), 100);
        assert_eq!(o.proc.cpu, Some(250.0));
        assert_eq!(o.proc.io, Some(500));
        for bad in [Duration::ZERO, Duration::from_secs(40)] {
            let mut o = next();
            rates(&mut o, &baseline, bad, 100);
            assert_eq!((o.proc.cpu, o.proc.io), (None, None));
        }
        let mut reset = Observation {
            ticks: 99,
            disk: Some((999, 9999)),
            ..Observation::default()
        };
        rates(&mut reset, &baseline, Duration::from_secs(1), 100);
        assert_eq!((reset.proc.cpu, reset.proc.io), (None, None));
        let mut reused = next();
        reused.proc.id.start += 1;
        rates(&mut reused, &baseline, Duration::from_secs(1), 100);
        assert_eq!((reused.proc.cpu, reused.proc.io), (None, None));
        let now = Instant::now();
        let mut late = next();
        late.at = Some(now + Duration::from_secs(2));
        let timed = Observation {
            at: Some(now),
            ..baseline
        };
        rates(&mut late, &timed, Duration::from_secs(1), 100);
        assert_eq!(late.proc.cpu, Some(250.0));
        let clock = Clock {
            now: Instant::now(),
            since_boot: Duration::from_secs(100),
        };
        let after = Clock {
            now: clock.now + Duration::from_secs(1),
            since_boot: Duration::from_secs(111),
        };
        assert_eq!(after.interval(clock), None);
    }

    #[test]
    fn pressure_hysteresis_and_missing_probes() {
        assert_eq!(
            psi("some avg10=12.34 avg60=0.00\nfull avg10=0.00"),
            Some(12.34)
        );
        assert_eq!(psi("some avg10=NaN"), None);
        assert_eq!(psi("some avg10=110"), None);
        let mut w = Weather::default();
        let mut events = Events::default();
        let t = Instant::now();
        let mut update = |sec, v| {
            w.update(
                t + Duration::from_secs(sec),
                [Some(Signal::new(v, 15.0, "test")), None, None],
                &mut events,
            )
            .0
        };
        assert_eq!(update(0, 0.0), "Clear");
        assert_eq!(update(2, 60.0), "Clear");
        assert_eq!(update(4, 60.0), "Clear");
        assert_eq!(update(10, 60.0), "Wind");
        assert_eq!(update(11, 0.0), "Wind");
        for i in 12..20 {
            assert_eq!(update(i, 0.0), "Wind");
        }
        assert_eq!(update(20, 0.0), "Clear");
        assert_eq!(
            w.update(t + Duration::from_secs(21), [None; 3], &mut events)
                .0,
            "Unknown"
        );
        assert_eq!(events.items.len(), 3);
    }

    #[test]
    fn alerts_require_sustained_evidence_and_can_be_disabled() {
        let run = |sensitivity, age| {
            let mut events = Events::default();
            let mut detector = Detector::default();
            let t = Instant::now();
            for i in 0..10 {
                let p = Proc {
                    age,
                    rss: (10 + i) * 10 * MIB,
                    cpu: Some(if i < 4 { 2.0 } else { 80.0 }),
                    io: Some(50 * MIB),
                    ..Proc::default()
                };
                detector.push(&p, t + Duration::from_secs(i), sensitivity, &mut events);
                if i < 7 {
                    assert!(events.alerts.is_empty());
                }
            }
            events.finish()
        };
        let alerts = run(1.0, 30);
        assert_eq!(alerts.len(), 3);
        assert!(alerts.iter().any(|e| e.contains("possible RSS growth")));
        assert!(alerts.iter().any(|e| e.contains("prior median")));
        assert!(run(0.0, 30).is_empty());
        assert!(run(1.0, 10).is_empty());
        let mut churn = Churn::default();
        let mut events = Events::default();
        for n in [100, 0, 4, 4, 4] {
            churn.push(n, 1.0, &mut events);
        }
        assert!(events.alerts.is_empty());
        churn.push(4, 1.0, &mut events);
        churn.push(4, 1.0, &mut events);
        assert_eq!(events.alerts.len(), 1);
    }

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unreadable_pid_keeps_only_scoped_family_evidence_until_disappearance() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut collector = Collector::new(0., 0);
        collector.root = tmp.path().join("proc");
        let root = collector.root.clone();
        for (pid, exe) in [(8, "/usr/bin/firefox"), (9, "/usr/bin/chromium")] {
            let dir = root.join(pid.to_string());
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("stat"), stat(pid, 1, 'S', "worker"))?;
            std::os::unix::fs::symlink(exe, dir.join("exe"))?;
        }
        let mut sample = collector.sample()?;
        assert!(sample.observed_at.is_some());
        let key = |p: &Proc| {
            p.app
                .as_ref()
                .map(|a| a.key.clone())
                .ok_or(io::ErrorKind::InvalidData)
        };
        let firefox = key(&sample.procs[0])?;
        let chromium = key(&sample.procs[1])?;
        let rules = crate::watch::Rules {
            families: vec![firefox.clone()],
            ..Default::default()
        };
        let mut engine = crate::watch::Engine::default();
        let mut lifetime = crate::watch::Engine::default();
        let exact = crate::watch::Rules {
            lifetimes: vec![(sample.boot.clone(), sample.procs[0].id)],
            ..Default::default()
        };
        sample.time = 0;
        lifetime.evaluate(&sample, &exact);
        engine.evaluate(&sample, &rules);
        collector.forced.insert(8, io::ErrorKind::PermissionDenied);
        for time in 1..=10 {
            sample = collector.sample()?;
            sample.time = time;
            assert!(sample.identity_incomplete && !sample.enumeration_incomplete);
            assert!(sample.family_uncertain(&firefox));
            assert!(!sample.family_uncertain(&chromium));
            assert_eq!(sample.procs.len(), if time <= 3 { 2 } else { 1 });
            assert!(lifetime.evaluate(&sample, &exact).is_empty());
            assert!(engine.evaluate(&sample, &rules).is_empty());
        }
        collector.forced.remove(&8);
        fs::remove_dir_all(root.join("8"))?;
        sample = collector.sample()?;
        sample.time = 11;
        assert_eq!(lifetime.evaluate(&sample, &exact).len(), 1);
        assert!(!sample.family_uncertain(&firefox));
        let alerts = engine.evaluate(&sample, &rules);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].title, "No longer observed");
        Ok(())
    }

    #[test]
    fn vanished_record_is_a_departure_not_an_unreadable_record() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "mochida-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let _guard = Fixture(root.clone());
        fs::create_dir_all(root.join("sys/kernel/random"))?;
        fs::write(
            root.join("sys/kernel/random/boot_id"),
            "12345678-0000-1111-2222-0123456789ab",
        )?;
        fs::create_dir(root.join("pressure"))?;
        fs::write(root.join("pressure/cpu"), "some avg10=0.0\n")?;
        for pid in [60u32, 61] {
            fs::create_dir(root.join(pid.to_string()))?;
            fs::write(
                root.join(pid.to_string()).join("stat"),
                stat(pid, 1, 'S', "worker"),
            )?;
        }
        let mut collector = Collector::new(1.0, 0);
        collector.root.clone_from(&root);
        assert_eq!(collector.sample()?.procs.len(), 2);
        fs::remove_file(root.join("60/stat"))?;
        let gone = collector.sample()?;
        assert!(
            gone.events.iter().any(|s| s == "no longer observed 60:1"),
            "a vanished record is a departure: {:?}",
            gone.events
        );
        assert!(!gone.events.iter().any(|s| s.starts_with("unobservable")));
        assert!(!gone.unreadable_pids.contains(&60));
        assert!(gone.procs.iter().all(|p| p.id.pid != 60));
        assert!(!gone.degraded);
        Ok(())
    }

    #[test]
    fn partial_scan_pid_reuse_and_failed_enumeration() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "mochida-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let _guard = Fixture(root.clone());
        fs::create_dir_all(root.join("sys/kernel/random"))?;
        fs::write(
            root.join("sys/kernel/random/boot_id"),
            "12345678-0000-1111-2222-0123456789ab",
        )?;
        fs::create_dir(root.join("pressure"))?;
        fs::write(root.join("pressure/cpu"), "some avg10=0.0\n")?;
        fs::create_dir(root.join("41"))?;
        fs::write(root.join("41/stat"), stat(41, 1, 'S', "rustc"))?;
        fs::write(
            root.join("41/status"),
            b"Name: \xff\nUid:\t42\t42\t42\t42\n",
        )?;
        let mut c = Collector::new(1.0, 0);
        c.root.clone_from(&root);
        let first = c.sample()?;
        // The user comes from the owner of the process directory, so the
        // fixture's own owner is the expected value.
        // `Uid:` carries the real user, which is what a reader expects.
        assert_eq!(first.procs[0].uid, Some(42));
        assert_eq!(first.procs[0].cpu, None);
        assert_eq!(first.procs[0].io, None);
        assert!(!first.degraded);
        fs::create_dir(root.join("42"))?;
        fs::write(root.join("42/stat"), stat(42, 2, 'S', "new"))?;
        let next = c.sample()?;
        assert!(next.events.iter().any(|s| s == "first observed 42:2"));
        fs::write(root.join("42/stat"), stat(42, 2, 'R', "renamed"))?;
        let running = c.sample()?;
        assert!(running.events.iter().any(|s| s == "state 42:2 S -> R"));
        assert!(running.events.iter().any(|s| s == "renamed 42:2"));
        fs::write(root.join("42/stat"), stat(42, 3, 'Z', "other"))?;
        let zombie = c.sample()?;
        assert_eq!(zombie.procs[1].kind, 6);
        assert_eq!(zombie.procs[1].cpu, None);
        assert!(zombie.events.iter().any(|s| s == "no longer observed 42:2"));
        fs::write(root.join("42/stat"), "bad")?;
        let stale = c.sample()?;
        assert!(stale.degraded && stale.procs[1].stale);
        fs::write(root.join("42/stat"), stat(42, 3, 'S', "other"))?;
        let resumed = c.sample()?;
        assert!(resumed.events.iter().any(|s| s == "collection recovered"));
        assert_eq!(resumed.procs[1].cpu, None);
        c.root = root.join("absent");
        assert!(c.sample().is_err());
        assert_eq!(c.previous.len(), 2);
        c.root.clone_from(&root);
        let gap = c.sample()?;
        assert!(gap.events.iter().any(|s| s == "observation gap"));
        assert!(gap.procs.iter().all(|p| p.cpu.is_none()));
        fs::remove_dir_all(root.join("42"))?;
        assert!(
            c.sample()?
                .events
                .iter()
                .any(|s| s == "no longer observed 42:3")
        );
        fs::write(
            root.join("sys/kernel/random/boot_id"),
            "12345678-0000-1111-2222-0123456789ac",
        )?;
        assert_eq!(c.sample()?.procs[0].cpu, None);
        fs::remove_file(root.join("pressure/cpu"))?;
        fs::write(root.join("loadavg"), "3.0 0.1 0.2 1/1 1")?;
        fs::write(root.join("stat"), "cpu 1\ncpu0 1\ncpu1 1\n")?;
        fs::write(
            root.join("meminfo"),
            "MemTotal: 100 kB\nMemAvailable: 4 kB\n",
        )?;
        let fallback = health(&root);
        assert_eq!(fallback[0].map(|signal| signal.value), Some(1.5));
        assert_eq!(fallback[1].map(|signal| signal.value), Some(4.0));
        assert!(fallback[2].is_none());
        Ok(())
    }

    #[test]
    fn kernel_records_for_self_and_an_owned_child() -> io::Result<()> {
        let mut buf = Vec::new();
        let own = std::process::id();
        let myself = observe(
            Path::new("/proc/self"),
            own,
            Some(own),
            &mut buf,
            None,
            false,
        )?;
        assert_eq!(myself.proc.kind, 7);
        assert_eq!(myself.proc.id.pid, own);
        let mut child = std::process::Command::new("/bin/sleep").arg("5").spawn()?;
        let pid = child.id();
        let path = Path::new("/proc").join(pid.to_string());
        let record = (|| -> io::Result<_> {
            let dir = File::open(&path)?;
            let mut snapshot = observe(&path, pid, Some(own), &mut buf, None, true)?;
            for _ in 0..50 {
                if snapshot.proc.state == 'S' {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
                snapshot = observe(&path, pid, Some(own), &mut buf, None, true)?;
            }
            Ok((snapshot.proc, dir))
        })();
        child.kill()?;
        child.wait()?;
        let (p, pinned) = record?;
        assert_eq!(p.parent, own);
        assert_eq!(p.state, 'S');
        assert_eq!(p.id.pid, pid);
        assert!(read_at(&pinned, c"stat", &mut buf).is_err());
        Ok(())
    }

    #[test]
    fn stale_retention_and_restricted_visibility_are_bounded() -> io::Result<()> {
        let mut c = Collector::new(0.0, 0);
        let clock = Clock::read()?;
        let dt = Some(Duration::from_secs(1));
        let mut events = Events::default();
        let live =
            vec![decode(stat(44, 2, 'S', "sleep").as_bytes()).ok_or(io::ErrorKind::InvalidData)?];
        c.reconcile(
            Scan {
                live,
                ..Scan::default()
            },
            clock,
            None,
            &mut events,
        );
        for _ in 0..4 {
            let missing = HashMap::from([(44, io::ErrorKind::PermissionDenied)]);
            c.reconcile(
                Scan {
                    missing,
                    ..Scan::default()
                },
                clock,
                dt,
                &mut events,
            );
        }
        assert!(c.previous.is_empty());
        assert!(events.items.iter().any(|s| s == "restricted 44:2"));
        assert!(events.items.iter().any(|s| s == "no longer observed 44:2"));
        Ok(())
    }

    #[test]
    fn bounded_churn_at_ten_thousand_tasks() -> io::Result<()> {
        let mut c = Collector::new(1.0, 0);
        let clock = Clock::read()?;
        for start in 1..=4 {
            let live = (1..=10_000)
                .map(|pid| Observation {
                    proc: Proc {
                        id: Id { pid, start },
                        ..Proc::default()
                    },
                    ..Observation::default()
                })
                .collect();
            let mut events = Events::default();
            let rows = c.reconcile(
                Scan {
                    live,
                    ..Scan::default()
                },
                clock,
                Some(Duration::from_secs(1)),
                &mut events,
            );
            assert_eq!(rows.len(), 10_000);
            assert_eq!(c.previous.len(), 10_000);
            assert_eq!(events.finish().len(), EVENT_LIMIT);
        }
        Ok(())
    }
}
