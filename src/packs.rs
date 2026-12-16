use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fd::OwnedFd;
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use serde::Deserialize;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Pixels = [u32; 24 * 24];
const MAX_BYTES: u64 = 8192;
const MAX_INSTALLED: usize = 64;
const ACTIVE: &str = ".active";
const BUILTINS: [(&str, &str); 2] = [
    ("kiln", include_str!("../packs/kiln.toml")),
    ("pollen", include_str!("../packs/pollen.toml")),
];

#[derive(Clone, Debug)]
pub struct Pack {
    pub id: String,
    pub author: String,
    pub license: String,
    pub species: String,
    pub alt: String,
    rules: Vec<String>,
    habitat: u8,
    frames: Vec<(u64, Pixels)>,
    period: u64,
}

impl Pack {
    pub fn matches(&self, name: &str) -> bool {
        self.rules.iter().any(|rule| match rule.strip_suffix('*') {
            Some(prefix) => name
                .get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix)),
            None => name.eq_ignore_ascii_case(rule),
        })
    }

    pub fn sprite(&self, ms: u64) -> Pixels {
        let phase = ms % self.period;
        self.frames
            .iter()
            .find(|(end, _)| phase < *end)
            .map_or([0; 576], |(_, pixels)| *pixels)
    }

    pub fn habitat(&self) -> u8 {
        self.habitat
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u8,
    id: String,
    author: String,
    license: String,
    species: String,
    alt: String,
    processes: Vec<String>,
    habitat: u8,
    palette: BTreeMap<String, String>,
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    ms: u64,
    rows: Vec<String>,
}

fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn parse(text: &str) -> Result<Pack> {
    if text.len() as u64 > MAX_BYTES {
        return Err("pack exceeds 8 KiB".into());
    }
    let m: Manifest = toml::from_str(text).map_err(|error: toml::de::Error| {
        let offset = error.span().map_or(0, |span| span.start);
        format!("invalid pack TOML or schema at byte {offset}")
    })?;
    if m.format != 1 || !valid_id(&m.id) || m.habitat > 6 {
        return Err("unsupported format, invalid pack ID or habitat".into());
    }
    for field in [&m.author, &m.license, &m.species, &m.alt] {
        if field.trim().is_empty()
            || field.len() > 160
            || field.chars().any(|c| {
                c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        {
            return Err("invalid pack metadata".into());
        }
    }
    if !(1..=32).contains(&m.processes.len())
        || m.processes.iter().any(|rule| {
            rule.is_empty()
                || rule.len() > 64
                || !rule
                    .strip_suffix('*')
                    .unwrap_or(rule)
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
        })
    {
        return Err("invalid process rules".into());
    }
    if !(1..=16).contains(&m.palette.len()) || !(1..=8).contains(&m.frames.len()) {
        return Err("expected 1–16 colors and 1–8 frames".into());
    }
    let mut colors = [0_u32; 256];
    for (key, value) in m.palette {
        let [symbol] = key.as_bytes() else {
            return Err("invalid palette symbol".into());
        };
        if !symbol.is_ascii_alphanumeric()
            || value.len() != 6
            || !value.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("expected alphanumeric symbol and RRGGBB color".into());
        }
        let rgb = u32::from_str_radix(&value, 16)?;
        if rgb == 0 {
            return Err("000000 is reserved for transparency".into());
        }
        colors[usize::from(*symbol)] = rgb;
    }
    let mut frames = Vec::with_capacity(m.frames.len());
    let mut period = 0;
    for frame in m.frames {
        if !(150..=10_000).contains(&frame.ms)
            || frame.rows.len() != 24
            || frame.rows.iter().any(|r| r.len() != 24)
        {
            return Err("expected 24×24 frame and duration of 150–10000 ms".into());
        }
        let mut pixels = [0; 576];
        for (out, symbol) in pixels
            .iter_mut()
            .zip(frame.rows.iter().flat_map(|row| row.bytes()))
        {
            if symbol != b'.' {
                *out = colors[usize::from(symbol)];
                if *out == 0 {
                    return Err("undefined palette symbol".into());
                }
            }
        }
        if pixels.iter().all(|&p| p == 0) {
            return Err("empty frame".into());
        }
        period += frame.ms;
        frames.push((period, pixels));
    }
    Ok(Pack {
        id: m.id,
        author: m.author,
        license: m.license,
        species: m.species,
        alt: m.alt,
        rules: m.processes,
        habitat: m.habitat,
        frames,
        period,
    })
}

fn directory(path: &Path, create: bool) -> Result<Option<OwnedFd>> {
    if path.as_os_str().is_empty() {
        return Err("empty pack directory".into());
    }
    if path.components().any(|c| c == Component::ParentDir) {
        return Err("parent directory traversal is not allowed".into());
    }
    let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDONLY;
    let mut fd = fs::open(
        if path.is_absolute() { "/" } else { "." },
        flags,
        Mode::empty(),
    )?;
    for part in path.components() {
        let Component::Normal(name) = part else {
            continue;
        };
        fd = match fs::openat(&fd, name, flags, Mode::empty()) {
            Err(Errno::NOENT) if create => {
                match fs::mkdirat(&fd, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => (),
                    Err(e) => return Err(e.into()),
                }
                fs::openat(&fd, name, flags, Mode::empty())?
            }
            Err(Errno::NOENT) => return Ok(None),
            result => result?,
        };
    }
    Ok(Some(fd))
}

fn file_path(path: &Path) -> Result<(OwnedFd, &OsStr)> {
    if path.extension() != Some(OsStr::new("toml")) {
        return Err("pack path must end in .toml".into());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok((
        directory(parent, false)?.ok_or("directory not found")?,
        path.file_name().ok_or("missing filename")?,
    ))
}

fn regular_file(dir: &OwnedFd, name: &OsStr) -> Result<bool> {
    match fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Ok(false),
        Ok(stat) if fs::FileType::from_raw_mode(stat.st_mode) == fs::FileType::RegularFile => {
            Ok(true)
        }
        Ok(_) => Err("expected a regular file, not a link or special file".into()),
        Err(e) => Err(e.into()),
    }
}

fn read(dir: &OwnedFd, name: &OsStr) -> Result<Option<String>> {
    if !regular_file(dir, name)? {
        return Ok(None);
    }
    let flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOCTTY;
    let file = match fs::openat(dir, name, flags, Mode::empty()) {
        Err(Errno::NOENT) => return Ok(None),
        result => File::from(result?),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err("expected regular file up to 8 KiB".into());
    }
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err("pack exceeds 8 KiB".into());
    }
    Ok(Some(text))
}

fn write(dir: &OwnedFd, name: &OsStr, text: &str, replace: bool) -> Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let temp = format!(
        ".pack-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
    let mut file = File::from(fs::openat(dir, &temp, flags, Mode::RUSR | Mode::WUSR)?);
    let result = (|| -> Result<()> {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        let mode = if replace {
            RenameFlags::empty()
        } else {
            RenameFlags::NOREPLACE
        };
        fs::renameat_with(dir, &temp, dir, name, mode)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::unlinkat(dir, &temp, AtFlags::empty());
    }
    result
}

fn builtin(id: &str) -> Option<&'static str> {
    BUILTINS
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, text)| *text)
}

