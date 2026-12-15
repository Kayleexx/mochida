use super::*;
pub(super) enum Destination {
    Key(i64),
    Story(Story),
}
const FILTERS: [&str; 6] = [
    "All",
    "Arrivals",
    "Departures",
    "Resources",
    "Health",
    "App",
];
fn index(c: Category) -> usize {
    match c {
        Category::Arrival => 1,
        Category::Departure => 2,
        Category::Resource => 3,
        Category::Health => 4,
        Category::Diagnostic => 5,
    }
}
impl Stage {
    pub(super) fn rewind(&mut self, aim: Option<Destination>) {
        if !self.cfg.history {
            self.alert("Recording disabled. No archive opened.");
            return;
        }
        self.open(Tab::Field);
        self.jump = aim;
        self.pending = Some(-1);
        self.request(Job::Timeline);
    }
    pub(super) fn filtered(&self) -> impl Iterator<Item = &Story> {
        self.feed
            .entries()
            .iter()
            .filter(|s| self.category == 0 || index(s.category) == self.category as usize)
    }
    pub(super) fn follow_story(&mut self) {
        if let Some(story) = self.story.take() {
            if let Some(id) = story.id
                && self.sample.boot == story.boot
                && self.sample.procs.iter().any(|p| p.id == id)
            {
                self.select(id)
            } else {
                self.rewind(Some(Destination::Story(story)))
            }
        }
    }
    pub(super) fn feed_page(&mut self, b: &mut Canvas, x: i32, y: i32, width: i32) {
        let l = x + 12;
        let now = self.trail.back().map_or(self.sample.time, |s| s.time);
        let t = y + 32;
        if let Some(s) = &self.story {
            b.bold(l, t + 4, &s.title, MOSS);
            b.text(
                l,
                t + 20,
                &format!(
                    "{}   /   {}",
                    replay::label(s.time, now, &self.zone),
                    FILTERS[index(s.category)]
                ),
                SHADE,
            );
            b.wrap(l, t + 39, &s.summary, INK, width - 24, 2);
            b.fill(l, t + 66, width - 26, 1, PAPER);
            let pid = s.id.map_or_else(
                || "System".into(),
                |id| format!("PID {}   Start tick {}", id.pid, id.start),
            );
            b.text(l, t + 76, &format!("{pid}  /  Unix {}", s.time), MOSS);
            b.wrap(l, t + 91, &s.detail, INK, width - 24, 3);
            let target = if s.boot == self.sample.boot
                && s.id
                    .is_some_and(|id| self.sample.procs.iter().any(|p| p.id == id))
            {
                "View resident"
            } else {
                "Recorded scene"
            };
            let end = self.button(b, l, b.h - 65, "Back", Action::Close, PAPER);
            self.button(b, end, b.h - 65, target, Action::Key('o'), GOLD);
            return;
        }
        let mut left = l;
        for (i, filter) in FILTERS.iter().enumerate() {
            left = self.button(
                b,
                left,
                t,
                filter,
                Action::Filter(i as u8),
                if self.category as usize == i {
                    MINT
                } else {
                    PAPER
                },
            );
        }
        let count = self.filtered().count();
        self.row = self.row.min(count.saturating_sub(1));
        let top = t + 26;
        if count == 0 {
            b.text(l, top + 8, "No observations in this category yet.", SHADE);
            return;
        }
        let mut j = top;
        let mut day = String::new();
        let limit = b.h - 42;
        let mut hits = Vec::with_capacity(10);
        let mut start = self.row.saturating_sub(1);
        if limit - top < 115 {
            start = self.row
        }
        for (i, s) in self.filtered().enumerate().skip(start) {
            let stamp = replay::label(s.time, now, &self.zone);
            let (date, clock) = stamp.rsplit_once(' ').unwrap_or(("", stamp.as_str()));
            if date != day {
                if j + 57 > limit {
                    break;
                }
                b.text(l, j, date, MOSS);
                day = date.to_owned();
                j += 13;
            }
            if j + 42 > limit {
                break;
            }
            let hit = Hit {
                i: l - 4,
                j,
                w: width - 16,
                h: 42,
                action: Action::Row(i),
            };
            if self.row == i || hit.contains(self.cursor) {
                b.fill(
                    l - 4,
                    j,
                    width - 16,
                    40,
                    if i == self.row { 0xffdf9d } else { PAPER },
                )
            }
            b.text(l, j + 5, clock, SHADE);
            b.text(l, j + 19, FILTERS[index(s.category)], MOSS);
            let warning = s.severity == Severity::Warning;
            b.fill(
                l + 64,
                j + 4,
                2,
                31,
                if warning { 0xbc5549 } else { 0x94ac83 },
            );
            b.bold(
                l + 74,
                j + 4,
                &short_title(&s.title, ((width - 99) / 8) as usize),
                INK,
            );
            b.wrap(l + 74, j + 16, &s.summary, INK, width - 101, 2);
            hits.push(hit);
            j += 42;
        }
        self.hits.extend(hits);
        b.text(
            x + width - 85,
            b.h - 48,
            &format!("{} / {count}", self.row + 1),
            SHADE,
        );
    }
    pub(super) fn help(&mut self, b: &mut Canvas, x: i32, y: i32, width: i32) {
        self.button(
            b,
            x + width - 105,
            y + 6,
            "Guide",
            Action::Open(Tab::Guide),
            MINT,
        );
        let rows = [
            ("Village", "Drag or arrows to pan   +/- zoom   0 home"),
            ("1  2  3  4", "Village, residents, Petdex, journal"),
            ("/  T  F  X", "Search, sort, filter, fold branch"),
            ("I  G  B  J", "Details, family, parent, first child"),
            ("C  K  H", "Pocket, second window, rest / wake"),
            ("E  Z  !", "Resources, system health (I), while away"),
            ("8  9  V  Y", "Preferences, watches, watch PID / family"),
            ("Space  O  J", "List: freeze, actions, recently absent"),
            ("4  U  F", "Activity, daily entries, cycle category"),
            ("R  Space  V", "Replay / live, play / pause, speed"),
            ("[  ]", "Previous / next marked event"),
            ("6  7  P", "Settings, diagnostics, pause recording"),
            ("L  M  A", "Eco, reduced motion, CPU guard"),
            ("N  W  S", "Night, weather, sound"),
            ("Esc  Q", "Dismiss / quit outside search"),
        ];
        for (i, (key, action)) in rows.iter().enumerate() {
            let j = y + 31 + i as i32 * ((b.h - 111) / 15).clamp(11, 17);
            b.text(x + 14, j, key, MOSS);
            b.label(x + 113, j, action, INK, 1, width - 130);
        }
    }
}
fn short_title(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
