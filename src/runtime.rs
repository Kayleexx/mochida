use crate::{
    config::*,
    history::{Entry, Store},
    model::*,
    packs::{self, Pack},
    telemetry::Collector,
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub enum Job {
    Copy(String),
    Resume,
    Save(Box<Config>),
    Welcome,
    Dismiss,
    Summary,
    Notify(Vec<crate::watch::Alert>),
    Record(Arc<Sample>, u64),
    Dex,
    Star(String),
    Journal,
    Awards,
    Timeline,
    Frame(i64),
    Recent,
    Trail(Id, String, i64),
    Packs,
    Activate(Option<String>),
}
pub enum Reply {
    Welcome,
    Message(String),
    Summary(Vec<(i64, String)>),
    Dex(Vec<Entry>),
    Journal(Vec<(i64, String)>),
    Awards(Vec<String>),
    Timeline(Vec<(i64, u64, bool)>),
    Frame(i64, Arc<Sample>),
    Recent(Vec<Sample>),
    Trail(Id, i64, Vec<Option<f32>>),
    Packs(Vec<Pack>, Option<String>),
    Error(String),
}
#[derive(Default)]
pub struct Metrics {
    pub bytes: AtomicU64,
    pub queued: AtomicU64,
    pub lost: AtomicU64,
    pub skipped: AtomicU64,
    pub paused: AtomicBool,
    pub period: AtomicU64,
    stop: AtomicBool,
}
type Reading = std::result::Result<Arc<Sample>, String>;
#[derive(Default)]
struct Mailbox {
    error: Option<String>,
    sample: Option<Arc<Sample>>,
}
impl Mailbox {
    fn publish(&mut self, reading: Reading, m: &Metrics) {
        let replaced = match reading {
            Ok(s) => u64::from(self.sample.replace(s).is_some()),
            Err(e) => {
                u64::from(self.sample.take().is_some()) + u64::from(self.error.replace(e).is_some())
            }
        };
        if replaced != 0 {
            m.skipped.fetch_add(replaced, Relaxed);
        }
    }
    fn take(&mut self) -> Option<Reading> {
        self.error
            .take()
            .map(Err)
            .or_else(|| self.sample.take().map(Ok))
    }
}
type Latest = Arc<Mutex<Mailbox>>;
pub struct Workers {
    rules: Arc<Mutex<Option<crate::watch::Rules>>>,
    pub stats: Arc<Metrics>,
    latest: Latest,
    pub replies: Receiver<Reply>,
    tx: Option<SyncSender<Job>>,
    workers: Vec<JoinHandle<()>>,
}
fn submit(tx: &SyncSender<Job>, job: Job, m: &Metrics) -> bool {
    m.queued.fetch_add(1, Relaxed);
    if tx.try_send(job).is_err() {
        m.queued.fetch_sub(1, Relaxed);
        false
    } else {
        true
    }
}
fn recent(db: &mut Store) -> Result<Vec<Sample>> {
    let mut rows = 5000;
    let mut frames = Vec::new();
    for key in db.recent_keys()? {
        let sample = db.load(key)?;
        if sample.procs.len() > rows {
            break;
        }
        rows -= sample.procs.len();
        frames.push(sample);
    }
    frames.reverse();
    Ok(frames)
}
fn trail(db: &mut Store, id: Id, boot: &str, end: i64) -> Result<Vec<Option<f32>>> {
    if end <= 0 {
        return Err("Invalid frame key".into());
    }
    let mut values = Vec::new();
    for key in (1..=end).rev().take(20) {
        let sample = match db.load(key) {
            Ok(sample) => sample,
            Err(e)
                if key != end
                    && matches!(
                        e.downcast_ref::<rusqlite::Error>(),
                        Some(rusqlite::Error::QueryReturnedNoRows)
                    ) =>
            {
                break;
            }
            Err(e) => return Err(e),
        };
        if boot.is_empty() || sample.boot != boot {
            break;
        }
        values.push(
            sample
                .procs
                .iter()
                .find(|p| p.id == id && !p.stale)
                .and_then(|p| p.cpu),
        );
        if sample.has_gap() {
            break;
        }
    }
    values.reverse();
    Ok(values)
}
fn handle(
    store: &mut Option<Store>,
    dir: &std::path::Path,
    job: Job,
    m: &Metrics,
) -> Result<Option<Reply>> {
    if matches!(job, Job::Packs | Job::Activate(_)) {
        if let Job::Activate(id) = job {
            packs::activate(dir, id.as_deref())?
        }
        return Ok(Some(Reply::Packs(packs::list(dir)?, packs::active(dir)?)));
    }
    let db = store.as_mut().ok_or("History disabled or unavailable")?;
    Ok(Some(match job {
        Job::Record(s, n) => {
            db.record(&s, n)?;
            m.bytes.store(db.bytes(), Relaxed);
            return Ok(None);
        }
        Job::Star(name) => {
            db.favorite(&name)?;
            Reply::Dex(db.dex()?)
        }
        Job::Dex => Reply::Dex(db.dex()?),
        Job::Journal => Reply::Journal(db.local_journal()?),
        Job::Summary => Reply::Summary(db.summary()?),
        Job::Awards => Reply::Awards(db.achievements()?),
        Job::Timeline => Reply::Timeline(db.replay_timeline()?),
        Job::Frame(key) => Reply::Frame(key, Arc::new(db.load(key)?)),
        Job::Recent => Reply::Recent(recent(db)?),
        Job::Trail(id, boot, key) => Reply::Trail(id, key, trail(db, id, &boot, key)?),
        _ => return Err("unexpected storage operation".into()),
    }))
}
const RESTARTS: u8 = 3;

#[derive(Default)]
struct Archive {
    clipboard: Option<Clipboard>,
    revision: Option<u64>,
    notifier: crate::watch::Notifier,
    store: Option<Store>,
    carry: u64,
    crashes: u8,
}

struct Clipboard(std::process::Child);
impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Clipboard {
    fn publish(text: &str) -> std::io::Result<Self> {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let mut command = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            let mut c = Command::new("/usr/bin/wl-copy");
            c.arg("--foreground");
            c
        } else {
            let mut c = Command::new("/usr/bin/xclip");
            c.args(["-selection", "clipboard", "-quiet", "-in"]);
            c
        };
        let mut owner = Self(
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?,
        );
        owner
            .0
            .stdin
            .take()
            .ok_or(std::io::ErrorKind::BrokenPipe)?
            .write_all(text.as_bytes())?;
        thread::sleep(Duration::from_millis(20));
        if owner.0.try_wait()?.is_some() {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        Ok(owner)
    }
}
impl Archive {
    fn process(
        &mut self,
        dir: &std::path::Path,
        cfg: &Config,
        job: Job,
        m: &Metrics,
    ) -> Option<Reply> {
        let guide = dir.join("guide-seen");
        match job {
            Job::Copy(text) => {
                let message = match Clipboard::publish(&text) {
                    Ok(owner) => {
                        self.clipboard = Some(owner);
                        "Copied to clipboard."
                    }
                    Err(_) => "Clipboard unavailable. Check xclip or wl-copy.",
                };
                return Some(Reply::Message(message.into()));
            }
            Job::Resume => {
                self.store = None;
                m.paused.store(false, Relaxed);
                return None;
            }
            Job::Welcome => {
                return (!guide.exists() && !dir.join("history.sqlite3").exists())
                    .then_some(Reply::Welcome);
            }
            Job::Dismiss => {
                let saved = private(dir).and_then(|()| std::fs::File::create_new(&guide));
                return match saved {
                    Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                        Some(Reply::Message(e.to_string()))
                    }
                    _ => None,
                };
            }
            Job::Save(mut config) => {
                config.session.revision = self.revision.or(config.session.revision);
                let saved = xdg("XDG_CONFIG_HOME", ".config")
                    .and_then(|d| config.save(&d.join("config.toml")));
                return Some(Reply::Message(match saved {
                    Ok(revision) => {
                        self.revision = Some(revision);
                        "Preferences saved".into()
                    }
                    Err(e) => format!("Not saved: {e}"),
                }));
            }
            Job::Notify(ref alerts) => return self.notifier.send(alerts).err().map(Reply::Message),
            _ => (),
        }
        self.run(job, m, |store, job| {
            if store.is_none() && cfg.history && !matches!(job, Job::Packs | Job::Activate(_)) {
                private(dir)?;
                *store = Some(Store::open(dir, cfg.days, cfg.mib)?);
            }
            handle(store, &dir.join("packs"), job, m)
        })
    }
    fn run(
        &mut self,
        mut job: Job,
        m: &Metrics,
        operation: impl FnOnce(&mut Option<Store>, Job) -> Result<Option<Reply>>,
    ) -> Option<Reply> {
        let writing = if let Job::Record(_, n) = &mut job {
            *n = n.saturating_add(self.carry);
            self.carry = n.saturating_add(1);
            true
        } else {
            false
        };
        let result = catch_unwind(AssertUnwindSafe(|| operation(&mut self.store, job)));
        let error = match result {
            Ok(Ok(reply)) => {
                if writing {
                    self.carry = 0;
                }
                return reply;
            }
            Ok(Err(e)) => {
                if writing {
                    m.paused.store(true, Relaxed);
                }
                e.to_string()
            }
            Err(_) => {
                self.store = None;
                self.crashes += 1;
                if self.crashes > RESTARTS {
                    "Archive worker stopped after repeated crashes".into()
                } else {
                    "Archive operation interrupted; connection reset".into()
                }
            }
        };
        if writing {
            m.lost.fetch_add(1, Relaxed);
        }
        Some(Reply::Error(error))
    }
}

