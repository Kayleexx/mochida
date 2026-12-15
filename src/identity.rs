use crate::{
    model::{Id, Proc, Sample},
    telemetry::{parse_stat, process_dir},
};
use rustix::fs::{Mode, OFlags, openat, readlinkat_raw};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::CStr,
    fs::{self, File, ReadDir},
    hash::{DefaultHasher, Hash, Hasher},
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppId {
    pub key: String,
    pub label: String,
    pub evidence: String,
    pub service: Option<String>,
    pub verified: bool,
}

fn fingerprint(identity: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    identity.hash(&mut hash);
    hash.finish()
}

fn family(identity: impl Hash, label: &str, evidence: &str, verified: bool) -> AppId {
    AppId {
        key: format!("a1-{:016x}", fingerprint(identity)),
        label: label.into(),
        evidence: evidence.into(),
        verified,
        service: None,
    }
}

const PROBES: usize = 16_384;
const DESKTOP_LIMIT: usize = 512;

type Pending = (Vec<PathBuf>, usize, Option<ReadDir>, Index, usize);

#[derive(Default)]
pub struct Resolver {
    cursor: usize,
    phase: u32,
    boot: String,
    cache: HashMap<Id, Cached>,
    members: HashMap<u32, Member>,
    desktop: Index,
    #[cfg(test)]
    extra: Vec<PathBuf>,
    local_dirs: usize,
    pending: Option<Pending>,
    refreshed: Option<Instant>,
}

struct Cached {
    stamp: u64,
    at: Instant,
}

struct Member {
    start: u64,
    key: String,
    executable: Option<u64>,
    coverage: Coverage,
}

#[derive(Default)]
enum Coverage {
    #[default]
    Absent,
    Matched,
    Uncertain,
}

struct Probe {
    app: Option<AppId>,
    helper: Option<&'static str>,
    complete: bool,
    executable: Option<u64>,
}

#[derive(Default, PartialEq)]
struct Index {
    labels: HashMap<String, String>,
    commands: HashMap<String, Option<String>>,
    /// Executable basenames whose desktop path is a wrapper — a script or a
    /// link that starts another file. Brave on Arch runs `/opt/brave-bin/brave`
    /// from the script `/usr/bin/brave`, so the absolute path alone cannot name
    /// it. Only wrappers are recorded here, and only when exactly one entry
    /// claims that basename: a name shared by two entries matches nothing,
    /// because a guess is worse than an unknown.
    wrappers: HashMap<String, Option<String>>,
    /// The desktop entry that owns each executable basename. A name is only
    /// matchable when exactly one entry claims it, so a second, different entry
    /// with the same basename takes the name away.
    claims: HashMap<String, String>,
    local: HashSet<String>,
}

/// Desktop directories in bounded precedence order: the fixture root first for
/// tests, then the system directory, then per-user and extra data directories.
/// Only a real `/proc` root reads the session's own directories; fixtures stay
/// hermetic.
fn desktop_dirs(root: &Path, extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(base) = root.parent() {
        dirs.push(base.join("usr/share/applications"));
    }
    dirs.extend_from_slice(extra);
    if root == Path::new("/proc") {
        if let Some(home) = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        {
            dirs.push(home.join("applications"));
        }
        let list = env::var_os("XDG_DATA_DIRS")
            .and_then(|v| v.to_str().map(str::to_owned))
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        for part in list.split(':').filter(|p| !p.is_empty()).take(4) {
            let path = Path::new(part).join("applications");
            if !dirs.contains(&path) {
                dirs.push(path)
            }
        }
    }
    dirs.truncate(8);
    dirs
}

/// The directories whose entries are user-controlled metadata rather than
/// system provenance. Only the session's own data home qualifies; entries from
/// `$XDG_DATA_DIRS` are installations and stay verified.
fn user_dir(root: &Path, dir: &Path) -> bool {
    if root != Path::new("/proc") {
        return false;
    }
    let home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    home.is_some_and(|home| dir == home.join("applications"))
}

impl Resolver {
    fn extra(&self) -> &[PathBuf] {
        #[cfg(test)]
        {
            &self.extra
        }
        #[cfg(not(test))]
        {
            &[]
        }
    }

    fn publish(&mut self, index: Index) {
        if self.desktop != index {
            self.desktop = index;
            self.cache.clear();
        }
    }

    fn refresh(&mut self, root: &Path) {
        if self.pending.is_none() {
            if self
                .refreshed
                .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
            {
                return;
            }
            self.refreshed = Some(Instant::now());
            let dirs = desktop_dirs(root, self.extra());
            self.local_dirs = self.extra().len();
            self.pending = Some((dirs, 0, None, Index::default(), 0));
        }
        let Some((dirs, cursor, entries, index, count)) = self.pending.as_mut() else {
            return;
        };
        for _ in 0..16 {
            if entries.is_none() {
                let Some(dir) = dirs.get(*cursor) else {
                    let ready = std::mem::take(index);
                    self.pending = None;
                    self.publish(ready);
                    return;
                };
                *cursor += 1;
                *entries = fs::read_dir(dir).ok();
                if entries.is_none() {
                    // An unreadable directory could shadow a system entry, so
                    // command matches stop being trustworthy.
                    if dir.exists() {
                        index.commands.clear();
                        index.wrappers.clear();
                        index.claims.clear();
                    }
                    continue;
                }
            }
            let Some(entry) = entries.as_mut().and_then(Iterator::next) else {
                *entries = None;
                continue;
            };
            match entry {
                Ok(entry) if *count < DESKTOP_LIMIT => {
                    *count += 1;
                    // Fixture-injected directories are user metadata in tests;
                    // otherwise only the session's own data home qualifies.
                    let local = *cursor > 1
                        && (*cursor <= self.local_dirs + 1 || user_dir(root, &dirs[*cursor - 1]));
                    index.add(&entry.path(), local, root);
                }
                _ => {
                    index.commands.clear();
                    index.wrappers.clear();
                    index.claims.clear()
                }
            }
        }
    }

