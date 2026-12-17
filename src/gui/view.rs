use super::*;
pub(super) const OPTIONS: [char; 9] = ['l', 'm', 'n', 'w', 's', 'a', 'p', 'c', '0'];
fn species(k: u8) -> &'static str {
    SPECIES.get(k as usize).copied().unwrap_or("Unknown")
}
/// What each species stands for, in plain words, for the Petdex guide.
pub(super) fn role(k: u8) -> &'static str {
    match k {
        0 => "Everyday programs no other kind claims.",
        1 => "Build tools and compilers: cargo, rustc, gcc, make.",
        2 => "Background services: systemd units, daemons, cron.",
        3 => "Browsers, editors and terminals: Brave, VS Code.",
        4 => "Heavy work: video encoding, 3D, local models.",
        5 => "Kernel workers with no program file in memory.",
        6 => "Zombies: only an exit status is left to collect.",
        _ => "This monitor itself, watching everything else.",
    }
}
/// Which application a crowd belongs to: one label when every member shares it,
/// else None plus whether any member had a resolved application at all.
pub(super) fn crowd_app(
    index: &std::collections::HashMap<Id, u32>,
    sample: &Option<Arc<Sample>>,
    members: &[Id],
) -> (Option<String>, bool) {
    let mut family: Option<(String, String)> = None;
    let mut named = false;
    let mut mixed = false;
    for id in members {
        let Some(app) = super::observed(index, sample, *id).and_then(|p| p.app.as_ref()) else {
            mixed = true;
            family = None;
            continue;
        };
        named = true;
        match &family {
            Some((key, _)) if *key != app.key => {
                mixed = true;
                family = None;
            }
            Some(_) => {}
            None if !mixed => family = Some((app.key.clone(), app.label.clone())),
            None => {}
        }
    }
    (family.map(|(_, label)| label), named)
}
/// A crowd of one kind is either one application, several, or processes whose
/// application could not be resolved, and the label says which.
pub(super) fn group_tip(kind: u8, count: usize, app: Option<&str>, named: bool) -> String {
    match (app, named) {
        (Some(app), _) => format!("{} / {} processes of one app", short(app, 12), count),
        (None, true) => format!("{} / {} processes, several apps", species(kind), count),
        (None, false) => format!("{} / {} processes, apps unknown", species(kind), count),
    }
}
/// The application name leads; the species is the secondary label.
pub(super) fn single_tip(name: &str, kind: u8) -> String {
    format!("{} / {}", name, species(kind))
}
fn cpu(p: &Proc) -> String {
    p.cpu.map_or_else(|| "--".into(), |v| format!("{v:.1}%"))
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

/// Overlapping area of two rectangles, zero when they do not meet.
fn overlap_area(a: [i32; 4], b: [i32; 4]) -> i64 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    i64::from(w.max(0)) * i64::from(h.max(0))
}

/// Where a crowd badge can stand without covering a creature or another badge.
/// The four candidates are above the head, to the right, to the left and below
/// the feet; the first that touches nothing wins, otherwise the one that covers
/// the least. A badge is never dropped for want of a perfectly clear spot.
fn badge_spot(at: [i32; 4], w: i32, taken: &[[i32; 4]], limits: [i32; 4]) -> [i32; 4] {
    let [l, t, size, _] = at;
    let h = 12;
    let candidates = [
        [l + size / 2 - w / 2, t - h - 2, w, h],
        [l + size + 2, t + size / 3, w, h],
        [l - w - 2, t + size / 3, w, h],
        [l + size / 2 - w / 2, t + size + 2, w, h],
        [l + size - 2, t - h - 8, w, h],
        [l - w + 2, t - h - 8, w, h],
    ];
    let mut best: Option<(i64, [i32; 4])> = None;
    let [left, top, right, bottom] = limits;
    for mut rect in candidates {
        rect[0] = rect[0].clamp(left, right.max(left));
        rect[1] = rect[1].clamp(top, bottom.max(top));
        let covered: i64 = taken.iter().map(|other| overlap_area(rect, *other)).sum();
        if covered == 0 {
            return rect;
        }
        if best.is_none_or(|(least, _)| covered < least) {
            best = Some((covered, rect));
        }
    }
    best.map_or(candidates[0], |(_, rect)| rect)
}

fn ball_offset(toy: &crate::behaviour::Prop, ms: u64, z: i32, fixed: bool) -> (i32, i32) {
    let remaining = if fixed {
        0
    } else {
        900 - ms.saturating_sub(toy.born).min(900) as i32
    };
    (
        remaining * remaining * toy.roll * z / (900 * 900),
        remaining,
    )
}

