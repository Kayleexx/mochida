use crate::model::Id;
use rustix::fs::{Dir, Mode, OFlags, openat};
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

#[derive(Debug, Hash, Eq, PartialEq)]
struct Client {
    driver: String,
    device: String,
    number: u64,
}

#[derive(Default)]
struct Reading {
    owner: Option<Id>,
    engines: HashMap<String, Engine>,
    /// When this reading was taken. A process is only read once per slice, so
    /// its reading has to survive the intervals that skip it; this is what
    /// keeps that bounded.
    at: Option<Instant>,
}

struct Engine {
    reported: u64,
    peak: u64,
}

type Clients = HashMap<Client, Reading>;

fn parse(text: &str) -> Option<(Client, HashMap<String, Engine>)> {
    let mut driver = None;
    let mut device = "";
    let mut number = None;
    let mut engines = HashMap::new();
    for (key, value) in text.lines().filter_map(|s| s.split_once(':')) {
        let value = value.trim();
        match key {
            "drm-driver" => driver = Some(value),
            "drm-pdev" => device = value,
            "drm-client-id" => number = value.parse().ok(),
            _ => {
                if let Some(engine) = key.strip_prefix("drm-engine-")
                    && !engine.starts_with("capacity-")
                    && !engine.is_empty()
                    && let Some(ns) = value.strip_suffix(" ns")
                    && let Ok(time) = ns.trim().parse()
                {
                    engines.insert(
                        engine.to_owned(),
                        Engine {
                            reported: time,
                            peak: time,
                        },
                    );
                }
            }
        }
    }
    if engines.is_empty() {
        return None;
    }
    Some((
        Client {
            driver: driver.filter(|s| !s.is_empty())?.to_owned(),
            device: device.to_owned(),
            number: number?,
        },
        engines,
    ))
}

/// How many processes one interval may list, and how many file descriptors that
/// slice may open in total.
const GPU_SLICE: usize = 96;
const GPU_FDS: usize = 8192;

pub(crate) struct Gpu {
    interval: Duration,
    last: Option<Instant>,
    previous: Clients,
    current: Clients,
    deltas: HashMap<Id, u64>,
    budget: usize,
    /// Processes left in this interval's slice, and where the slice starts.
    /// Listing a process's `fdinfo` costs about eighty microseconds on a busy
    /// desktop, so a slice covers a bounded number of processes and the next
    /// interval starts where this one stopped: every process is still seen,
    /// a few samples later, instead of every process on every sample.
    slots: usize,
    offset: usize,
    seen: usize,
    nodes: usize,
    cursor: usize,
}

impl Gpu {
    pub(crate) fn new(seconds: u64) -> Self {
        Self {
            interval: Duration::from_secs(seconds),
            last: None,
            previous: Clients::new(),
            current: Clients::new(),
            deltas: HashMap::new(),
            budget: 0,
            slots: 0,
            offset: 0,
            seen: 0,
            nodes: 0,
            cursor: 0,
        }
    }

    pub(crate) fn begin(&mut self, now: Instant, reset: bool) -> bool {
        if reset {
            self.previous.clear();
            self.deltas.clear();
            self.last = None;
        }
        if self.interval.is_zero()
            || self
                .last
                .is_some_and(|last| now.duration_since(last) < self.interval)
        {
            return false;
        }
        self.last = Some(now);
        self.current.clear();
        let present = Path::new("/dev/dri").exists();
        self.nodes = self.seen.max(1);
        self.seen = 0;
        self.offset = self.cursor % self.nodes;
        self.cursor = self.cursor.wrapping_add(GPU_SLICE);
        self.slots = if present { GPU_SLICE } else { 0 };
        self.budget = if present { GPU_FDS } else { 0 };
        true
    }

    /// Whether this process is in the slice being read now. Deciding by
    /// process id rather than by call order lets the sampler keep its cheap
    /// path for every other process instead of opening every directory.
    pub(crate) fn wants(&self, id: Id) -> bool {
        if self.slots == 0 {
            return false;
        }
        let slot = (id.pid as usize + self.nodes - self.offset) % self.nodes;
        slot < GPU_SLICE
    }

    pub(crate) fn observe(&mut self, dir: &File, id: Id) {
        let index = self.seen;
        self.seen += 1;
        if self.budget == 0 || self.slots == 0 {
            return;
        }
        // The slice wraps: starting at `offset` and running `GPU_SLICE` places
        // forward covers every process over a few intervals, without the tail or
        // the head of the list ever going unread.
        let position = (index + self.nodes - self.offset) % self.nodes;
        if position >= GPU_SLICE {
            return;
        }
        self.slots -= 1;
        let Ok(fd) = openat(
            dir,
            c"fdinfo",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        ) else {
            return;
        };
        let Ok(entries) = Dir::read_from(&fd) else {
            return;
        };
        let mut text = String::with_capacity(512);
        for entry in entries.take(258).flatten() {
            if self.budget == 0 {
                break;
            }
            if entry.file_name().to_bytes().starts_with(b".") {
                continue;
            }
            self.budget -= 1;
            let Ok(file) = openat(
                &fd,
                entry.file_name(),
                OFlags::RDONLY | OFlags::CLOEXEC,
                Mode::empty(),
            ) else {
                continue;
            };
            text.clear();
            if File::from(file)
                .take(16385)
                .read_to_string(&mut text)
                .is_ok()
                && text.len() <= 16384
            {
                self.record(&text, id);
            }
        }
    }

