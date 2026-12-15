use super::*;
const SIGNS: [[u8; 9]; 4] = [
    [16, 56, 124, 254, 68, 84, 84, 84, 238],
    [0, 68, 238, 68, 0, 56, 124, 124, 0],
    [0, 238, 146, 214, 146, 146, 146, 238, 16],
    [254, 130, 186, 130, 186, 130, 178, 130, 254],
];
impl Stage {
    pub(super) fn bar(&mut self, b: &mut Canvas) {
        let (w, h) = (b.w, b.h);
        let village = self.tab == Tab::Field;
        let col = if self.replay { GOLD } else { MILK };
        b.panel(6, 4, 103, 23, MILK);
        b.stamp(9, 4, 22, &art::sprite(7, 0, 0, false));
        b.bold(36, 12, "mochida", MOSS);
        let status = if self.replay {
            "Replay"
        } else if self.stale {
            "Stale"
        } else if self.sample.degraded {
            "Partial"
        } else if self.sample.time == 0 {
            "Reading"
        } else {
            &self.sample.weather
        };
        let count = format!("{} residents  /  {}", self.sample.procs.len(), status);
        let width = (count.len() as i32 * 6 + 13).min(w - 272);
        b.panel(114, 7, width, 17, col);
        b.label(120, 12, &count, INK, 1, width - 10);
        self.hit(114, 7, width, 17, Action::Open(Tab::Events));
        self.button(b, w - 146, 7, "Find", Action::Key('/'), MILK);
        self.button(b, w - 105, 7, "?", Action::Key('?'), MILK);
        self.button(
            b,
            w - 80,
            7,
            "Settings",
            Action::Open(Tab::Options),
            if self.tab == Tab::Options { GOLD } else { MILK },
        );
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
        } else if !self.historical() {
            self.button(b, 7, 35, "-", Action::Key('-'), MILK);
            self.button(b, 29, 35, "+", Action::Key('+'), MILK);
            self.button(b, 51, 35, "Home", Action::Key('0'), MILK);
            let mut next = self.button(b, 96, 35, "Why?", Action::Open(Tab::Diagnosis), MINT);
            for index in 0..self.cfg.indicators.len() {
                if let Some(r) = Resource::parse(&self.cfg.indicators[index]) {
                    let v = r.value(&self.sample);
                    let label = format!(
                        "{} {}",
                        r.name(),
                        if v.is_none() {
                            "--".into()
                        } else {
                            r.format(v)
                        }
                    );
                    if next + label.len() as i32 * 6 + 14 > w - 67 {
                        break;
                    }
                    next = self.button(b, next, 35, &label, Action::Metric(r), MILK)
                }
            }
            if self.welcome {
                self.button(
                    b,
                    7,
                    h - 54,
                    "New here?  Field notes",
                    Action::Open(Tab::Guide),
                    GOLD,
                );
            }
            self.button(b, w - 61, 35, "Pocket", Action::Key('c'), MILK);
            if self.cfg.low_power || self.slow && self.cfg.adaptive {
                self.button(
                    b,
                    w - 61,
                    57,
                    if self.cfg.low_power { "Eco" } else { "Guard" },
                    Action::Open(Tab::Options),
                    GOLD,
                );
            }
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
        if self.sample.has_gap() {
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
