use mochida::{config::*, history::Store, packs, telemetry::Collector};
use std::{
    env,
    io::{self, Write},
    path::Path,
    time::{Duration, Instant},
};

const HELP: &str = "mochida   /   your computer is alive.

mochida [--low-power] [--no-history] [--reduced-motion] [--no-audio] [--companion]
mochida --headless [--samples N] [--low-power] [--no-history]   live JSON Lines
mochida status | doctor | diagnose | benchmark
mochida config validate | config defaults
mochida packs list | packs install PATH | packs remove ID | packs export ID PATH
mochida packs activate ID | packs reset
mochida history export PATH | history summary | history clear --yes
mochida history reset-all --yes   also erase favorites and discoveries

Default sound: off. History: local. Esc closes panels; / searches; Q quits.";

fn main() {
    if let Err(e) = run() {
        eprintln!("mochida: {e}");
        std::process::exit(1)
    }
}
fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let a: Vec<_> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["--help" | "-h"] => {
            println!("{HELP}");
            return Ok(());
        }
        ["--version"] => {
            println!("mochida {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        ["config", "defaults"] => {
            print!("{}", toml::to_string_pretty(&Config::default())?);
            return Ok(());
        }
        ["benchmark"] => return mochida::bench::run(),
        _ => (),
    }
    let path = xdg("XDG_CONFIG_HOME", ".config")?.join("config.toml");
    let mut c = match Config::load(&path) {
        Ok(c) => c,
        Err(e) if a.first().is_none_or(|s| s.starts_with('-')) => {
            eprintln!(
                "{}: {e}; using safe defaults with history disabled",
                path.display()
            );
            Config {
                history: false,
                ..Config::default()
            }
        }
        Err(e) => return Err(format!("{}: {e}", path.display()).into()),
    };
    let data = xdg("XDG_DATA_HOME", ".local/share")?;
    let dir = data.join("packs");
    match a.as_slice() {
        ["config", "validate"] => {
            println!(
                "{}: {}",
                path.display(),
                if path.exists() {
                    "valid"
                } else {
                    "absent; using defaults"
                }
            );
            return Ok(());
        }
        ["packs", "list"] => {
            let active = packs::active(&dir)?;
            for p in packs::list(&dir)? {
                println!(
                    "{} {} by {} ({})",
                    if Some(&p.id) == active.as_ref() {
                        "*"
                    } else {
                        "-"
                    },
                    p.id,
                    p.author,
                    p.license
                )
            }
            return Ok(());
        }
        ["packs", "install", p] => {
            private(&dir)?;
            return packs::install(&dir, Path::new(p));
        }
        ["packs", "remove", id] => return packs::remove(&dir, id),
        ["packs", "activate", id] => {
            private(&dir)?;
            return packs::activate(&dir, Some(id));
        }
        ["packs", "reset"] => return packs::activate(&dir, None),
        ["packs", "export", id, p] => return packs::export(&dir, id, Path::new(p)),
        ["history", "export", p] => return Store::open(&data, c.days, c.mib)?.export(Path::new(p)),
        ["history", "clear", "--yes"] => return Store::open(&data, c.days, c.mib)?.clear_history(),
        ["history", "reset-all", "--yes"] => return Store::open(&data, c.days, c.mib)?.clear(),
        ["history", "summary"] => {
            for (key, line) in Store::open(&data, c.days, c.mib)?.summary()? {
                println!("{key}: {line}")
            }
            return Ok(());
        }
        ["diagnose"] => {
            let mut collector = Collector::new(c.sensitivity, c.gpu_interval);
            collector.sample()?;
            std::thread::sleep(Duration::from_secs(1));
            let sample = collector.sample()?;
            for line in mochida::diagnostics::explain(&sample, &[&sample]) {
                println!("{}", line.text)
            }
            return Ok(());
        }
        ["doctor" | "status", "--report"] => {
            let s = Collector::new(c.sensitivity, c.gpu_interval).sample()?;
            let context = mochida::capability::Context {
                live: true,
                display: mochida::capability::display_backend(),
                recording: c.history,
                journal: 0,
                audio: None,
                notifications: None,
            };
            print!("{}", mochida::capability::report(&s, &context));
            return Ok(());
        }
        ["status"] | ["doctor"] => {
            let s = Collector::new(c.sensitivity, c.gpu_interval).sample()?;
            println!(
                "NVML compiled: {} / devices: {}",
                cfg!(feature = "nvml"),
                s.devices.len()
            );
            for device in &s.devices {
                println!(
                    "NVIDIA {}: busy {:?}% / used {:?} bytes",
                    device.index, device.busy_percent, device.used_bytes
                );
            }
            println!(
                "{} processes / {} us / {}: {}",
                s.procs.len(),
                s.latency_us,
                s.weather,
                s.reason
            );
            println!(
                "procfs degraded: {} / GUI compiled: {} / audio compiled: {}",
                s.degraded,
                cfg!(feature = "gui"),
                cfg!(feature = "audio")
            );
            for p in ["/proc/pressure", "/dev/dri", "/dev/snd"] {
                println!("{p}: {}", Path::new(p).exists())
            }
            println!("data: {}", data.display());
            return Ok(());
        }
        _ => (),
    }
    let mut headless = !cfg!(feature = "gui");
    let mut limit = None;
    let mut flags = a.into_iter();
    let mut companion = false;
    let mut silent = false;
    while let Some(flag) = flags.next() {
        match flag {
            "--headless" => headless = true,
            "--samples" => {
                limit = Some(
                    flags
                        .next()
                        .ok_or("missing sample count")?
                        .parse::<std::num::NonZeroU64>()?
                        .get(),
                )
            }
            "--low-power" => {
                c.session.power.get_or_insert((c.low_power, c.auto_power));
                c.low_power = true;
                c.auto_power = false
            }
            "--no-history" => {
                c.session.history.get_or_insert(c.history);
                c.history = false
            }
            "--no-audio" => silent = true,
            "--reduced-motion" => {
                c.session.motion.get_or_insert(c.reduced_motion);
                c.reduced_motion = true
            }
            "--companion" => companion = true,
            _ => return Err(format!("unknown argument: {flag}\n{HELP}").into()),
        }
    }
    if headless {
        if companion {
            return Err("companion requires GUI mode".into());
        }
        let _ = silent;
        let mut collector = Collector::new(c.sensitivity, c.gpu_interval);
        let mut watches = mochida::watch::Engine::default();
        let mut notify = mochida::watch::Notifier::default();
        let mut store = if c.history {
            private(&data)
                .map_err(Into::into)
                .and_then(|()| Store::open(&data, c.days, c.mib))
                .map_err(|e| eprintln!("recording unavailable: {e}"))
                .ok()
        } else {
            None
        };
        let mut out = io::stdout().lock();
        let mut gaps = 0u64;
        for n in 1..=limit.unwrap_or(u64::MAX) {
            let then = Instant::now();
            match collector.sample() {
                Ok(mut s) => {
                    s.watches = watches.evaluate(&s, &c.watch);
                    if c.watch.notify
                        && !s.watches.is_empty()
                        && let Err(e) = notify.send(&s.watches)
                    {
                        eprintln!("notification: {e}")
                    }
                    if c.auto_power
                        && let Some(value) = s.system.on_battery
                    {
                        c.low_power = value
                    }
                    if let Some(db) = &mut store
                        && let Err(e) = db.record(&s, gaps)
                    {
                        eprintln!("recording stopped: {e}");
                        store = None
                    }
                    gaps = 0;
                    serde_json::to_writer(&mut out, &s)?;
                    writeln!(out)?;
                    out.flush()?;
                }
                Err(e) => {
                    gaps = gaps.saturating_add(1);
                    if gaps == 1 {
                        eprintln!("collection gap: {e}")
                    }
                    if limit == Some(n) {
                        return Err(e.into());
                    }
                }
            }
            if limit != Some(n) {
                std::thread::sleep(
                    Duration::from_secs(c.period(false)).saturating_sub(then.elapsed()),
                )
            }
        }
        return Ok(());
    }
    if limit.is_some() {
        return Err("--samples requires --headless".into());
    }
    #[cfg(feature = "gui")]
    return mochida::gui::run(c, data, companion, silent)
        .map_err(|e| format!("{e}; try --headless").into());
    #[cfg(not(feature = "gui"))]
    Err("GUI not compiled".into())
}
