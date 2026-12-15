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
fn twilight(from: u32, to: u32, step: u32) -> u32 {
    let channel = |mask| (((from & mask) * (16 - step) + (to & mask) * step) >> 4) & mask;
    channel(0xff00ff) | channel(0x00ff00)
}

impl Stage {
    fn book(&mut self, b: &mut Canvas) {
        let width = (b.w - 32).min(620);
        let x = (b.w - width) / 2;
        let y = 34;
        let title = match self.tab {
            Tab::Tree => "Residents",
            Tab::Dex => "Petdex",
            Tab::Diary | Tab::Feed => "Journal",
            Tab::Packs | Tab::Awards => "Petdex",
            Tab::Options => "Settings",
            Tab::Events => "Diagnostics",
            Tab::Help => "Field guide",
            _ => return,
        };
        b.panel(x, y, width, b.h - 69, MILK);
        b.label(x + 9, y + 8, title, MOSS, 2, width - 50);
        self.button(b, x + width - 30, y + 6, "X", Action::Close, PINK);
        match self.tab {
            Tab::Dex | Tab::Packs | Tab::Awards => {
                let a = self.button(
                    b,
                    x + width - 252,
                    y + 6,
                    "Families",
                    Action::Open(Tab::Dex),
                    if self.tab == Tab::Dex { GOLD } else { PAPER },
                );
                let a = self.button(
                    b,
                    a,
                    y + 6,
                    "Achievements",
                    Action::Open(Tab::Awards),
                    if self.tab == Tab::Awards { GOLD } else { PAPER },
                );
                self.button(
                    b,
                    a,
                    y + 6,
                    "Packs",
                    Action::Open(Tab::Packs),
                    if self.tab == Tab::Packs { GOLD } else { PAPER },
                );
            }
            Tab::Feed | Tab::Diary => {
                let a = self.button(
                    b,
                    x + width - 226,
                    y + 6,
                    "Activity",
                    Action::Open(Tab::Feed),
                    if self.tab == Tab::Feed { GOLD } else { PAPER },
                );
                let a = self.button(
                    b,
                    a,
                    y + 6,
                    "Days",
                    Action::Open(Tab::Diary),
                    if self.tab == Tab::Diary { GOLD } else { PAPER },
                );
                self.button(
                    b,
                    a,
                    y + 6,
                    if self.historical() { "Live" } else { "Replay" },
                    Action::Key('r'),
                    MINT,
                );
                if self.tab == Tab::Feed {
                    self.feed_page(b, x, y, width);
                    return;
                }
            }
            Tab::Options => {
                self.button(
                    b,
                    x + width - 130,
                    y + 6,
                    "Diagnostics",
                    Action::Open(Tab::Events),
                    PAPER,
                );
            }
            Tab::Help => {
                self.help(b, x, y, width);
                return;
            }
            _ => (),
        }
        let left = x + 11;
        let mut top = y + 45;
        let mut step = 17;
        let mut info = "Use arrows or scroll to explore.".to_string();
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
                    ["Sort: Tree", "Sort: CPU", "Sort: RSS"][self.sort as usize],
                    Action::Key('t'),
                    GOLD,
                );
                self.button(
                    b,
                    end,
                    y + 29,
                    &format!(
                        "Show: {}",
                        if self.filter == 0 {
                            "All"
                        } else {
                            species(self.filter - 1)
                        }
                    ),
                    Action::Key('f'),
                    PAPER,
                );
                if self.sort == 0 && self.query.is_empty() && self.members.is_empty() {
                    self.button(
                        b,
                        x + width - 95,
                        y + 29,
                        "Fold branch",
                        Action::Key('x'),
                        PAPER,
                    );
                }
                top = y + 65;
                b.text(left + 2, y + 52, "Process", MOSS);
                b.text(
                    x + width - 290,
                    y + 52,
                    "PID     State              CPU / core     RSS",
                    MOSS,
                );
                order = self.rows();
                if self.sort == 0 {
                    depth.extend(world::tree(&self.sample, &HashSet::new()))
                }
                info = format!(
                    "{} found   /   Select a resident for their profile",
                    order.len()
                );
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
            Tab::Awards => {
                step = 26;
                info = "Milestones from recorded activity".into();
                self.awards.len()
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
                info = "Select to favorite   /   * favorite   /   UTC".into();
                self.dex.len()
            }
            Tab::Diary => {
                step = 39;
                info = "Select a day entry to open the recorded scene.".into();
                self.journal.len()
            }
            Tab::Options => {
                top = y + 32;
                step = ((b.h - 130) / 9).clamp(12, 21);
                OPTIONS.len()
            }
            Tab::Events => {
                b.label(left, y + 30, &self.sample.reason, MOSS, 1, width - 22);
                info = "Latest raw sample / PID:start ticks".into();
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
                    b.label(left + indent, j + 5, &s, INK, 1, width - 304 - indent);
                    b.text(
                        x + width - 290,
                        j + 5,
                        &format!(
                            "{:<7} {:<18} {:>8} {:>10}",
                            p.id.pid,
                            if p.stale {
                                "Stale"
                            } else {
                                profile::state(p.state)
                            },
                            cpu(p),
                            profile::memory(p.rss)
                        ),
                        INK,
                    );
                }
                Tab::Awards => {
                    let (kind, reason) = match self.awards[i].as_str() {
                        "The Architect" => (1, "Observed a build tool in the workshop."),
                        "Ghost Hunter" => (6, "Observed a zombie process."),
                        "The Immortal" => (2, "Observed a process at least seven days old."),
                        _ => (0, "Recorded discovery."),
                    };
                    b.stamp(left, j, 23, &art::sprite(kind, 2, 0, false));
                    b.label(left + 30, j + 8, &self.awards[i], INK, 1, 108);
                    b.label(left + 146, j + 8, reason, MOSS, 1, width - 166);
                }
                Tab::Dex => {
                    let e = &self.dex[i];
                    b.stamp(left, j, 32, &art::sprite(e.kind, e.first, 0, false));
                    b.label(
                        left + 38,
                        j + 4,
                        &format!(
                            "{} {} / {} / Encounters: {} / Looks: {}",
                            if e.favorite { "*" } else { "-" },
                            e.name,
                            species(e.kind),
                            e.count,
                            e.variants
                        ),
                        INK,
                        1,
                        width - 60,
                    );
                    b.label(
                        left + 38,
                        j + 17,
                        &if width < 520 {
                            format!(
                                "First {}   Last {}   Age {}",
                                short(&date(e.first), 10),
                                short(&date(e.last), 10),
                                profile::age(e.max_age)
                            )
                        } else {
                            format!(
                                "First {}   Last {}   Oldest {}",
                                date(e.first),
                                date(e.last),
                                profile::age(e.max_age)
                            )
                        },
                        SHADE,
                        1,
                        width - 60,
                    );
                }
                Tab::Diary => {
                    let line = &self.journal[i].1;
                    b.wrap(left, j + 4, line, INK, width - 24, 3);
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
                    let value = if i == 8 {
                        "reset"
                    } else if i == 7 {
                        "open"
                    } else if i == 4 && self.silent || i == 6 && !c.history {
                        "disabled"
                    } else if on {
                        "on"
                    } else {
                        "off"
                    };
                    b.text(left + 3, j + 3, &format!("  {:<20} {}", label, value), INK);
                    b.label(
                        left + 196,
                        j + 3,
                        [
                            "Slower scans, fewer effects",
                            "Hold animations still",
                            "Light the village lanterns",
                            "Show pressure in the landscape",
                            "Ambient sounds and soft chimes",
                            "Ease off when CPU stays high",
                            "Keep local observations",
                            "Use the same window and sampler",
                            "Return to the village center",
                        ][i],
                        SHADE,
                        1,
                        width - 217,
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
    pub(super) fn hit(&mut self, i: i32, j: i32, w: i32, h: i32, action: Action) {
        self.hits.push(Hit { i, j, w, h, action })
    }
    pub(super) fn button(
        &mut self,
        b: &mut Canvas,
        x: i32,
        y: i32,
        s: &str,
        a: Action,
        col: u32,
    ) -> i32 {
        let w = s.len() as i32 * 6 + 12;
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
    pub(super) fn pixels(&self, p: &Proc, seed: u64, frame: u8, sleep: bool) -> [u32; 576] {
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
        if self.cfg.reduced_motion
            || self.cfg.low_power
            || self
                .previous_land
                .as_ref()
                .is_some_and(|(_, start)| start.elapsed() >= Duration::from_millis(1200))
        {
            self.previous_land = None
        }
        let fade = self
            .previous_land
            .as_ref()
            .map(|(old, start)| (old, (start.elapsed().as_millis() / 75).min(16) as u32));
        for (y, row) in b.data.chunks_exact_mut(b.w as usize).enumerate() {
            let wy = ((y as i32 - my) / z + oy).clamp(0, 539);
            let start = (wy * 960 + ox) as usize;
            if let Some((old, step)) = fade {
                for (x, c) in row.iter_mut().enumerate() {
                    let idx = (wy * 960 + ((x as i32 - mx) / z + ox).clamp(0, 959)) as usize;
                    *c = twilight(old[idx], self.land[idx], step)
                }
            } else if z == 1 && b.w <= 960 {
                row.copy_from_slice(&self.land[start..start + b.w as usize])
            } else {
                for (x, c) in row.iter_mut().enumerate() {
                    *c = self.land[(wy * 960 + ((x as i32 - mx) / z + ox).clamp(0, 959)) as usize]
                }
            }
        }
        let ms = self.ms();
        let fixed = self.cfg.reduced_motion || self.replay;
        if !fixed && !self.cfg.low_power {
            crate::ambience::decorate(
                b,
                (mx - ox * z, my - oy * z),
                z,
                ms,
                self.cfg.night,
                self.cfg.weather.then_some(self.sample.weather.as_str()),
            );
        }
        self.landmarks(b, (mx - ox * z, my - oy * z), z);
        let actors = self.world.display(ms, fixed);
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
                            format!("{} group / {} residents", species(a.kind), a.count)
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
            let mut pixels = if let Some(p) = p
                && a.kind != 8
            {
                self.pixels(p, a.seed, a.frame, a.sleep)
            } else {
                art::sprite(a.kind, a.seed, a.frame, a.sleep)
            };
            if !fixed && self.active.is_none() {
                crate::ambience::pose(a, &mut pixels, ms)
            }
            b.stamp(l, t, size, &pixels);
            if a.kind != 8 && p.is_some_and(|p| self.favorite.contains(&p.name)) {
                b.fill(l, t + 1, 7, 4, INK);
                b.fill(l + 1, t + 1, 5, 3, GOLD);
                b.fill(l + 2, t, 3, 5, GOLD)
            }
            if Some(a.id) == self.selected {
                for i in 0..4 {
                    b.fill(x - 4 + i, t - 9 + i, 9 - 2 * i, 1, INK)
                }
                b.fill(x - 2, t - 8, 5, 1, GOLD)
            }
            if a.count > 1 {
                let s = format!("x{}", a.count);
                let w = s.len() as i32 * 6 + 6;
                b.fill(x + 4, t - 3, w, 12, INK);
                b.text(x + 7, t - 1, &s, GOLD);
                self.hit(x + 4, t - 3, w, 12, Action::Group(a.id));
            } else if a.io {
                b.fill(l, t + size / 2, 6, 6, SHADE);
                b.fill(l + 1, t + size / 2, 4, 4, GOLD)
            }
        }
        if let Some((x, y, name)) = tip {
            let s = short(&name, 28);
            let w = s.chars().count() as i32 * 6 + 12;
            let l = (x - w / 2).clamp(0, (b.w - w).max(0));
            b.panel(l, y, w, 17, MILK);
            b.text(l + 6, y + 5, &s, INK)
        }
    }
    pub(super) fn draw(&mut self, b: &mut Canvas) {
        self.hits.clear();
        if self.companion {
            let fg = if self.cfg.night { MILK } else { INK };
            b.data.fill(if self.cfg.night { INK } else { MILK });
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
                let name = short(&p.name, 15);
                b.bold((b.w - 8 * name.chars().count() as i32) / 2, 47, &name, fg);
                let info = if p.stale || self.stale {
                    "Stale observation".into()
                } else {
                    format!("{} / CPU {}", profile::state(p.state), cpu(p))
                };
                b.label(5, 61, &info, fg, 1, b.w - 10)
            } else {
                b.stamp((b.w - 36) / 2, 3, 36, &art::sprite(8, 0, 0, false));
                b.text(6, 43, "No longer observed", fg);
                b.text(6, 57, "Click to return", fg)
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
    #[test]
    fn lighting_preserves_channel_boundaries() {
        let old = 0xff88cc;
        let new = 0x011004;
        assert_eq!(twilight(old, new, 0), old);
        assert_eq!(twilight(old, new, 8), 0x804c68);
        assert_eq!(twilight(old, new, 16), new);
    }
}
