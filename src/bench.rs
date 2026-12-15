use crate::{config::*, history::Store, model::*, telemetry::*, world::*};
use std::{
    collections::HashSet,
    fs,
    hint::black_box,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
fn measure(name: &str, n: usize, mut f: impl FnMut() -> Result<()>) -> Result<()> {
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        let start = Instant::now();
        f()?;
        v.push(start.elapsed().as_nanos())
    }
    v.sort_unstable();
    println!(
        "{name:20} p50 {:>10} ns  p95 {:>10} ns",
        v[n / 2],
        v[n * 95 / 100]
    );
    Ok(())
}
pub fn run() -> Result<()> {
    measure("stat parse", 10000, || {
        black_box(
            parse_stat(black_box(
                b"12 (a)( b)) S 42 5 6 7 -1 0 10 11 12 13 1000 45 16 17 20 -1 3 21 22 123456 12 25",
            ))
            .ok_or("invalid benchmark")?,
        );
        Ok(())
    })?;
    let mut c = Collector::new(1., 5);
    println!("Live: {} processes", c.sample()?.procs.len());
    measure("procfs + lifecycle", 30, || {
        black_box(c.sample()?);
        Ok(())
    })?;
    let root = xdg("XDG_CACHE_HOME", ".cache")?;
    private(&root)?;
    let path = root.join(format!("bench-{}", std::process::id()));
    fs::create_dir(&path)?;
    for n in [100, 300, 1000, 10000] {
        println!("Synthetic: {n}");
        let mut s = Sample {
            time: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            boot: "benchmark".into(),
            weather: "Clear".into(),
            procs: (1..=n)
                .map(|pid| Proc {
                    id: Id {
                        pid,
                        start: pid as u64,
                    },
                    parent: pid / 2,
                    name: format!("task{}", pid % 69),
                    rss: u64::from(pid) * 4096,
                    kind: (pid % 6) as u8,
                    state: 'S',
                    ..Proc::default()
                })
                .collect(),
            ..Sample::default()
        };
        let mut w = World::default();
        let mut ms = 0;
        measure("group + update", 40, || {
            ms += 1000;
            w.update(&s, ms);
            Ok(())
        })?;
        measure("tree", 40, || {
            black_box(tree(&s, &HashSet::new()));
            Ok(())
        })?;
        measure("simulation", 100, || {
            ms += 33;
            black_box(w.visible(ms, false));
            Ok(())
        })?;
        #[cfg(feature = "gui")]
        {
            let mut b = crate::paint::Canvas::new(640, 360);
            let mut dst = vec![0; 1280 * 720];
            measure("sprites + expand", 100, || {
                for a in w.visible(ms, false) {
                    b.stamp(
                        a.x - 160,
                        a.y - 120,
                        a.size,
                        &crate::art::sprite(a.kind, a.seed, a.frame, a.sleep, a.mood),
                    )
                }
                b.expand(black_box(&mut dst), 1280, 2);
                Ok(())
            })?;
        }
        #[cfg(feature = "gui")]
        {
            let land: Vec<u32> = (0..960 * 540).map(|n| (n % 251) as u32).collect();
            let mut b = crate::paint::Canvas::new(640, 360);
            measure("terrain copy", 100, || {
                let (ox, oy, z, mx, my) = (0i32, 0i32, 2i32, 0i32, 0i32);
                for (y, row) in b.data.as_chunks_mut::<640>().0.iter_mut().enumerate() {
                    let wy = ((y as i32 - my) / z + oy).clamp(0, 539);
                    let source = &land[(wy * 960) as usize..][..960];
                    if z == 2 && mx == 0 {
                        for (pair, c) in row
                            .as_chunks_mut::<2>()
                            .0
                            .iter_mut()
                            .zip(&source[ox as usize..])
                        {
                            *pair = [*c; 2]
                        }
                    }
                }
                Ok(())
            })?;
            measure("terrain divide", 100, || {
                let (ox, oy, z, mx, my) = (0i32, 0i32, 2i32, 0i32, 0i32);
                for (y, row) in b.data.as_chunks_mut::<640>().0.iter_mut().enumerate() {
                    let wy = ((y as i32 - my) / z + oy).clamp(0, 539);
                    for (x, c) in row.iter_mut().enumerate() {
                        *c = land[(wy * 960 + ((x as i32 - mx) / z + ox).clamp(0, 959)) as usize]
                    }
                }
                Ok(())
            })?;
            measure("36 stamps", 100, || {
                for n in 0..36u64 {
                    let pixels = crate::art::sprite((n % 8) as u8, n, (n % 4) as u8, false, 1);
                    b.stamp(n as i32 * 8, 40, 24, &pixels)
                }
                Ok(())
            })?;
        }
        let mut db = Store::open(&path, 7, 100)?;
        measure("store", 20, || {
            s.time += 1;
            db.record(&s, 0)
        })?;
        let k = db.timeline()?.last().ok_or("empty history")?.0;
        measure("replay", 20, || {
            black_box(db.load(k)?);
            Ok(())
        })?;
        measure("summary", 5, || {
            black_box(db.summary()?);
            Ok(())
        })?;
        println!("archive {} bytes", db.bytes());
    }
    fs::remove_dir_all(path)?;
    Ok(())
}
