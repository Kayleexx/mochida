use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub version: u8,
    pub history: bool,
    pub days: u32,
    pub mib: u32,
    pub low_power: bool,
    pub reduced_motion: bool,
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
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            history: true,
            days: 7,
            mib: 100,
            low_power: false,
            reduced_motion: false,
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
        let c: Self = toml::from_str(&s)?;
        if c.version != 1
            || !(1..=365).contains(&c.days)
            || !(16..=512).contains(&c.mib)
            || !(1..=30).contains(&c.fps)
            || !(1..=15).contains(&c.companion_fps)
            || !(1..=20).contains(&c.interval)
            || !(c.gpu_interval == 0 || (3..=300).contains(&c.gpu_interval))
            || !(0.0..=2.0).contains(&c.sensitivity)
            || c.ambient > 100
            || c.effects > 100
            || c.scale > 4
        {
            return Err("unsupported config version or out-of-range value; see README".into());
        }
        Ok(c)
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
