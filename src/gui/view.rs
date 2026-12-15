use super::*;
pub(super) const OPTIONS: [char; 9] = ['l', 'm', 'n', 'w', 's', 'a', 'p', 'c', '0'];
fn species(k: u8) -> &'static str {
    SPECIES.get(k as usize).copied().unwrap_or("Unknown")
}
fn cpu(p: &Proc) -> String {
    p.cpu.map_or_else(|| "--".into(), |v| format!("{v:.1}%"))
}
fn mb(n: u64) -> f64 {
    n as f64 / 1048576.
}
fn num(n: Option<u64>) -> String {
    n.map_or_else(|| "--".into(), |n| n.to_string())
}
fn date(t: u64) -> String {
    let z = t / 86400 + 719468;
    let day = z % 146097;
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let ordinal = day - (365 * year + year / 4 - year / 100);
    let march_month = (5 * ordinal + 2) / 153;
    let d = ordinal - (153 * march_month + 2) / 5 + 1;
    let m = (march_month + 2) % 12 + 1;
    let y = z / 146097 * 400 + year + u64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        t / 3600 % 24,
        t / 60 % 60,
        t % 60
    )
}
fn short(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
const NOTES: [&str; 8] = [
    "Everyday resident",
    "Build tools & compilers",
    "Background service",
    "Interactive applications",
    "Compute workload",
    "Kernel worker",
    "Zombie process",
    "The habitat keeper",
];

impl Stage {
    fn book(&mut self, b: &mut Canvas) {
        let width = (b.w - 32).min(620);
        let x = (b.w - width) / 2;
        let y = 34;
        let title = match self.tab {
            Tab::Tree => "Process trail",
            Tab::Dex => "Petdex",
            Tab::Diary => "Daily journal",
            Tab::Packs => "Sprite market",
            Tab::Options => "Field settings",
            Tab::Events => "Field notes",
            _ => return,
        };
        b.panel(x, y, width, b.h - 69, MILK);
        b.label(x + 9, y + 8, title, MOSS, 2, width - 50);
        self.button(b, x + width - 30, y + 6, "X", Action::Close, PINK);
        let left = x + 11;
        let mut top = y + 45;
        let mut step = 17;
        let mut info = "Up / Down    Enter to select    Esc to close".to_string();
        let mut order = Vec::new();
        let mut depth = std::collections::HashMap::new();
        let n = match self.tab {
            Tab::Tree => {
                let v = if self.typing {
                    format!("/ {}_", self.query)
                } else if self.members.is_empty() {
                    format!(
                        "/ {}",
                        if self.query.is_empty() {
                            "Find"
                        } else {
                            &self.query
                        }
                    )
                } else {
                    format!("Group of {}", self.members.len())
                };
                b.panel(left, y + 29, 132, 17, PAPER);
                b.label(left + 5, y + 34, &v, INK, 1, 124);
                self.hit(left, y + 29, 132, 17, Action::Focus);
                let end = self.button(
                    b,
                    left + 138,
                    y + 29,
                    ["T Tree", "T CPU", "T RSS"][self.sort as usize],
                    Action::Key('t'),
                    GOLD,
                );
                self.button(
                    b,
                    end,
                    y + 29,
                    &format!(
                        "F {}",
                        if self.filter == 0 {
                            "All"
                        } else {
                            species(self.filter - 1)
                        }
                    ),
                    Action::Key('f'),
                    PAPER,
                );
                top = y + 65;
                b.text(left + 2, y + 52, "Process", MOSS);
                b.text(
                    x + width - 245,
                    y + 52,
                    "PID     S   CPU/core  RSS MiB",
                    MOSS,
                );
                order = self.rows();
                if self.sort == 0 {
                    depth.extend(world::tree(&self.sample, &HashSet::new()))
                }
                info = format!("{} found   X fold   Enter inspect", order.len());
                if !self.members.is_empty() {
                    let total = order
                        .iter()
                        .map(|i| self.sample.procs[*i].rss)
                        .fold(0u64, u64::saturating_add);
                    info = format!(
                        "{} listed / sum RSS {:.1} MiB (shared repeats)",
                        order.len(),
                        mb(total)
                    );
                }
                order.len()
            }
            Tab::Packs => {
                step = 42;
                info = "Enter toggles pack. Import via packs install PATH".into();
                self.packs.len()
            }
            Tab::Dex => {
                step = 34;
                let known: HashSet<_> = self.dex.iter().map(|e| e.kind).collect();
                for k in 0..8 {
                    let px = left + k as i32 * 27;
                    if known.contains(&k) {
                        b.stamp(px, y + 27, 25, &art::sprite(k, 0, 0, false))
                    } else {
                        b.text(px + 8, y + 36, "?", SHADE)
                    }
                }
                let title = if self.dex.iter().any(|e| e.max_age >= 604800) {
                    "The Immortal"
                } else if known.contains(&6) {
                    "Ghost Hunter"
                } else if known.contains(&1) {
                    "The Architect"
                } else {
                    ""
                };
                b.text(left + 230, y + 36, title, MOSS);
                top = y + 56;
                info = "Enter: favorite   * saved   times in UTC".into();
                self.dex.len()
            }
            Tab::Diary => {
                step = 39;
                info = "UTC / Enter to read a saved scene".into();
                self.journal.len()
            }
            Tab::Options => {
                top = y + 32;
                step = ((b.h - 130) / 9).clamp(12, 21);
                OPTIONS.len()
            }
            Tab::Events => {
                b.label(left, y + 30, &self.sample.reason, MOSS, 1, width - 22);
                info = "Latest sample / signatures are PID:start ticks".into();
                self.sample.events.len()
            }
            _ => 0,
        };
        self.row = self.row.min(n.saturating_sub(1));
        let per = ((b.h - 58 - top) / step).max(1) as usize;
        let start = self.row.saturating_sub(per / 2).min(n.saturating_sub(per));
        if n == 0 {
            b.text(
                left,
                top + 5,
                if self.tab == Tab::Tree {
                    "No matching processes"
                } else if self.tab == Tab::Events {
                    "No events in this sample"
                } else if !self.cfg.history {
                    "History disabled"
                } else {
                    "No entries yet"
                },
                SHADE,
            )
        }
        for i in start..(start + per).min(n) {
            let j = top + (i - start) as i32 * step;
            let hit = Hit {
                i: left - 3,
                j,
                w: width - 16,
                h: step,
                action: Action::Row(i),
            };
            if i == self.row || hit.contains(self.cursor) {
                b.fill(
                    left - 3,
                    j,
                    width - 16,
                    step - 1,
                    if i == self.row { GOLD } else { PAPER },
                )
            }
            self.hits.push(hit);
            match self.tab {
                Tab::Tree => {
                    let idx = order[i];
                    let p = &self.sample.procs[idx];
                    let indent = depth.get(&idx).copied().unwrap_or_default().min(8) as i32 * 6;
                    let s = format!(
                        "{} {}",
                        if self.closed.contains(&p.id) {
                            "+"
                        } else if p.stale {
                            "!"
                        } else {
                            "-"
                        },
                        p.name
                    );
                    b.label(left + indent, j + 5, &s, INK, 1, width - 260 - indent);
                    b.text(
                        x + width - 245,
                        j + 5,
                        &format!(
                            "{:<7} {}  {:>8} {:>8.1}",
                            p.id.pid,
                            p.state,
                            cpu(p),
                            mb(p.rss)
                        ),
                        INK,
                    );
                }
                Tab::Dex => {
                    let e = &self.dex[i];
                    b.stamp(left, j, 32, &art::sprite(e.kind, e.first, 0, false));
                    b.label(
                        left + 38,
                        j + 4,
                        &format!(
                            "{} {} / {} x{} / max age {}s",
                            if e.favorite { "*" } else { "-" },
                            e.name,
                            species(e.kind),
                            e.count,
                            e.max_age
                        ),
                        INK,
                        1,
                        width - 60,
                    );
                    b.label(
                        left + 38,
                        j + 17,
                        &format!("First {}  Last {}", date(e.first), date(e.last)),
                        SHADE,
                        1,
                        width - 60,
                    );
                }
                Tab::Diary => {
                    let line = &self.journal[i].1;
                    let len = ((width - 24) / 8) as usize;
                    for k in 0..3 {
                        let line: String = line.chars().skip(k * len).take(len).collect();
                        b.text(left, j + 4 + k as i32 * 11, &line, INK)
                    }
                }
                Tab::Packs => {
                    let a = &self.packs[i];
                    b.stamp(
                        left,
                        j + 1,
                        38,
                        &a.sprite(if self.cfg.reduced_motion {
                            0
                        } else {
                            self.ms()
                        }),
                    );
                    b.label(
                        left + 44,
                        j + 4,
                        &format!(
                            "{} {} / {}",
                            if Some(&a.id) == self.active.as_ref() {
                                "ON"
                            } else {
                                "--"
                            },
                            a.id,
                            a.species
                        ),
                        INK,
                        1,
                        width - 66,
                    );
                    b.label(
                        left + 44,
                        j + 16,
                        &format!("{} / {}", a.author, a.license),
                        MOSS,
                        1,
                        width - 66,
                    );
                    b.label(left + 44, j + 28, &a.alt, SHADE, 1, width - 66)
                }
                Tab::Options => {
                    let c = &self.cfg;
                    let (label, on) = [
                        ("Low power", c.low_power),
                        ("Reduced motion", c.reduced_motion),
                        ("Night palette", c.night),
                        ("Weather effects", c.weather),
                        ("Sound", self.sound),
                        ("Adaptive CPU guard", c.adaptive),
                        (
                            "Recording",
                            c.history && !self.workers.stats.paused.load(Relaxed),
                        ),
                        ("Pocket companion", self.companion),
                        ("Reset camera", false),
                    ][i];
                    let value = if i == 8 || i == 7 {
                        "open"
                    } else if i == 4 && self.silent || i == 6 && !c.history {
                        "disabled"
                    } else if on {
                        "on"
                    } else {
                        "off"
                    };
                    b.text(
                        left + 3,
                        j + 3,
                        &format!("[{}] {:<22} {}", OPTIONS[i], label, value),
                        INK,
                    );
                    info = "Session only / edit config.toml for defaults".into();
                    #[cfg(feature = "audio")]
                    if let Some(e) = self.audio.error() {
                        info = e
                    }
                }
                Tab::Events => b.label(left, j + 4, &self.sample.events[i], INK, 1, width - 22),
                _ => (),
            }
        }
        if n > per {
            b.fill(
                x + width - 7,
                top + (self.row * per * step as usize / n) as i32,
                3,
                5,
                SHADE,
            )
        }
        b.label(left, b.h - 51, &info, MOSS, 1, width - 22)
    }
    fn hit(&mut self, i: i32, j: i32, w: i32, h: i32, action: Action) {
        self.hits.push(Hit { i, j, w, h, action })
    }
    fn button(&mut self, b: &mut Canvas, x: i32, y: i32, s: &str, a: Action, col: u32) -> i32 {
        let w = s.len() as i32 * 8 + 12;
        let hit = Hit {
            i: x,
            j: y,
            w,
            h: 17,
            action: a,
        };
        let color = if hit.contains(self.cursor) { GOLD } else { col };
        b.panel(x, y, w, 17, color);
        b.text(x + 6, y + 5, s, INK);
        self.hits.push(hit);
        x + w + 4
    }
    fn pixels(&self, p: &Proc, seed: u64, frame: u8, sleep: bool) -> [u32; 576] {
        if p.kind < 6
            && let Some(pack) = self
                .packs
                .iter()
                .find(|a| Some(&a.id) == self.active.as_ref() && a.matches(&p.name))
        {
            return pack.sprite(if self.cfg.reduced_motion || self.replay {
                0
            } else {
                self.ms()
            });
        }
        art::sprite(p.kind, seed, frame, sleep)
    }
    fn field(&mut self, b: &mut Canvas) {
        let z = self.zoom;
        let span = (b.w / z, b.h / z);
        self.center.0 = self.center.0.clamp(0, 960);
        self.center.1 = self.center.1.clamp(0, 540);
        let ox = (self.center.0 - span.0 / 2).clamp(0, (960 - span.0).max(0));
        let oy = (self.center.1 - span.1 / 2).clamp(0, (540 - span.1).max(0));
        let mx = (b.w - 960 * z).max(0) / 2;
        let my = (b.h - 540 * z).max(0) / 2;
        for (y, row) in b.data.chunks_exact_mut(b.w as usize).enumerate() {
            let wy = ((y as i32 - my) / z + oy).clamp(0, 539);
            let start = (wy * 960 + ox) as usize;
            if z == 1 && b.w <= 960 {
                row.copy_from_slice(&self.land[start..start + b.w as usize])
            } else {
                for (x, c) in row.iter_mut().enumerate() {
                    *c = self.land[(wy * 960 + ((x as i32 - mx) / z + ox).clamp(0, 959)) as usize]
                }
            }
        }
        let ms = self.ms();
        let fixed = self.cfg.reduced_motion || self.replay;
        if self.cfg.weather && !fixed && !self.cfg.low_power {
            let (n, dx, dy, c) = match self.sample.weather.as_str() {
                "Rain" => (95, 1, 7, 0xa8cfde),
                "Wind" => (50, 6, 1, MILK),
                "Fog" => (38, 16, 0, 0xd4dec7),
                _ => (18, 2, 1, PINK),
            };
            for i in 0..n {
                let t = (ms / 55 % 1000000) as i32;
                let x = (i * 131 + t * dx / 2) % b.w;
                let y = (i * i * 23 + t * dy) % b.h;
                b.fill(
                    x,
                    y,
                    if dy == 7 { 1 } else { dx },
                    if dy == 7 { 5 } else { 2 },
                    c,
                );
            }
        }
        let actors = self.world.visible(ms, fixed);
        self.visible = 0;
        let mut tip = None;
        for a in &actors {
            let x = (a.x - ox) * z + mx;
            let y = (a.y - oy) * z + my;
            let size = a.size * z;
            let l = x - size / 2;
            let t = y - size / 2;
            if l + size < 0 || l >= b.w || t + size < 25 || t > b.h - 24 {
                continue;
            }
            self.visible += 1;
            let p = self.sample.procs.iter().find(|p| p.id == a.id);
            if a.kind != 8 {
                let hit = Hit {
                    i: l,
                    j: t,
                    w: size,
                    h: size,
                    action: if a.count > 1 {
                        Action::Group(a.id)
                    } else {
                        Action::Select(a.id)
                    },
                };
                let hover =
                    hit.contains(self.cursor) && self.selected.is_none() && self.tab == Tab::Field;
                if hover {
                    tip = Some((
                        x,
                        y - size / 2 - 21,
                        if a.count > 1 {
                            format!("{} x{}", species(a.kind), a.count)
                        } else {
                            p.map_or_else(String::new, |p| format!("{} #{}", p.name, p.id.pid))
                        },
                    ))
                }
                let shade = if hover || Some(a.id) == self.selected {
                    MILK
                } else if a.gpu {
                    GOLD
                } else {
                    0x607649
                };
                b.fill(l + size / 6, t + size - 4, size * 2 / 3, 4, shade);
                b.fill(l + size / 4, t + size - 5, size / 2, 6, shade);
                self.hits.push(hit);
            }
            let pixels = if let Some(p) = p
                && a.kind != 8
            {
                self.pixels(p, a.seed, a.frame, a.sleep)
            } else {
                art::sprite(a.kind, a.seed, a.frame, a.sleep)
            };
            b.stamp(l, t, size, &pixels);
            if a.count > 1 {
                let s = a.count.to_string();
                let w = s.len() as i32 * 8 + 4;
                b.fill(x + 4, t - 1, w, 11, INK);
                b.text(x + 6, t + 1, &s, MILK)
            } else if a.io {
                b.fill(l, t + size / 2, 6, 6, SHADE);
                b.fill(l + 1, t + size / 2, 4, 4, GOLD)
            }
        }
        if let Some((x, y, name)) = tip {
            let s = short(&name, 28);
            let w = s.len() as i32 * 8 + 12;
            let l = (x - w / 2).clamp(0, (b.w - w).max(0));
            b.panel(l, y, w, 17, MILK);
            b.text(l + 6, y + 5, &s, INK)
        }
    }
    fn bar(&mut self, b: &mut Canvas) {
        let w = b.w;
        let h = b.h;
        b.fill(0, 0, w, 27, INK);
        b.fill(0, 0, w, 25, MILK);
        b.stamp(6, 0, 24, &art::sprite(7, 0, 0, false));
        b.label(34, 5, "mochida", MOSS, 2, 116);
        if w >= 560 {
            b.text(
                162,
                9,
                &format!("{} residents", self.sample.procs.len()),
                SHADE,
            );
        }
        let status = if self.replay {
            "REPLAY"
        } else if self.stale {
            "STALE"
        } else if self.sample.degraded {
            "Partial"
        } else if self.sample.time == 0 {
            "Reading"
        } else {
            "LIVE"
        };
        let climate = short(&self.sample.weather, 9);
        b.text(w - 270, 9, &format!("{status} / {climate}"), MOSS);
        self.button(b, w - 122, 3, "/ Find", Action::Key('/'), PAPER);
        self.button(
            b,
            w - 58,
            3,
            if self.cfg.low_power { "Eco" } else { "Full" },
            Action::Key('l'),
            GOLD,
        );
        b.fill(0, h - 27, w, 27, INK);
        let wide = w >= 606;
        let labels = if wide {
            [
                "World", "Tree", "Petdex", "Diary", "Packs", "Setup", "Log", "Rewind",
            ]
        } else {
            ["Map", "PID", "Dex", "Day", "Art", "Set", "Log", "<<"]
        };
        let mut x = 5;
        for (i, label) in labels.iter().enumerate() {
            let active = if i == 7 {
                self.replay
            } else {
                self.tab as usize == i
            };
            let k = if i == 7 {
                'r'
            } else {
                (b'1' + i as u8) as char
            };
            let s = if i == 7 && self.historical() {
                "Live".to_string()
            } else if wide {
                format!("{k} {label}")
            } else {
                label.to_string()
            };
            x = self.button(
                b,
                x,
                h - 23,
                &s,
                Action::Key(k),
                if active { GOLD } else { MILK },
            )
        }
        if self.tab == Tab::Field && self.selected.is_none() && !self.historical() {
            self.button(b, 8, 34, "-", Action::Key('-'), MILK);
            self.button(b, 32, 34, "+", Action::Key('+'), MILK);
            self.button(b, 56, 34, "Home", Action::Key('0'), MILK);
            self.button(b, w - 90, 34, "C Pocket", Action::Key('c'), MILK);
            if let Some(e) = self.sample.events.iter().find(|e| e.starts_with("alert")) {
                b.panel(7, h - 49, 305, 16, GOLD);
                b.label(12, h - 45, e, INK, 1, 296);
                self.hit(7, h - 49, 305, 16, Action::Open(Tab::Events))
            }
        }
        if self.replay && self.tab == Tab::Field && self.selected.is_none() {
            self.hits
                .retain(|h| h.j >= b.h - 27 || h.j + h.h < b.h - 62);
            b.fill(0, h - 62, w, 35, SHADE);
            let n = self.history.len();
            b.text(
                8,
                h - 55,
                &replay::label(
                    self.sample.time,
                    self.trail.back().map_or(self.sample.time, |s| s.time),
                    &self.zone,
                ),
                MILK,
            );
            if n > 0 {
                let x = self.button(
                    b,
                    168,
                    h - 60,
                    if self.playing { "Pause" } else { "Play" },
                    Action::Key(' '),
                    GOLD,
                );
                let x = self.button(
                    b,
                    x,
                    h - 60,
                    &format!("{}x", self.speed),
                    Action::Key('v'),
                    MILK,
                );
                self.button(b, x, h - 60, "[", Action::Key('['), PAPER);
                self.button(b, x + 24, h - 60, "]", Action::Key(']'), PAPER);
                b.fill(10, h - 36, w - 20, 3, PAPER);
                let len = n.saturating_sub(1).max(1);
                for i in 0..w - 20 {
                    self.hit(
                        10 + i,
                        h - 42,
                        1,
                        15,
                        Action::Seek(i as usize * len / (w - 21) as usize),
                    )
                }
                b.fill(
                    8 + ((w - 21) as usize * self.at / len) as i32,
                    h - 40,
                    5,
                    11,
                    GOLD,
                )
            }
        }
    }
    fn inspector(&mut self, b: &mut Canvas, id: Id) {
        self.hits.retain(|h| h.j >= b.h - 27 || h.j < 26);
        let span = b.w / self.zoom;
        let origin = (self.center.0 - span / 2).clamp(0, (960 - span).max(0));
        let right = self
            .world
            .position(id)
            .is_some_and(|(x, _)| (x - origin) * self.zoom > b.w - 268);
        let x = if right { 6 } else { b.w - 250 };
        let y = 31;
        b.panel(x, y, 244, b.h - 64, MILK);
        self.button(b, x + 216, y + 5, "X", Action::Close, PINK);
        let Some(p) = self.sample.procs.iter().find(|p| p.id == id) else {
            b.text(x + 8, y + 10, "No longer observed", SHADE);
            return;
        };
        b.stamp(
            x + 6,
            y + 3,
            36,
            &self.pixels(p, id.start, 0, p.state == 'S'),
        );
        b.text(x + 47, y + 8, species(p.kind), SHADE);
        b.label(x + 47, y + 21, &p.name, INK, 1, 186);
        let mut lines = vec![
            format!("PID {}  PPID {}", p.id.pid, p.parent),
            format!("{}  {} threads  age {}s", p.state, p.threads, p.age),
            format!("CPU {} / one core", cpu(p)),
            format!("RSS {:.2} MiB (shared too)", mb(p.rss)),
            format!("I/O {} B/s", num(p.io)),
            format!("GPU {} ns/last poll", num(p.gpu)),
            format!(
                "UID {} / {}",
                num(p.uid.map(u64::from)),
                if self.replay {
                    "history"
                } else if p.stale || self.stale {
                    "stale"
                } else {
                    "observed"
                }
            ),
            NOTES
                .get(p.kind as usize)
                .copied()
                .unwrap_or("Unknown")
                .into(),
        ];
        if p.kind == 7 && !self.replay {
            let m = &self.workers.stats;
            lines.extend([
                format!("PSS {} KiB", num(p.pss.map(|n| n / 1024))),
                format!("{:.1} fps  {} us/frame", self.fps, self.draw_us),
                format!(
                    "scan {} us / {} seen",
                    self.sample.latency_us,
                    self.sample.procs.len()
                ),
                format!(
                    "{} drawn / queue {}/6",
                    self.visible,
                    m.queued.load(Relaxed)
                ),
                format!(
                    "gaps {} / merged {}",
                    m.lost.load(Relaxed),
                    m.skipped.load(Relaxed)
                ),
                format!(
                    "disk {:.1} MiB / {}",
                    mb(m.bytes.load(Relaxed)),
                    if self.cfg.low_power {
                        "eco"
                    } else if self.cfg.adaptive && self.slow {
                        "CPU guard"
                    } else {
                        "normal"
                    }
                ),
            ])
        }
        if p.kind != 7 {
            for device in &self.sample.devices {
                for (task, records) in
                    [("compute", &device.compute), ("graphics", &device.graphics)]
                {
                    if let Some((_, bytes)) = records
                        .as_ref()
                        .and_then(|rows| rows.iter().find(|(key, _)| *key == p.id))
                    {
                        lines.push(format!(
                            "NV{} {task} {} MiB",
                            device.index,
                            bytes.map_or_else(|| "--".into(), |v| format!("{:.1}", mb(v)))
                        ));
                    }
                }
            }
            lines.push(format!("D descendants: {}", self.branch.len()));
            if lines.len() > 14 {
                lines.truncate(13);
                lines.push("More in JSON output".into())
            }
        }
        let step = ((b.h - 161) / lines.len() as i32).clamp(9, 13);
        for (i, line) in lines.iter().enumerate() {
            b.label(x + 9, y + 41 + i as i32 * step, line, INK, 1, 228)
        }
        let base = b.h - 82;
        if !self.replay {
            b.text(x + 9, base, "CPU", MOSS);
            for (i, s) in self.trail.iter().enumerate() {
                if let Some(cpu) = s.procs.iter().find(|q| q.id == id).and_then(|q| q.cpu) {
                    let height = (cpu.min(100.) * 0.13) as i32 + 1;
                    b.fill(x + 42 + i as i32 * 8, base + 8 - height, 6, height, MOSS)
                }
            }
        }
        let a = self.button(b, x + 7, b.h - 58, "B Parent", Action::Key('b'), PAPER);
        let a = self.button(b, a, b.h - 58, "J Child", Action::Key('j'), PAPER);
        if !self.historical() {
            self.button(b, a, b.h - 58, "C Pin", Action::Key('c'), GOLD);
        }
    }
    pub(super) fn draw(&mut self, b: &mut Canvas) {
        self.hits.clear();
        if self.companion {
            b.data.fill(MILK);
            if let Some(p) = self.sample.procs.iter().find(|p| Some(p.id) == self.pinned) {
                let frame = if self.cfg.reduced_motion {
                    0
                } else {
                    (self.ms() / 250 % 4) as u8
                };
                b.stamp(
                    (b.w - 44) / 2,
                    2,
                    44,
                    &self.pixels(p, p.id.start, frame, p.state == 'S'),
                );
                b.text(6, 49, &short(&p.name, 16), INK);
                b.text(6, 61, &format!("CPU {}", cpu(p)), MOSS)
            } else {
                b.text(5, 12, "Not observed", INK)
            }
            return;
        }
        self.field(b);
        if self.tab != Tab::Field {
            self.hits.clear();
            self.book(b)
        }
        self.bar(b);
        if let Some(id) = self.selected {
            self.inspector(b, id)
        }
        if !self.notice.is_empty() || self.pending.is_some() {
            let msg = if self.notice.is_empty() {
                "Reading archive..."
            } else {
                &self.notice
            };
            b.panel(8, 30, b.w - 16, 18, PINK);
            b.label(14, 35, msg, INK, 1, b.w - 28)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utc_and_leap_day() {
        assert_eq!(date(0), "1970-01-01 00:00:00");
        assert_eq!(date(951782400), "2000-02-29 00:00:00");
        assert_eq!(date(1709251199), "2024-02-29 23:59:59");
    }
}