fn installed(dir: &OwnedFd) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for entry in fs::Dir::read_from(dir)? {
        let entry = entry?;
        if let Some(id) = entry
            .file_name()
            .to_str()
            .ok()
            .and_then(|s| s.strip_suffix(".toml"))
            && valid_id(id)
            && builtin(id).is_none()
        {
            if ids.len() >= MAX_INSTALLED {
                return Err("too many installed packs".into());
            }
            ids.push(id.to_owned());
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

fn load(dir: Option<&OwnedFd>, id: &str) -> Result<(Pack, String)> {
    if !valid_id(id) {
        return Err("invalid pack ID".into());
    }
    let text = match builtin(id) {
        Some(text) => text.to_owned(),
        None => read(
            dir.ok_or("pack not found")?,
            OsStr::new(&format!("{id}.toml")),
        )?
        .ok_or("pack not found")?,
    };
    let pack = parse(&text)?;
    if pack.id != id {
        return Err("pack ID does not match filename".into());
    }
    Ok((pack, text))
}

pub fn list(dir: &Path) -> Result<Vec<Pack>> {
    let mut packs = Vec::new();
    for (id, _) in BUILTINS {
        packs.push(load(None, id)?.0);
    }
    if let Some(fd) = directory(dir, false)? {
        for id in installed(&fd)? {
            if let Ok((pack, _)) = load(Some(&fd), &id) {
                packs.push(pack);
            }
        }
    }
    Ok(packs)
}

struct DirectoryLock<'a>(&'a OwnedFd);

impl<'a> DirectoryLock<'a> {
    fn acquire(fd: &'a OwnedFd) -> rustix::io::Result<Self> {
        fs::flock(fd, fs::FlockOperation::NonBlockingLockExclusive)?;
        Ok(Self(fd))
    }
}

impl Drop for DirectoryLock<'_> {
    fn drop(&mut self) {
        // A concurrent spawn can inherit the descriptor until exec. Release
        // the lock explicitly so that child cannot extend the critical section.
        let _ = fs::flock(self.0, fs::FlockOperation::Unlock);
    }
}

pub fn install(dir: &Path, path: &Path) -> Result<()> {
    let (parent, filename) = file_path(path)?;
    let text = read(&parent, filename)?.ok_or("pack not found")?;
    let pack = parse(&text)?;
    if builtin(&pack.id).is_some() {
        return Err("cannot replace a built-in pack".into());
    }
    let fd = directory(dir, true)?.ok_or("missing packs directory")?;
    let _lock = DirectoryLock::acquire(&fd)?;
    if installed(&fd)?.len() >= MAX_INSTALLED {
        return Err("pack catalog full".into());
    }
    write(&fd, OsStr::new(&format!("{}.toml", pack.id)), &text, false)
}

pub fn export(dir: &Path, id: &str, path: &Path) -> Result<()> {
    let (_, text) = load(directory(dir, false)?.as_ref(), id)?;
    let (parent, filename) = file_path(path)?;
    write(&parent, filename, &text, false)
}

fn selection(fd: &OwnedFd) -> Result<Option<String>> {
    let id = read(fd, OsStr::new(ACTIVE))?;
    if id.as_deref().is_some_and(|s| !valid_id(s)) {
        return Err("invalid active pack ID".into());
    }
    Ok(id)
}

