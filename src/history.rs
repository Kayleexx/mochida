use crate::model::{SPECIES, Sample};
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::collections::HashMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DAY: u64 = 86_400;
const MIB: u64 = 1 << 20;
const FRAME_LIMIT: u64 = 16 * MIB;
const TIMELINE_LIMIT: i64 = 1_000_000;
const FAMILY_LIMIT: u64 = 65_536;
const APPLICATION_ID: u32 = 0x4d4f4348;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub kind: u8,
    pub first: u64,
    pub last: u64,
    pub count: u64,
    pub favorite: bool,
    pub max_age: u64,
}

pub struct Store {
    db: Connection,
    path: PathBuf,
    horizon: u64,
    soft_pages: u64,
}

fn initialize(db: &mut Connection) -> Result<()> {
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;",
    )?;
    let check: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err("history database damaged; preserve the directory before recovery".into());
    }
    let id: u32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if id == APPLICATION_ID && version == 1 {
        db.prepare("SELECT id,stamp,weather,significant,payload FROM frames LIMIT 0")?;
        db.prepare("SELECT name,kind,first,last,count,favorite,max_age FROM dex LIMIT 0")?;
        db.prepare("SELECT pid,start,boot,stamp FROM seen LIMIT 0")?;
        db.prepare("SELECT day,topic,frame,total FROM notes LIMIT 0")?;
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
    tx.execute_batch(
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
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    tx.commit()?;
    Ok(())
}

fn clean(text: &mut String, chars: usize) {
    text.retain(|c| {
        !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    });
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

fn sanitize(sample: &mut Sample) -> Result<()> {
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
        clean(&mut p.name, 128);
        if p.name.contains('/') || p.name.is_empty() {
            p.name = "[redacted]".into();
        }
        if p.state.is_control() {
            p.state = '?';
        }
    }
    Ok(())
}

fn encode(sample: &Sample) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(sample)?;
    if bytes.len() as u64 > FRAME_LIMIT {
        return Err("history observation exceeds decoded size limit".into());
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&bytes)?;
    Ok(encoder.finish()?)
}

fn decode(payload: &[u8]) -> Result<Sample> {
    let mut bytes = Vec::new();
    let mut decoder = GzDecoder::new(payload);
    (&mut decoder)
        .take(FRAME_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FRAME_LIMIT || !decoder.get_ref().is_empty() {
        return Err("invalid history checkpoint length".into());
    }
    let mut sample = serde_json::from_slice(&bytes)?;
    sanitize(&mut sample)?;
    Ok(sample)
}

fn observe(db: &Connection, sample: &Sample) -> Result<u64> {
    let bucket = sample.time / 300;
    let mut lookup =
        db.prepare_cached("SELECT stamp FROM seen WHERE pid=?1 AND start=?2 AND boot=?3")?;
    let mut mark =
        db.prepare_cached("INSERT OR REPLACE INTO seen(pid,start,boot,stamp) VALUES(?1,?2,?3,?4)")?;
    let mut families = HashMap::new();
    for p in &sample.procs {
        let start = p.id.start.to_be_bytes();
        let previous = lookup
            .query_row(params![p.id.pid, start, sample.boot], |r| {
                r.get::<_, u64>(0)
            })
            .optional()?;
        if p.stale && previous.is_none() {
            continue;
        }
        if previous != Some(bucket) {
            mark.execute(params![p.id.pid, start, sample.boot, bucket])?;
        }
        if p.stale {
            continue;
        }
        let (kind, count, age) = families.entry(&p.name).or_insert((p.kind, 0_u64, 0_u64));
        *kind = p.kind;
        *count += u64::from(previous.is_none());
        *age = (*age).max(p.age);
    }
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
            return Err("Petdex family capacity reached; export or clear history".into());
        }
    }
    Ok(discoveries)
}

