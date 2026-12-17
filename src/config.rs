use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// How much of the machine the animation may use. Eco gives the machine more
/// room and the village less; Smooth spends more on frames. Balanced is the
/// default and lets the measured loop decide inside the documented budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    Eco,
    #[default]
    Balanced,
    Smooth,
}

impl Pace {
    pub fn label(self) -> &'static str {
        match self {
            Self::Eco => "eco",
            Self::Balanced => "balanced",
            Self::Smooth => "smooth",
        }
    }
    /// Microseconds of one core per second the ambient frames may spend.
    pub fn share_us(self) -> u64 {
        match self {
            Self::Eco => 3_000,
            Self::Balanced => 9_000,
            Self::Smooth => 48_000,
        }
    }
    /// How long an interaction keeps the full frame rate afterwards.
    pub fn burst_ms(self) -> u64 {
        match self {
            Self::Eco => 600,
            Self::Balanced => 1_200,
            Self::Smooth => 2_500,
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Eco => Self::Balanced,
            Self::Balanced => Self::Smooth,
            Self::Smooth => Self::Eco,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[serde(skip)]
    pub session: Session,
    pub width: u32,
    pub height: u32,
    pub default_view: String,
    pub indicators: Vec<String>,
    pub columns: Vec<String>,
    pub sort: crate::residents::Sort,
    pub species_filter: u8,
    pub dense: bool,
    pub auto_power: bool,
    pub hotspots: bool,
    pub watch: crate::watch::Rules,
    pub version: u8,
    pub history: bool,
    pub days: u32,
    pub mib: u32,
    pub low_power: bool,
    pub reduced_motion: bool,
    pub pace: Pace,
    /// Nicknames by application family key, so a name survives the processes
    /// that carry it. Bounded in `validate`.
    pub nicknames: std::collections::BTreeMap<String, String>,
    pub weather: bool,
    pub night: bool,
    pub fps: u32,
    pub interval: u64,
    pub companion_fps: u32,
    pub floating: bool,
    pub gpu_interval: u64,
    pub sensitivity: f32,
    pub ambient: u8,
    pub effects: u8,
    pub scale: u32,
    pub adaptive: bool,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Session {
    pub revision: Option<u64>,
    pub history: Option<bool>,
    pub power: Option<(bool, bool)>,
    pub motion: Option<bool>,
}
fn revision(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}
/// The words a person reads for a resident column, whatever the config key is.
pub fn column_label(key: &str) -> &str {
    match key {
        "pid" => "PID",
        "cpu" => "CPU",
        "rss" => "memory",
        "io" => "disk",
        "gpu" => "GPU",
        other => other,
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            session: Session::default(),
            width: 1280,
            height: 720,
            default_view: "village".into(),
            indicators: vec!["cpu".into(), "ram".into()],
            columns: ["cpu", "rss"].map(String::from).into(),
            sort: Default::default(),
            species_filter: 0,
            dense: false,
            auto_power: false,
            hotspots: false,
            watch: Default::default(),
            version: 1,
            history: true,
            days: 7,
            mib: 100,
            low_power: false,
            reduced_motion: false,
            pace: Pace::default(),
            nicknames: std::collections::BTreeMap::new(),
            weather: true,
            night: false,
            fps: 30,
            interval: 1,
            companion_fps: 8,
            floating: false,
            gpu_interval: 5,
            sensitivity: 1.,
            ambient: 28,
            effects: 50,
            scale: 0,
            adaptive: true,
        }
    }
}
impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let mut s = String::new();
        match fs::File::open(path) {
            Ok(f) => {
                f.take(65537).read_to_string(&mut s)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        }
        if s.len() > 65536 {
            return Err("config exceeds 64 KiB".into());
        }
        let mut c: Self = toml::from_str(&s)?;
        c.session.revision = Some(revision(&s));
        c.validate()?;
        Ok(c)
    }
    pub fn validate(&self) -> Result<()> {
        let c = self;
        if c.species_filter > 8
            || !(450..=7680).contains(&c.width)
            || !(285..=4320).contains(&c.height)
            || ![
                "village",
                "residents",
                "applications",
                "services",
                "journal",
                "petdex",
            ]
            .contains(&c.default_view.as_str())
        {
            return Err("invalid window size or default_view".into());
        }
        check_list(
            &c.columns,
            &["pid", "state", "cpu", "rss", "io", "gpu", "age", "threads"],
            1,
            5,
        )?;
        check_list(
            &c.indicators,
            &[
                "cpu", "ram", "swap", "network", "disk", "gpu", "battery", "temp",
            ],
            0,
            4,
        )?;
        if c.nicknames.len() > 64
            || c.nicknames
                .iter()
                .any(|(key, name)| key.is_empty() || key.len() > 64 || name.len() > 16)
        {
            return Err("too many nicknames or one is too long".into());
        }
        if !c.watch.validate() {
            return Err("invalid watch rules or watchlist capacity exceeded".into());
        }
        if c.version != 1
            || !(1..=365).contains(&c.days)
            || !(16..=512).contains(&c.mib)
            || !(1..=60).contains(&c.fps)
            || !(1..=60).contains(&c.companion_fps)
            || !(1..=20).contains(&c.interval)
            || !(c.gpu_interval == 0 || (3..=300).contains(&c.gpu_interval))
            || !(0.0..=2.0).contains(&c.sensitivity)
            || c.ambient > 100
            || c.effects > 100
            || c.scale > 4
        {
            return Err("unsupported config version or out-of-range value; see README".into());
        }
        Ok(())
    }
    pub fn save(&self, path: &Path) -> Result<u64> {
        self.validate()?;
        let parent = path.parent().ok_or("missing config directory")?;
        private(parent)?;
        if path.try_exists()? && !path.symlink_metadata()?.is_file() {
            return Err("configuration must be a regular file".into());
        }
        let _guard = lock(path)?;
        if Self::load(path)?.session.revision != self.session.revision {
            return Err("preferences changed on disk; reopen before saving".into());
        }
        let mut saved = self.clone();
        if let Some(v) = self.session.history {
            saved.history = v
        }
        if let Some((low, auto)) = self.session.power {
            saved.low_power = low;
            saved.auto_power = auto
        }
        if let Some(v) = self.session.motion {
            saved.reduced_motion = v
        }
        let text = toml::to_string_pretty(&saved)?;
        if text.len() > 65536 {
            return Err("config exceeds 64 KiB".into());
        }
        let tmp = parent.join(format!(
            ".preferences-{}.{}",
            std::process::id(),
            self.session.revision.unwrap_or(0)
        ));
        let _ = fs::remove_file(&tmp);
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = (|| -> io::Result<()> {
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            fs::rename(&tmp, path)?;
            fs::File::open(parent)?.sync_all()
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        Ok(revision(&text))
    }
    pub fn period(&self, hidden: bool) -> u64 {
        self.interval.max(if hidden {
            5
        } else if self.low_power {
            3
        } else {
            1
        })
    }
}
fn check_list(list: &[String], options: &[&str], min: usize, max: usize) -> Result<()> {
    if !(min..=max).contains(&list.len())
        || list
            .iter()
            .enumerate()
            .any(|(i, s)| !options.contains(&s.as_str()) || list[..i].contains(s))
    {
        return Err(format!(
            "choose {min}..{max} distinct entries from {}",
            options.join(", ")
        )
        .into());
    }
    Ok(())
}
pub fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    let base = env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(fallback))
                .filter(|p| p.is_absolute())
        })
        .ok_or("set HOME or absolute XDG directories")?;
    Ok(base.join("mochida"))
}
fn lock(path: &Path) -> io::Result<fs::File> {
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path.with_extension("toml.lock"))?;
    for _ in 0..200 {
        match rustix::fs::flock(&f, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => return Ok(f),
            Err(rustix::io::Errno::WOULDBLOCK) => {
                std::thread::sleep(std::time::Duration::from_millis(5))
            }
            Err(e) => return Err(io::Error::from(e)),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        "another instance is saving preferences",
    ))
}
pub fn private(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_external_edits_and_session_flags() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("config.toml");
        let mut c = Config::default();
        c.session.history = Some(true);
        c.history = false;
        c.save(&path)?;
        let loaded = Config::load(&path)?;
        assert!(loaded.history);
        fs::write(&path, "history=false")?;
        assert!(loaded.save(&path).is_err());
        assert!(!Config::load(&path)?.history);
        Ok(())
    }
    #[test]
    fn safe_preferences() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir()?;
        let p = d.path().join("prefs/config.toml");
        let mut cfg = Config {
            auto_power: true,
            width: 980,
            ..Config::default()
        };
        cfg.save(&p)?;
        assert_eq!(p.metadata()?.permissions().mode() & 0o777, 0o600);
        assert!(Config::load(&p)?.auto_power);
        cfg.indicators.push("cpu".into());
        assert!(cfg.save(&p).is_err());
        assert_eq!(Config::load(&p)?.width, 980);
        fs::write(&p, "version=42")?;
        assert!(Config::default().save(&p).is_err());
        assert_eq!(fs::read_to_string(&p)?, "version=42");
        Ok(())
    }
    #[test]
    fn concurrent_saves_serialize_and_never_overwrite_newer_preferences() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("prefs/config.toml");
        Config::default().save(&path)?;
        let base = Config::load(&path)?;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let wins = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut threads = Vec::new();
        for i in 0..8u8 {
            let mut c = base.clone();
            c.ambient = i * 10;
            let (path, barrier, wins) = (path.clone(), barrier.clone(), wins.clone());
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                if c.save(&path).is_ok()
                    && let Ok(mut w) = wins.lock()
                {
                    w.push(i)
                }
            }));
        }
        for t in threads {
            t.join().map_err(|_| "worker panicked")?;
        }
        let wins = wins.lock().map(|w| w.clone()).map_err(|_| "poisoned")?;
        assert_eq!(
            wins.len(),
            1,
            "exactly one writer may replace preferences: {wins:?}"
        );
        assert_eq!(Config::load(&path)?.ambient, wins[0] * 10);
        assert!(d.path().join("prefs/config.toml.lock").exists());
        assert_eq!(fs::read_dir(d.path().join("prefs"))?.count(), 2);
        Ok(())
    }
    #[test]
    fn config_bounds() -> Result<()> {
        let p = env::temp_dir().join(format!("mochida-test-{}", std::process::id()));
        let mut f = fs::File::create_new(&p)?;
        io::Write::write_all(&mut f, b"fps=0")?;
        assert!(Config::load(&p).is_err());
        fs::write(&p, "abc=1")?;
        assert!(Config::load(&p).is_err());
        fs::write(&p, "low_power=true")?;
        let c = Config::load(&p)?;
        assert_eq!((c.period(false), c.period(true)), (3, 5));
        fs::remove_file(p)?;
        Ok(())
    }
}
