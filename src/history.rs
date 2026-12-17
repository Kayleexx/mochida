use crate::model::{Evidence, Id, Proc, SPECIES, Sample};
use crate::world::{seed, sprite_style};
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use jiff::{Timestamp, tz::TimeZone};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::collections::HashMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DAY: u64 = 86_400;
const MIB: u64 = 1 << 20;
const FRAME_LIMIT: u64 = 16 * MIB;
const TIMELINE_LIMIT: i64 = 1_000_000;
const FAMILY_LIMIT: u64 = 65_536;
const APPLICATION_ID: u32 = 0x4d4f4348;
const SIGNIFICANT: i64 = 1;
const CONTINUOUS: i64 = 2;
const BOUNDARY: i64 = 4;
const INITIAL: i64 = 6;
const ORDINAL_ONLY: i64 = 8;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub kind: u8,
    pub first: u64,
    pub last: u64,
    pub count: u64,
    pub favorite: bool,
    pub max_age: u64,
    pub variants: u32,
}

pub struct Store {
    db: Connection,
    path: PathBuf,
    horizon: u64,
    soft_pages: u64,
    zone: Option<TimeZone>,
    recent: Recent,
    previous: Option<(i64, u64, Option<Instant>)>,
    scratch: Vec<u8>,
    json: Vec<u8>,
}

fn clocks_agree(previous: Option<Instant>, current: Option<Instant>, delta: u64) -> bool {
    match (previous, current) {
        (None, None) => (1..=30).contains(&delta),
        (Some(start), Some(end)) => end.checked_duration_since(start).is_some_and(|span| {
            !span.is_zero()
                && span <= Duration::from_secs(30)
                && (1..=30).contains(&delta)
                && span.abs_diff(Duration::from_secs(delta)) < Duration::from_secs(1)
        }),
        _ => false,
    }
}

fn recording_gap(frame: &Sample) -> bool {
    frame.has_gap()
        || frame
            .events
            .iter()
            .any(|e| e == "observation gap" || e.starts_with("Recording gap:"))
}

fn replay_break(flags: i64, adjacent: bool) -> bool {
    match flags & !SIGNIFICANT {
        INITIAL => false,
        CONTINUOUS => !adjacent,
        _ => true,
    }
}

fn replay(frame: Sample, flags: i64, adjacent: bool) -> Sample {
    let mut frame = frame;
    if flags & !SIGNIFICANT == ORDINAL_ONLY && adjacent {
        frame.clock_break = true;
    } else if replay_break(flags, adjacent) && !frame.has_gap() {
        frame.activity.push(crate::model::Activity::new(
            frame.time,
            None,
            Evidence::Discontinuity,
        ));
    }
    frame
}

#[derive(Default)]
struct Recent {
    version: u64,
    boot: String,
    bucket: u64,
    known: HashMap<Id, (String, u8)>,
}

impl Recent {
    fn remember(&mut self, version: u64, frame: Sample) {
        self.version = version;
        self.boot = frame.boot;
        self.bucket = frame.time / 300;
        self.known.clear();
        self.known.extend(
            frame
                .procs
                .into_iter()
                .filter(|p| !p.stale)
                .take(16_384)
                .map(|p| (p.id, (p.name, p.kind))),
        );
    }
}

fn initialize(db: &mut Connection) -> Result<()> {
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;
         PRAGMA cache_size=-1024;",
    )?;
    let check: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err("history database damaged; preserve the directory before recovery".into());
    }
    let id: u32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if id == APPLICATION_ID && matches!(version, 1 | 2) {
        db.prepare("SELECT id,stamp,weather,significant,payload FROM frames LIMIT 0")?;
        db.prepare("SELECT name,kind,first,last,count,favorite,max_age FROM dex LIMIT 0")?;
        db.prepare("SELECT pid,start,boot,stamp FROM seen LIMIT 0")?;
        db.prepare("SELECT day,topic,frame,total FROM notes LIMIT 0")?;
        if version == 1 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            upgrade(&tx)?;
            tx.commit()?;
        }
        db.prepare("SELECT scope FROM notes LIMIT 0")?;
        db.prepare("SELECT name,style FROM variants LIMIT 0")?;
        db.prepare("SELECT title FROM achievements LIMIT 0")?;
        return Ok(());
    }
    let empty: bool = db.query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
        r.get(0)
    })?;
    if id != 0 || version != 0 || !empty {
        return Err("unrecognized or unsupported history database; refusing migration".into());
    }
    db.execute_batch("PRAGMA auto_vacuum=FULL")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    create_v1(&tx)?;
    upgrade(&tx)?;
    tx.commit()?;
    Ok(())
}

fn create_v1(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE frames(
            id INTEGER PRIMARY KEY AUTOINCREMENT, stamp INTEGER NOT NULL,
            weather TEXT NOT NULL, significant INTEGER NOT NULL, payload BLOB NOT NULL);
         CREATE INDEX frame_time ON frames(stamp);
         CREATE INDEX timeline ON frames(id,stamp,significant);
         CREATE TABLE dex(
            name TEXT PRIMARY KEY, kind INTEGER NOT NULL, first INTEGER NOT NULL,
            last INTEGER NOT NULL, count INTEGER NOT NULL, favorite INTEGER NOT NULL DEFAULT 0,
            max_age INTEGER NOT NULL) WITHOUT ROWID;
         CREATE TABLE seen(pid INTEGER PRIMARY KEY, start BLOB NOT NULL, boot TEXT NOT NULL,
            stamp INTEGER NOT NULL);
         CREATE INDEX seen_time ON seen(stamp);
         CREATE TABLE notes(
            day INTEGER NOT NULL, topic TEXT NOT NULL, frame INTEGER NOT NULL,
            total INTEGER NOT NULL, PRIMARY KEY(day,topic)) WITHOUT ROWID;
         PRAGMA user_version=1;",
    )?;
    db.pragma_update(None, "application_id", APPLICATION_ID)?;
    Ok(())
}

fn upgrade(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE variants(name TEXT NOT NULL, style INTEGER NOT NULL,
             PRIMARY KEY(name,style)) WITHOUT ROWID;
         CREATE TABLE achievements(title TEXT PRIMARY KEY) WITHOUT ROWID;
         ALTER TABLE notes RENAME TO utc_notes;
         CREATE TABLE notes(
            scope TEXT NOT NULL, day INTEGER NOT NULL, topic TEXT NOT NULL,
            frame INTEGER NOT NULL, total INTEGER NOT NULL,
            PRIMARY KEY(scope,day,topic)) WITHOUT ROWID;
         INSERT INTO notes SELECT 'utc',day,topic,frame,total FROM utc_notes;
         INSERT INTO notes SELECT 'legacy',day,topic,frame,total FROM utc_notes;
         DROP TABLE utc_notes;
         PRAGMA user_version=2;",
    )?;
    let mut titles = Titles::default();
    let mut query = db.prepare("SELECT kind,max_age FROM dex")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        titles.observe(row.get(0)?, row.get(1)?);
    }
    titles.save(db)
}

#[derive(Default)]
struct Titles {
    architect: bool,
    ghost: bool,
    immortal: bool,
}

impl Titles {
    fn observe(&mut self, kind: u8, age: u64) {
        self.architect |= kind == 1;
        self.ghost |= kind == 6;
        self.immortal |= age >= 7 * DAY;
    }

    fn save(self, db: &Connection) -> Result<()> {
        let mut insert =
            db.prepare_cached("INSERT OR IGNORE INTO achievements(title) VALUES(?1)")?;
        for (title, unlocked) in [
            ("The Architect", self.architect),
            ("Ghost Hunter", self.ghost),
            ("The Immortal", self.immortal),
        ] {
            if unlocked {
                insert.execute([title])?;
            }
        }
        Ok(())
    }
}

fn variant(p: &Proc) -> u64 {
    let style = sprite_style(seed(p.id));
    let coat = style & 3;
    let ears = if matches!(p.kind, 0 | 2..=4 | 7) {
        style & 8
    } else {
        0
    };
    let height = if p.kind == 1 { 0 } else { style & 16 };
    let sprout = if p.kind == 0 { style & 32 } else { 0 };
    let flower = u64::from(p.kind < 6 && (style >> 6) & 3 == 1) << 6;
    let eyes = if p.kind == 6 { 0 } else { style & 0x700 };
    (u64::from(p.kind) << 11) | coat | ears | height | sprout | flower | eyes
}

