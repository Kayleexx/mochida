use crate::model::{Id, Proc, Sample};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const MIB: u64 = 1024 * 1024;
const LIMIT: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Alert {
    pub time: u64,
    pub id: Option<Id>,
    pub title: String,
    pub detail: String,
}

impl Alert {
    pub fn sanitize(&mut self) {
        self.title = crate::activity::clean(&self.title.replace("I/O", "IO"), 64);
        self.detail = crate::activity::clean(&self.detail.replace("MiB/s", "MiB per second"), 256);
    }
    pub fn line(&self) -> String {
        format!("{}: {}", self.title, self.detail)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    pub families: Vec<String>,
    pub lifetimes: Vec<(String, Id)>,
    pub pressure: bool,
    pub notify: bool,
    pub cpu_percent: u32,
    pub rss_mib: u64,
    pub growth_mib: u64,
    pub io_mib: u64,
    pub cpu_psi: f32,
    pub mem_psi: f32,
    pub io_psi: f32,
    pub samples: u8,
    pub cooldown_secs: u64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            families: Vec::new(),
            lifetimes: Vec::new(),
            pressure: false,
            notify: false,
            cpu_percent: 90,
            rss_mib: 1024,
            growth_mib: 128,
            io_mib: 32,
            cpu_psi: 15.0,
            mem_psi: 2.0,
            io_psi: 5.0,
            samples: 4,
            cooldown_secs: 60,
        }
    }
}

impl Rules {
    pub fn validate(&self) -> bool {
        let valid =
            |s: &str| s.len() <= 256 && !s.trim().is_empty() && !s.chars().any(char::is_control);
        self.families.len() <= LIMIT
            && self.lifetimes.len() <= LIMIT
            && self.families.iter().all(|key| valid(key))
            && self
                .lifetimes
                .iter()
                .all(|(boot, id)| valid(boot) && id.pid > 0)
            && self.families.iter().collect::<HashSet<_>>().len() == self.families.len()
            && self.lifetimes.iter().collect::<HashSet<_>>().len() == self.lifetimes.len()
            && (1..=1_000_000).contains(&self.cpu_percent)
            && [self.rss_mib, self.growth_mib, self.io_mib]
                .into_iter()
                .all(|n| (1..=1_048_576_000).contains(&n))
            && [self.cpu_psi, self.mem_psi, self.io_psi]
                .into_iter()
                .all(|n| (0.01..=100.0).contains(&n))
            && (3..=60).contains(&self.samples)
            && (10..=86_400).contains(&self.cooldown_secs)
    }
}

#[derive(Default)]
struct Gate {
    count: u8,
    active: bool,
    last: Option<u64>,
}

impl Gate {
    fn check(
        &mut self,
        value: Option<f64>,
        floor: f64,
        count: u8,
        now: u64,
        rules: &Rules,
    ) -> bool {
        self.count = if value.is_some_and(|v| v >= floor) {
            self.count.saturating_add(1)
        } else {
            0
        };
        if value.is_some_and(|v| v < floor * 0.8) {
            self.active = false;
        }
        if self.active
            || self.count < count
            || self
                .last
                .is_some_and(|last| now.saturating_sub(last) < rules.cooldown_secs)
        {
            return false;
        }
        self.active = true;
        self.last = Some(now);
        true
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Target<'a> {
    Family(&'a str),
    Lifetime(Id),
}

#[derive(Default)]
struct Totals<'a> {
    label: Option<&'a str>,
    cpu: f64,
    io: u64,
    rss: u64,
    missing_cpu: bool,
    missing_io: bool,
    partial: bool,
}

impl<'a> Totals<'a> {
    fn add(&mut self, p: &'a Proc, label: &'a str) {
        if p.stale {
            self.partial = true;
            return;
        }
        self.label.get_or_insert(label);
        self.rss = self.rss.saturating_add(p.rss);
        if let Some(cpu) = p.cpu.filter(|v| v.is_finite() && *v >= 0.0) {
            self.cpu += f64::from(cpu);
        } else {
            self.missing_cpu = true;
        }
        if let Some(io) = p.io {
            self.io = self.io.saturating_add(io);
        } else {
            self.missing_io = true;
        }
    }
}

#[derive(Default)]
struct Track {
    label: Option<String>,
    lost_at: Option<u64>,
    cpu: Gate,
    rss: Gate,
    io: Gate,
    growth: Gate,
    window: VecDeque<u64>,
}

fn safe_label(label: &str) -> String {
    if label.contains(['/', '\\']) {
        return "[redacted]".into();
    }
    label
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(48)
        .collect()
}

impl Track {
    fn interrupt(&mut self, rearm: bool) {
        self.window.clear();
        for gate in [&mut self.cpu, &mut self.rss, &mut self.io, &mut self.growth] {
            gate.count = 0;
            if rearm {
                gate.active = false;
            }
        }
    }

