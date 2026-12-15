use super::*;
const SIGNS: [[u8; 9]; 4] = [
    [16, 56, 124, 254, 68, 84, 84, 84, 238],
    [0, 68, 238, 68, 0, 56, 124, 124, 0],
    [0, 238, 146, 214, 146, 146, 146, 238, 16],
    [254, 130, 186, 130, 186, 130, 178, 130, 254],
];
/// How old the picture is, in words rather than a bare number of seconds.
fn freshness(age: u64) -> String {
    match age {
        0..=2 => "just now".into(),
        3..=59 => format!("updated {age}s ago"),
        60..=3599 => format!("updated {}m ago", age / 60),
        _ => format!("updated {}h ago", age / 3600),
    }
}

impl Stage {
    pub(super) fn bar(&mut self, b: &mut Canvas) {
        self.paint_bar(b)
    }

    fn paint_bar(&mut self, b: &mut Canvas) {
        let (w, h) = (b.w, b.h);
        let village = self.tab == Tab::Field;
        let frozen = self.browser.frozen.is_some();
        let status = if self.historical() {
            "Replay"
        } else if frozen {
            "Frozen"
        } else if self.stale {
            "Stale"
        } else if self.sample.time == 0 {
            "Reading"
        } else {
            "Live"
        };
        b.panel(5, 3, w - 10, 25, MILK);
        b.stamp(8, 4, 22, &art::sprite(7, 0, 0, false, 0));
        let mut left = 32;
        if w >= 570 {
            b.bold(left, 12, "mochida", MOSS);
            left += 64;
        }
        let age = self.received.elapsed().as_secs();
        let n = self.sample.procs.len();
        let state = if w >= 585 && status == "Live" {
            format!(
                "{n} {}, {}",
                if n == 1 { "process" } else { "processes" },
                freshness(age)
            )
        } else {
            status.into()
        };
        let sw = state.len() as i32 * 6 + 9;
        b.fill(
            left,
            8,
            sw,
            15,
            if frozen || self.historical() {
                GOLD
            } else if self.stale {
                PINK
            } else {
                MINT
            },
        );
        b.text(left + 4, 12, &state, INK);
        self.hit(left, 8, sw, 15, Action::Open(Tab::Events));
        left += sw + 7;
        if self.quiet && !self.notice.is_empty() {
            b.label(left, 12, &self.notice, MOSS, 1, (w - left - 260).max(40));
            left += self.notice.chars().count() as i32 * 6 + 12;
        }
        let mut end = w - 10;
        for (label, action) in [
            (
                if w < 540 { "Set" } else { "Settings" },
                Action::Open(Tab::Options),
            ),
            ("?", Action::Key('?')),
            ("Find", Action::Key('/')),
            ("Health", Action::Open(Tab::Diagnosis)),
        ] {
            end -= label.len() as i32 * 6 + 12;
            self.button(
                b,
                end,
                7,
                label,
                action,
                if label == "Health" { MINT } else { PAPER },
            );
            end -= 3;
        }
        if village {
            if !self.cfg.indicators.is_empty() {
                b.text(left, 12, "System", MOSS);
                left += 43;
            }
            for index in 0..self.cfg.indicators.len() {
                let Some(r) = Resource::parse(&self.cfg.indicators[index]) else {
                    continue;
                };
                let v = r.value(&self.sample);
                let value = match (r, v, self.sample.system.total) {
                    (Resource::Ram, Some(n), Some(total)) if total >= 1 << 30 => format!(
                        "{:.1}/{:.1} GiB",
                        n / 1073741824.,
                        total as f64 / 1073741824.
                    ),
                    (_, None, _) => "--".into(),
                    _ => r.format(v),
                };
                let label = format!("{} {value}", r.name());
                let width = label.len() as i32 * 6 + 10;
                if left + width > end {
                    break;
                }
                let hit = Hit {
                    i: left,
                    j: 6,
                    w: width,
                    h: 19,
                    action: Action::Metric(r),
                };
                b.fill(
                    left,
                    7,
                    width - 2,
                    17,
                    if hit.contains(self.cursor) {
                        GOLD
                    } else {
                        PAPER
                    },
                );
                b.text(left + 4, 12, &label, INK);
                self.hits.push(hit);
                left += width + 2;
            }
            if left + 51 < end && !self.historical() {
                self.button(b, left, 7, "Pocket", Action::Key('c'), PAPER);
            }
        } else {
            let detail = if self.historical() {
                "Recorded scene".to_string()
            } else if frozen {
                "List paused / collector live".into()
            } else {
                format!(
                    "{}  /  {}",
                    self.sample.weather,
                    if self.cfg.low_power {
                        "Eco"
                    } else if self.slow && self.cfg.adaptive {
                        "Fewer frames"
                    } else {
                        "Normal"
                    }
                )
            };
            b.label(left, 12, &detail, MOSS, 1, end - left - 2)
        }
        let sections = [Tab::Field, Tab::Tree, Tab::Dex, Tab::Feed];
        let active = match self.tab {
            Tab::Packs | Tab::Awards => Tab::Dex,
            Tab::Diary => Tab::Feed,
            Tab::Field if self.replay => Tab::Feed,
            t => t,
        };
        let mut x = (w - 376) / 2;
        let y = h - 27;
        b.panel(x - 4, y - 2, 384, 25, INK);
        for (i, name) in ["Village", "Residents", "Petdex", "Journal"]
            .iter()
            .enumerate()
        {
            let t = sections[i];
            let hit = Hit {
                i: x,
                j: y,
                w: 93,
                h: 21,
                action: if t == Tab::Field && self.historical() {
                    Action::Key('r')
                } else {
                    Action::Open(t)
                },
            };
            let on = t == active;
            b.panel(
                x,
                y,
                93,
                21,
                if on {
                    GOLD
                } else if hit.contains(self.cursor) {
                    PAPER
                } else {
                    MILK
                },
            );
            let tx = x + (93 - name.len() as i32 * if on { 8 } else { 6 } - 15) / 2;
            for (j, row) in SIGNS[i].iter().enumerate() {
                for bit in 0..8 {
                    if (row >> bit) & 1 == 1 {
                        b.fill(tx + 7 - bit, y + 6 + j as i32, 1, 1, MOSS)
                    }
                }
            }
            if on {
                b.bold(tx + 14, y + 7, name, INK)
            } else {
                b.text(tx + 14, y + 7, name, INK)
            }
            self.hits.push(hit);
            x += 94
        }
        if !village || self.selected.is_some() {
            return;
        }
        if self.replay {
            self.rail(b);
        } else if !self.historical() && self.welcome {
            // A short walkthrough, not a manual: three things to try, and one
            // way to ask for the full reference if it is wanted.
            let w = 356.min(b.w - 16);
            let x = 7;
            let y = h - 86;
            b.panel(x, y, w, 62, MILK);
            b.bold(x + 8, y + 6, "New here? Three things to try", INK);
            b.text(x + 8, y + 19, "Click a creature to see what it is.", MOSS);
            b.text(x + 8, y + 31, "O opens pet, treat, ball and bell.", MOSS);
            b.text(x + 8, y + 43, "?  shows every shortcut, grouped.", MOSS);
            // Anywhere on the card closes it; the two buttons below are pushed
            // after this, so they still win their own corners.
            self.hit(x, y, w, 62, Action::Dismiss);
            let got = self.button(b, x + w - 96, y + 38, "Got it", Action::Dismiss, MINT);
            self.button(b, got, y + 38, "Keys", Action::Open(Tab::Help), PAPER);
        }
    }
    fn rail(&mut self, b: &mut Canvas) {
        let y = b.h - 67;
        let w = (b.w - 14).min(540);
        let x = (b.w - w) / 2;
        self.hits.retain(|h| {
            !matches!(
                h.action,
                Action::Group(_) | Action::Select(_) | Action::Landmark(_)
            ) || h.j + h.h < y
        });
        b.panel(x, y, w, 34, MOSS);
        b.text(
            x + 8,
            y + 9,
            &replay::label(
                self.sample.time,
                self.trail.back().map_or(self.sample.time, |s| s.time),
                &self.zone,
            ),
            MILK,
        );
        let n = self.history.len();
        if n > 1 {
            let mut a = x + 139;
            for (text, key) in [
                ("Prev", '['),
                (if self.playing { "Pause" } else { "Play" }, ' '),
                ("Next", ']'),
                (
                    match self.speed {
                        1 => "1x",
                        2 => "2x",
                        _ => "4x",
                    },
                    'v',
                ),
            ] {
                a = self.button(
                    b,
                    a,
                    y + 3,
                    text,
                    Action::Key(key),
                    if key == ' ' { GOLD } else { PAPER },
                )
            }
            let length = (w - 20) as usize;
            b.fill(x + 9, y + 25, length as i32, 2, PAPER);
            for i in 0..length {
                let idx = i * (n - 1) / (length - 1);
                self.hit(x + 9 + i as i32, y + 21, 1, 12, Action::Seek(idx));
            }
            b.fill(
                x + 7 + ((length - 1) * self.at.min(n - 1) / (n - 1)) as i32,
                y + 22,
                5,
                8,
                GOLD,
            )
        }
        self.button(b, x + w - 47, y + 3, "Live", Action::Key('r'), MILK);
        if self.sample.has_gap() || self.sample.clock_break {
            b.panel(x, y - 20, 194, 17, PINK);
            b.text(x + 6, y - 15, "Recording gap before this scene", INK)
        }
    }
    pub(super) fn landmarks(&mut self, b: &mut Canvas, (x, y): (i32, i32), z: i32) {
        if self.selected.is_some() || self.tab != Tab::Field {
            return;
        }
        for (cx, cy, w, h, label, k) in [
            (249, 243, 112, 62, "Forest house / services", 2),
            (654, 253, 123, 68, "Workshop / builders", 1),
            (841, 285, 84, 81, "Grove / spirits", 6),
        ] {
            let hit = Hit {
                i: x + cx * z,
                j: y + cy * z,
                w: w * z,
                h: h * z,
                action: Action::Landmark(k),
            };
            if hit.contains(self.cursor) {
                let left = hit.i.clamp(0, (b.w - 156).max(0));
                let top = (hit.j - 21).max(32);
                b.panel(left, top, 155, 17, MILK);
                b.text(left + 5, top + 5, label, INK);
            }
            self.hits.push(hit);
        }
    }
}