fn displayable(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

fn clean(text: &mut String, chars: usize) {
    if text.len() <= chars && !text.contains(['/', '~', '=']) && text.chars().all(displayable) {
        return;
    }
    text.retain(displayable);
    if let Some((end, _)) = text.char_indices().nth(chars) {
        text.truncate(end);
    }
    if text
        .split_whitespace()
        .any(|word| word.starts_with('/') || word.starts_with("~/") || word.contains("=/"))
    {
        *text = "[redacted]".into();
    }
}

fn clean_label(text: &mut String) {
    if !text.contains(['/', '\\']) {
        clean(text, 128);
    } else {
        *text = "[redacted]".into();
    }
}

fn valid_key(key: &str) -> bool {
    !key.trim().is_empty()
        && key.len() <= 256
        && !key.contains(['/', '\\'])
        && key.chars().all(displayable)
}

fn sanitize(sample: &mut Sample) -> Result<()> {
    sample.uncertain_families.retain(|key| valid_key(key));
    sample.uncertain_families.sort_unstable();
    sample.uncertain_families.dedup();
    for alert in &mut sample.watches {
        alert.sanitize();
    }
    for event in &mut sample.activity {
        event.sanitize();
    }
    clean(&mut sample.boot, 128);
    clean(&mut sample.weather, 64);
    clean(&mut sample.reason, 512);
    for event in &mut sample.events {
        clean(event, 512);
    }
    for p in &mut sample.procs {
        if usize::from(p.kind) >= SPECIES.len() {
            return Err("invalid species index in history".into());
        }
        clean_label(&mut p.name);
        if p.name.is_empty() {
            p.name = "[redacted]".into();
        }
        if let Some(app) = &mut p.app {
            clean_label(&mut app.label);
            clean_label(&mut app.evidence);
            if let Some(service) = &mut app.service {
                clean_label(service);
            }
            if !valid_key(&app.key) {
                p.app = None;
            }
        }
        if !displayable(p.state) {
            p.state = '?';
        }
    }
    Ok(())
}

#[cfg(test)]
fn encode(sample: &Sample) -> Result<Vec<u8>> {
    encode_into(&mut Vec::new(), sample)
}

fn encode_into(bytes: &mut Vec<u8>, sample: &Sample) -> Result<Vec<u8>> {
    bytes.clear();
    serde_json::to_writer(&mut *bytes, sample)?;
    if bytes.len() as u64 > FRAME_LIMIT {
        return Err("history observation exceeds decoded size limit".into());
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(bytes)?;
    Ok(encoder.finish()?)
}

fn decode(payload: &[u8]) -> Result<Sample> {
    Ok(decode_sized_into(&mut Vec::new(), payload)?.0)
}

fn decode_sized_into(bytes: &mut Vec<u8>, payload: &[u8]) -> Result<(Sample, usize)> {
    bytes.clear();
    let mut decoder = GzDecoder::new(payload);
    (&mut decoder).take(FRAME_LIMIT + 1).read_to_end(bytes)?;
    if bytes.len() as u64 > FRAME_LIMIT || !decoder.get_ref().is_empty() {
        return Err("invalid history checkpoint length".into());
    }
    let mut sample = serde_json::from_slice(bytes)?;
    sanitize(&mut sample)?;
    Ok((sample, bytes.len()))
}

fn observe(db: &Connection, sample: &Sample, recent: &Recent, version: u64) -> Result<u64> {
    let bucket = sample.time / 300;
    let reuse = version == recent.version && sample.boot == recent.boot;
    let mut lookup =
        db.prepare_cached("SELECT stamp FROM seen WHERE pid=?1 AND start=?2 AND boot=?3")?;
    let mut mark =
        db.prepare_cached("INSERT OR REPLACE INTO seen(pid,start,boot,stamp) VALUES(?1,?2,?3,?4)")?;
    let mut families = HashMap::new();
    let mut collect =
        db.prepare_cached("INSERT OR IGNORE INTO variants(name,style) VALUES(?1,?2)")?;
    let mut titles = Titles::default();
    for p in &sample.procs {
        let start = p.id.start.to_be_bytes();
        let known = reuse
            && recent
                .known
                .get(&p.id)
                .is_some_and(|(name, kind)| *name == p.name && *kind == p.kind);
        let previous = if known {
            Some(recent.bucket)
        } else {
            lookup
                .query_row(params![p.id.pid, start, sample.boot], |r| {
                    r.get::<_, u64>(0)
                })
                .optional()?
        };
        if p.stale && previous.is_none() {
            continue;
        }
        if previous != Some(bucket) {
            mark.execute(params![p.id.pid, start, sample.boot, bucket])?;
        }
        if p.stale {
            continue;
        }
        if !known {
            collect.execute(params![p.name, variant(p)])?;
        }
        titles.observe(p.kind, p.age);
        let (kind, count, age) = families.entry(&p.name).or_insert((p.kind, 0_u64, 0_u64));
        *kind = p.kind;
        *count += u64::from(previous.is_none());
        *age = (*age).max(p.age);
    }
    titles.save(db)?;
    db.execute(
        "DELETE FROM seen WHERE stamp<?1",
        [bucket.saturating_sub(12)],
    )?;
    let mut update = db.prepare_cached(
        "UPDATE dex SET kind=?2,first=min(first,?3),last=max(last,?3),
         count=count+?4,max_age=max(max_age,?5) WHERE name=?1",
    )?;
    let mut insert = db.prepare_cached(
        "INSERT INTO dex(name,kind,first,last,count,max_age) VALUES(?1,?2,?3,?3,?4,?5)",
    )?;
    let mut discoveries = 0;
    for (name, (kind, count, age)) in families {
        if update.execute(params![name, kind, sample.time, count, age])? == 0 {
            insert.execute(params![name, kind, sample.time, count.max(1), age])?;
            discoveries += 1;
        }
    }
    if discoveries > 0 {
        let total: u64 = db.query_row("SELECT count(*) FROM dex", [], |r| r.get(0))?;
        if total > FAMILY_LIMIT {
            return Err("Petdex family capacity reached; export or reset the collection".into());
        }
        // A settled village is its own milestone: twenty-five distinct
        // residents is earned by watching, not by configuration.
        if total >= 25 {
            db.prepare_cached("INSERT OR IGNORE INTO achievements(title) VALUES('Settler')")?
                .execute([])?;
        }
    }
    Ok(discoveries)
}

fn local_day(zone: Option<&TimeZone>, time: u64) -> Result<(&'static str, i64)> {
    let seconds = i64::try_from(time)?;
    let (Some(zone), Ok(timestamp)) = (zone, Timestamp::from_second(seconds)) else {
        return Ok(("legacy", seconds / DAY as i64));
    };
    let offset = zone.to_offset(timestamp);
    Ok((
        "local",
        (seconds + i64::from(offset.seconds())).div_euclid(DAY as i64),
    ))
}

fn summarize(
    db: &Connection,
    sample: &Sample,
    key: i64,
    discoveries: u64,
    dropped: u64,
    changed: bool,
    local: (&str, i64),
) -> Result<()> {
    let mut note = db.prepare_cached(
        "INSERT INTO notes(scope,day,topic,frame,total) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(scope,day,topic) DO UPDATE SET total=total+excluded.total,frame=excluded.frame",
    )?;
    let dates = [("utc", (sample.time / DAY) as i64), local];
    for (topic, count) in [
        ("New families discovered", discoveries),
        ("Observations dropped", dropped),
        ("Watch alerts recorded", sample.watches.len() as u64),
        ("Observed weather changes", u64::from(changed)),
        (
            "Resource alerts recorded",
            if sample.activity.is_empty() {
                sample
                    .events
                    .iter()
                    .filter(|event| event.starts_with("alert "))
                    .count()
            } else {
                sample
                    .activity
                    .iter()
                    .filter(|event| {
                        matches!(
                            event.evidence,
                            crate::model::Evidence::Growth { .. }
                                | crate::model::Evidence::SustainedCpu { .. }
                                | crate::model::Evidence::Storage { .. }
                                | crate::model::Evidence::Churn(_)
                        )
                    })
                    .count()
            } as u64,
        ),
    ] {
        if count > 0 {
            for (scope, day) in dates {
                note.execute(params![scope, day, topic, key, count])?;
            }
        }
    }
    let mut milestone = db.prepare_cached(
        "INSERT OR IGNORE INTO notes(scope,day,topic,frame,total) VALUES(?1,?2,?3,?4,0)",
    )?;
    for (topic, observed) in [
        (
            "A little ghost appeared: a zombie was observed.",
            sample.procs.iter().any(|p| !p.stale && p.state == 'Z'),
        ),
        (
            "An old friend was spotted: at least seven days old.",
            sample.procs.iter().any(|p| !p.stale && p.age >= 7 * DAY),
        ),
        (
            "The view was incomplete during collection.",
            sample.degraded,
        ),
        (
            "The fog lifted: memory pressure gave way to clear skies.",
            sample.activity.iter().any(|event|matches!(&event.evidence,crate::model::Evidence::Weather{from,to,..} if from=="Fog"&&to=="Clear"))
                ||sample.activity.is_empty()&&sample.events.iter().any(|event| event=="weather Fog -> Clear"),
        ),
        (
            "A gap in the logbook: some activity may have gone unseen.",
            sample.has_gap() || sample.activity.is_empty()&&sample.events.iter().any(|event| event=="observation gap"),
        ),
    ] {
        if observed {
            for (scope, day) in dates {
                milestone.execute(params![scope, day, topic, key])?;
            }
        }
    }
    Ok(())
}

fn live_pages(db: &Connection) -> Result<u64> {
    let pages: u64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
    let free: u64 = db.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
    Ok(pages.saturating_sub(free))
}

fn prune(db: &Connection, horizon: u64, soft_pages: u64, zone: Option<&TimeZone>) -> Result<()> {
    db.execute(
        "DELETE FROM frames WHERE id <= (SELECT max(id)-?1 FROM frames)",
        [TIMELINE_LIMIT],
    )?;
    let latest: u64 = db.query_row("SELECT coalesce(max(stamp),0) FROM frames", [], |r| {
        r.get(0)
    })?;
    db.execute(
        "DELETE FROM frames WHERE stamp<?1",
        [latest.saturating_sub(horizon)],
    )?;
    db.execute(
        "DELETE FROM notes WHERE scope IN ('utc','legacy') AND day<?1",
        [(latest / DAY) as i64 - 365],
    )?;
    db.execute(
        "DELETE FROM notes WHERE scope='local' AND day<?1",
        [local_day(zone, latest)?.1 - 365],
    )?;
    if live_pages(db)? > soft_pages {
        let target = soft_pages * 9 / 10;
        while live_pages(db)? > target {
            let removed = db.execute(
                "DELETE FROM frames WHERE id IN (
                 SELECT id FROM frames WHERE id<(SELECT max(id) FROM frames)
                 ORDER BY id LIMIT (SELECT max(1,count(*)/10) FROM frames))",
                [],
            )?;
            if removed == 0 {
                if live_pages(db)? > soft_pages {
                    return Err("history budget exhausted by summaries or newest checkpoint".into());
                }
                break;
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Trend {
    peak: Option<(i64, f64)>,
    newer: Option<(usize, f64)>,
    weighted: f64,
    seconds: u64,
    episodes: usize,
    latest: Option<(i64, f64)>,
    start: f64,
    run: u64,
    split: bool,
}

impl Trend {
    fn add(&mut self, point: Point, value: f64, threshold: Option<f64>) {
        if self.peak.is_none_or(|(_, peak)| value > peak) {
            self.peak = Some((point.key, value));
        }
        let next = self
            .newer
            .filter(|(index, _)| *index + 1 == point.index && point.span > 0);
        if let Some((_, newer)) = next {
            self.weighted += newer * point.span as f64;
            self.seconds += point.span;
            if !self.split {
                self.start = value;
                self.run += point.span;
            }
        } else if self.latest.is_some() {
            self.split = true;
        } else {
            self.latest = Some((point.key, value));
        }
        if let Some(floor) = threshold
            && value >= floor
            && next.is_none_or(|(_, v)| v < floor)
        {
            self.episodes += 1;
        }
        self.newer = Some((point.index, value));
    }

    fn change(&self, label: &str, unit: &str) -> Option<(i64, String)> {
        let (key, end) = self.latest?;
        (self.run > 0).then(|| {
            (
                key,
                format!(
                    "{label}: {:.1} -> {end:.1}{unit} over {}s (last uninterrupted run)",
                    self.start, self.run
                ),
            )
        })
    }

    fn line(&self, label: &str, unit: &str) -> Option<(i64, String)> {
        let (key, peak) = self.peak?;
        let mean = if self.seconds == 0 {
            "mean unavailable".to_string()
        } else {
            format!(
                "mean {:.1}{unit} over {}s",
                self.weighted / self.seconds as f64,
                self.seconds
            )
        };
        let episodes = if self.episodes > 0 {
            format!(" / {} high episodes", self.episodes)
        } else {
            String::new()
        };
        Some((
            key,
            format!("{label}: peak {peak:.1}{unit}, {mean}{episodes}"),
        ))
    }
}

#[derive(Clone, Copy)]
struct Point {
    key: i64,
    index: usize,
    span: u64,
}

#[derive(Default)]
struct AppTotals {
    members: Vec<Id>,
    cpu: f64,
    rss: f64,
    unknown: bool,
    stale: bool,
}

#[derive(Default)]
struct AppTrend {
    label: String,
    members: Vec<Id>,
    trends: [Trend; 2],
}

#[derive(Default)]
struct Overview {
    omitted: bool,
    individual: [Option<(f64, i64, String)>; 3],
    apps: HashMap<String, AppTrend>,
    system: [Trend; 5],
    changes: [(usize, Option<(i64, String)>); 2],
    watches: Vec<(i64, String)>,
}

impl Overview {
    fn add(&mut self, point: Point, frame: &Sample) {
        for event in &frame.activity {
            let index = match event.evidence {
                Evidence::FirstSeen => 0,
                Evidence::LastSeen => 1,
                Evidence::Omitted(_) => {
                    self.omitted = true;
                    continue;
                }
                _ => continue,
            };
            if let Some(id) = event.id {
                let (count, example) = &mut self.changes[index];
                *count += 1;
                example
                    .get_or_insert_with(|| (point.key, format!("{} (PID {})", event.name, id.pid)));
            }
        }
        for alert in frame.watches.iter().take(5 - self.watches.len()) {
            self.watches
                .push((point.key, format!("Watch: {}", alert.line())));
        }
        let s = &frame.system;
        let used = s.total.zip(s.available).and_then(|(t, a)| t.checked_sub(a));
        for (trend, (value, threshold)) in self.system.iter_mut().zip([
            (s.cpu.map(f64::from), None),
            (used.map(|n| n as f64 / MIB as f64), None),
            (s.cpu_psi.map(f64::from), Some(15.)),
            (s.mem_psi.map(f64::from), Some(2.)),
            (s.io_psi.map(f64::from), Some(5.)),
        ]) {
            if let Some(value) = value {
                trend.add(point, value, threshold);
            }
        }
        let mut totals = HashMap::<&str, (&str, AppTotals)>::new();
        for p in &frame.procs {
            if !p.stale && p.app.is_none() {
                for (peak, value) in self.individual.iter_mut().zip([
                    p.cpu.map(f64::from),
                    Some(p.rss as f64 / MIB as f64),
                    p.io.map(|v| v as f64 / MIB as f64),
                ]) {
                    if let Some(v) = value
                        && v > 0.
                        && peak.as_ref().is_none_or(|(last, ..)| v > *last)
                    {
                        *peak = Some((v, point.key, format!("{} (PID {})", p.name, p.id.pid)));
                    }
                }
            }
            let Some(app) = &p.app else { continue };
            let (_, total) = totals
                .entry(&app.key)
                .or_insert((p.display_name(), AppTotals::default()));
            total.stale |= p.stale;
            total.members.push(p.id);
            total.rss += p.rss as f64 / MIB as f64;
            total.unknown |= p.cpu.is_none();
            total.cpu += f64::from(p.cpu.unwrap_or_default());
        }
        for (key, (label, mut total)) in totals {
            if total.stale || frame.family_uncertain(key) {
                continue;
            }
            let app = self.apps.entry(key.into()).or_insert_with(|| AppTrend {
                label: label.into(),
                ..Default::default()
            });
            total.members.sort_unstable();
            let mut point = point;
            if total.members != app.members {
                point.span = 0;
                app.members = total.members;
            }
            if !total.unknown {
                app.trends[0].add(point, total.cpu, None);
            }
            app.trends[1].add(point, total.rss, None);
        }
    }

    fn lines(self, result: &mut Vec<(i64, String)>) {
        if self.omitted {
            result.push((
                0,
                "Some events omitted; arrival and departure counts are lower bounds.".into(),
            ))
        }
        for (label, (count, example)) in ["Newly observed", "No longer observed"]
            .into_iter()
            .zip(self.changes)
        {
            if let Some((key, name)) = example {
                result.push((key, format!("{label}: {count} / latest: {name}")));
            }
        }
        result.extend(self.watches);
        for (trend, (label, unit)) in self.system.iter().zip([
            ("System CPU", "%"),
            ("Memory used", " MiB"),
            ("CPU PSI (high >=15%)", "%"),
            ("Memory PSI (high >=2%)", "%"),
            ("I/O PSI (high >=5%)", "%"),
        ]) {
            result.extend(trend.line(label, unit));
        }
        for (peak, (label, unit)) in
            self.individual
                .into_iter()
                .zip([("CPU", "% core"), ("RSS", " MiB"), ("I/O", " MiB/s")])
        {
            if let Some((value, key, name)) = peak {
                result.push((
                    key,
                    format!("Ungrouped {label} peak: {name} {value:.2}{unit}"),
                ));
            }
        }
        for (index, (metric, unit)) in [("CPU", "%"), ("RSS", " MiB")].into_iter().enumerate() {
            let mut top: Vec<_> = self
                .apps
                .iter()
                .filter_map(|(key, app)| {
                    let trend = &app.trends[index];
                    Some((trend.peak?.1, key, &app.label, trend))
                })
                .collect();
            top.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
            for (_, _, name, trend) in top.into_iter().take(3) {
                let label = format!("{name} {metric}");
                result.extend(trend.line(&label, unit));
                result.extend(trend.change(&label, unit));
            }
        }
    }
}

fn utc(time: u64) -> String {
    i64::try_from(time)
        .ok()
        .and_then(|s| Timestamp::from_second(s).ok())
        .map_or_else(
            || time.to_string(),
            |stamp| stamp.strftime("%F %T").to_string(),
        )
}

impl Store {
    pub fn open(dir: &Path, days: u32, mib: u32) -> Result<Self> {
        if !(1..=365).contains(&days) || !(1..=512).contains(&mib) {
            return Err("history requires 1–365 days and 1–512 MiB".into());
        }
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let directory = dir.symlink_metadata()?;
        if !directory.is_dir() || directory.mode() & 0o022 != 0 {
            return Err("history requires a private directory".into());
        }
        let path = dir.join("history.sqlite3");
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let file = path.symlink_metadata()?;
                if !file.is_file() || file.nlink() != 1 || file.mode() & 0o077 != 0 {
                    return Err("history must be a private regular file".into());
                }
            }
            Err(e) => return Err(e.into()),
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut db = Connection::open_with_flags(&path, flags)?;
        db.busy_timeout(Duration::from_millis(200))?;
        initialize(&mut db)?;
        db.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;")?;
        let page_size: u64 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let soft_pages = u64::from(mib) * MIB / page_size;
        let horizon = u64::from(days) * DAY;
        let zone = TimeZone::try_system().ok();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        prune(&tx, horizon, soft_pages, zone.as_ref())?;
        tx.commit()?;
        db.pragma_update(None, "max_page_count", soft_pages + soft_pages / 4)?;
        Ok(Self {
            db,
            path,
            horizon,
            soft_pages,
            zone,
            recent: Recent::default(),
            previous: None,
            scratch: Vec::new(),
            json: Vec::new(),
        })
    }

    pub fn record(&mut self, sample: &Sample, dropped: u64) -> Result<()> {
        let committed = self.previous.take();
        let mut frame = sample.clone();
        frame.gap = frame.gap.saturating_add(dropped);
        if dropped > 0 {
            frame
                .events
                .push(format!("Recording gap: {dropped} observations dropped"));
        }
        sanitize(&mut frame)?;
        let payload = encode_into(&mut self.json, &frame)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: Option<(i64, String)> = tx
            .query_row(
                "SELECT id,weather FROM frames ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let edge = match (&previous, committed) {
            _ if recording_gap(&frame) => BOUNDARY,
            (None, _) => INITIAL,
            (Some((id, _)), Some((key, time, None)))
                if *id == key
                    && frame.observed_at.is_none()
                    && !frame.boot.is_empty()
                    && frame.boot == self.recent.boot
                    && !(1..=30).contains(&frame.time.saturating_sub(time)) =>
            {
                ORDINAL_ONLY
            }
            (Some((id, _)), Some((key, time, at)))
                if *id == key
                    && !frame.boot.is_empty()
                    && frame.boot == self.recent.boot
                    && clocks_agree(at, frame.observed_at, frame.time.saturating_sub(time)) =>
            {
                CONTINUOUS
            }
            _ => BOUNDARY,
        };
        let changed = previous.is_some_and(|(_, w)| w != frame.weather);
        let version = tx.query_row("PRAGMA data_version", [], |r| r.get(0))?;
        let discoveries = observe(&tx, &frame, &self.recent, version)?;
        let significant = changed
            || !frame.watches.is_empty()
            || discoveries > 0
            || frame.has_gap()
            || frame.activity.iter().any(|a| {
                !matches!(
                    a.evidence,
                    crate::model::Evidence::State {
                        to: 'S' | 'R' | 'I',
                        ..
                    } | crate::model::Evidence::Parent { .. }
                        | crate::model::Evidence::Renamed(_)
                )
            })
            || (frame.activity.is_empty() && !frame.events.is_empty());
        tx.execute(
            "INSERT INTO frames(stamp,weather,significant,payload) VALUES(?1,?2,?3,?4)",
            params![
                frame.time,
                frame.weather,
                edge | i64::from(significant),
                payload
            ],
        )?;
        let key = tx.last_insert_rowid();
        summarize(
            &tx,
            &frame,
            key,
            discoveries,
            dropped,
            changed,
            local_day(self.zone.as_ref(), frame.time)?,
        )?;
        prune(&tx, self.horizon, self.soft_pages, self.zone.as_ref())?;
        tx.commit()?;
        self.previous = Some((key, frame.time, frame.observed_at));
        self.recent.remember(version, frame);
        Ok(())
    }

    pub fn timeline(&mut self) -> Result<Vec<(i64, u64, bool)>> {
        self.timeline_with_breaks(false)
    }

    pub fn replay_timeline(&mut self) -> Result<Vec<(i64, u64, bool)>> {
        self.timeline_with_breaks(true)
    }

    fn timeline_with_breaks(&self, breaks: bool) -> Result<Vec<(i64, u64, bool)>> {
        let mut query = self
            .db
            .prepare("SELECT id,stamp,significant FROM frames ORDER BY id")?;
        let mut previous = None;
        Ok(query
            .query_map([], |r| {
                let key: i64 = r.get(0)?;
                let flags: i64 = r.get(2)?;
                let adjacent = previous == key.checked_sub(1);
                previous = Some(key);
                Ok((
                    key,
                    r.get(1)?,
                    flags & SIGNIFICANT != 0 || (breaks && replay_break(flags, adjacent)),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    #[cfg(feature = "gui")]
    pub(crate) fn recent_keys(&self) -> Result<Vec<i64>> {
        let mut q = self
            .db
            .prepare("SELECT id FROM frames ORDER BY id DESC LIMIT 30")?;
        Ok(q.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn frame(&mut self, payload: &[u8]) -> Result<Sample> {
        Ok(decode_sized_into(&mut self.scratch, payload)?.0)
    }

    pub fn load(&mut self, key: i64) -> Result<Sample> {
        let (payload, flags, adjacent): (Vec<u8>, i64, bool) = self.db.query_row(
            "SELECT payload,significant,EXISTS(SELECT 1 FROM frames WHERE id=?1-1)
             FROM frames WHERE id=?1 AND length(payload)<=?2",
            params![key, 2 * FRAME_LIMIT],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(replay(self.frame(&payload)?, flags, adjacent))
    }

    pub fn dex(&mut self) -> Result<Vec<Entry>> {
        let mut query = self.db.prepare(
            "SELECT name,kind,first,last,count,favorite,max_age,
             (SELECT count(*) FROM variants WHERE variants.name=dex.name)
             FROM dex ORDER BY favorite DESC,name",
        )?;
        let mut result = Vec::new();
        let mut rows = query.query([])?;
        while let Some(r) = rows.next()? {
            let mut name: String = r.get(0)?;
            clean(&mut name, 128);
            let kind: u8 = r.get(1)?;
            if usize::from(kind) >= SPECIES.len() {
                return Err("invalid species index in Petdex".into());
            }
            result.push(Entry {
                name,
                kind,
                first: r.get(2)?,
                last: r.get(3)?,
                count: r.get(4)?,
                favorite: r.get(5)?,
                max_age: r.get(6)?,
                variants: r.get(7)?,
            });
        }
        Ok(result)
    }

    pub fn favorite(&mut self, name: &str) -> Result<()> {
        if self
            .db
            .execute("UPDATE dex SET favorite=NOT favorite WHERE name=?1", [name])?
            == 0
        {
            return Err("unknown Petdex family".into());
        }
        Ok(())
    }

    pub fn journal(&mut self) -> Result<Vec<(i64, String)>> {
        self.notes(false)
    }

    pub fn local_journal(&mut self) -> Result<Vec<(i64, String)>> {
        self.notes(true)
    }

    pub fn summary(&mut self) -> Result<Vec<(i64, String)>> {
        let mut query = self.db.prepare(
            "SELECT id,CASE WHEN length(payload)<=?1 THEN payload END,significant FROM frames ORDER BY id DESC LIMIT 300"
        )?;
        let mut rows = query.query([2 * FRAME_LIMIT])?;
        let mut scratch = Vec::new();
        let mut report = Overview::default();
        let mut newer: Option<(i64, u64, String, bool)> = None;
        let mut latest_gap = None;
        let mut incomplete = None;
        let (mut last, mut first, mut count, mut decoded, mut gaps, mut seconds) =
            (0, 0, 0, 0, 0, 0);
        while let Some(row) = rows.next()? {
            let key: i64 = row.get(0)?;
            let (mut frame, size) = decode_sized_into(&mut scratch, row.get_ref(1)?.as_blob()?)?;
            let flags: i64 = row.get(2)?;
            if flags & !SIGNIFICANT == 0 && frame.identity_incomplete {
                frame.enumeration_incomplete = true;
            }
            if frame.degraded || frame.identity_incomplete || frame.enumeration_incomplete {
                incomplete.get_or_insert(key);
            }
            let span = if let Some((id, time, boot, gap)) = &newer {
                let delta = time.saturating_sub(frame.time);
                if key.checked_add(1) != Some(*id)
                    || *gap
                    || frame.boot != *boot
                    || !(1..=30).contains(&delta)
                {
                    gaps += 1;
                    latest_gap.get_or_insert(*id);
                    0
                } else {
                    delta
                }
            } else {
                last = frame.time;
                0
            };
            report.add(
                Point {
                    key,
                    index: count,
                    span,
                },
                &frame,
            );
            first = frame.time;
            count += 1;
            decoded += size;
            seconds += span;
            let gap = flags & !SIGNIFICANT != CONTINUOUS || recording_gap(&frame);
            newer = Some((key, frame.time, frame.boot, gap));
            if decoded >= 16 * MIB as usize {
                break;
            }
        }
        let mut lines = Vec::new();
        if let Some((key, ..)) = newer {
            lines.push((
                key,
                format!(
                    "{} to {} UTC / samples: {count}, {seconds}s covered, gaps: {gaps}",
                    utc(first),
                    utc(last)
                ),
            ));
            if let Some(key) = latest_gap {
                lines.push((
                    key,
                    "Last break in coverage: no assumptions across this interval".into(),
                ));
            }
            if let Some(key) = incomplete {
                lines.push((
                    key,
                    "Incomplete collection: some processes may be missing".into(),
                ));
            }
            report.lines(&mut lines);
        }
        Ok(lines)
    }

    pub fn achievements(&mut self) -> Result<Vec<String>> {
        let mut query = self
            .db
            .prepare("SELECT title FROM achievements ORDER BY title")?;
        Ok(query
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn notes(&self, local: bool) -> Result<Vec<(i64, String)>> {
        let mut query = self.db.prepare(
            "SELECT frame,coalesce(date(day*86400,'unixepoch'), 'unknown date'),topic,total,
             EXISTS(SELECT 1 FROM frames WHERE id=frame),scope='local'
             FROM notes WHERE (scope!='utc')=?1 ORDER BY day DESC,frame DESC,topic",
        )?;
        let rows = query.query_map([local], |r| {
            let date: String = r.get(1)?;
            let mut topic: String = r.get(2)?;
            clean(&mut topic, 128);
            let total: u64 = r.get(3)?;
            let count = if total > 0 {
                format!(": {total}")
            } else {
                String::new()
            };
            let suffix = if r.get::<_, bool>(4)? {
                ""
            } else {
                " (expired)"
            };
            let zone = if r.get::<_, bool>(5)? { "local" } else { "UTC" };
            Ok((r.get(0)?, format!("{date} {zone} / {topic}{count}{suffix}")))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn export(&mut self, path: &Path) -> Result<()> {
        #[derive(serde::Serialize)]
        struct Export {
            #[serde(flatten)]
            sample: Sample,
            recording_boundary: bool,
        }
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        let mut output = BufWriter::new(file);
        let mut query = self
            .db
            .prepare("SELECT payload,id,significant FROM frames ORDER BY id")?;
        let mut rows = query.query([])?;
        let mut previous = None;
        while let Some(row) = rows.next()? {
            let payload = row.get_ref(0)?.as_blob()?;
            let key: i64 = row.get(1)?;
            let sample = decode(payload)?;
            let frame = Export {
                recording_boundary: recording_gap(&sample)
                    || replay_break(row.get(2)?, previous == key.checked_sub(1)),
                sample,
            };
            previous = Some(key);
            serde_json::to_writer(&mut output, &frame)?;
            output.write_all(b"\n")?;
        }
        output.flush()?;
        output.get_ref().sync_all()?;
        Ok(())
    }

    pub fn clear(&mut self) -> Result<()> {
        self.erase(true)
    }

    pub fn clear_history(&mut self) -> Result<()> {
        self.erase(false)
    }

    fn erase(&mut self, collection: bool) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("DELETE FROM frames; DELETE FROM notes; DELETE FROM seen;")?;
        if collection {
            tx.execute_batch("DELETE FROM dex; DELETE FROM achievements; DELETE FROM variants;")?;
        }
        tx.commit()?;
        self.recent = Recent::default();
        Ok(())
    }

    pub fn bytes(&self) -> u64 {
        ["", "-journal", "-wal", "-shm"]
            .into_iter()
            .filter_map(|suffix| {
                let mut name = self.path.as_os_str().to_owned();
                name.push(suffix);
                fs::symlink_metadata(name).ok().map(|m| m.len())
            })
            .fold(0, u64::saturating_add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Id, Proc};
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    fn sample(time: u64) -> Sample {
        Sample {
            time,
            boot: "boot-a".into(),
            weather: "Clear".into(),
            procs: vec![Proc {
                id: Id {
                    pid: 321,
                    start: 789,
                },
                name: "worker".into(),
                parent: 12,
                age: 50,
                state: 'R',
                cpu: Some(2.75),
                io: Some(432),
                gpu: Some(1_000),
                ..Proc::default()
            }],
            ..Sample::default()
        }
    }

    #[test]
    fn clockless_order_is_not_elapsed_coverage() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        for time in [10, 10, 9, 41] {
            db.record(&sample(time), 0)?;
        }
        assert!(db.summary()?[0].1.contains("0s covered, gaps: 3"));
        for (id, _, marked) in db.replay_timeline()?.into_iter().skip(1) {
            assert!(marked && db.load(id)?.clock_break);
        }
        let file = dir.path().join("clock.jsonl");
        db.export(&file)?;
        for line in fs::read_to_string(file)?.lines().skip(1) {
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(line)?["recording_boundary"],
                true
            );
        }
        Ok(())
    }
    #[test]
    fn coverage_break_reopen_is_not_three_seconds_of_monitoring() -> Result<()> {
        let dir = tempdir()?;
        Store::open(dir.path(), 7, 16)?.record(&sample(10), 0)?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        db.record(&sample(13), 0)?;
        let rows = db.summary()?;
        assert!(rows[0].1.contains("0s covered, gaps: 1"), "{rows:?}");
        assert!(db.load(2)?.has_gap());
        assert!(db.replay_timeline()?[1].2);
        assert_eq!(db.load(2)?.gap, 0);
        db.record(&sample(14), 0)?;
        drop(db);
        let mut db = Store::open(dir.path(), 7, 16)?;
        assert!(db.summary()?[0].1.contains("1s covered, gaps: 1"));
        assert!(!db.load(3)?.has_gap());
        assert!(!db.replay_timeline()?[2].2);
        Ok(())
    }

    #[test]
    fn coverage_break_legacy_rows_are_not_proof_of_continuity() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        for time in 10..=11 {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
            encoder.write_all(&serde_json::to_vec(&sample(time))?)?;
            db.db.execute(
                "INSERT INTO frames(stamp,weather,significant,payload) VALUES(?1,'Clear',0,?2)",
                params![time, encoder.finish()?],
            )?;
        }
        let rows = db.summary()?;
        assert!(rows[0].1.contains("0s covered, gaps: 1"), "{rows:?}");
        assert!(db.load(2)?.has_gap());
        assert!(db.replay_timeline()?[1].2);
        db.record(&sample(12), 0)?;
        assert!(db.load(3)?.has_gap());
        assert!(db.summary()?[0].1.contains("0s covered, gaps: 2"));
        Ok(())
    }

    #[test]
    fn coverage_break_live_timing_and_collector_resets() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        let now = Instant::now();
        for (time, offset) in [
            (10, 1),
            (13, 4),
            (14, 4),
            (15, 2),
            (16, 6),
            (17, 7),
            (18, 8),
            (18, 9),
            (21, 10),
            (52, 41),
        ] {
            let mut frame = sample(time);
            frame.observed_at = Some(now + Duration::from_secs(offset));
            if time == 17 {
                frame.activity.push(crate::model::Activity::new(
                    time,
                    None,
                    Evidence::Discontinuity,
                ));
            }
            db.record(&frame, 0)?;
        }
        let rows = db.summary()?;
        assert!(rows[0].1.contains("4s covered, gaps: 7"), "{rows:?}");
        for (key, _, marked) in db.replay_timeline()?.into_iter().skip(1) {
            let frame = db.load(key)?;
            assert_eq!(marked, (3..=6).contains(&key) || key >= 8);
            assert_eq!(frame.has_gap(), marked);
            assert_eq!(frame.activity.len(), usize::from(marked));
            assert_eq!(frame.procs[0].cpu, Some(2.75));
        }
        Ok(())
    }

    #[test]
    fn coverage_break_interleaved_writers_and_pruned_predecessors() -> Result<()> {
        let dir = tempdir()?;
        let mut a = Store::open(dir.path(), 7, 16)?;
        let mut b = Store::open(dir.path(), 7, 16)?;
        a.record(&sample(10), 0)?;
        b.record(&sample(11), 0)?;
        a.record(&sample(12), 0)?;
        a.record(&sample(13), 0)?;
        assert!(a.summary()?[0].1.contains("1s covered, gaps: 2"));
        assert!(a.load(2)?.has_gap() && a.load(3)?.has_gap());
        b.db.execute("DELETE FROM frames WHERE id=3", [])?;
        assert!(a.summary()?[0].1.contains("0s covered, gaps: 2"));
        assert!(a.load(4)?.has_gap());
        assert!(a.replay_timeline()?[2].2);
        Ok(())
    }

    #[test]
    fn coverage_break_failed_write_cannot_bridge_samples() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        db.record(&sample(10), 0)?;
        let mut bad = sample(11);
        bad.procs[0].kind = u8::MAX;
        assert!(db.record(&bad, 0).is_err());
        db.record(&sample(12), 0)?;
        let rows = db.summary()?;
        assert!(rows[0].1.contains("0s covered, gaps: 1"), "{rows:?}");
        assert!(db.load(2)?.has_gap());
        db.db.execute_batch(
            "CREATE TEMP TRIGGER fail AFTER INSERT ON frames
             BEGIN SELECT RAISE(ABORT,'interrupted write'); END;",
        )?;
        assert!(db.record(&sample(13), 0).is_err());
        db.db.execute_batch("DROP TRIGGER fail")?;
        db.record(&sample(14), 0)?;
        assert_eq!(db.load(3)?.time, 14);
        assert!(db.load(3)?.has_gap());
        assert!(db.summary()?[0].1.contains("0s covered, gaps: 2"));
        Ok(())
    }

    #[test]
    fn coverage_break_family_membership_and_unrelated_identity_loss() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        for time in 1..=3 {
            let mut frame = sample(time);
            frame.identity_incomplete = time == 2;
            frame.procs[0].id.start += u64::from(time == 1);
            frame.procs[0].app = Some(crate::identity::AppId {
                key: "a".into(),
                label: "Build".into(),
                ..Default::default()
            });
            frame.procs[0].cpu = Some(time as f32);
            db.record(&frame, 0)?;
        }
        let rows = db.summary()?;
        assert!(
            rows.iter()
                .any(|(_, s)| s.contains("Build CPU: 2.0 -> 3.0% over 1s")),
            "{rows:?}"
        );
        Ok(())
    }

    #[test]
    fn family_uncertainty_filters_only_affected_peaks_and_intervals() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        for time in 1..=4 {
            let mut frame = sample(time);
            frame.identity_incomplete = true;
            frame.enumeration_incomplete = time == 4;
            if time == 2 {
                frame.uncertain_families =
                    vec!["z".into(), "a".into(), "/private".into(), "a".into()];
            }
            let mut other = frame.procs[0].clone();
            other.id.pid += 1;
            frame.procs.push(other);
            for (p, (key, label)) in frame
                .procs
                .iter_mut()
                .zip([("a", "Build"), ("b", "Editor")])
            {
                p.app = Some(crate::identity::AppId {
                    key: key.into(),
                    label: label.into(),
                    ..Default::default()
                });
                p.cpu = Some(if time % 2 == 0 { 99. } else { time as f32 });
            }
            if time == 4 {
                frame.procs[1].cpu = Some(200.);
            }
            db.record(&frame, 0)?;
        }
        assert_eq!(db.load(2)?.uncertain_families, ["a", "z"]);
        let rows = db.summary()?;
        assert!(
            rows.iter()
                .any(|(_, s)| s.contains("Build CPU: peak 3.0%, mean unavailable")),
            "{rows:?}"
        );
        assert!(
            rows.iter()
                .any(|(_, s)| s.contains("Editor CPU: peak 99.0%, mean 51.0% over 2s")),
            "{rows:?}"
        );
        Ok(())
    }

    fn v1(dir: &Path) -> Result<Connection> {
        let path = dir.join("history.sqlite3");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let db = Connection::open(path)?;
        create_v1(&db)?;
        db.execute_batch(
            "INSERT INTO dex VALUES('worker',1,1,5,2,1,604800);
             INSERT INTO seen VALUES(321,x'0000000000000315','boot-a',0);
             INSERT INTO notes VALUES(0,'Original discovery',3,2);",
        )?;
        let mut payload = GzEncoder::new(Vec::new(), Compression::fast());
        payload.write_all(br#"{"boot":"boot-a","time":5,"procs":[],"weather":"Clear","reason":"","events":[],"degraded":false,"latency_us":0}"#)?;
        db.execute(
            "INSERT INTO frames VALUES(3,5,'Clear',1,?1)",
            [payload.finish()?],
        )?;
        Ok(db)
    }

    #[test]
    fn history_only_clear_preserves_collection_and_invalidates_other_writers() -> Result<()> {
        let dir = tempdir()?;
        let mut writer = Store::open(dir.path(), 7, 16)?;
        let mut other = Store::open(dir.path(), 7, 16)?;
        let mut frame = sample(1);
        frame.procs[0].kind = 1;
        writer.record(&frame, 1)?;
        writer.favorite("worker")?;
        other.clear_history()?;
        assert!(writer.timeline()?.is_empty());
        assert!(writer.summary()?.is_empty());
        assert!(writer.local_journal()?.is_empty());
        assert!(writer.journal()?.is_empty());
        assert_eq!(writer.achievements()?, ["The Architect"]);
        assert!(writer.dex()?[0].favorite);
        assert_eq!(writer.dex()?[0].variants, 1);
        writer.record(&frame, 0)?;
        assert_eq!(writer.dex()?[0].count, 2);
        assert_eq!(writer.timeline()?, [(2, 1, false)]);
        other.clear()?;
        writer.record(&frame, 0)?;
        assert_eq!(writer.dex()?[0].variants, 1);
        assert!(!writer.dex()?[0].favorite);
        Ok(())
    }

    #[test]
    fn cached_observations_follow_renames_species_and_atomic_rollbacks() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        let mut frame = sample(10);
        db.record(&frame, 0)?;
        db.db.execute_batch(
            "CREATE TEMP TRIGGER fail BEFORE INSERT ON variants
            BEGIN SELECT RAISE(ABORT,'unexpected variant insert'); END;",
        )?;
        frame.time = 601;
        db.record(&frame, 0)?;
        frame.procs[0].kind = 6;
        assert!(db.record(&frame, 0).is_err());
        db.db.execute_batch("DROP TRIGGER fail")?;
        db.record(&frame, 0)?;
        assert_eq!(db.dex()?[0].variants, 2);
        frame.procs[0].name = "builder".into();
        db.record(&frame, 0)?;
        assert_eq!(db.dex()?[0].name, "builder");
        assert_eq!(db.dex()?[0].variants, 1);
        assert_eq!(db.dex()?[1].count, 1);
        Ok(())
    }

    #[test]
    fn summary_uses_typed_evidence_app_totals_and_contiguous_time() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        for (time, cpu) in [(10, 5.), (11, 20.), (14, 40.), (15, 90.)] {
            let mut frame = sample(time);
            frame.system.cpu = Some(cpu);
            frame.system.mem_psi = Some(3.);
            frame.procs[0].app = Some(crate::identity::AppId {
                key: "a".into(),
                label: "Build".into(),
                ..Default::default()
            });
            frame.procs[0].cpu = Some(cpu);
            frame.procs[0].rss = time * MIB;
            let mut sibling = frame.procs[0].clone();
            sibling.id.pid += 1;
            if time == 11 || time == 15 {
                frame.activity.push(crate::model::Activity::new(
                    time,
                    Some(&sibling),
                    if time == 11 {
                        Evidence::FirstSeen
                    } else {
                        Evidence::LastSeen
                    },
                ));
            }
            if time != 15 {
                frame.procs.push(sibling);
            }
            db.record(&frame, u64::from(time == 15))?;
        }
        let rows = db.summary()?;
        assert!(rows[0].1.contains("samples: 4, 4s covered, gaps: 1"));
        assert_eq!(rows[1].0, 4);
        for (key, text) in [
            (2, "Newly observed: 1 / latest: worker (PID 322)"),
            (4, "No longer observed: 1"),
            (4, "System CPU: peak 90.0%, mean 35.0% over 4s"),
            (4, "2 high episodes"),
            (4, "Build CPU: peak 90.0%, mean 70.0% over 4s"),
            (3, "Build RSS: peak 28.0 MiB, mean 26.5 MiB over 4s"),
        ] {
            assert!(
                rows.iter()
                    .any(|(k, line)| *k == key && line.contains(text)),
                "{rows:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn unknown_process_peaks_are_linked_not_grouped() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        for time in 1..=3 {
            let mut frame = sample(time);
            frame.procs[0].cpu = Some(10. * time as f32);
            frame.procs[0].stale = time == 3;
            db.record(&frame, 0)?;
        }
        assert!(db.summary()?.iter().any(|(k, line)| *k == 2
            && line.contains("Ungrouped CPU peak: worker")
            && line.ends_with("20.00% core")));
        Ok(())
    }
    #[test]
    fn summary_skips_missing_values_and_splits_reboots_time_jumps_and_stale_rows() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        for (index, time) in [0, 1, 2, 1, 1, 32, 33].into_iter().enumerate() {
            let mut frame = sample(time);
            if index == 6 {
                frame.boot = "boot-b".into();
            }
            frame.procs[0].app = Some(crate::identity::AppId {
                key: "a".into(),
                label: "Widget".into(),
                ..Default::default()
            });
            frame.procs[0].stale = index == 1;
            frame.system.cpu = (index != 1).then_some(40.);
            db.record(&frame, 0)?;
        }
        let rows = db.summary()?;
        assert!(rows[0].1.contains("2s covered, gaps: 4"));
        assert_eq!(rows.len(), 5);
        assert!(
            rows.iter()
                .skip(2)
                .all(|(_, line)| line.contains("mean unavailable"))
        );
        Ok(())
    }

    #[test]
    fn summary_stops_at_three_hundred_records_and_links_last_contiguous_change() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 7, 16)?;
        let tx = db.db.transaction()?;
        tx.execute(
            "INSERT INTO frames(stamp,weather,significant,payload) VALUES(0,'Clear',0,x'00')",
            [],
        )?;
        for time in 1..=300 {
            let mut frame = sample(time);
            frame.gap = u64::from(time == 296);
            frame.procs[0].cpu = Some(time as f32);
            frame.procs[0].app = Some(crate::identity::AppId {
                key: "a".into(),
                label: "App".into(),
                ..Default::default()
            });
            tx.execute(
                "INSERT INTO frames(stamp,weather,significant,payload) VALUES(?1,'Clear',?3,?2)",
                params![time, encode(&frame)?, CONTINUOUS],
            )?;
        }
        tx.commit()?;
        let rows = db.summary()?;
        assert_eq!(rows[0].0, 2);
        assert!(rows[0].1.contains("samples: 300, 298s covered"));
        assert!(
            rows.iter()
                .any(|(k, line)| *k == 301 && line.contains("296.0 -> 300.0% over 4s"))
        );
        Ok(())
    }

    #[test]
    fn app_fields_are_sanitized_without_merging_invalid_keys() -> Result<()> {
        let mut frame = sample(10);
        frame.procs[0].app = Some(crate::identity::AppId {
            key: "family:123".into(),
            label: "demo\u{202e}\n".into(),
            service: Some("User\u{200f} service".into()),
            evidence: "/private/example".into(),
            verified: true,
        });
        let mut invalid = frame.procs[0].clone();
        invalid.id.pid += 1;
        invalid.app.as_mut().ok_or("missing app")?.key = "key:/private".into();
        frame.procs.push(invalid);
        let stored = decode(&encode(&frame)?)?;
        let app = stored.procs[0].app.as_ref().ok_or("missing app")?;
        assert_eq!(app.label, "demo");
        assert_eq!(app.evidence, "[redacted]");
        assert_eq!(app.service.as_deref(), Some("User service"));
        assert!(stored.procs[1].app.is_none());
        Ok(())
    }

    #[test]
    fn a_settled_village_earns_its_title_from_recorded_residents() -> Result<()> {
        let tmp = tempdir()?;
        let mut db = Store::open(tmp.path(), 1, 16)?;
        let mut frame = sample(1);
        frame.procs = (0..24)
            .map(|i| {
                let mut p = frame.procs[0].clone();
                p.id = Id {
                    pid: 100 + i,
                    start: 12,
                };
                p.name = format!("worker{i}");
                p
            })
            .collect();
        db.record(&frame, 0)?;
        assert!(
            !db.achievements()?.iter().any(|a| a == "Settler"),
            "twenty-four residents are not a settled village"
        );
        let mut frame = sample(2);
        frame.procs = (0..25)
            .map(|i| {
                let mut p = frame.procs[0].clone();
                p.id = Id {
                    pid: 200 + i,
                    start: 12,
                };
                p.name = format!("settler{i}");
                p
            })
            .collect();
        db.record(&frame, 0)?;
        assert!(db.achievements()?.iter().any(|a| a == "Settler"));
        Ok(())
    }

    #[test]
    fn upgrade_preserves_v1_replay_favorites_and_utc_summaries() -> Result<()> {
        let tmp = tempdir()?;
        drop(v1(tmp.path())?);
        let mut db = Store::open(tmp.path(), 1, 16)?;
        assert_eq!(db.timeline()?, [(3, 5, true)]);
        assert_eq!(db.load(3)?.time, 5);
        let dex = db.dex()?;
        let entry = dex.first().ok_or("missing family")?;
        assert!(entry.favorite);
        assert_eq!(
            (entry.first, entry.last, entry.count, entry.variants),
            (1, 5, 2, 0)
        );
        assert_eq!(db.achievements()?, ["The Architect", "The Immortal"]);
        assert_eq!(db.journal()?, db.local_journal()?);
        assert_eq!(
            db.local_journal()?,
            [(3, "1970-01-01 UTC / Original discovery: 2".into())]
        );
        db.record(&sample(6), 0)?;
        drop(db);
        let mut db = Store::open(tmp.path(), 1, 16)?;
        assert_eq!(db.dex()?[0].variants, 1);
        assert_eq!(db.dex()?[0].count, 2);
        assert_eq!(db.local_journal()?.len(), 1);
        assert_eq!(db.achievements()?, ["The Architect", "The Immortal"]);
        Ok(())
    }

    #[test]
    fn migration_failure_rolls_back_schema_and_notes() -> Result<()> {
        let tmp = tempdir()?;
        let db = v1(tmp.path())?;
        db.execute_batch("CREATE TABLE utc_notes(unrelated TEXT)")?;
        assert!(Store::open(tmp.path(), 1, 16).is_err());
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
            1
        );
        assert!(db.prepare("SELECT * FROM variants").is_err());
        assert_eq!(
            db.query_row("SELECT total FROM notes", [], |r| r.get::<_, u32>(0))?,
            2
        );
        Ok(())
    }

    #[test]
    fn distinct_styles_and_achievements_survive_pruning_but_not_clear() -> Result<()> {
        let tmp = tempdir()?;
        let mut db = Store::open(tmp.path(), 1, 16)?;
        let mut frame = sample(1);
        frame.procs[0].kind = 6;
        frame.procs[0].stale = true;
        db.record(&frame, 0)?;
        assert!(db.achievements()?.is_empty());
        frame.procs = (1..=256)
            .map(|pid| Proc {
                id: Id { pid, start: 3 },
                name: "worker".into(),
                kind: 6,
                ..Proc::default()
            })
            .collect();
        db.record(&frame, 0)?;
        db.record(&frame, 0)?;
        assert_eq!(db.dex()?[0].variants, 8);
        assert_eq!(db.achievements()?, ["Ghost Hunter"]);
        db.record(&sample(367 * DAY), 0)?;
        drop(db);
        let mut db = Store::open(tmp.path(), 1, 16)?;
        assert_eq!(db.dex()?[0].variants, 9);
        assert_eq!(db.achievements()?, ["Ghost Hunter"]);
        assert!(db.local_journal()?.is_empty());
        db.clear()?;
        assert!(db.achievements()?.is_empty());
        db.record(&sample(1), 0)?;
        assert_eq!(db.dex()?[0].variants, 1);
        Ok(())
    }

    #[cfg(feature = "gui")]
    #[test]
    fn style_keys_distinguish_only_real_sprite_differences() {
        for kind in 0..8 {
            let mut images = HashMap::new();
            let mut keys = HashMap::new();
            for pid in 1..=1024 {
                let p = Proc {
                    id: Id { pid, start: 5 },
                    kind,
                    ..Proc::default()
                };
                let image = crate::art::sprite(kind, seed(p.id), 0, false, 0);
                let key = variant(&p);
                assert_eq!(*images.entry(key).or_insert(image), image, "kind {kind}");
                assert_eq!(*keys.entry(image).or_insert(key), key, "kind {kind}");
            }
        }
    }

    #[test]
    fn daylight_saving_days_use_each_samples_offset() -> Result<()> {
        let eastern = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0")?;
        for (midnight, hours) in [(1_741_496_400, 23), (1_762_056_000, 25)] {
            let next = midnight + hours * 3600;
            let (scope, day) = local_day(Some(&eastern), midnight)?;
            assert_eq!(scope, "local");
            assert_eq!(local_day(Some(&eastern), next - 1)?.1, day);
            assert_eq!(local_day(Some(&eastern), next)?.1, day + 1);
        }
        assert_eq!(local_day(Some(&eastern), 0)?.1, -1);
        Ok(())
    }

    #[test]
    fn local_midnight_splits_counters_without_changing_utc_links() -> Result<()> {
        let tmp = tempdir()?;
        let mut db = Store::open(tmp.path(), 1, 16)?;
        db.zone = Some(TimeZone::fixed(jiff::tz::Offset::from_seconds(19_800)?));
        let midnight = DAY - 19_800;
        db.record(&sample(midnight - 1), 1)?;
        db.record(&sample(midnight), 2)?;
        db.record(&sample(midnight + 1), 3)?;
        db.zone = None;
        let notes = db.local_journal()?;
        assert!(notes.contains(&(1, "1970-01-01 local / Observations dropped: 1".into())));
        assert!(notes.contains(&(3, "1970-01-02 local / Observations dropped: 5".into())));
        assert!(
            db.journal()?
                .contains(&(3, "1970-01-01 UTC / Observations dropped: 6".into()))
        );
        db.record(&sample(midnight + 2), 1)?;
        assert!(
            db.local_journal()?
                .contains(&(4, "1970-01-01 UTC / Observations dropped: 1".into()))
        );
        Ok(())
    }

    #[test]
    fn restart_preserves_identity_favorites_gaps_and_replay() -> Result<()> {
        let dir = tempdir()?;
        let mut store = Store::open(dir.path(), 7, 16)?;
        let mut observation = sample(10);
        store.record(&observation, 0)?;
        store.favorite("worker")?;
        drop(store);
        let mut store = Store::open(dir.path(), 7, 16)?;
        observation.time = 11;
        store.record(&observation, 0)?;
        let p = observation.procs.first_mut().ok_or("missing fixture")?;
        p.id.start += 1;
        p.age = 7 * DAY;
        p.state = 'Z';
        observation.time = 12;
        observation.weather = "Fog".into();
        store.record(&observation, 2)?;
        observation.boot = "boot-b".into();
        store.record(&observation, 0)?;
        assert_eq!(
            store.timeline()?,
            vec![(1, 10, true), (2, 11, false), (3, 12, true), (4, 12, false)]
        );
        let dex = store.dex()?;
        let entry = dex.first().ok_or("missing worker")?;
        assert_eq!(
            (entry.first, entry.last, entry.max_age, entry.count),
            (10, 12, 7 * DAY, 3)
        );
        assert!(entry.favorite);
        store.favorite("worker")?;
        assert!(!store.dex()?.first().ok_or("missing worker")?.favorite);
        assert!(store.favorite("unobserved").is_err());
        assert_eq!(
            serde_json::to_value(store.load(1)?)?,
            serde_json::to_value(sample(10))?
        );
        assert!(
            store
                .load(3)?
                .events
                .iter()
                .any(|e| e.contains("2 observations dropped"))
        );
        let notes = store.journal()?;
        assert_eq!(
            notes.iter().filter(|(_, s)| s.contains("zombie")).count(),
            1
        );
        assert!(
            notes
                .iter()
                .any(|(k, s)| *k == 3 && s.contains("seven days"))
        );
        assert!(notes.iter().any(|(k, s)| *k == 3 && s.contains("weather")));
        Ok(())
    }

    #[test]
    fn prune_clear_and_stale_observations_do_not_invent_encounters() -> Result<()> {
        let dir = tempdir()?;
        let mut db = Store::open(dir.path(), 1, 16)?;
        let mut stale = sample(0);
        stale.procs.first_mut().ok_or("missing fixture")?.stale = true;
        db.record(&stale, 0)?;
        assert!(db.dex()?.is_empty());
        db.record(&sample(10), 0)?;
        db.record(&sample(DAY + 11), 0)?;
        assert_eq!(db.timeline()?, vec![(3, DAY + 11, false)]);
        assert!(db.load(2).is_err());
        assert!(
            db.journal()?
                .iter()
                .any(|(k, s)| *k == 2 && s.contains("expired"))
        );
        assert_eq!(db.dex()?.first().ok_or("missing worker")?.count, 1);
        db.clear()?;
        assert!(db.timeline()?.is_empty());
        assert!(db.dex()?.is_empty());
        assert!(db.journal()?.is_empty());
        db.record(&sample(11), 0)?;
        assert_eq!(db.timeline()?, vec![(4, 11, true)]);
        Ok(())
    }

    #[test]
    fn private_export_no_overwrite_or_link_traversal() -> Result<()> {
        let tmp = tempdir()?;
        let dir = tmp.path().join("data");
        let mut db = Store::open(&dir, 7, 16)?;
        assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
        assert_eq!(db.path.metadata()?.mode() & 0o777, 0o600);
        let mut frame = sample(10);
        frame.procs.first_mut().ok_or("missing fixture")?.name = "/private/path\u{1b}".into();
        frame.events.push("alert\nresource".into());
        db.record(&frame, 0)?;
        db.record(&sample(11), 0)?;
        let path = tmp.path().join("out");
        db.export(&path)?;
        assert_eq!(path.metadata()?.mode() & 0o777, 0o600);
        let json = fs::read_to_string(&path)?;
        assert_eq!(json.lines().count(), 2);
        assert!(!json.contains("/private") && !json.contains("\\n"));
        for line in json.lines() {
            serde_json::from_str::<Sample>(line)?;
        }
        assert!(db.export(&path).is_err());
        let other = tmp.path().join("other");
        fs::create_dir(&other)?;
        symlink(&path, other.join("history.sqlite3"))?;
        assert!(Store::open(&other, 7, 16).is_err());
        assert_eq!(fs::read_to_string(path)?, json);
        Ok(())
    }

    #[test]
    fn refuse_foreign_future_or_damaged_databases_without_replacing() -> Result<()> {
        let dir = tempdir()?;
        let db = Store::open(dir.path(), 7, 16)?;
        db.db.pragma_update(None, "user_version", 42)?;
        let path = db.path.clone();
        drop(db);
        let original = fs::read(&path)?;
        assert!(Store::open(dir.path(), 7, 16).is_err());
        assert_eq!(fs::read(&path)?, original);
        fs::write(&path, b"damaged")?;
        assert!(Store::open(dir.path(), 7, 16).is_err());
        assert_eq!(fs::read(&path)?, b"damaged");
        fs::remove_file(&path)?;
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        Connection::open(&path)?.execute_batch("CREATE TABLE unrelated(v INTEGER)")?;
        let foreign = fs::read(&path)?;
        assert!(Store::open(dir.path(), 7, 16).is_err());
        assert_eq!(fs::read(&path)?, foreign);
        Ok(())
    }

    #[test]
    fn failed_batch_rolls_back_all_tables_and_malformed_frames_fail_closed() -> Result<()> {
        let tmp = tempdir()?;
        let mut db = Store::open(tmp.path(), 7, 16)?;
        db.db.execute_batch(
            "CREATE TEMP TRIGGER fail BEFORE INSERT ON notes
            BEGIN SELECT RAISE(ABORT,'injected failure'); END;",
        )?;
        assert!(db.record(&sample(1), 0).is_err());
        assert!(db.timeline()?.is_empty());
        assert!(db.dex()?.is_empty());
        db.db.execute_batch("DROP TRIGGER fail")?;
        db.record(&sample(1), 0)?;
        db.db.execute_batch("UPDATE frames SET payload=x'00'")?;
        assert!(db.load(1).is_err());
        let mut truncated = encode(&sample(1))?;
        truncated.pop();
        assert!(decode(&truncated).is_err());
        let mut invalid = sample(1);
        invalid.procs.first_mut().ok_or("missing fixture")?.kind = u8::MAX;
        assert!(decode(&encode(&invalid)?).is_err());
        Ok(())
    }

    #[test]
    fn grouped_encounters_and_daily_summaries_use_real_observations() -> Result<()> {
        let tmp = tempdir()?;
        let mut db = Store::open(tmp.path(), 7, 16)?;
        let mut frame = sample(DAY - 1);
        let mut sibling = frame.procs.first().ok_or("missing fixture")?.clone();
        sibling.id.pid += 1;
        sibling.age = 100;
        frame.procs.push(sibling);
        frame.events.push("alert churn".into());
        db.record(&frame, 0)?;
        frame.time = DAY;
        db.record(&frame, 0)?;
        db.record(&frame, 0)?;
        let dex = db.dex()?;
        let entry = dex.first().ok_or("missing worker")?;
        assert_eq!((entry.count, entry.max_age), (2, 100));
        let notes = db.journal()?;
        assert!(notes.iter().any(|(k, s)| *k == 1
            && s.contains("1970-01-01 UTC")
            && s.contains("alerts recorded: 1")));
        assert!(notes.iter().any(|(k, s)| *k == 3
            && s.contains("1970-01-02 UTC")
            && s.contains("alerts recorded: 2")));
        Ok(())
    }

    #[test]
    fn multiple_connections_and_sqlite_full_do_not_half_commit() -> Result<()> {
        let tmp = tempdir()?;
        let mut writer = Store::open(tmp.path(), 7, 16)?;
        let mut other = Store::open(tmp.path(), 7, 16)?;
        writer.record(&sample(1), 0)?;
        other.record(&sample(2), 0)?;
        assert_eq!(writer.dex()?.first().ok_or("missing worker")?.count, 1);
        let pages = live_pages(&writer.db)?;
        writer.db.pragma_update(None, "max_page_count", pages)?;
        let mut too_big = sample(3);
        too_big.procs = (1..=300)
            .map(|pid| Proc {
                id: Id { pid, start: 1 },
                name: format!("family-{pid}"),
                state: 'S',
                ..Proc::default()
            })
            .collect();
        let result = writer.record(&too_big, 0);
        let error = result.err().ok_or("expected disk-full error")?;
        assert_eq!(
            error
                .downcast_ref::<rusqlite::Error>()
                .and_then(rusqlite::Error::sqlite_error_code),
            Some(rusqlite::ErrorCode::DiskFull)
        );
        assert_eq!(other.timeline()?.len(), 2);
        assert_eq!(other.dex()?.len(), 1);
        other.record(&sample(4), 0)?;
        assert_eq!(writer.timeline()?.len(), 3);
        Ok(())
    }

    #[test]
    fn page_budget_reclaims_space_while_preserving_latest_frame() -> Result<()> {
        let tmp = tempdir()?;
        let mut db = Store::open(tmp.path(), 7, 1)?;
        let mut frame = sample(1);
        frame.events = (0..64)
            .map(|i| {
                (0..25)
                    .map(|j| {
                        format!(
                            "{:016x}",
                            (i * 25 + j + 1_u64).wrapping_mul(0x9e3779b97f4a7c15)
                        )
                    })
                    .collect()
            })
            .collect();
        for time in 1..=100 {
            frame.time = time;
            db.record(&frame, 0)?;
            assert!(db.bytes() <= MIB);
        }
        assert!(db.timeline()?.len() < 100);
        assert_eq!(db.load(100)?.time, 100);
        db.clear()?;
        assert!(db.bytes() < MIB / 4);
        Ok(())
    }
}