    fn observe(
        &mut self,
        target: Target<'_>,
        totals: &Totals<'_>,
        now: u64,
        rules: &Rules,
        alerts: &mut Vec<Alert>,
    ) {
        let id = match target {
            Target::Lifetime(id) => Some(id),
            Target::Family(_) => None,
        };
        let mut emit = |title: &str, detail: String| {
            alerts.push(Alert {
                time: now,
                id,
                title: title.into(),
                detail,
            });
        };
        let Some(name) = totals.label else {
            self.interrupt(!totals.partial);
            if !totals.partial
                && let Some(label) = self.label.take()
                && self
                    .lost_at
                    .is_none_or(|t| now.saturating_sub(t) >= rules.cooldown_secs)
            {
                self.lost_at = Some(now);
                emit(
                    "No longer observed",
                    format!("{label} absent from this scan; not proof of exit."),
                );
            }
            return;
        };
        let name = safe_label(name);
        let label = self.label.insert(match id {
            Some(id) => format!("{name} PID {}", id.pid),
            None => format!("{name} family"),
        });
        let n = rules.samples;
        let cpu = f64::from(rules.cpu_percent);
        let io = (rules.io_mib * MIB) as f64;
        let rss = (rules.rss_mib * MIB) as f64;
        let reading = |value, floor, missing: bool| {
            (value >= floor || !(totals.partial || missing)).then_some(value)
        };
        let known_cpu = reading(totals.cpu, cpu, totals.missing_cpu);
        let known_io = reading(totals.io as f64, io, totals.missing_io);
        if self.cpu.check(known_cpu, cpu, n, now, rules) {
            emit(
                "High CPU",
                format!(
                    "{label}: >= {cpu}% of one core for {n} scans, now at least {:.1}%.",
                    totals.cpu
                ),
            );
        }
        if self.io.check(known_io, io, n, now, rules) {
            emit(
                "High storage I/O",
                format!(
                    "{label}: >= {} MiB/s for {n} scans, now at least {} MiB/s.",
                    rules.io_mib,
                    totals.io / MIB
                ),
            );
        }
        let known_rss = reading(totals.rss as f64, rss, false);
        if self.rss.check(known_rss, rss, n, now, rules) {
            emit(
                "High RSS",
                format!(
                    "{label}: >= {} MiB for {n} scans, now at least {} MiB.",
                    rules.rss_mib,
                    totals.rss / MIB
                ),
            );
        }
        if totals.partial {
            self.window.clear();
            return;
        }
        if self.window.len() >= usize::from(n) {
            self.window.pop_front();
        }
        self.window.push_back(totals.rss);
        if self.window.len() == usize::from(n)
            && let Some(first) = self.window.front()
        {
            let increases = self
                .window
                .iter()
                .zip(self.window.iter().skip(1))
                .filter(|(a, b)| a < b)
                .count();
            let delta = if self.window.iter().is_sorted() && increases >= usize::from(n).div_ceil(2)
            {
                totals.rss.saturating_sub(*first)
            } else {
                0
            };
            if self.growth.check(
                Some(delta as f64),
                (rules.growth_mib * MIB) as f64,
                1,
                now,
                rules,
            ) {
                emit(
                    "RSS growth",
                    format!(
                        "{label}: +{} MiB over {n} scans; not proof of a leak.",
                        delta / MIB
                    ),
                );
            }
        }
    }
}

#[derive(Default)]
pub struct Engine {
    boot: String,
    time: Option<u64>,
    rules: Rules,
    tracks: Vec<Track>,
    pressure: [Gate; 3],
}

impl Engine {
    pub fn evaluate(&mut self, s: &Sample, rules: &Rules) -> Vec<Alert> {
        if !rules.pressure && rules.families.is_empty() && rules.lifetimes.is_empty() {
            if self.time.is_some() {
                *self = Self::default();
            }
            return Vec::new();
        }
        self.rules.notify = rules.notify;
        if &self.rules != rules || self.boot != s.boot || self.time.is_some_and(|t| s.time < t) {
            if !rules.validate() {
                *self = Self::default();
                return Vec::new();
            }
            *self = Self {
                boot: s.boot.clone(),
                rules: rules.clone(),
                ..Self::default()
            };
        } else if s.has_gap() || self.time.is_some_and(|t| s.time.saturating_sub(t) > 30) {
            for track in &mut self.tracks {
                track.interrupt(true);
                track.label = None;
            }
            for gate in &mut self.pressure {
                gate.count = 0;
                gate.active = false;
            }
        }
        if s.enumeration_incomplete || (s.identity_incomplete && s.procs.is_empty()) {
            for track in &mut self.tracks {
                track.interrupt(false);
                track.label = None;
            }
            for gate in &mut self.pressure {
                gate.count = 0;
            }
            self.time = Some(s.time);
            return Vec::new();
        }
        if self.time == Some(s.time) {
            return Vec::new();
        }
        self.time = Some(s.time);
        let mut alerts = Vec::new();
        if rules.pressure {
            let sources = [
                ("CPU", s.system.cpu_psi, rules.cpu_psi),
                ("Memory", s.system.mem_psi, rules.mem_psi),
                ("I/O", s.system.io_psi, rules.io_psi),
            ];
            for (gate, (resource, value, floor)) in self.pressure.iter_mut().zip(sources) {
                let value = value.filter(|v| (0.0..=100.0).contains(v)).map(f64::from);
                if gate.check(value, floor.into(), rules.samples, s.time, rules)
                    && let Some(value) = value
                {
                    alerts.push(Alert {
                        time: s.time,
                        id: None,
                        title: format!("{resource} pressure"),
                        detail: format!(
                            "PSI some avg10 >= {floor}% for {} scans, now {value:.2}%.",
                            rules.samples
                        ),
                    });
                }
            }
        }
        let targets = rules.families.iter().map(|key| Target::Family(key)).chain(
            rules
                .lifetimes
                .iter()
                .filter(|(boot, _)| *boot == s.boot)
                .map(|(_, id)| Target::Lifetime(*id)),
        );
        let mut totals: HashMap<_, _> = targets.clone().map(|t| (t, Totals::default())).collect();
        if !totals.is_empty() {
            for p in &s.procs {
                if let Some(t) = totals.get_mut(&Target::Lifetime(p.id)) {
                    t.add(p, &p.name);
                }
                if let Some(app) = &p.app
                    && let Some(t) = totals.get_mut(&Target::Family(&app.key))
                {
                    t.add(p, p.display_name());
                }
            }
            self.tracks.resize_with(totals.len(), Track::default);
            for (target, track) in targets.zip(&mut self.tracks) {
                if let Some(t) = totals.get_mut(&target) {
                    t.partial |= match target {
                        Target::Family(key) => s.family_uncertain(key),
                        Target::Lifetime(id) => s.unreadable_pids.binary_search(&id.pid).is_ok(),
                    };
                    track.observe(target, t, s.time, rules, &mut alerts);
                }
            }
        }
        if alerts.len() > LIMIT {
            let omitted = alerts.len() - (LIMIT - 1);
            alerts.truncate(LIMIT - 1);
            alerts.push(Alert {
                time: s.time,
                id: None,
                title: "More watch alerts".into(),
                detail: format!("{omitted} alerts omitted this scan."),
            });
        }
        alerts
    }
}

#[derive(Default)]
pub struct Notifier {
    last: Option<Instant>,
}

impl Notifier {
    pub fn send(&mut self, alerts: &[Alert]) -> Result<(), String> {
        if alerts.is_empty()
            || self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
        {
            return Ok(());
        }
        self.last = Some(Instant::now());
        let mut command = Command::new("/usr/bin/notify-send");
        command.args([
            "--app-name=mochida",
            "--expire-time=5000",
            "mochida watch",
            "New alerts. Open mochida for details.",
        ]);
        run(&mut command, Duration::from_millis(500))
    }
}

fn run(command: &mut Command, timeout: Duration) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Desktop notifications unavailable: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("Desktop notification failed".into()),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Desktop notification timed out or was interrupted".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::AppId;