fn summarize(
    db: &Connection,
    sample: &Sample,
    key: i64,
    discoveries: u64,
    dropped: u64,
    changed: bool,
) -> Result<()> {
    let mut note = db.prepare_cached(
        "INSERT INTO notes(day,topic,frame,total) VALUES(?1,?2,?3,?4)
         ON CONFLICT(day,topic) DO UPDATE SET total=total+excluded.total,frame=excluded.frame",
    )?;
    let day = sample.time / DAY;
    for (topic, count) in [
        ("New families discovered", discoveries),
        ("Observations dropped", dropped),
        ("Observed weather changes", u64::from(changed)),
        (
            "Resource alerts recorded",
            sample
                .events
                .iter()
                .filter(|event| event.starts_with("alert "))
                .count() as u64,
        ),
    ] {
        if count > 0 {
            note.execute(params![day, topic, key, count])?;
        }
    }
    let mut milestone =
        db.prepare_cached("INSERT OR IGNORE INTO notes(day,topic,frame,total) VALUES(?1,?2,?3,0)")?;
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
            sample
                .events
                .iter()
                .any(|event| event == "weather Fog -> Clear"),
        ),
        (
            "A gap in the logbook: some activity may have gone unseen.",
            sample
                .events
                .iter()
                .any(|event| event.starts_with("observation gap")),
        ),
    ] {
        if observed {
            milestone.execute(params![day, topic, key])?;
        }
    }
    Ok(())
}

fn live_pages(db: &Connection) -> Result<u64> {
    let pages: u64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
    let free: u64 = db.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
    Ok(pages.saturating_sub(free))
}

fn prune(db: &Connection, horizon: u64, soft_pages: u64) -> Result<()> {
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
        "DELETE FROM notes WHERE day<?1",
        [(latest / DAY).saturating_sub(365)],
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
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        prune(&tx, horizon, soft_pages)?;
        tx.commit()?;
        db.pragma_update(None, "max_page_count", soft_pages + soft_pages / 4)?;
        Ok(Self {
            db,
            path,
            horizon,
            soft_pages,
        })
    }

    pub fn record(&mut self, sample: &Sample, dropped: u64) -> Result<()> {
        let mut frame = sample.clone();
        if dropped > 0 {
            frame
                .events
                .push(format!("Recording gap: {dropped} observations dropped"));
        }
        sanitize(&mut frame)?;
        let payload = encode(&frame)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT weather FROM frames ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let changed = previous.is_some_and(|w| w != frame.weather);
        let discoveries = observe(&tx, &frame)?;
        let significant = changed
            || discoveries > 0
            || frame
                .events
                .iter()
                .any(|event| !event.starts_with("state ") && !event.starts_with("parent "));
        tx.execute(
            "INSERT INTO frames(stamp,weather,significant,payload) VALUES(?1,?2,?3,?4)",
            params![frame.time, frame.weather, significant, payload],
        )?;
        let key = tx.last_insert_rowid();
        summarize(&tx, &frame, key, discoveries, dropped, changed)?;
        prune(&tx, self.horizon, self.soft_pages)?;
        tx.commit()?;
        Ok(())
    }

    pub fn timeline(&mut self) -> Result<Vec<(i64, u64, bool)>> {
        let mut query = self
            .db
            .prepare("SELECT id,stamp,significant FROM frames ORDER BY id")?;
        Ok(query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn load(&mut self, key: i64) -> Result<Sample> {
        let payload: Vec<u8> = self.db.query_row(
            "SELECT payload FROM frames WHERE id=?1 AND length(payload)<=?2",
            params![key, 2 * FRAME_LIMIT],
            |r| r.get(0),
        )?;
        decode(&payload)
    }

    pub fn dex(&mut self) -> Result<Vec<Entry>> {
        let mut query = self.db.prepare(
            "SELECT name,kind,first,last,count,favorite,max_age FROM dex ORDER BY favorite DESC,name",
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
        let mut query = self.db.prepare(
            "SELECT frame,coalesce(date(day*86400,'unixepoch'), 'unknown date'),topic,total,
             EXISTS(SELECT 1 FROM frames WHERE id=frame)
             FROM notes ORDER BY day DESC,frame DESC,topic",
        )?;
        let rows = query.query_map([], |r| {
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
            Ok((r.get(0)?, format!("{date} UTC · {topic}{count}{suffix}")))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn export(&mut self, path: &Path) -> Result<()> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        let mut output = BufWriter::new(file);
        let mut query = self.db.prepare("SELECT payload FROM frames ORDER BY id")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let payload = row.get_ref(0)?.as_blob()?;
            serde_json::to_writer(&mut output, &decode(payload)?)?;
            output.write_all(b"\n")?;
        }
        output.flush()?;
        output.get_ref().sync_all()?;
        Ok(())
    }

    pub fn clear(&mut self) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "DELETE FROM frames; DELETE FROM notes; DELETE FROM dex; DELETE FROM seen;",
        )?;
        tx.commit()?;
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