impl Stage {
    fn book(&mut self, b: &mut Canvas) {
        let width = (b.w - 32).min(620);
        let x = (b.w - width) / 2;
        let y = 34;
        let title = match self.tab {
            Tab::Departed => "Last seen",
            Tab::Overview => "Resources",
            Tab::Diagnosis => "System health",
            Tab::Preferences => "Preferences",
            Tab::Summary => "While away",
            Tab::Guide => "Welcome",
            Tab::Watches => "Watches",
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
            Tab::Departed => return self.departed(b, x, y, width),
            Tab::Overview
            | Tab::Diagnosis
            | Tab::Preferences
            | Tab::Summary
            | Tab::Guide
            | Tab::Watches => return self.monitor(b, x, y, width),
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
                self.button(
                    b,
                    x + width - 284,
                    y + 6,
                    "Away",
                    Action::Open(Tab::Summary),
                    MINT,
                );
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
                    x + width - 230,
                    y + 6,
                    "Preferences",
                    Action::Open(Tab::Preferences),
                    MINT,
                );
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
        let mut discoveries = Vec::new();
        let n = match self.tab {
            Tab::Tree => return self.explorer(b, x, y, width),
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
                let mut guide = None;
                for k in 0..8 {
                    let px = left + k as i32 * 27;
                    if known.contains(&k) {
                        b.stamp(px, y + 27, 25, &art::sprite(k, 0, 0, false, 0))
                    } else {
                        b.text(px + 8, y + 36, "?", SHADE)
                    }
                    let (cx, cy) = self.cursor;
                    if cx >= px && cx < px + 25 && cy >= y + 27 && cy < y + 52 {
                        guide = Some((k, known.contains(&k)))
                    }
                    // The window only redraws when the pointer crosses a hit,
                    // and these icons are the whole guide, so they register one.
                    self.hits.push(Hit {
                        i: px,
                        j: y + 27,
                        w: 25,
                        h: 25,
                        action: Action::Idle,
                    });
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
                if self.typing || !self.query.is_empty() {
                    b.label(
                        left + 225,
                        y + 36,
                        &format!("/ {}_", self.query),
                        INK,
                        1,
                        width - 250,
                    );
                } else if let Some((k, met)) = guide {
                    let line = if met {
                        format!("{}: {}", species(k), role(k))
                    } else {
                        "Not met yet. It appears once observed.".into()
                    };
                    b.label(left + 225, y + 32, &line, MOSS, 1, width - 248)
                } else {
                    b.text(left + 230, y + 36, title, MOSS);
                }
                top = y + 56;
                info = "Hover a species for its role   /   Select to favorite".into();
                discoveries = self.discoveries();
                discoveries.len()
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
                } else if self.pending.is_some() || self.waited.is_some() {
                    // A read in flight is not an empty archive: showing
                    // "No entries yet" over a pending answer reads as a defect.
                    "Reading the archive"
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
                Tab::Awards => {
                    let (kind, reason) = match self.awards[i].as_str() {
                        "The Architect" => (1, "Observed a build tool in the workshop."),
                        "Ghost Hunter" => (6, "Observed a zombie process."),
                        "The Immortal" => (2, "Observed a process at least seven days old."),
                        "Settler" => (0, "Recorded twenty-five distinct residents."),
                        _ => (0, "Recorded discovery."),
                    };
                    b.stamp(left, j, 23, &art::sprite(kind, 2, 0, false, 0));
                    b.label(left + 30, j + 8, &self.awards[i], INK, 1, 108);
                    b.label(left + 146, j + 8, reason, MOSS, 1, width - 166);
                }
                Tab::Dex => {
                    let e = &self.dex[discoveries[i]];
                    b.stamp(left, j, 32, &art::sprite(e.kind, e.first, 0, false, 0));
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
                    info = "8 Preferences to save settings   /   K second pocket".into();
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
    pub(super) fn pixels(
        &self,
        p: &Proc,
        seed: u64,
        frame: u8,
        sleep: bool,
        mood: u8,
    ) -> [u32; 576] {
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
        art::sprite(p.kind, seed, frame, sleep, mood)
    }

    fn bridge_foreground(&self, b: &mut Canvas, a: &crate::world::Actor) {
        use crate::terrain::{BRIDGE_HALF, BRIDGE_X, BRIDGE_Y, W, front_rail, on_bridge};
        let foot = a.ground.1 + a.size / 3;
        if a.kind == 8 || !on_bridge(a.ground.0, foot) {
            return;
        }
        let (ox, oy, z, mx, my) = self.view;
        let half = (a.size + 1) / 2;
        for wy in (a.y - half).max(BRIDGE_Y - 7)..=(a.y + half).min(BRIDGE_Y + 26) {
            for wx in (a.x - half).max(BRIDGE_X - BRIDGE_HALF - 1)
                ..=(a.x + half).min(BRIDGE_X + BRIDGE_HALF + 1)
            {
                if front_rail(wx, wy) {
                    let index = (wy * W + wx) as usize;
                    let pixel = self.land[index];
                    let pixel = self.previous_land.as_ref().map_or(pixel, |(old, start)| {
                        twilight(
                            old[index],
                            pixel,
                            (start.elapsed().as_millis() / 75).min(16) as u32,
                        )
                    });
                    b.fill((wx - ox) * z + mx, (wy - oy) * z + my, z, z, pixel);
                }
            }
        }
    }

    fn field(&mut self, b: &mut Canvas, ms: u64) {
        // Navigation (27), the notice band (30) and the care popover (26) all
        // sit over the meadow, so aiming stops above them.
        self.chrome_from = b.h - 64;
        let want = if self.cfg.weather {
            Some(self.sample.weather.clone())
        } else {
            None
        };
        if self.land_weather != want {
            self.land = crate::art::landscape(self.cfg.night);
            if let Some(weather) = &want {
                crate::art::tint(&mut self.land, weather);
            }
            self.land_weather = want;
        }
        self.refresh_lookup();
        let z = self.zoom;
        let span = (b.w / z, b.h / z);
        self.center.0 = self.center.0.clamp(0, 960);
        self.center.1 = self.center.1.clamp(0, 540);
        let ox = (self.center.0 - span.0 / 2).clamp(0, (960 - span.0).max(0));
        let oy = (self.center.1 - span.1 / 2).clamp(0, (540 - span.1).max(0));
        let mx = (b.w - 960 * z).max(0) / 2;
        let my = (b.h - 540 * z).max(0) / 2;
        self.view = (ox, oy, z, mx, my);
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
        let started = std::time::Instant::now();
        // The landscape is copied by source pixel and expanded into spans, so
        // no pixel needs a division and the writes stay in row order.
        for (y, row) in b.data.chunks_exact_mut(b.w as usize).enumerate() {
            let wy = ((y as i32 - my) / z + oy).clamp(0, 539);
            let source = &self.land[(wy * 960) as usize..][..960];
            if let Some((old, step)) = fade {
                let old = &old[(wy * 960) as usize..][..960];
                for (x, c) in row.iter_mut().enumerate() {
                    let idx = ((x as i32 - mx) / z + ox).clamp(0, 959) as usize;
                    *c = twilight(old[idx], source[idx], step)
                }
            } else if z == 1 && b.w <= 960 {
                row.copy_from_slice(&source[ox as usize..ox as usize + b.w as usize])
            } else if z == 2 && mx == 0 {
                let (pairs, tail) = row.as_chunks_mut::<2>();
                for (pair, c) in pairs.iter_mut().zip(&source[ox as usize..]) {
                    *pair = [*c; 2]
                }
                // An odd canvas width leaves one column past the pairs.
                if let Some(last) = tail.first_mut() {
                    *last = source[(pairs.len() + ox as usize).min(959)]
                }
            } else if mx == 0 {
                // Whole columns are visible: one pass per source column.
                let mut wx = ox;
                let mut left = 0;
                while left < b.w as usize && wx < 960 {
                    let right = ((left as i32 + z) as usize).min(b.w as usize);
                    row[left..right].fill(source[wx as usize]);
                    left = right;
                    wx += 1;
                }
                if left < b.w as usize {
                    row[left..].fill(source[959]);
                }
            } else {
                for (x, slot) in row.iter_mut().enumerate() {
                    *slot = source[((x as i32 - mx) / z + ox).clamp(0, 959) as usize];
                }
            }
        }
        // The landscape is written straight into the pixels, so a frame that
        // rebakes it — a pan, a zoom, a night toggle or a twilight fade — has to
        // present the whole canvas rather than the damage bands.
        let key = (b.w, b.h, z, ox, oy, self.cfg.night);
        if fade.is_some() || self.land_key != Some(key) {
            self.land_key = Some(key);
            b.touch(0, 0, b.w, b.h);
        }
        self.part(6, started);
        // Reduced motion stills the picture by request. Replay is a recording of
        // real observations, not a still: its residents keep breathing, blinking
        // and bobbing, and the light keeps moving, so the scene reads as alive
        // while every number on screen still belongs to the archived moment.
        let fixed = self.cfg.reduced_motion;
        let ambient = std::time::Instant::now();
        if !fixed {
            crate::ambience::decorate(
                b,
                (mx - ox * z, my - oy * z),
                z,
                ms,
                self.cfg.night,
                self.cfg.weather.then_some(self.sample.weather.as_str()),
                !self.cfg.low_power,
            );
        }
        self.part(7, ambient);
        self.landmarks(b, (mx - ox * z, my - oy * z), z);
        let walk = std::time::Instant::now();
        let actors = self.world.display(ms, fixed);
        let (replay, field) = (self.historical(), self.tab == Tab::Field || self.zen);
        let clip = [0, 25, b.w, b.h - 24];
        if let Some(trace) = &mut self.trace {
            let events = self.world.take_events();
            trace.begin(trace::Scene {
                ms,
                sample: &self.sample,
                replay,
                fixed,
                field,
                initialized: self.world.initialized(),
                view: self.view,
                clip,
            });
            trace.events(&events);
        }
        self.part(2, walk);
        self.visible = 0;
        let mut tip = None;
        let pet = self.village.tool == Tool::Pet && self.tab == Tab::Field && !replay;
        let pet_hover = if pet && !self.over_ui() {
            actors
                .iter()
                .rev()
                .find(|a| {
                    let half = a.size * z / 2;
                    let x = (a.x - ox) * z + mx;
                    let y = (a.y - oy) * z + my;
                    a.life == world::Life::Active
                        && (self.cursor.0 - x).abs() < half
                        && (self.cursor.1 - y).abs() < half
                        && super::observed(&self.lookup, &self.lookup_sample, a.id)
                            .is_some_and(|p| !p.stale)
                })
                .map(|a| a.body)
        } else {
            None
        };
        // Reserve the painted feet, props and earlier badges in screen space.
        let s = (z + 1).max(2);
        let mut bodies: Vec<[i32; 4]> = Vec::with_capacity(
            actors.len() * 2 + self.village.toys.len() + self.village.treats.len(),
        );
        for a in &actors {
            let size = a.size * z;
            let l = (a.x - ox) * z + mx - size / 2;
            let t = (a.y - oy) * z + my - size / 2;
            bodies.push([l + size * 3 / 10, t + size / 5, size * 2 / 5, size * 3 / 5]);
        }
        for toy in &self.village.toys {
            let (offset, _) = ball_offset(toy, ms, z, fixed);
            let x = (toy.x - ox) * z + mx - offset;
            let y = (toy.y - oy) * z + my;
            bodies.push([x - 4 * s, y - 8 * s, 9 * s, 13 * s]);
        }
        for treat in &self.village.treats {
            let x = (treat.x - ox) * z + mx;
            let y = (treat.y - oy) * z + my;
            bodies.push([x - 3 * s, y - 2 * s, 7 * s, 7 * s]);
        }
        for a in &actors {
            let x = (a.x - ox) * z + mx;
            let y = (a.y - oy) * z + my;
            let size = a.size * z;
            let l = x - size / 2;
            let t = y - size / 2;
            if l + size <= clip[0] || l >= clip[2] || t + size <= clip[1] || t >= clip[3] {
                if let Some(trace) = &mut self.trace {
                    trace.actor(a, [l, t, size], None, clip, field, "culled");
                }
                continue;
            }
            self.visible += 1;
            let p = super::observed(&self.lookup, &self.lookup_sample, a.id);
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
                let hover = if pet {
                    pet_hover == Some(a.body)
                } else {
                    hit.contains(self.cursor) && self.selected.is_none() && self.tab == Tab::Field
                };
                if hover
                    && !pet
                    && !self.village.popover
                    && (!self.village.notice || self.notice.is_empty())
                {
                    tip = Some((
                        x,
                        y - size / 2 - 21,
                        if a.count > 1 {
                            let (app, named) = crowd_app(
                                &self.lookup,
                                &self.lookup_sample,
                                self.world.members(a.id),
                            );
                            group_tip(a.kind, a.count, app.as_deref(), named)
                        } else {
                            p.map_or_else(String::new, |p| single_tip(&self.label_of(p), p.kind))
                        },
                    ));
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
                if !pet || a.life == world::Life::Active && p.is_some_and(|p| !p.stale) {
                    self.hits.push(hit);
                }
            }
            let mut pixels = if let Some(p) = p
                && a.kind != 8
                && self.active.is_some()
            {
                self.pixels(p, a.seed, a.frame, a.sleep, a.mood)
            } else {
                cached_sprite(&mut self.sprites, a.kind, a.seed, a.frame, a.sleep, a.mood)
            };
            if !fixed && self.active.is_none() {
                crate::ambience::pose(a, &mut pixels, ms)
            }
            b.stamp(l, t, size, &pixels);
            self.bridge_foreground(b, a);
            if let Some(trace) = &mut self.trace {
                trace.actor(a, [l, t, size], Some(&pixels), clip, field, "drawn");
            }
            if let Some(p) = p.filter(|p| a.kind != 8 && !p.stale) {
                if let Some(color) = world::accessory(p) {
                    b.fill(x - 3, t + size / 4, 6, 3, INK);
                    b.fill(x - 2, t + size / 4, 4, 2, color);
                }
                if self.cfg.hotspots && (p.cpu.is_some_and(|v| v >= 90.) || p.rss >= 1 << 30) {
                    b.fill(l, t + size - 2, size, 2, PINK)
                }
            }
            if a.kind != 8 && p.is_some_and(|p| self.favorite.contains(&p.name)) {
                b.fill(l, t + 1, 7, 4, INK);
                b.fill(l + 1, t + 1, 5, 3, GOLD);
                b.fill(l + 2, t, 3, 5, GOLD)
            }
            if Some(a.id) == self.selected || Some(a.id) == self.browser.marker {
                for dx in [l - 1, l + size] {
                    b.fill(dx, t + 4, 1, size - 8, GOLD)
                }
                for i in 0..4 {
                    b.fill(x - 4 + i, t - 9 + i, 9 - 2 * i, 1, INK)
                }
                b.fill(x - 2, t - 8, 5, 1, GOLD)
            }
            if a.count > 1 {
                // A crowd badge stands beside its creature, never on it: the
                // planner looks at every body and every badge already placed,
                // and the result is clamped so it neither runs out of the
                // window nor climbs under the top bar.
                let label = format!("x{}", a.count);
                let w = label.len() as i32 * 6 + 6;
                let spot = badge_spot([l, t, size, 0], w, &bodies, [4, 30, b.w - w - 4, b.h - 46]);
                let [bx, by, _, _] = spot;
                bodies.push(spot);
                b.fill(bx, by, w, 12, INK);
                b.text(bx + 3, by + 2, &label, GOLD);
                if !pet {
                    self.hit(bx, by, w, 12, Action::Group(a.id));
                }
            } else if a.io {
                b.fill(l, t + size / 2, 6, 6, SHADE);
                b.fill(l + 1, t + size / 2, 4, 4, GOLD)
            }
        }
        // Cosmetic props: treats, the ball, and bounded hearts. They are drawn
        // in landscape coordinates like the actors they sit beside.
        if !self.historical() {
            // A pointer resting on the popover or the bar is not aiming at the
            // meadow, so it must not overwrite the last real aim.
            if !self.over_ui()
                && let Some(aim) = self.pointer_landscape().filter(|at| super::meadow(*at))
            {
                self.village.aim = Some(aim);
            }
        } else {
            self.village.treats.clear();
            self.village.toys.clear();
            self.village.motes.clear();
        }
        crate::behaviour::expire(&mut self.village.treats, ms);
        crate::behaviour::expire(&mut self.village.toys, ms);
        // Props are drawn in screen pixels, so they scale with the field: a
        // four pixel berry is a stray mark beside a resident at 2x.
        // The field fits into a logical canvas that the presenter then scales,
        // so a prop sized in single canvas pixels reads as a dot on a 1080p
        // screen. Size props against the sprite scale instead.
        for toy in &self.village.toys {
            let (offset, remaining) = ball_offset(toy, ms, z, fixed);
            let x = (toy.x - ox) * z + mx - offset;
            let ground = (toy.y - oy) * z + my;
            let phase = (offset.abs() / s) % 8;
            let bounce = (phase.min(8 - phase)) * s * remaining / 1800;
            let y = ground - bounce;
            b.fill(x - 3 * s, ground + 4 * s, 7 * s, s, 0x607649);
            for (row, half) in [1, 2, 3, 4, 4, 4, 3, 2, 1].into_iter().enumerate() {
                let top = y + (row as i32 - 4) * s;
                b.fill(x - half * s, top, (2 * half + 1) * s, s, INK);
                if row == 0 || row == 8 {
                    continue;
                }
                let shade = if row > 5 { 0xd8cdb8 } else { MILK };
                b.fill(x - (half - 1) * s, top, (2 * half - 1) * s, s, shade);
                let stripe = (phase + row as i32 / 2) % 6 - 2;
                if stripe.abs() < half {
                    b.fill(x + stripe * s, top, s, s, 0xe46a86);
                }
            }
        }
        if !self.historical()
            && let Some((at, (x, y), _)) = &self.village.gather
            && at.elapsed() < Duration::from_millis(760)
        {
            let age = if self.cfg.reduced_motion {
                0
            } else {
                at.elapsed().as_millis() as i32
            };
            let x = (x - ox) * z + mx;
            let y = (y - oy) * z + my;
            let r = (11 + age / 35) * z;
            for dx in [-r, r] {
                b.fill(x + dx - s, y - s, 2 * s, 3 * s, GOLD);
            }
            for dy in [-r / 2, r / 2] {
                b.fill(x - 2 * s, y + dy, 4 * s, s, GOLD);
            }
        }
        for treat in &self.village.treats {
            let x = (treat.x - ox) * z + mx;
            let y = (treat.y - oy) * z + my;
            b.fill(x - 3 * s, y - s, 7 * s, 4 * s, INK);
            b.fill(x - 2 * s, y + 3 * s, 5 * s, s, INK);
            b.fill(x - s, y + 4 * s, 3 * s, s, INK);
            b.fill(x - 2 * s, y, 5 * s, 3 * s, 0xd94a5a);
            b.fill(x - s, y + 3 * s, 3 * s, s, 0xb83952);
            b.fill(x - 2 * s, y, s, s, 0xf2a0a8);
            b.fill(x + s, y + s, s, s, 0xf2a0a8);
            b.fill(x - 2 * s, y - 2 * s, 5 * s, 2 * s, 0x466845);
            b.fill(x - s, y - 2 * s, 2 * s, s, 0x8cab5c);
        }
        for mote in &self.village.motes {
            let Some(age) = ms.checked_sub(mote.born) else {
                continue;
            };
            let Some(actor) = actors
                .iter()
                .find(|a| (a.id, a.body) == mote.anchor && a.life == world::Life::Active)
            else {
                continue;
            };
            if age >= crate::behaviour::MOTE_MS {
                continue;
            }
            let rise = if fixed { 0 } else { (age / 80) as i32 };
            let x = (actor.x + mote.x - ox) * z + mx - 2 * s;
            let y = (actor.y - actor.size / 2 + mote.y - oy) * z + my - (rise + 5) * z - 3 * s;
            if y < 32 || y + 7 * s >= b.h - 30 {
                continue;
            }
            let pink = 0xe46a86;
            b.fill(x - s / 2, y + 2 * s, 6 * s, 2 * s, INK);
            b.fill(x, y + s / 2, 2 * s, s, INK);
            b.fill(x + 3 * s, y + s / 2, 2 * s, s, INK);
            b.fill(x, y + s, 2 * s, s, pink);
            b.fill(x + 3 * s, y + s, 2 * s, s, pink);
            b.fill(x, y + 2 * s, 5 * s, 2 * s, pink);
            b.fill(x + s, y + 4 * s, 3 * s, s, pink);
            b.fill(x + 2 * s, y + 5 * s, s, s, pink);
        }
        self.village
            .motes
            .retain(|mote| ms.saturating_sub(mote.born) < crate::behaviour::MOTE_MS);
        if pet_hover.is_some() {
            // A small paw-like marker follows the pointer so the active mode is
            // obvious without covering the village or the guide bubble.
            let (cx, cy) = self.cursor;
            if cx > 0 && cy > 24 {
                b.fill(cx + 6, cy + 6, 5 * s, 4 * s, INK);
                b.fill(cx + 6 + s, cy + 6 + s, 3 * s, 2 * s, 0xe46a86);
                b.fill(cx + 6 + 2 * s, cy + 4 + s, s, 2 * s, 0xe46a86);
            }
        }
        if let Some((x, y, name)) = tip {
            let s = short(&name, 40);
            let w = s.chars().count() as i32 * 6 + 12;
            let l = (x - w / 2).clamp(0, (b.w - w).max(0));
            let y = y.clamp(27, (b.h - 46).max(27));
            b.panel(l, y, w, 17, MILK);
            b.text(l + 6, y + 5, &s, INK)
        }
    }
    #[cfg(test)]
    pub(super) fn draw(&mut self, b: &mut Canvas) {
        self.draw_scene(b, self.ms());
    }

    pub(super) fn draw_scene(&mut self, b: &mut Canvas, ms: u64) {
        self.hits.clear();
        if self.companion {
            self.input.compact = self.pocket_target();
            let fg = if self.cfg.night { MILK } else { INK };
            b.data.fill(if self.cfg.night { INK } else { MILK });
            b.touch(0, 0, b.w, b.h);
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
                    &self.pixels(p, p.id.start, frame, p.state == 'S', 0),
                );
                let name = short(&p.name, 15);
                b.bold((b.w - 8 * name.chars().count() as i32) / 2, 47, &name, fg);
                let info = if p.stale || self.stale {
                    "Stale observation".into()
                } else {
                    format!("CPU {}  Mem {}", cpu(p), profile::memory(p.rss))
                };
                b.label(5, 61, &info, fg, 1, b.w - 10)
            } else {
                b.stamp((b.w - 36) / 2, 3, 36, &art::sprite(8, 0, 0, false, 0));
                b.text(6, 43, "No longer observed", fg);
                b.text(6, 57, "Click to return", fg)
            }
            return;
        }
        let started = std::time::Instant::now();
        self.field(b, ms);
        self.part(0, started);
        if self.zen {
            // Zen keeps the village and drops everything else; one small,
            // clickable line is the way back.
            let hint = "Zen  .  or  Esc  restores";
            let width = hint.chars().count() as i32 * 6 + 12;
            let y = b.h - 17;
            b.panel(6, y, width, 13, PINK);
            b.text(12, y + 4, hint, INK);
            b.touch(6, y, width, 13);
            self.hit(6, y, width, 13, Action::Key('.'));
            return;
        }
        if self.tab != Tab::Field {
            self.hits.clear();
            let started = std::time::Instant::now();
            self.book(b);
            self.part(3, started);
        }
        let started = std::time::Instant::now();
        self.bar(b);
        if let Some(id) = self.selected {
            self.inspector(b, id)
        }
        if self.browser.menu.is_some() {
            self.draw_menu(b)
        }
        // Notices are a small toast above the navigation bar: they say what just
        // happened without covering the header or taking a click. Waiting for an
        // archived frame is only worth saying when the wait is actually long, so
        // replay playback does not flash a toast over the village every second.
        let waiting = self
            .pending
            .is_some_and(|_| self.waited.is_some_and(|at| at.elapsed().as_millis() > 400));
        if (!self.notice.is_empty() && !self.quiet) || waiting {
            let msg = if self.notice.is_empty() {
                "Reading archive..."
            } else {
                &self.notice
            };
            let need = msg.chars().count() as i32 * 6 + 14;
            let width = need.clamp(120, (b.w * 3 / 5).max(120));
            let lines = ((need + width - 1) / width).clamp(1, 3);
            let height = 6 + lines * 9;
            let x = b.w - width - 8;
            let lift = if self.village.popover && self.tab == Tab::Field {
                32
            } else {
                0
            };
            let y = if self.village.notice && self.tab == Tab::Field {
                31
            } else {
                b.h - 34 - height - lift
            };
            b.panel(x, y, width, height, PINK);
            b.wrap(x + 6, y + 4, msg, INK, width - 12, lines as usize);
            b.touch(x, y, width, height);
        }
        if self.village.popover && self.tab == Tab::Field {
            let labels = ["Pet", "Treat", "Ball", "Bell"];
            let width = 4 * 54 + 6;
            let x = (b.w - width) / 2;
            let y = b.h - 34 - 30;
            b.panel(x, y, width, 26, MILK);
            self.hit(x, y, width, 26, Action::Idle);
            let icons: [[u8; 5]; 4] = [
                [0b01010, 0b11111, 0b11111, 0b01110, 0b00100],
                [0b00100, 0b01110, 0b11011, 0b11111, 0b01110],
                [0b01110, 0b11011, 0b10101, 0b11011, 0b01110],
                [0b00100, 0b01110, 0b01110, 0b11111, 0b00100],
            ];
            for (i, label) in labels.iter().enumerate() {
                let at = x + 5 + i as i32 * 54;
                let on = i == 0 && self.village.tool == Tool::Pet;
                let hovered = (at..at + 50).contains(&self.cursor.0)
                    && (y + 4..y + 22).contains(&self.cursor.1);
                let color = if on {
                    MINT
                } else if hovered {
                    GOLD
                } else {
                    PAPER
                };
                b.panel(at, y + 4, 50, 18, color);
                for (row, mask) in icons[i].into_iter().enumerate() {
                    for col in 0..5 {
                        if mask & (1 << (4 - col)) != 0 {
                            let color = if i == 1 && row == 0 { 0x466845 } else { INK };
                            b.fill(at + 4 + col * 2, y + 7 + row as i32 * 2, 2, 2, color);
                        }
                    }
                }
                b.text(at + 17, y + 9, label, INK);
                self.hit(at, y + 4, 50, 18, Action::Care(i as u8));
            }
        }
        self.part(4, started);
        let started = std::time::Instant::now();
        self.bind_rows();
        self.part(5, started);
    }
}

/// Sprites are pure functions of these five values, so a frame that only moves
/// residents reuses the pixels drawn last time. The cache is bounded: it is
/// dropped whole once it outgrows the distinct looks a frame can contain.
/// Sprites are 2.3 KiB each, so the cache is capped at a size that keeps at
/// most a few hundred kilobytes resident while still holding every look the
/// village draws in one frame.
pub(super) const SPRITES: usize = 96;

pub(super) fn cached_sprite(
    cache: &mut std::collections::HashMap<[u64; 5], [u32; 576]>,
    kind: u8,
    seed: u64,
    frame: u8,
    sleep: bool,
    mood: u8,
) -> [u32; 576] {
    // The whole key is compared, so two looks can never be confused for one
    // another the way a folded hash could.
    let key = [
        world::sprite_style(seed),
        u64::from(kind),
        u64::from(frame),
        u64::from(sleep),
        u64::from(mood),
    ];
    if let Some(pixels) = cache.get(&key) {
        return *pixels;
    }
    let pixels = art::sprite(kind, seed, frame, sleep, mood);
    if cache.len() >= SPRITES {
        cache.clear()
    }
    cache.insert(key, pixels);
    pixels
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
    fn crowd_badges_never_cover_a_creature_or_each_other() {
        // Six creatures standing in a row, all crowds: every badge must clear
        // every body and every badge already placed, which is what the meadow
        // looked like when a crowd sat under the house.
        let mut bodies = Vec::new();
        let mut actors = Vec::new();
        for i in 0..6 {
            let size = 21 + i % 3 * 4;
            let l = 120 + i * 26;
            let t = 300 + (i % 2) * 6;
            actors.push([l, t, size, 0]);
            bodies.push([l + size * 3 / 10, t + size / 5, size * 2 / 5, size * 3 / 5]);
        }
        let mut badges: Vec<[i32; 4]> = Vec::new();
        for (index, at) in actors.iter().enumerate() {
            let label = "x120";
            let w = label.len() as i32 * 6 + 6;
            let mut blockers = bodies.clone();
            blockers.extend_from_slice(&badges);
            blockers.swap_remove(index);
            let spot = badge_spot(*at, w, &blockers, [0, 0, 960, 540]);
            let rect = [spot[0], spot[1], w, 12];
            for body in &bodies {
                assert_eq!(
                    overlap_area(rect, *body),
                    0,
                    "badge on a creature: {rect:?}"
                );
            }
            for other in &badges {
                assert_eq!(
                    overlap_area(rect, *other),
                    0,
                    "badges on each other: {rect:?}"
                );
            }
            badges.push(rect);
        }
    }

    #[test]
    fn a_badge_with_nowhere_clear_still_lands_beside_its_creature() {
        // A creature ringed by bodies: the planner still returns a rectangle
        // beside it rather than dropping the badge.
        let at = [400, 300, 30, 0];
        let ring: Vec<[i32; 4]> = (-1..=1)
            .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
            .filter(|(dx, dy)| (*dx, *dy) != (0, 0))
            .map(|(dx, dy)| [385 + dx * 26, 290 + dy * 26, 18, 18])
            .collect();
        let spot = badge_spot(at, 24, &ring, [0, 0, 960, 540]);
        assert_eq!(spot[2], 24);
        assert_eq!(spot[3], 12);
        assert!((spot[0] - 400).abs() < 60 && (spot[1] - 300).abs() < 60);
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