    fn process(pid: u32) -> Proc {
        Proc {
            id: Id { pid, start: 12 },
            name: "brush".into(),
            app: Some(AppId {
                key: "art".into(),
                label: "Painter".into(),
                ..AppId::default()
            }),
            cpu: Some(50.0),
            rss: 512 * MIB,
            io: Some(16 * MIB),
            ..Proc::default()
        }
    }

    fn family() -> Rules {
        Rules {
            families: vec!["art".into()],
            ..Rules::default()
        }
    }

    fn sample(time: u64) -> Sample {
        Sample {
            time,
            boot: "boot".into(),
            procs: vec![process(17), process(42)],
            ..Sample::default()
        }
    }

    #[test]
    fn cpu_hysteresis_band_documents_when_a_condition_can_repeat() {
        let mut engine = Engine::default();
        let rules = Rules {
            cpu_percent: 90,
            samples: 3,
            cooldown_secs: 10,
            ..family()
        };
        let mut fired = Vec::new();
        for time in 1..=40u64 {
            let mut s = sample(time);
            let cpu = match time {
                1..=4 => 95.,
                // Inside the 80% band: the streak resets but the condition stays armed.
                5..=9 => 85.,
                10..=20 => 95.,
                // Below 80% of the threshold re-arms it.
                21 => 60.,
                22..=40 => 95.,
                _ => 0.,
            };
            s.procs[0].cpu = Some(cpu);
            s.procs[1].cpu = Some(0.);
            if !engine.evaluate(&s, &rules).is_empty() {
                fired.push(time)
            }
        }
        assert_eq!(
            fired,
            vec![3, 24],
            "an alert inside the 80% band stays quiet; clearing it re-arms"
        );
    }