    pub fn resolve(&mut self, root: &Path, s: &mut Sample) {
        self.resolve_scan(root, s, &[]);
    }

    pub(crate) fn resolve_scan(&mut self, root: &Path, s: &mut Sample, unreadable: &[u32]) {
        self.refresh(root);
        s.uncertain_families.clear();
        s.identity_incomplete =
            s.enumeration_incomplete || !unreadable.is_empty() || s.procs.len() > PROBES;
        for p in &mut s.procs {
            s.identity_incomplete |= p.stale;
            p.app = None;
        }
        let n = s.procs.len();
        let mut helpers = Vec::new();
        let mut parents = HashMap::new();
        let mut buf = Vec::with_capacity(1024);
        let mut next = HashMap::with_capacity(self.cache.len());
        if self.boot != s.boot || s.has_gap() || s.enumeration_incomplete || n == 0 {
            self.cache.clear();
            self.members.clear();
            self.boot.clone_from(&s.boot);
        }
        if n == 0 || s.enumeration_incomplete {
            return;
        }
        self.phase = (self.phase + 1) % 4;
        let now = Instant::now();
        for k in 0..n.min(PROBES) {
            let i = (self.cursor + k) % n;
            let p = &mut s.procs[i];
            if p.stale || matches!(p.kind, 5 | 6) {
                continue;
            }
            let stamp = fingerprint((&p.name, p.uid, p.parent));
            let cached = self.cache.remove(&p.id).filter(|entry| {
                let sleeping_unknown = matches!(p.state, 'S' | 'I') && p.cpu == Some(0.);
                entry.stamp == stamp
                    && (sleeping_unknown || p.id.pid % 4 != self.phase)
                    && now.duration_since(entry.at)
                        < Duration::from_secs(if sleeping_unknown {
                            8 + u64::from(p.id.pid % 5)
                        } else {
                            12
                        })
            });
            if let Some(entry) = cached {
                next.insert(p.id, entry);
                continue;
            }
            let Some(entry) = self.probe(root, p, &mut buf) else {
                s.identity_incomplete = true;
                continue;
            };
            s.identity_incomplete |= !entry.complete;
            if let Some(app) = entry.app {
                self.remember(p.id, &app, entry.executable);
                p.app = Some(app);
                parents.insert(p.id.pid, i);
            } else if let Some(browser) = entry.helper {
                helpers.push((i, browser, entry.executable));
            } else if entry.complete && !self.members.contains_key(&p.id.pid) {
                next.insert(p.id, Cached { stamp, at: now });
            }
        }
        self.cursor = (self.cursor + n.min(PROBES)) % n;
        self.cache = next;
        for (i, browser, executable) in helpers {
            let child = &s.procs[i];
            let Some(&j) = parents.get(&child.parent) else {
                continue;
            };
            let parent = &s.procs[j];
            if child.uid.is_some()
                && child.uid == parent.uid
                && child.id.start >= parent.id.start
                && let Some(app) = &parent.app
                && app.verified
                && app.service.is_none()
                && app.key == builtin(browser).key
            {
                self.remember(child.id, app, executable);
                s.procs[i].app = Some(AppId {
                    evidence: "Helper executable + parent".into(),
                    verified: false,
                    ..app.clone()
                });
            }
        }
        self.coverage(s, unreadable);
    }

    fn remember(&mut self, id: Id, app: &AppId, executable: Option<u64>) {
        self.members
            .entry(id.pid)
            .and_modify(|member| {
                member.start = id.start;
                if member.key != app.key {
                    member.key.clone_from(&app.key);
                }
                member.executable = executable;
                member.coverage = Coverage::Matched;
            })
            .or_insert_with(|| Member {
                start: id.start,
                key: app.key.clone(),
                executable,
                coverage: Coverage::Matched,
            });
    }

    fn coverage(&mut self, s: &mut Sample, unreadable: &[u32]) {
        for p in &s.procs {
            if p.app.is_none()
                && let Some(member) = self.members.get_mut(&p.id.pid)
                && member.start == p.id.start
            {
                member.coverage = Coverage::Uncertain;
            }
        }
        for pid in unreadable {
            if let Some(member) = self.members.get_mut(pid) {
                member.coverage = Coverage::Uncertain;
            }
        }
        let mut keys = HashSet::new();
        self.members
            .retain(|_, m| match std::mem::take(&mut m.coverage) {
                Coverage::Absent => false,
                Coverage::Matched => true,
                Coverage::Uncertain => {
                    if !keys.contains(&m.key) {
                        keys.insert(m.key.clone());
                    }
                    true
                }
            });
        s.uncertain_families.extend(keys);
        s.identity_incomplete |= !s.uncertain_families.is_empty();
        s.uncertain_families.sort_unstable();
    }

