use crate::{
    model::{Id, Proc, Sample},
    telemetry::{parse_stat, process_dir},
};
use rustix::fs::{Mode, OFlags, openat, readlinkat_raw};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    ffi::CStr,
    fs::{self, File, ReadDir},
    hash::{DefaultHasher, Hash, Hasher},
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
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

#[derive(Default)]
pub struct Resolver {
    cursor: usize,
    phase: u32,
    boot: String,
    cache: HashMap<Id, Cached>,
    desktop: Index,
    pending: Option<(ReadDir, Index, usize)>,
    refreshed: Option<Instant>,
}

struct Cached {
    stamp: u64,
    at: Instant,
    app: Option<AppId>,
    helper: Option<&'static str>,
}

#[derive(Default, PartialEq)]
struct Index {
    labels: HashMap<String, String>,
    commands: HashMap<String, Option<String>>,
}

impl Resolver {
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
            let Some(entries) = root
                .parent()
                .and_then(|base| fs::read_dir(base.join("usr/share/applications")).ok())
            else {
                self.publish(Index::default());
                return;
            };
            self.pending = Some((entries, Index::default(), 0));
        }
        let Some((entries, index, count)) = self.pending.as_mut() else {
            return;
        };
        for _ in 0..16 {
            match entries.next() {
                Some(Ok(entry)) if *count < DESKTOP_LIMIT => {
                    *count += 1;
                    index.add(&entry.path());
                    continue;
                }
                Some(_) => index.commands.clear(),
                None => (),
            }
            let ready = std::mem::take(index);
            self.pending = None;
            self.publish(ready);
            return;
        }
    }

    pub fn resolve(&mut self, root: &Path, s: &mut Sample) {
        self.refresh(root);
        s.identity_incomplete |= s.procs.len() > PROBES;
        for p in &mut s.procs {
            s.identity_incomplete |= p.stale;
            p.app = None;
        }
        let n = s.procs.len();
        if n == 0 {
            self.cache.clear();
            return;
        }
        let mut helpers = Vec::new();
        let mut parents = HashMap::new();
        let mut buf = Vec::with_capacity(1024);
        let mut next = HashMap::with_capacity(self.cache.len());
        if self.boot != s.boot || s.has_gap() {
            self.cache.clear();
            self.boot.clone_from(&s.boot);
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
                let sleeping_unknown = entry.app.is_none()
                    && entry.helper.is_none()
                    && matches!(p.state, 'S' | 'I')
                    && p.cpu == Some(0.);
                entry.stamp == stamp
                    && (sleeping_unknown || p.id.pid % 4 != self.phase)
                    && now.duration_since(entry.at)
                        < Duration::from_secs(if sleeping_unknown {
                            8 + u64::from(p.id.pid % 5)
                        } else {
                            12
                        })
            });
            let Some(entry) = cached.or_else(|| self.probe(root, p, stamp, now, &mut buf)) else {
                s.identity_incomplete = true;
                continue;
            };
            if let Some(app) = &entry.app {
                p.app = Some(app.clone());
                parents.insert(p.id.pid, i);
            } else if let Some(browser) = entry.helper {
                helpers.push((i, browser));
            }
            next.insert(p.id, entry);
        }
        self.cursor = (self.cursor + n.min(PROBES)) % n;
        self.cache = next;
        for (i, browser) in helpers {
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
                s.procs[i].app = Some(AppId {
                    evidence: "Helper executable + parent".into(),
                    verified: false,
                    ..app.clone()
                });
            }
        }
    }

    fn probe(
        &self,
        root: &Path,
        p: &Proc,
        stamp: u64,
        at: Instant,
        buf: &mut Vec<u8>,
    ) -> Option<Cached> {
        let dir = process_dir(&root.join(p.id.pid.to_string())).ok()?;
        let mut link = [0; 1024];
        let exe = readlinkat_raw(&dir, c"exe", &mut link[..])
            .ok()
            .filter(|&size| size < link.len())
            .and_then(|size| str::from_utf8(&link[..size]).ok());
        let app = if let Some(label) = exe.and_then(known) {
            Some(builtin(label))
        } else {
            let unit = read(&dir, c"cgroup", buf)
                .and_then(|bytes| str::from_utf8(bytes).ok())
                .and_then(cgroup);
            self.desktop.identify(exe, unit)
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
        Some(Cached {
            stamp,
            at,
            app,
            helper,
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
            && (token.starts_with("/usr/") || token.starts_with("/opt/"))
            && token[1..]
                .split('/')
                .all(|part| identifier(part) && !matches!(part, "." | "..")))
        .then(|| token.into())
    }
}

impl Index {
    fn add(&mut self, path: &Path) -> Option<()> {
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
        self.labels.insert(id.into(), name.into());
        if let Some(exe) = exec {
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
            return Some(family(
                ("desktop", id),
                self.labels.get(id)?,
                "Desktop entry + executable",
                true,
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
        assert_eq!(app(&s.procs[0])?.label, "Firefox");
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
        assert!(s.procs[1..].iter().all(|p| p.app.is_none()));
        assert!(!resolver.desktop.labels.contains_key("oversize"));
        add("duplicate", "Other Editor", "/usr/bin/editor")?;
        resolver.refreshed = None;
        resolver.resolve(root, &mut s);
        resolver.resolve(root, &mut s);
        assert!(s.procs.iter().all(|p| p.app.is_none()));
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
        let cached = resolver
            .cache
            .get_mut(&s.procs[0].id)
            .ok_or(io::ErrorKind::NotFound)?;
        cached.at = cached
            .at
            .checked_sub(Duration::from_secs(12))
            .ok_or(io::ErrorKind::InvalidData)?;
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