    #[test]
    fn partial_families_can_prove_high_subtotals_but_not_growth_or_recovery() {
        let mut engine = Engine::default();
        let rules = Rules {
            cooldown_secs: 10,
            ..family()
        };
        for time in 1..=24 {
            let mut s = sample(time);
            if time <= 16 {
                s.identity_incomplete = true;
                if time % 2 == 0 {
                    s.procs.pop();
                    s.uncertain_families.push("art".into());
                } else {
                    s.procs[1].stale = true;
                    s.procs[1].cpu = Some(999.);
                    s.procs[1].rss = 9999 * MIB;
                    s.procs[1].io = Some(999 * MIB);
                }
            }
            if matches!(time, 1..=4 | 10..=16) {
                s.procs[0].cpu = Some(150.);
                s.procs[0].io = Some(32 * MIB);
                s.procs[0].rss = (1024 + 100 * time) * MIB;
            }
            if time == 17 {
                s.procs.pop();
            }
            let alerts = engine.evaluate(&s, &rules);
            if matches!(time, 4 | 21) {
                assert_eq!(
                    alerts.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(),
                    ["High CPU", "High storage I/O", "High RSS"]
                );
                if time == 4 {
                    assert!(alerts[0].detail.contains("150.0%"));
                }
            } else {
                assert!(alerts.is_empty(), "scan {time}: {alerts:?}");
            }
        }
    }

    #[test]
    fn missing_family_breaks_growth_but_an_unrelated_failure_does_not() {
        let mut engine = Engine::default();
        let rules = family();
        for time in 0..=6 {
            let mut s = sample(time);
            s.identity_incomplete = true;
            s.uncertain_families
                .push(if time == 2 { "art" } else { "other" }.into());
            s.procs.pop();
            s.procs[0].rss = 60 * time * MIB;
            let alerts = engine.evaluate(&s, &rules);
            if time == 6 {
                assert_eq!(alerts.len(), 1);
                assert_eq!(alerts[0].title, "RSS growth");
            } else {
                assert!(alerts.is_empty());
            }
        }
    }

    #[test]
    fn global_enumeration_failure_breaks_streaks_and_absence_baselines() {
        let mut engine = Engine::default();
        let rules = family();
        for time in 0..=9 {
            let mut s = sample(time);
            s.enumeration_incomplete = matches!(time, 3 | 8);
            if time == 9 {
                s.procs.clear();
            }
            let alerts = engine.evaluate(&s, &rules);
            assert_eq!(alerts.len(), if time == 7 { 3 } else { 0 }, "{time}");
        }
    }