fn deactivate(fd: &OwnedFd) -> Result<()> {
    match fs::unlinkat(fd, ACTIVE, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub fn remove(dir: &Path, id: &str) -> Result<()> {
    if !valid_id(id) || builtin(id).is_some() {
        return Err("expected an installed pack ID".into());
    }
    let fd = directory(dir, false)?.ok_or("pack not found")?;
    let _lock = DirectoryLock::acquire(&fd)?;
    let filename = format!("{id}.toml");
    if !regular_file(&fd, OsStr::new(&filename))? {
        return Err("pack not found".into());
    }
    if selection(&fd)?.as_deref() == Some(id) {
        deactivate(&fd)?;
    }
    fs::unlinkat(&fd, filename, AtFlags::empty())?;
    Ok(())
}

pub fn activate(dir: &Path, id: Option<&str>) -> Result<()> {
    let Some(fd) = directory(dir, id.is_some())? else {
        return Ok(());
    };
    let _lock = DirectoryLock::acquire(&fd)?;
    if let Some(id) = id {
        load(Some(&fd), id)?;
        write(&fd, OsStr::new(ACTIVE), id, true)
    } else {
        deactivate(&fd)
    }
}

pub fn active(dir: &Path) -> Result<Option<String>> {
    let Some(fd) = directory(dir, false)? else {
        return Ok(None);
    };
    let Some(id) = selection(&fd)? else {
        return Ok(None);
    };
    if builtin(&id).is_none() && !regular_file(&fd, OsStr::new(&format!("{id}.toml")))? {
        return Ok(None);
    }
    Ok(Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir, read_dir, read_to_string, remove_dir_all, write};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;

    const SAMPLE: &str = include_str!("../packs/lagoon.toml");

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Result<Self> {
            static ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "mochida-packs-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            create_dir(&path)?;
            write(path.join("sample.toml"), SAMPLE)?;
            Ok(Self(path))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = remove_dir_all(&self.0);
        }
    }

    #[test]
    fn builtins_match_names_and_loop_at_frame_boundaries() -> Result<()> {
        let pack = parse(builtin("kiln").ok_or("missing kiln")?)?;
        assert_eq!(pack.habitat(), 1);
        assert!(pack.matches("Cargo"));
        assert!(pack.matches("clang-18"));
        assert!(!pack.matches("cargo-run"));
        assert!(!pack.matches("火🔥"));
        let first = pack.sprite(0);
        assert!(first.contains(&0));
        assert!(first.contains(&0x372443));
        assert_eq!(first, pack.sprite(679));
        assert_ne!(first, pack.sprite(680));
        assert_eq!(first, pack.sprite(960));
        assert_eq!(pack.sprite(u64::MAX), pack.sprite(u64::MAX % 960));
        Ok(())
    }

    #[test]
    fn lifecycle_is_private_and_never_overwrites() -> Result<()> {
        let tmp = Scratch::new()?;
        let dir = tmp.0.join("packs");
        let sample = tmp.0.join("sample.toml");
        assert_eq!(list(&dir)?.len(), 2);
        assert_eq!(active(&dir)?, None);
        assert!(!dir.exists());
        install(&dir, &sample)?;
        assert_eq!(dir.metadata()?.permissions().mode() & 0o777, 0o700);
        let file = dir.join("lagoon.toml");
        assert_eq!(file.metadata()?.permissions().mode() & 0o777, 0o600);
        let packs = list(&dir)?;
        assert_eq!(packs.len(), 3);
        assert!(
            packs
                .iter()
                .any(|p| p.id == "lagoon" && p.matches("firefox"))
        );
        for _ in 0..8 {
            activate(&dir, Some("kiln"))?;
            assert_eq!(active(&dir)?.as_deref(), Some("kiln"));
            activate(&dir, None)?;
            assert_eq!(active(&dir)?, None);
            activate(&dir, Some("lagoon"))?;
        }
        assert!(activate(&dir, Some("unknown")).is_err());
        assert_eq!(active(&dir)?.as_deref(), Some("lagoon"));
        write(&sample, SAMPLE.replace("Lagoon drop", "Replacement"))?;
        assert!(install(&dir, &sample).is_err());
        assert_eq!(read_to_string(&file)?, SAMPLE);
        let copy = tmp.0.join("copy.toml");
        export(&dir, "lagoon", &copy)?;
        assert!(export(&dir, "pollen", &copy).is_err());
        assert_eq!(read_to_string(copy)?, SAMPLE);
        assert!(remove(&dir, "kiln").is_err());
        remove(&dir, "lagoon")?;
        assert_eq!(active(&dir)?, None);
        assert_eq!(read_dir(dir)?.count(), 0);
        Ok(())
    }

    #[test]
    fn malformed_documents_are_rejected() -> Result<()> {
        for (before, after) in [
            ("format = 1", "format = 2"),
            ("format = 1", "format = 1\nimage = '/etc/example'"),
            ("format = 1", "format = 1\nformat = 1"),
            ("lagoon", "../other"),
            ("firefox*", "fire*fox"),
            ("habitat = 3", "habitat = 7"),
            ("Mochida contributors", r"A\u001BB"),
            ("CC0-1.0", "  "),
            ("ms = 680", "ms = 0"),
            ("ms = 680", "ms = 10001"),
            ("........................", "..."),
            ("........................", ".......................x"),
            ("28294D", "000000"),
            ("28294D", "+00123"),
        ] {
            assert!(
                parse(&SAMPLE.replacen(before, after, 1)).is_err(),
                "{after}"
            );
        }
        let (head, frame) = SAMPLE
            .split_once("[[frames]]")
            .ok_or("missing example frame")?;
        let too_many = format!("{head}{}", format!("[[frames]]{frame}").repeat(9));
        assert!(too_many.len() < MAX_BYTES as usize);
        assert!(parse(&too_many).is_err());
        assert!(parse(&format!("{SAMPLE}#{}", " ".repeat(MAX_BYTES as usize))).is_err());
        assert!(parse(&format!("a = {}{}", "[".repeat(4000), "]".repeat(4000))).is_err());
        Ok(())
    }

    #[test]
    fn symlinks_traversal_and_unsupported_files_cannot_escape() -> Result<()> {
        let tmp = Scratch::new()?;
        let dir = tmp.0.join("packs");
        let sample = tmp.0.join("sample.toml");
        let alias = tmp.0.join("link");
        let link = tmp.0.join("link.toml");
        symlink(&tmp.0, &alias)?;
        symlink(&sample, &link)?;
        assert!(install(&dir, &link).is_err());
        assert!(install(&dir, &alias.join("sample.toml")).is_err());
        assert!(install(&alias.join("packs"), &sample).is_err());
        assert!(!dir.exists());
        install(&dir, &sample)?;
        assert!(export(&dir, "kiln", &link).is_err());
        assert!(export(&dir, "kiln", &alias.join("new.toml")).is_err());
        assert!(export(&dir, "kiln", &dir.join("../new.toml")).is_err());
        assert!(export(&dir, "kiln", &tmp.0.join("new.zip")).is_err());
        assert!(remove(&dir, "../sample").is_err());
        assert!(activate(&dir, Some("../sample")).is_err());
        assert_eq!(read_to_string(&sample)?, SAMPLE);
        assert!(!tmp.0.join("new.toml").exists());
        Ok(())
    }

    #[test]
    fn damaged_neighbors_are_isolated_and_invalid_imports_leave_no_files() -> Result<()> {
        let tmp = Scratch::new()?;
        let dir = tmp.0.join("packs");
        let sample = tmp.0.join("sample.toml");
        install(&dir, &sample)?;
        write(dir.join("bad.toml"), "broken")?;
        write(dir.join("mismatch.toml"), SAMPLE)?;
        symlink(&sample, dir.join("link.toml"))?;
        assert_eq!(list(&dir)?.len(), 3);
        for id in ["bad", "mismatch", "link"] {
            assert!(activate(&dir, Some(id)).is_err());
        }
        assert!(remove(&dir, "link").is_err());
        write(&sample, builtin("pollen").ok_or("missing pollen")?)?;
        assert!(install(&dir, &sample).is_err());
        write(&sample, [0xff; 64])?;
        assert!(install(&dir, &sample).is_err());
        write(&sample, [0; MAX_BYTES as usize + 1])?;
        assert!(install(&dir, &sample).is_err());
        assert_eq!(read_dir(&dir)?.count(), 4);
        assert_eq!(read_to_string(dir.join("lagoon.toml"))?, SAMPLE);
        Ok(())
    }

    #[test]
    fn full_catalog_rejects_new_entries_without_displacing_existing_packs() -> Result<()> {
        let tmp = Scratch::new()?;
        let dir = tmp.0.join("packs");
        create_dir(&dir)?;
        for i in 0..MAX_INSTALLED {
            write(
                dir.join(format!("p{i}.toml")),
                SAMPLE.replace("lagoon", &format!("p{i}")),
            )?;
        }
        assert!(install(&dir, &tmp.0.join("sample.toml")).is_err());
        assert_eq!(list(&dir)?.len(), MAX_INSTALLED + BUILTINS.len());
        remove(&dir, "p0")?;
        install(&dir, &tmp.0.join("sample.toml"))?;
        activate(&dir, Some("lagoon"))?;
        std::fs::remove_file(dir.join("lagoon.toml"))?;
        assert_eq!(active(&dir)?, None);
        Ok(())
    }
}