    fn probe(&self, root: &Path, p: &Proc, buf: &mut Vec<u8>) -> Option<Probe> {
        let dir = process_dir(&root.join(p.id.pid.to_string())).ok()?;
        let mut link = [0; 1024];
        let exe = readlinkat_raw(&dir, c"exe", &mut link[..])
            .ok()
            .filter(|&size| size < link.len())
            .and_then(|size| str::from_utf8(&link[..size]).ok());
        if exe.is_some_and(|path| path.ends_with(" (deleted)")) {
            return None;
        }
        let previous = self
            .members
            .get(&p.id.pid)
            .filter(|m| m.start == p.id.start);
        if exe.is_none() && previous.is_some_and(|m| m.executable.is_some()) {
            return None;
        }
        let mut complete = true;
        let app = if let Some(label) = exe.and_then(known) {
            Some(builtin(label))
        } else {
            let unit = read(&dir, c"cgroup", buf)
                .and_then(|bytes| str::from_utf8(bytes).ok())
                .and_then(cgroup);
            if unit.is_none() && previous.is_some_and(|m| m.executable.is_none()) {
                return None;
            }
            let app = self.desktop.identify(exe, unit);
            complete = app.is_some() || (exe.is_some() && unit.is_some());
            app
        };
        let helper = match exe {
            Some("/usr/lib/firefox/plugin-container") => Some("Firefox"),
            Some("/opt/google/chrome/chrome_crashpad_handler") => Some("Google Chrome"),
            Some("/usr/lib/chromium/chrome_crashpad_handler") => Some("Chromium"),
            _ => None,
        };
        if app.is_some() || helper.is_some() {
            let last = parse_stat(read(&dir, c"stat", buf)?)?;
            if last.id != p.id || last.name != p.name || last.parent != p.parent {
                return None;
            }
        }
        let executable = if let Some(a) = &app
            && (!a.verified || a.service.is_some())
        {
            if a.service.is_some()
                && previous
                    .and_then(|m| m.executable)
                    .is_some_and(|old| Some(old) == exe.map(fingerprint))
            {
                return None;
            }
            None
        } else {
            exe.map(fingerprint)
        };
        Some(Probe {
            complete,
            app,
            helper,
            executable,
        })
    }
}

fn read<'a>(dir: &File, name: &CStr, buf: &'a mut Vec<u8>) -> Option<&'a [u8]> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(openat(dir, name, flags, Mode::empty()).ok()?);
    buf.clear();
    file.take(8193).read_to_end(buf).ok()?;
    (buf.len() <= 8192).then_some(buf)
}

fn cgroup(text: &str) -> Option<&str> {
    text.lines().find_map(|line| {
        let (id, fields) = line.split_once(':')?;
        let (controllers, path) = fields.split_once(':')?;
        let valid = (id == "0" && controllers.is_empty())
            || (id.parse::<u32>().is_ok() && controllers == "name=systemd");
        (valid && path.starts_with('/')).then_some(path)
    })
}

fn builtin(label: &str) -> AppId {
    family(("builtin", label), label, "Executable", true)
}

fn known(exe: &str) -> Option<&'static str> {
    Some(match exe {
        "/usr/bin/firefox"
        | "/usr/lib/firefox/firefox"
        | "/usr/lib/firefox/firefox-bin"
        | "/usr/lib/firefox-esr/firefox-esr"
        | "/opt/firefox/firefox" => "Firefox",
        "/opt/google/chrome/chrome" | "/usr/bin/google-chrome" => "Google Chrome",
        "/usr/bin/chromium"
        | "/usr/lib/chromium/chromium"
        | "/usr/lib/chromium-browser/chromium-browser" => "Chromium",
        "/opt/brave.com/brave/brave" => "Brave",
        "/usr/share/code/code" => "Visual Studio Code",
        "/usr/bin/mochida" => "Mochida",
        _ => return None,
    })
}

/// A desktop entry can name a launcher rather than a program: a shell script or
/// a symlink whose target has a different name. Following it is the only way to
/// connect `/usr/bin/brave` to the browser that actually runs as
/// `/opt/brave-bin/brave`, and it is a fact of the filesystem, not a guess.
fn launches_elsewhere(root: &Path, exe: &str) -> bool {
    // Fixtures keep the same tree under their own root, so the probe follows
    // the executable inside it rather than touching the host's own files.
    let probe = if root == Path::new("/proc") {
        PathBuf::from(exe)
    } else {
        root.join(exe.trim_start_matches('/'))
    };
    let path = probe.as_path();
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return fs::read_link(path)
            .ok()
            .and_then(|t| {
                t.file_name()
                    .map(|n| n != path.file_name().unwrap_or_default())
            })
            .unwrap_or(true);
    }
    let Ok(file) = File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
    else {
        return false;
    };
    let mut head = [0u8; 2];
    use std::io::Read as _;
    file.take(2).read_exact(&mut head).is_ok() && &head == b"#!"
}