    #[test]
    fn loss_of_one_family_does_not_mask_departure_of_another() {
        let mut engine = Engine::default();
        let rules = family();
        engine.evaluate(&sample(0), &rules);
        let mut s = sample(1);
        s.identity_incomplete = true;
        s.uncertain_families.push("other".into());
        for p in &mut s.procs {
            p.app = None;
            p.stale = true;
            p.id.pid += 500;
        }
        let alerts = engine.evaluate(&s, &rules);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].title, "No longer observed");
    }

    #[test]
    fn partial_identity_cannot_trigger_a_departure() {
        let mut engine = Engine::default();
        let rules = family();
        engine.evaluate(&sample(1), &rules);
        let mut missing = sample(2);
        missing.procs.clear();
        missing.identity_incomplete = true;
        assert!(engine.evaluate(&missing, &rules).is_empty());
        missing.time = 3;
        missing.identity_incomplete = false;
        assert!(engine.evaluate(&missing, &rules).is_empty());
    }
    #[test]
    fn rule_defaults_bounds_and_round_trip() -> crate::config::Result<()> {
        let mut rules: Rules = toml::from_str("")?;
        assert!(!rules.notify && !rules.pressure && rules.validate());
        rules.lifetimes.push(("boot".into(), process(17).id));
        let text = toml::to_string(&rules)?;
        assert_eq!(toml::from_str::<Rules>(&text)?, rules);
        rules.families = vec!["test".into(); 2];
        assert!(!rules.validate());
        rules.families = (0..=LIMIT).map(|n| n.to_string()).collect();
        assert!(!rules.validate());
        rules.families = vec!["\n".into()];
        assert!(!rules.validate());
        rules = family();
        rules.mem_psi = f32::NAN;
        assert!(!rules.validate());
        rules = family();
        rules.samples = 1;
        assert!(!rules.validate());
        rules = family();
        rules.cooldown_secs = 0;
        assert!(!rules.validate());
        rules = family();
        rules.rss_mib = u64::MAX;
        assert!(!rules.validate());
        assert!(Engine::default().evaluate(&sample(0), &rules).is_empty());
        assert!(toml::from_str::<Rules>("unknown = 1").is_err());
        Ok(())
    }

    #[test]
    fn aggregate_family_requires_sustained_values_and_reports_once() {
        let rules = family();
        let mut engine = Engine::default();
        for t in 0..10 {
            let mut s = sample(t);
            s.procs[0].rss += t * 50 * MIB;
            let alerts = engine.evaluate(&s, &rules);
            if t == 3 {
                assert_eq!(
                    alerts.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(),
                    ["High CPU", "High storage I/O", "High RSS", "RSS growth"]
                );
                assert!(
                    alerts
                        .iter()
                        .all(|a| a.id.is_none() && a.detail.contains("Painter family"))
                );
            } else {
                assert!(alerts.is_empty());
            }
        }
        let mut s = sample(10);
        s.procs.pop();
        assert!(engine.evaluate(&s, &rules).is_empty());
        s.time += 1;
        s.procs.clear();
        assert_eq!(engine.evaluate(&s, &rules).len(), 1);
        for t in 12..16 {
            s = sample(t);
            if t % 2 == 0 {
                s.procs.clear();
            }
            assert!(engine.evaluate(&s, &rules).is_empty());
        }
    }

    #[test]
    fn lifetime_follows_start_ticks_not_name_or_pid_and_respects_boot() {
        let id = process(17).id;
        let rules = Rules {
            lifetimes: vec![("boot".into(), id)],
            ..Rules::default()
        };
        let mut engine = Engine::default();
        let mut s = sample(1);
        assert!(engine.evaluate(&s, &rules).is_empty());
        s.procs[0].name = "/private/file".into();
        s.time = 2;
        assert!(engine.evaluate(&s, &rules).is_empty());
        s.procs[0].stale = true;
        s.time = 3;
        assert!(engine.evaluate(&s, &rules).is_empty());
        s.procs[0].id.start += 1;
        s.time = 4;
        let alerts = engine.evaluate(&s, &rules);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].id, Some(id));
        assert_eq!(alerts[0].title, "No longer observed");
        assert!(!alerts[0].detail.contains("private"));
        s = sample(5);
        s.boot = "other".into();
        for t in 5..10 {
            s.time = t;
            s.procs[0].cpu = Some(120.0);
            assert!(engine.evaluate(&s, &rules).is_empty());
        }
    }

    #[test]
    fn gaps_stale_rows_unknown_rates_and_one_off_jumps_break_streaks() {
        let mut engine = Engine::default();
        let rules = family();
        for t in 0..12 {
            let mut s = sample(t);
            s.procs[0].rss = if t < 9 { MIB } else { 200 * MIB };
            s.gap = u64::from(t == 3);
            s.procs[0].stale = t == 6;
            if t == 9 {
                s.procs[0].cpu = None;
                s.procs[1].io = None;
            }
            assert!(engine.evaluate(&s, &rules).is_empty());
            assert!(engine.evaluate(&s, &rules).is_empty());
        }
        let mut s = sample(12);
        s.procs.clear();
        s.gap = 1;
        assert!(engine.evaluate(&s, &rules).is_empty());
    }

    #[test]
    fn pressure_needs_real_psi_hysteresis_and_cooldown() {
        let mut engine = Engine::default();
        let rules = Rules {
            pressure: true,
            samples: 3,
            cooldown_secs: 10,
            ..Rules::default()
        };
        for t in 0..=20 {
            let mut s = sample(t);
            s.system.mem_psi = match t {
                2 => None,
                6 => Some(1.9),
                7 => Some(f32::NAN),
                11 => Some(1.5),
                _ => Some(2.0),
            };
            let alerts = engine.evaluate(&s, &rules);
            if t == 5 || t == 15 {
                assert_eq!(alerts.len(), 1);
                assert_eq!(alerts[0].title, "Memory pressure");
            } else {
                assert!(alerts.is_empty());
            }
        }
    }

    #[test]
    fn gap_preserves_cooldown_and_unknown_pressure_does_not_rearm() {
        let mut engine = Engine::default();
        let mut rules = Rules {
            pressure: true,
            samples: 3,
            cooldown_secs: 10,
            ..Rules::default()
        };
        for t in 0..=32 {
            let mut s = sample(t);
            s.gap = u64::from(t == 4);
            rules.notify = t >= 8;
            s.system.cpu_psi = match t {
                13 => None,
                17 => Some(14.0),
                26 => Some(11.0),
                _ => Some(15.0),
            };
            let alerts = engine.evaluate(&s, &rules);
            assert_eq!(
                alerts.len(),
                usize::from(matches!(t, 2 | 12 | 29)),
                "scan {t}"
            );
        }
    }

    #[test]
    fn missing_rates_are_only_lower_bounds_for_families() {
        let mut engine = Engine::default();
        let rules = family();
        for t in 1..=8 {
            let mut s = sample(t);
            s.procs[0].cpu = None;
            s.procs[0].io = None;
            s.procs[0].rss = 0;
            if t > 4 {
                s.procs[1].cpu = Some(103.0);
                s.procs[1].io = Some(33 * MIB);
            }
            let alerts = engine.evaluate(&s, &rules);
            assert_eq!(alerts.len(), if t == 8 { 2 } else { 0 });
        }
    }

    #[test]
    fn burst_is_bounded_and_identifies_omissions() {
        let mut engine = Engine::default();
        let mut s = sample(0);
        s.procs = (1..=32).map(process).collect();
        let rules = Rules {
            lifetimes: s.procs.iter().map(|p| (s.boot.clone(), p.id)).collect(),
            rss_mib: 512,
            cpu_percent: 50,
            ..Rules::default()
        };
        for t in 0..3 {
            s.time = t;
            assert!(engine.evaluate(&s, &rules).is_empty());
        }
        s.time = 3;
        let alerts = engine.evaluate(&s, &rules);
        assert_eq!(alerts.len(), LIMIT);
        assert_eq!(alerts[0].id, Some(process(1).id));
        assert!(alerts[LIMIT - 1].detail.starts_with("33 alerts omitted"));
    }

    #[test]
    fn notification_failure_timeout_and_throttle_without_a_session() {
        let mut notifier = Notifier::default();
        assert!(notifier.send(&[]).is_ok());
        assert!(notifier.last.is_none());
        let last = Instant::now();
        notifier.last = Some(last);
        let alert = Alert {
            title: "test".into(),
            detail: String::new(),
            time: 0,
            id: None,
        };
        assert!(notifier.send(&[alert]).is_ok());
        assert_eq!(notifier.last, Some(last));
        assert!(
            run(
                &mut Command::new("/nonexistent/mochida-test"),
                Duration::ZERO
            )
            .is_err()
        );
        assert!(run(&mut Command::new("/usr/bin/false"), Duration::from_secs(1)).is_err());
        assert!(run(Command::new("/usr/bin/sleep").arg("5"), Duration::ZERO).is_err());
    }
}
