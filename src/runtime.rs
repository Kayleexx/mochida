use crate::{
    config::*,
    history::{Entry, Store},
    model::*,
    packs::{self, Pack},
    telemetry::Collector,
};
use std::{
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
    Record(Arc<Sample>, u64),
    Dex,
    Star(String),
    Journal,
    Timeline,
    Frame(i64),
    Packs,
    Activate(Option<String>),
}
pub enum Reply {
    Dex(Vec<Entry>),
    Journal(Vec<(i64, String)>),
    Timeline(Vec<(i64, u64, bool)>),
    Frame(i64, Sample),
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
type Latest = Arc<Mutex<Option<std::result::Result<Arc<Sample>, String>>>>;
pub struct Workers {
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
        Job::Journal => Reply::Journal(db.journal()?),
        Job::Timeline => Reply::Timeline(db.timeline()?),
        Job::Frame(key) => Reply::Frame(key, db.load(key)?),
        _ => return Err("unexpected storage operation".into()),
    }))
}
impl Workers {
    pub fn new(cfg: &Config, dir: PathBuf) -> Result<Self> {
        let (tx, jobs) = mpsc::sync_channel(6);
        let (responses, replies) = mpsc::sync_channel(8);
        let stats = Arc::new(Metrics::default());
        stats.period.store(cfg.period(false), Relaxed);
        let latest: Latest = Arc::default();
        let m = stats.clone();
        let c = cfg.clone();
        let db = thread::Builder::new()
            .name("archive".into())
            .spawn(move || {
                let mut store = None;
                if c.history {
                    match private(&dir)
                        .map_err(Into::into)
                        .and_then(|()| Store::open(&dir, c.days, c.mib))
                    {
                        Ok(db) => store = Some(db),
                        Err(e) => {
                            m.paused.store(true, Relaxed);
                            let _ = responses.try_send(Reply::Error(e.to_string()));
                        }
                    }
                }
                let packs = dir.join("packs");
                for job in jobs {
                    m.queued.fetch_sub(1, Relaxed);
                    let writing = matches!(job, Job::Record(..));
                    let response = match handle(&mut store, &packs, job, &m) {
                        Ok(None) => continue,
                        Ok(Some(r)) => r,
                        Err(e) => {
                            if writing {
                                m.paused.store(true, Relaxed)
                            }
                            Reply::Error(e.to_string())
                        }
                    };
                    if responses.send(response).is_err() {
                        break;
                    }
                }
            })?;
        let m = stats.clone();
        let out = latest.clone();
        let send = tx.clone();
        let c = cfg.clone();
        let sampler = thread::Builder::new()
            .name("procfs".into())
            .spawn(move || {
                let mut collector = Collector::new(c.sensitivity, c.gpu_interval);
                let mut gaps = 0u64;
                while !m.stop.load(Relaxed) {
                    let now = Instant::now();
                    let result = collector.sample().map(Arc::new).map_err(|e| e.to_string());
                    if c.history {
                        if let Ok(s) = &result
                            && !m.paused.load(Relaxed)
                            && submit(&send, Job::Record(s.clone(), gaps), &m)
                        {
                            gaps = 0
                        } else {
                            gaps = gaps.saturating_add(1);
                            m.lost.fetch_add(1, Relaxed);
                        }
                    }
                    if let Ok(mut slot) = out.lock()
                        && slot.replace(result).is_some()
                    {
                        m.skipped.fetch_add(1, Relaxed);
                    }
                    let delay =
                        Duration::from_secs(m.period.load(Relaxed)).saturating_sub(now.elapsed());
                    thread::park_timeout(delay.max(Duration::from_millis(100)));
                }
            })?;
        let runtime = Self {
            stats,
            latest,
            replies,
            tx: Some(tx),
            workers: vec![sampler, db],
        };
        runtime.ask(Job::Packs);
        Ok(runtime)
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