fn identifier(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn command(exec: &str) -> Option<String> {
    let mut words = exec.split_ascii_whitespace();
    let token = words.next()?;
    let name = token.rsplit('/').next()?;
    if words.any(|word| !matches!(word, "%u" | "%U" | "%f" | "%F"))
        || !identifier(name)
        || [
            "python", "java", "node", "electron", "perl", "ruby", "php", "wine", "lua",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || matches!(
            name,
            "env"
                | "flatpak"
                | "snap"
                | "sh"
                | "dash"
                | "bash"
                | "zsh"
                | "fish"
                | "busybox"
                | "server"
                | "xdg-open"
                | "gio"
        )
    {
        return None;
    }
    if name == token {
        Some(format!("/usr/bin/{name}"))
    } else {
        (token.len() <= 256
            && token.starts_with('/')
            && token[1..].split('/').count() >= 2
            && token[1..]
                .split('/')
                .all(|part| identifier(part) && !matches!(part, "." | "..")))
        .then(|| token.into())
    }
}

impl Index {
    fn add(&mut self, path: &Path, local: bool, root: &Path) -> Option<()> {
        let id = path.file_name()?.to_str()?.strip_suffix(".desktop")?;
        if !identifier(id) {
            return None;
        }
        let file = File::options()
            .read(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(path)
            .ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut text = String::new();
        file.take(16385).read_to_string(&mut text).ok()?;
        if text.len() > 16384 {
            return None;
        }
        let mut lines = text.lines().skip_while(|l| *l != "[Desktop Entry]");
        lines.next()?;
        let mut label = None;
        let mut exec = None;
        let mut application = false;
        for line in lines.take_while(|l| !l.starts_with('[')) {
            match line.split_once('=') {
                Some(("Type", "Application")) => application = true,
                Some(("Hidden", "true")) => return None,
                Some(("Name", name)) => label = Some(name.trim()),
                Some(("Exec", cmd)) => exec = command(cmd),
                _ => (),
            }
        }
        let name = label?;
        if !application
            || !(1..=64).contains(&name.len())
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || " .-+&()_".contains(c))
        {
            return None;
        }
        if local {
            self.local.insert(id.into());
        }
        self.labels.insert(id.into(), name.into());
        if let Some(exe) = exec {
            if let Some(base) = exe.rsplit('/').next() {
                // Two entries naming the same program leave the basename
                // unusable, and so does one entry that names a real binary:
                // only a lone entry whose path merely launches another file
                // can speak for that basename. Counting every claim means the
                // order the entries are read in cannot change the answer.
                // The same entry can be read twice — a user copy overrides the
                // system one — so only a different entry takes the name away.
                match self.claims.get(base) {
                    None => {
                        self.claims.insert(base.to_owned(), id.to_owned());
                        if launches_elsewhere(root, &exe) {
                            self.wrappers.insert(base.to_owned(), Some(id.into()));
                        }
                    }
                    Some(owner) if owner == id => (),
                    Some(_) => {
                        self.wrappers.insert(base.to_owned(), None);
                    }
                }
            }
            self.commands
                .entry(exe)
                .and_modify(|v| *v = None)
                .or_insert_with(|| Some(id.into()));
        }
        Some(())
    }

    fn identify(&self, exe: Option<&str>, group: Option<&str>) -> Option<AppId> {
        let path = group.unwrap_or_default();
        let unit = path.rsplit('/').next()?;
        let scope = unit.strip_prefix("app-").and_then(|name| {
            if let Some(scope) = name.strip_suffix(".scope") {
                let (id, instance) = scope.rsplit_once('-')?;
                (!instance.is_empty() && instance.bytes().all(|b| b.is_ascii_hexdigit()))
                    .then_some(id)
            } else {
                name.strip_suffix(".service")?.split('@').next()
            }
        });
        if let Some(id) = scope.and_then(|s| s.strip_prefix("flatpak-"))
            && identifier(id)
            && id.split('.').all(|part| !part.is_empty())
            && id.split('.').count() >= 3
        {
            let label = match id {
                "org.mozilla.firefox" => Some("Firefox"),
                "org.chromium.Chromium" => Some("Chromium"),
                "com.google.Chrome" => Some("Google Chrome"),
                "com.visualstudio.code" => Some("Visual Studio Code"),
                _ => self.labels.get(id).map(String::as_str),
            };
            return Some(family(
                ("flatpak", id),
                label.unwrap_or("Flatpak app"),
                "Flatpak scope",
                false,
            ));
        }
        if let Some(id) = exe
            .and_then(|e| self.commands.get(e))
            .and_then(Option::as_deref)
        {
            let local = self.local.contains(id);
            return Some(family(
                ("desktop", id),
                self.labels.get(id)?,
                if local {
                    "User desktop entry + executable"
                } else {
                    "Desktop entry + executable"
                },
                !local,
            ));
        }
        if let Some(id) = exe
            .and_then(|e| e.rsplit('/').next())
            .filter(|base| {
                self.claims.get(*base).is_some_and(|owner| {
                    self.wrappers.get(*base).and_then(Option::as_deref) == Some(owner)
                })
            })
            .and_then(|base| self.wrappers.get(base))
            .and_then(Option::as_deref)
        {
            return Some(family(
                ("desktop", id),
                self.labels.get(id)?,
                "Desktop entry wrapper",
                false,
            ));
        }
        if let Some(scope) = scope
            && exe.is_none()
        {
            let id = scope
                .strip_prefix("gnome-")
                .or_else(|| scope.strip_prefix("KDE-"))
                .unwrap_or(scope);
            if let Some(label) = match id {
                "firefox" | "org.mozilla.firefox" => Some("Firefox"),
                "chromium" | "org.chromium.Chromium" => Some("Chromium"),
                "google-chrome" | "com.google.Chrome" => Some("Google Chrome"),
                "code" | "com.visualstudio.code" => Some("Visual Studio Code"),
                _ => None,
            } {
                return Some(AppId {
                    verified: false,
                    evidence: "Application scope".into(),
                    ..builtin(label)
                });
            }
            if let Some(label) = self.labels.get(id) {
                return Some(family(("desktop", id), label, "Application scope", false));
            }
        }
        if let Some(service) = unit.strip_suffix(".service")
            && !service.is_empty()
            && !service.starts_with("user@")
            && !service.starts_with("app-")
            && (path.starts_with("/system.slice/") || path.starts_with("/user.slice/"))
        {
            let kind = if path.starts_with("/user.slice/") {
                "User service"
            } else {
                "System service"
            };
            let label = match service {
                "pipewire" => "PipeWire",
                "wireplumber" => "WirePlumber",
                "dbus" | "dbus-broker" => "D-Bus",
                "ssh" | "sshd" => "OpenSSH",
                "nginx" => "nginx",
                "NetworkManager" => "NetworkManager",
                "docker" => "Docker",
                "postgresql" => "PostgreSQL",
                _ => kind,
            };
            let mut app = family(("service", path), label, "Service cgroup", true);
            app.service = Some(kind.into());
            return Some(app);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io, os::unix::fs::symlink};

    const FIREFOX: &str = "/usr/lib/firefox/firefox";
    const HELPER: &str = "/usr/lib/firefox/plugin-container";
    const CHROME: &str = "/opt/google/chrome/chrome";

    fn process(root: &Path, pid: u32, parent: u32, exe: &str, group: &str) -> io::Result<Proc> {
        let dir = root.join(pid.to_string());
        fs::create_dir_all(&dir)?;
        let p = Proc {
            id: Id {
                pid,
                start: u64::from(pid),
            },
            name: "worker".into(),
            uid: Some(1000),
            parent,
            ..Proc::default()
        };
        stat(root, &p)?;
        if !exe.is_empty() {
            symlink(exe, dir.join("exe"))?;
        }
        if !group.is_empty() {
            fs::write(dir.join("cgroup"), format!("0::{group}\n"))?;
        }
        Ok(p)
    }

    fn stat(root: &Path, p: &Proc) -> io::Result<()> {
        let text = format!(
            "{} ({}) S {} 5 6 7 -1 0 10 11 12 13 1000 45 16 17 20 -1 3 21 {} 123456 12 25\n",
            p.id.pid, p.name, p.parent, p.id.start
        );
        fs::write(root.join(p.id.pid.to_string()).join("stat"), text)
    }

    fn app(p: &Proc) -> io::Result<&AppId> {
        p.app
            .as_ref()
            .ok_or_else(|| io::Error::other("missing app"))
    }

    #[test]
    fn family_coverage_unrelated_stale_row_preserves_firefox_alert() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut firefox = process(root, 7, 1, FIREFOX, "/")?;
        firefox.cpu = Some(150.);
        let mut s = Sample {
            procs: vec![
                firefox,
                Proc {
                    stale: true,
                    ..Proc::default()
                },
            ],
            ..Sample::default()
        };
        let rules = crate::watch::Rules {
            families: vec![builtin("Firefox").key],
            ..Default::default()
        };
        let mut engine = crate::watch::Engine::default();
        let mut resolver = Resolver::default();
        let mut alerts = Vec::new();
        for time in 1..=6 {
            s.time = time;
            resolver.resolve(root, &mut s);
            alerts.extend(engine.evaluate(&s, &rules));
        }
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].title, "High CPU");
        assert_eq!(alerts[0].time, 4);
        Ok(())
    }

    #[test]
    fn family_coverage_exe_loss_is_not_departure() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample {
            procs: vec![process(root, 2, 1, FIREFOX, "/")?],
            ..Sample::default()
        };
        let rules = crate::watch::Rules {
            families: vec![builtin("Firefox").key],
            ..Default::default()
        };
        let mut engine = crate::watch::Engine::default();
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        engine.evaluate(&s, &rules);
        fs::remove_file(root.join("2/exe"))?;
        for time in 1..=90 {
            s.time = time;
            resolver.resolve(root, &mut s);
            let alerts = engine.evaluate(&s, &rules);
            assert!(alerts.is_empty(), "{alerts:?}");
            assert!(s.procs[0].app.is_none());
            assert!(s.family_uncertain(&rules.families[0]));
        }
        symlink(FIREFOX, root.join("2/exe"))?;
        s.time += 1;
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Firefox");
        assert!(!s.family_uncertain(&rules.families[0]));
        assert!(engine.evaluate(&s, &rules).is_empty());
        s.procs.clear();
        s.time += 1;
        resolver.resolve(root, &mut s);
        let alerts = engine.evaluate(&s, &rules);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].title, "No longer observed");
        Ok(())
    }

    #[test]
    fn lost_positive_evidence_never_survives_as_a_fresh_match() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample {
            procs: vec![
                process(root, 7, 1, FIREFOX, "/system.slice/private.service")?,
                process(root, 8, 1, "", "/system.slice/pipewire.service")?,
                process(root, 9, 7, HELPER, "/")?,
                process(root, 10, 1, CHROME, "/")?,
            ],
            ..Sample::default()
        };
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        let firefox = app(&s.procs[0])?.key.clone();
        let service = app(&s.procs[1])?.key.clone();
        assert_eq!(app(&s.procs[2])?.key, firefox);
        let exe = root.join("7/exe");
        fs::remove_file(&exe)?;
        fs::remove_file(root.join("8/cgroup"))?;
        for target in [None, Some(format!("{FIREFOX} (deleted)"))] {
            if let Some(link) = target {
                symlink(link, &exe)?;
            }
            resolver.resolve(root, &mut s);
            assert!(s.procs[..3].iter().all(|p| p.app.is_none()));
            assert!(s.family_uncertain(&firefox));
            assert!(s.family_uncertain(&service));
            assert_eq!(s.uncertain_families.len(), 2);
            assert!(!s.family_uncertain(&app(&s.procs[3])?.key));
        }
        fs::remove_file(&exe)?;
        symlink(CHROME, &exe)?;
        fs::write(root.join("8/cgroup"), "0::/system.slice/nginx.service\n")?;
        s.procs[2].id.start += 1;
        stat(root, &s.procs[2])?;
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Google Chrome");
        assert_eq!(app(&s.procs[1])?.label, "nginx");
        assert!(s.procs[2].app.is_none());
        assert!(s.uncertain_families.is_empty());
        for discontinuity in ["gap", "boot"] {
            resolver.resolve(root, &mut s);
            s.procs[0].stale = true;
            resolver.resolve(root, &mut s);
            assert!(s.family_uncertain(&builtin("Google Chrome").key));
            if discontinuity == "gap" {
                s.gap = 1;
            } else {
                s.boot = "other".into();
            }
            resolver.resolve(root, &mut s);
            assert!(s.uncertain_families.is_empty());
            s.procs[0].stale = false;
            s.gap = 0;
        }
        Ok(())
    }

    #[test]
    fn browser_children_require_executable_and_matching_parent() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample {
            procs: vec![
                process(root, 11, 10, HELPER, "")?,
                process(root, 10, 1, FIREFOX, "")?,
                process(root, 12, 11, FIREFOX, "")?,
                process(root, 13, 10, CHROME, "")?,
                process(root, 14, 13, HELPER, "")?,
                process(root, 15, 10, "/usr/bin/python3", "")?,
                process(root, 16, 10, "/home/private/firefox", "")?,
                process(root, 17, 10, "", "")?,
                process(root, 9, 10, HELPER, "")?,
                process(root, 18, 10, HELPER, "")?,
            ],
            ..Sample::default()
        };
        s.procs[9].uid = Some(99);
        s.procs[2].name = "Web Content".into();
        stat(root, &s.procs[2])?;
        Resolver::default().resolve(root, &mut s);
        let p = &s.procs;
        assert_eq!(app(&p[0])?.key, app(&p[1])?.key);
        assert!(!app(&p[0])?.verified);
        assert!(app(&p[1])?.verified);
        assert_eq!(app(&p[1])?.label, "Firefox");
        assert_eq!(app(&p[1])?.key, app(&p[2])?.key);
        assert_ne!(app(&p[1])?.key, app(&p[3])?.key);
        assert!(p[4..].iter().all(|p| p.app.is_none()));
        Ok(())
    }

    #[test]
    fn pid_reuse_comm_exec_and_permission_changes() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample {
            procs: vec![process(root, 7, 1, FIREFOX, "")?],
            ..Sample::default()
        };
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Firefox");
        let exe = root.join("7/exe");
        fs::remove_file(&exe)?;
        symlink(CHROME, &exe)?;
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Google Chrome");
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Google Chrome");
        s.procs[0].id.start += 1;
        resolver.resolve(root, &mut s);
        assert!(s.procs[0].app.is_none());
        stat(root, &s.procs[0])?;
        s.procs[0].name = "renamed".into();
        resolver.resolve(root, &mut s);
        assert!(s.procs[0].app.is_none());
        stat(root, &s.procs[0])?;
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Google Chrome");
        s.procs[0].stale = true;
        resolver.resolve(root, &mut s);
        assert!(s.procs[0].app.is_none());
        s.procs[0].stale = false;
        fs::remove_file(&exe)?;
        resolver.resolve(root, &mut s);
        assert!(s.procs[0].app.is_none());
        Ok(())
    }

    #[test]
    fn services_scopes_flatpak_and_redaction() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let units = [
            "/system.slice/private@secret.service",
            "/system.slice/private@other.service",
            "/user.slice/user-1000.slice/user@1000.service/app.slice/pipewire.service",
            "/user.slice/app-flatpak-org.mozilla.firefox-42.scope",
            "/user.slice/app-flatpak-org.mozilla.firefox-67.scope",
            "/user.slice/app-flatpak-org.private.secret-12.scope",
            "/user.slice/app-gnome-firefox-76.scope",
            "/user.slice/user@1000.service",
            "/user.slice/session-12.scope",
            "/system.slice/not-a-service.slice",
            "/user.slice/app-gnome-firefox-76.scope",
        ];
        let mut s = Sample::default();
        for (i, group) in units.iter().enumerate() {
            let exe = if i == 10 { "/usr/bin/node" } else { "" };
            s.procs.push(process(root, 20 + i as u32, 1, exe, group)?);
        }
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        let p = &s.procs;
        assert_eq!(app(&p[0])?.service.as_deref(), Some("System service"));
        assert_ne!(app(&p[0])?.key, app(&p[1])?.key);
        assert_eq!(app(&p[2])?.service.as_deref(), Some("User service"));
        assert_eq!(app(&p[2])?.label, "PipeWire");
        assert_eq!(app(&p[3])?.key, app(&p[4])?.key);
        assert!(!app(&p[3])?.verified);
        assert_eq!(app(&p[5])?.label, "Flatpak app");
        assert_ne!(app(&p[5])?.key, app(&p[3])?.key);
        assert_eq!(app(&p[6])?.label, "Firefox");
        assert!(p[7..].iter().all(|p| p.app.is_none()));
        let json = serde_json::to_string(&s)?;
        for private in ["secret", "private", "slice", "scope/", "1000.service"] {
            assert!(!json.contains(private));
        }
        fs::write(
            root.join("20/cgroup"),
            "1:name=systemd:/system.slice/nginx.service\n",
        )?;
        for _ in 0..3 {
            resolver.resolve(root, &mut s);
        }
        assert_eq!(app(&s.procs[0])?.label, "nginx");
        fs::write(
            root.join("20/cgroup"),
            format!("0::/system.slice/{}.service", "x".repeat(8192)),
        )?;
        for _ in 0..4 {
            resolver.resolve(root, &mut s);
        }
        assert!(s.procs[0].app.is_none());
        Ok(())
    }

    #[test]
    fn user_local_desktop_entries_are_inferred_not_verified() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let system = tmp.path().join("usr/share/applications");
        let user = tmp.path().join("home/user/.local/share/applications");
        fs::create_dir_all(&system)?;
        fs::create_dir_all(&user)?;
        fs::write(
            system.join("system-tool.desktop"),
            "[Desktop Entry]\nType=Application\nName=System Tool\nExec=/usr/bin/system-tool\n",
        )?;
        fs::write(
            user.join("user-tool.desktop"),
            "[Desktop Entry]\nType=Application\nName=User Tool\nExec=/home/user/.local/bin/user-tool %U\n",
        )?;
        fs::write(
            user.join("appimage.desktop"),
            "[Desktop Entry]\nType=Application\nName=Local Game\nExec=/home/user/Applications/game.AppImage\n",
        )?;
        let mut s = Sample::default();
        for (i, exe) in [
            "/usr/bin/system-tool",
            "/home/user/.local/bin/user-tool",
            "/home/user/Applications/game.AppImage",
        ]
        .iter()
        .enumerate()
        {
            s.procs
                .push(process(root, i as u32 + 5, 1, exe, "/user.slice/x.scope")?);
        }
        let mut resolver = Resolver {
            extra: vec![user],
            ..Resolver::default()
        };
        for _ in 0..3 {
            resolver.resolve(root, &mut s);
        }
        let system_app = app(&s.procs[0])?;
        assert_eq!(system_app.label, "System Tool");
        assert!(system_app.verified);
        let user_app = app(&s.procs[1])?;
        assert_eq!(user_app.label, "User Tool");
        assert!(
            !user_app.verified,
            "user metadata is evidence, not provenance"
        );
        assert_eq!(user_app.evidence, "User desktop entry + executable");
        assert!(!app(&s.procs[2])?.verified);
        Ok(())
    }

    #[test]
    fn a_wrapper_basename_is_dropped_by_a_second_entry() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("proc");
        let apps = tmp.path().join("applications");
        fs::create_dir_all(root.join("usr/bin"))?;
        fs::create_dir_all(&apps)?;
        // A launcher that starts another file speaks for its basename.
        fs::write(
            root.join("usr/bin/browser"),
            "#!/bin/sh\nexec /opt/browser/browser\n",
        )?;
        fs::write(
            apps.join("org.example.Browser.desktop"),
            "[Desktop Entry]\nType=Application\nName=Example Browser\nExec=/usr/bin/browser\n",
        )?;
        let mut index = Index::default();
        index.add(&apps.join("org.example.Browser.desktop"), false, &root);
        let app = index
            .identify(Some("/opt/browser/browser"), None)
            .ok_or_else(|| io::Error::other("a wrapper basename should match"))?;
        assert_eq!(
            (app.label.as_str(), app.verified),
            ("Example Browser", false)
        );
        // A second entry naming a real binary at that basename means the name
        // no longer identifies one program, so it stops matching.
        fs::write(
            apps.join("org.example.Other.desktop"),
            "[Desktop Entry]\nType=Application\nName=Other Browser\nExec=/tmp/browser\n",
        )?;
        index.add(&apps.join("org.example.Other.desktop"), false, &root);
        assert!(
            index.identify(Some("/opt/browser/browser"), None).is_none(),
            "an ambiguous basename matches nothing"
        );
        // Reading the real binary first changes nothing: the claim count decides.
        let mut reversed = Index::default();
        reversed.add(&apps.join("org.example.Other.desktop"), false, &root);
        reversed.add(&apps.join("org.example.Browser.desktop"), false, &root);
        assert!(
            reversed
                .identify(Some("/opt/browser/browser"), None)
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn desktop_matches_are_exact_unique_bounded_and_refreshed() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let dir = tmp.path().join("usr/share/applications");
        fs::create_dir_all(&dir)?;
        let add = |id: &str, name: &str, cmd: &str| {
            fs::write(
                dir.join(format!("{id}.desktop")),
                format!(
                    "[Desktop Entry]\nType=Application\nName={name}\nExec={cmd}\n[Desktop Action New]\nName=Ignored\nExec=bad"
                ),
            )
        };
        add("org.example.Editor", "Example Editor", "editor %U")?;
        add("private", "/home/private", "other")?;
        add("python", "Runner", "/usr/bin/python3")?;
        add("wrapper", "Runner", "wrapper secret")?;
        add("oversize", "Large", &"a".repeat(20000))?;
        for i in 0..20 {
            add(&format!("Dummy{i}"), "Dummy", "dummy")?;
        }
        symlink(
            dir.join("org.example.Editor.desktop"),
            dir.join("link.desktop"),
        )?;
        let mut s = Sample::default();
        for (i, exe) in [
            "/usr/bin/editor",
            "/opt/editor",
            "/usr/bin/other",
            "/usr/bin/python3",
            "/usr/bin/wrapper",
            "/usr/bin/dummy",
        ]
        .iter()
        .enumerate()
        {
            s.procs.push(process(root, i as u32 + 5, 1, exe, "")?);
        }
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        assert!(resolver.pending.is_some());
        assert!(s.procs.iter().all(|p| p.app.is_none()));
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Example Editor");
        let editor = app(&s.procs[0])?.key.clone();
        assert!(s.procs[1..].iter().all(|p| p.app.is_none()));
        assert!(!resolver.desktop.labels.contains_key("oversize"));
        fs::write(root.join("5/cgroup"), "0::/system.slice/fallback.service\n")?;
        add("duplicate", "Other Editor", "/usr/bin/editor")?;
        resolver.refreshed = None;
        resolver.resolve(root, &mut s);
        resolver.resolve(root, &mut s);
        assert!(s.procs.iter().all(|p| p.app.is_none()));
        assert!(s.family_uncertain(&editor));
        Ok(())
    }

    #[test]
    fn positive_and_negative_probes_expire_and_discontinuities_refresh() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample {
            procs: vec![process(root, 9, 1, "/usr/bin/node", "/")?],
            ..Sample::default()
        };
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        assert_eq!(resolver.cache.len(), 1);
        let group = root.join("9/cgroup");
        fs::write(&group, "0::/system.slice/private.service\n")?;
        for _ in 0..3 {
            resolver.resolve(root, &mut s);
            assert!(s.procs[0].app.is_none());
        }
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "System service");
        fs::write(&group, "0::/\n")?;
        s.gap = 1;
        resolver.resolve(root, &mut s);
        assert!(s.procs[0].app.is_none());
        s.gap = 0;
        let exe = root.join("9/exe");
        fs::remove_file(&exe)?;
        symlink(FIREFOX, exe)?;
        s.boot = "another-boot".into();
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Firefox");
        s.procs[0].name = "new comm".into();
        fs::remove_file(root.join("9/exe"))?;
        symlink(CHROME, root.join("9/exe"))?;
        stat(root, &s.procs[0])?;
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.label, "Google Chrome");
        resolver.resolve(root, &mut s);
        assert!(!resolver.cache.contains_key(&s.procs[0].id));
        fs::remove_file(root.join("9/exe"))?;
        resolver.resolve(root, &mut s);
        assert!(s.procs[0].app.is_none());
        Ok(())
    }

    #[test]
    fn quiet_unknown_rechecks_on_activity_or_deadline() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample {
            procs: vec![process(root, 9, 1, "/usr/bin/sleep", "/")?],
            ..Default::default()
        };
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        s.procs[0].state = 'S';
        s.procs[0].cpu = Some(0.);
        fs::write(root.join("9/cgroup"), "0::/system.slice/moved.service\n")?;
        for _ in 0..4 {
            resolver.resolve(root, &mut s);
        }
        assert!(s.procs[0].app.is_none());
        let entry = resolver
            .cache
            .get_mut(&s.procs[0].id)
            .ok_or(io::ErrorKind::NotFound)?;
        entry.at = entry
            .at
            .checked_sub(Duration::from_secs(12))
            .ok_or(io::ErrorKind::InvalidData)?;
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[0])?.service.as_deref(), Some("System service"));
        Ok(())
    }
    #[test]
    fn rotating_budget_does_not_retain_skipped_rows() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample::default();
        s.procs.resize(
            PROBES - 1,
            Proc {
                stale: true,
                ..Proc::default()
            },
        );
        s.procs.push(process(root, 1, 0, FIREFOX, "")?);
        s.procs.push(process(root, 2, 0, CHROME, "")?);
        let mut resolver = Resolver::default();
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[PROBES - 1])?.label, "Firefox");
        assert!(s.procs[PROBES].app.is_none());
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[PROBES])?.label, "Google Chrome");
        assert!(s.procs[PROBES - 1].app.is_none());
        assert!(s.family_uncertain(&builtin("Firefox").key));
        assert!(!s.family_uncertain(&builtin("Google Chrome").key));
        resolver.resolve(root, &mut s);
        assert_eq!(app(&s.procs[PROBES - 1])?.label, "Firefox");
        assert!(s.uncertain_families.is_empty());
        s.procs.clear();
        resolver.resolve(root, &mut s);
        assert!(resolver.cache.is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "synthetic identity timing"]
    fn resolver_overhead() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = &tmp.path().join("proc");
        let mut s = Sample::default();
        let mut resolver = Resolver::default();
        for pid in 1..=300 {
            let exe = if pid % 3 == 0 {
                FIREFOX
            } else {
                "/usr/bin/sleep"
            };
            s.procs
                .push(process(root, pid, 0, exe, "/user.slice/session-1.scope")?);
        }
        let mut elapsed = Vec::new();
        for _ in 0..100 {
            let now = Instant::now();
            resolver.resolve(root, &mut s);
            elapsed.push(now.elapsed().as_micros());
            assert_eq!(s.procs.iter().filter(|p| p.app.is_some()).count(), 100);
        }
        elapsed.sort_unstable();
        println!(
            "300 synthetic identities (us): p50 {}, p95 {}",
            elapsed[49], elapsed[94]
        );
        Ok(())
    }
}