#[derive(Default)]
struct Sampler {
    collector: Option<Collector>,
    crashes: u8,
    failures: u32,
    gaps: u64,
}
impl Sampler {
    fn observe(&mut self, cfg: &Config) -> Reading {
        self.scan(|collector| {
            collector
                .get_or_insert_with(|| Collector::new(cfg.sensitivity, cfg.gpu_interval))
                .sample()
        })
    }
    fn scan(
        &mut self,
        sample: impl FnOnce(&mut Option<Collector>) -> std::io::Result<Sample>,
    ) -> Reading {
        let result = match catch_unwind(AssertUnwindSafe(|| sample(&mut self.collector))) {
            Ok(result) => result.map_err(|e| e.to_string()),
            Err(_) => {
                self.collector = None;
                self.crashes += 1;
                Err(if self.crashes > RESTARTS {
                    "Collector stopped after repeated crashes"
                } else {
                    "Collector interrupted; restarting"
                }
                .into())
            }
        };
        match result {
            Ok(mut s) => {
                if self.failures > 0 && !s.has_gap() {
                    s.events.push("observation gap".into());
                    s.activity
                        .push(Activity::new(s.time, None, Evidence::Discontinuity));
                }
                self.failures = 0;
                Ok(Arc::new(s))
            }
            Err(e) => {
                self.failures = (self.failures + 1).min(5);
                Err(e)
            }
        }
    }
    fn period(&self, base: u64) -> Duration {
        Duration::from_secs(base.saturating_mul(1 << self.failures).min(30))
    }
    fn record(&mut self, reading: &Reading, tx: &SyncSender<Job>, m: &Metrics) {
        if let Ok(s) = reading
            && !m.paused.load(Relaxed)
            && submit(tx, Job::Record(s.clone(), self.gaps), m)
        {
            self.gaps = 0;
        } else {
            self.gaps = self.gaps.saturating_add(1);
            m.lost.fetch_add(1, Relaxed);
        }
    }
}
impl Workers {
    pub fn new(cfg: &Config, dir: PathBuf) -> Result<Self> {
        let (tx, jobs) = mpsc::sync_channel(6);
        let (responses, replies) = mpsc::sync_channel(8);
        let stats = Arc::new(Metrics::default());
        stats.period.store(cfg.period(false), Relaxed);
        submit(&tx, Job::Welcome, &stats);
        let latest: Latest = Arc::default();
        let rules: Arc<Mutex<Option<crate::watch::Rules>>> = Arc::default();
        let m = stats.clone();
        let c = cfg.clone();
        let db = thread::Builder::new()
            .name("archive".into())
            .spawn(move || {
                let mut archive = Archive::default();
                for job in jobs {
                    m.queued.fetch_sub(1, Relaxed);
                    if let Some(response) = archive.process(&dir, &c, job, &m)
                        && responses.send(response).is_err()
                    {
                        break;
                    }
                    if archive.crashes > RESTARTS {
                        m.paused.store(true, Relaxed);
                        break;
                    }
                }
            })?;
        let m = stats.clone();
        let out = latest.clone();
        let send = tx.clone();
        let changes = rules.clone();
        let c = cfg.clone();
        let sampler = thread::Builder::new()
            .name("procfs".into())
            .spawn(move || {
                let mut sampler = Sampler::default();
                let mut watches = crate::watch::Engine::default();
                let mut current = c.watch.clone();
                let mut seen = 0u64;
                while !m.stop.load(Relaxed) {
                    let now = Instant::now();
                    let mut result = sampler.observe(&c);
                    let observed = now.elapsed().as_micros();
                    if let Ok(mut slot) = changes.try_lock()
                        && let Some(new) = slot.take()
                    {
                        current = new
                    }
                    if let Ok(sample) = &mut result {
                        let s = Arc::make_mut(sample);
                        s.watches = watches.evaluate(s, &current);
                        if current.notify && !s.watches.is_empty() {
                            submit(&send, Job::Notify(s.watches.clone()), &m);
                        }
                    }
                    if c.history {
                        sampler.record(&result, &send, &m);
                    }
                    if let Ok(mut slot) = out.lock() {
                        slot.publish(result, &m);
                    }
                    seen += 1;
                    if std::env::var_os("MOCHIDA_TIMING").is_some() && seen.is_multiple_of(10) {
                        eprintln!(
                            "loop: observe {} us, rest of the tick {} us, period {} s",
                            observed,
                            now.elapsed().as_micros().saturating_sub(observed),
                            sampler.period(m.period.load(Relaxed)).as_secs()
                        );
                    }
                    if sampler.crashes > RESTARTS {
                        break;
                    }
                    let delay = sampler
                        .period(m.period.load(Relaxed))
                        .saturating_sub(now.elapsed());
                    thread::park_timeout(delay.max(Duration::from_millis(100)));
                }
            })?;
        let runtime = Self {
            rules,
            stats,
            latest,
            replies,
            tx: Some(tx),
            workers: vec![sampler, db],
        };
        runtime.ask(Job::Packs);
        Ok(runtime)
    }
    pub fn update_rules(&self, rules: crate::watch::Rules) -> bool {
        if let Ok(mut slot) = self.rules.try_lock() {
            *slot = Some(rules);
            true
        } else {
            false
        }
    }
    pub fn ask(&self, job: Job) -> bool {
        self.tx
            .as_ref()
            .is_some_and(|tx| submit(tx, job, &self.stats))
    }
    pub fn take(&self) -> Option<std::result::Result<Arc<Sample>, String>> {
        self.latest.try_lock().ok()?.take()
    }
    pub fn failed(&self) -> bool {
        self.workers.iter().any(JoinHandle::is_finished)
    }
}
impl Drop for Workers {
    fn drop(&mut self) {
        self.stats.stop.store(true, Relaxed);
        self.tx.take();
        let end = Instant::now() + Duration::from_secs(2);
        for w in self.workers.drain(..) {
            w.thread().unpark();
            while !w.is_finished() && Instant::now() < end {
                while self.replies.try_recv().is_ok() {}
                thread::sleep(Duration::from_millis(5))
            }
            if w.is_finished() {
                if w.join().is_err() {
                    eprintln!("worker failed")
                }
            } else {
                eprintln!("worker shutdown deadline exceeded")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation(time: u64) -> Sample {
        Sample {
            time,
            boot: "current".into(),
            procs: vec![Proc {
                id: Id {
                    pid: 42,
                    start: 101,
                },
                name: "worker".into(),
                cpu: Some(time as f32),
                ..Proc::default()
            }],
            ..Sample::default()
        }
    }

    #[test]
    fn backoff_preserves_collector_and_recovery_cannot_hide_failure() -> Result<()> {
        let mut sampler = Sampler {
            collector: Some(Collector::new(0., 0)),
            ..Sampler::default()
        };
        let mut mailbox = Mailbox::default();
        let m = Metrics::default();
        for seconds in [2, 4, 8, 16, 30, 30] {
            let reading = sampler.scan(|_| Err(std::io::Error::other("offline")));
            mailbox.publish(reading, &m);
            assert!(sampler.collector.is_some());
            assert_eq!(sampler.period(1).as_secs(), seconds);
        }
        mailbox.publish(sampler.scan(|_| Ok(observation(9))), &m);
        assert!(matches!(mailbox.take(), Some(Err(e)) if e == "offline"));
        let recovered = mailbox.take().ok_or("missing recovery")??;
        assert!(recovered.has_gap());
        assert_eq!(recovered.time, 9);
        assert_eq!(sampler.period(3).as_secs(), 3);
        assert!(mailbox.take().is_none());
        Ok(())
    }

    #[test]
    fn collector_unwind_discards_only_damaged_state_and_limits_restarts() {
        let mut sampler = Sampler {
            gaps: 7,
            ..Sampler::default()
        };
        for attempt in 0..=RESTARTS {
            let result = sampler.scan(|collector| {
                *collector = Some(Collector::new(0., 0));
                std::panic::resume_unwind(Box::new("injected collector failure"))
            });
            assert!(result.is_err());
            assert!(sampler.collector.is_none());
            assert_eq!(sampler.gaps, 7);
            assert_eq!(sampler.crashes > RESTARTS, attempt == RESTARTS);
            if attempt < RESTARTS {
                assert!(sampler.scan(|_| Ok(observation(1))).is_ok());
            }
        }
    }

    #[test]
    fn resume_between_scans_starts_a_new_run() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = Config::default();
        let m = Metrics::default();
        let mut archive = Archive::default();
        let record = |time| Job::Record(Arc::new(observation(time)), 0);
        assert!(archive.process(dir.path(), &cfg, record(1), &m).is_none());
        m.paused.store(true, Relaxed);
        archive.process(dir.path(), &cfg, Job::Resume, &m);
        assert!(!m.paused.load(Relaxed));
        assert!(archive.process(dir.path(), &cfg, record(2), &m).is_none());
        let db = archive.store.as_mut().ok_or("missing store")?;
        assert!(db.load(2)?.has_gap());
        assert!(db.summary()?[0].1.contains("0s covered, gaps: 1"));
        Ok(())
    }
    #[test]
    fn archive_reopens_after_unwind_without_replaying_interrupted_job() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = Config::default();
        let m = Metrics::default();
        let mut archive = Archive::default();
        let record = |time| Job::Record(Arc::new(observation(time)), 0);
        assert!(archive.process(dir.path(), &cfg, record(1), &m).is_none());
        let result = archive.run(record(2), &m, |_, _| {
            std::panic::resume_unwind(Box::new("injected archive failure"))
        });
        assert!(matches!(result, Some(Reply::Error(_))));
        assert!(archive.store.is_none());
        assert_eq!(archive.crashes, 1);
        assert_eq!(m.lost.load(Relaxed), 1);
        assert!(!m.paused.load(Relaxed));
        assert!(archive.process(dir.path(), &cfg, record(3), &m).is_none());
        let reply = archive.process(dir.path(), &cfg, Job::Recent, &m);
        let Some(Reply::Recent(frames)) = reply else {
            return Err("missing recent frames".into());
        };
        assert_eq!(frames.len(), 2);
        assert_eq!((frames[0].time, frames[1].time), (1, 3));
        assert!(frames[1].has_gap());
        Ok(())
    }

    #[test]
    fn recent_and_trail_cannot_enable_disabled_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = Config {
            history: false,
            ..Config::default()
        };
        let m = Metrics::default();
        let mut archive = Archive::default();
        for job in [Job::Recent, Job::Trail(Id::default(), "current".into(), 1)] {
            assert!(matches!(
                archive.process(dir.path(), &cfg, job, &m),
                Some(Reply::Error(_))
            ));
        }
        assert!(archive.store.is_none());
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn failed_writes_carry_queue_and_pause_gaps_exactly_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = Config::default();
        let mut archive = Archive::default();
        let mut sampler = Sampler::default();
        let m = Metrics::default();
        let (tx, rx) = mpsc::sync_channel(2);
        let mut invalid = observation(1);
        invalid.procs[0].kind = u8::MAX;
        let bad = Ok(Arc::new(invalid));
        let good = Ok(Arc::new(observation(2)));
        sampler.record(&Err("collector failed".into()), &tx, &m);
        sampler.record(&bad, &tx, &m);
        sampler.record(&bad, &tx, &m);
        sampler.record(&good, &tx, &m);
        for expected in [2, 3] {
            let reply = archive.process(dir.path(), &cfg, rx.try_recv()?, &m);
            assert!(matches!(reply, Some(Reply::Error(_))));
            assert_eq!(archive.carry, expected);
        }
        assert!(m.paused.load(Relaxed));
        sampler.record(&good, &tx, &m);
        assert_eq!(sampler.gaps, 2);
        assert_eq!(m.lost.load(Relaxed), 5);
        m.paused.store(false, Relaxed);
        for _ in 0..2 {
            sampler.record(&good, &tx, &m);
            assert!(
                archive
                    .process(dir.path(), &cfg, rx.try_recv()?, &m)
                    .is_none()
            );
            assert_eq!(archive.carry, 0);
        }
        let db = archive.store.as_mut().ok_or("missing store")?;
        let frames = recent(db)?;
        assert_eq!(frames.len(), 2);
        assert!(frames[0].has_gap());
        assert!(!frames[1].has_gap());
        assert!(
            db.journal()?
                .iter()
                .any(|(_, note)| note.contains("Observations dropped: 5"))
        );
        assert_eq!(m.lost.load(Relaxed), 5);
        Ok(())
    }