    fn record(&mut self, text: &str, id: Id) {
        if let Some((client, engines)) = parse(text) {
            let reading = self.current.entry(client).or_insert_with(|| Reading {
                owner: Some(id),
                ..Reading::default()
            });
            reading.at = Some(Instant::now());
            if reading.owner != Some(id) {
                reading.owner = None;
            }
            reading.engines = engines;
        }
    }

    pub(crate) fn finish(&mut self) {
        self.deltas.clear();
        for (key, reading) in &mut self.current {
            let Some(id) = reading.owner else { continue };
            let Some(old) = self.previous.get(key).filter(|r| r.owner == Some(id)) else {
                continue;
            };
            for (engine, time) in &mut reading.engines {
                let Some(previous) = old.engines.get(engine) else {
                    continue;
                };
                time.peak = time.reported.max(previous.peak);
                if time.reported >= previous.peak || time.reported == previous.reported {
                    let delta = time.peak - previous.peak;
                    let sum = self.deltas.entry(id).or_default();
                    *sum = sum.saturating_add(delta);
                }
            }
        }
        // Keep every reading seen recently, not just the last window: a slice
        // reads a process once every few intervals, so swapping would leave
        // most processes without a previous value and therefore without a
        // delta. Readings older than a minute are dropped to stay bounded.
        for (key, reading) in self.current.drain() {
            self.previous.insert(key, reading);
        }
        self.previous
            .retain(|_, r| r.at.is_none_or(|at| at.elapsed() < Duration::from_secs(60)));
    }

    pub(crate) fn delta(&self, id: Id) -> Option<u64> {
        self.deltas.get(&id).copied()
    }

    pub(crate) fn retain_visible(&mut self, visible: impl Fn(Id) -> bool) {
        self.deltas.retain(|id, _| visible(*id));
        self.previous.retain(|_, r| r.owner.is_some_and(&visible));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(card: u32, n: u64) -> String {
        format!(
            "drm-driver:\ti915\ndrm-client-id:\t9\ndrm-pdev: 0000:0{card}:00.0\ndrm-engine-render:\t{n} ns\ndrm-engine-capacity-render: 2\ndrm-engine-copy: 1 ms\n"
        )
    }

    #[test]
    fn temporary_counter_dip_does_not_count_the_same_work_twice() {
        let mut gpu = Gpu::new(1);
        let id = Id { pid: 12, start: 10 };
        for (reading, expected) in [(30, None), (20, None), (25, None), (33, Some(3))] {
            gpu.record(&info(1, reading), id);
            gpu.finish();
            assert_eq!(gpu.delta(id), expected);
        }
    }

    #[test]
    fn deduplicates_clients_per_device_and_rejects_resets() {
        let mut gpu = Gpu::new(1);
        let a = Id { pid: 12, start: 10 };
        for (n, delta) in [(10, None), (20, Some(20)), (8, None), (8, Some(0))] {
            for card in [1, 1, 2] {
                gpu.record(&info(card, n), a);
            }
            gpu.finish();
            assert_eq!(gpu.delta(a), delta);
        }
        let b = Id { start: 99, ..a };
        gpu.record(&info(1, 20), b);
        gpu.finish();
        assert_eq!(gpu.delta(b), None);
        gpu.record(&info(1, 30), b);
        gpu.record(&info(1, 31), a);
        gpu.finish();
        assert_eq!(gpu.delta(b), None);
        assert_eq!(gpu.delta(a), None);
    }

    #[test]
    fn unsupported_and_disabled() {
        assert!(parse("drm-engine-copy: 1 ns").is_none());
        assert!(parse("drm-driver: xe\ndrm-client-id: 5\ndrm-memory-vram: 2048 KiB").is_none());
        assert!(!Gpu::new(0).begin(Instant::now(), false));
    }

    #[test]
    fn multi_engine_samples_obey_the_independent_interval() {
        let sample = |n: u64| {
            format!(
                "drm-driver: amdgpu\ndrm-client-id: 1\ndrm-engine-gfx: {n} ns\ndrm-engine-compute: {n} ns\ndrm-engine-dma: 5 ns\n"
            )
        };
        let mut gpu = Gpu::new(5);
        let id = Id { pid: 12, start: 10 };
        let start = Instant::now();
        assert!(gpu.begin(start, false));
        gpu.record(&sample(5), id);
        gpu.finish();
        assert!(!gpu.begin(start + Duration::from_secs(4), false));
        assert!(gpu.begin(start + Duration::from_secs(5), false));
        gpu.record(&sample(11), id);
        gpu.finish();
        assert_eq!(gpu.delta(id), Some(12));
        gpu.retain_visible(|_| false);
        assert_eq!(gpu.delta(id), None);
        assert!(gpu.begin(start + Duration::from_secs(10), false));
        gpu.record(&sample(20), id);
        gpu.finish();
        assert_eq!(gpu.delta(id), None);
        assert!(gpu.begin(start + Duration::from_secs(11), true));
    }
}