    #[test]
    fn bounded_recent_and_trail_use_archive_order_not_wall_time() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        let id = observation(1).procs[0].id;
        for t in (1..=32).rev() {
            db.record(&observation(t), 0)?;
        }
        let frames = recent(&mut db)?;
        assert_eq!(frames.len(), 30);
        assert_eq!(frames[0].time, 30);
        assert_eq!(frames[29].time, 1);
        let key = db.timeline()?[30].0;
        let values = trail(&mut db, id, "current", key)?;
        assert_eq!(values.len(), 20);
        assert_eq!(values[0], Some(21.));
        assert_eq!(values[19], Some(2.));
        let mut crowd = observation(33);
        crowd.procs.resize(4999, Proc::default());
        db.record(&crowd, 0)?;
        let frames = recent(&mut db)?;
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].time, 1);
        assert_eq!(frames[1].procs.len(), 4999);
        Ok(())
    }

    #[test]
    fn trail_respects_boot_identity_gaps_and_stale_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        let id = observation(1).procs[0].id;
        for time in 1..=6 {
            let mut s = observation(time);
            match time {
                1 => s.boot = "previous".into(),
                4 => s.procs[0].id.start += 1,
                5 => s.procs[0].stale = true,
                _ => {}
            }
            db.record(&s, u64::from(time == 3))?;
        }
        let keys = db.timeline()?;
        assert_eq!(trail(&mut db, id, "current", keys[1].0)?, [Some(2.)]);
        assert_eq!(
            trail(&mut db, id, "current", keys[5].0)?,
            [Some(3.), None, None, Some(6.)]
        );
        assert!(trail(&mut db, id, "previous", keys[5].0)?.is_empty());
        assert!(trail(&mut db, id, "current", i64::MAX).is_err());
        Ok(())
    }

    #[test]
    fn stalled_queue_never_grows() {
        let m = Metrics::default();
        let (tx, rx) = mpsc::sync_channel(6);
        for n in 0..10000 {
            assert_eq!(submit(&tx, Job::Timeline, &m), n < 6)
        }
        assert_eq!(m.queued.load(Relaxed), 6);
        assert_eq!(rx.try_iter().count(), 6);
    }
    #[test]
    fn shutdown_with_full_response_buffer() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cfg = Config {
            history: false,
            ..Config::default()
        };
        let w = Workers::new(&cfg, dir.path().into())?;
        for _ in 0..50 {
            w.ask(Job::Packs);
            thread::sleep(Duration::from_millis(1))
        }
        let start = Instant::now();
        drop(w);
        assert!(start.elapsed() < Duration::from_secs(3));
        Ok(())
    }
}
