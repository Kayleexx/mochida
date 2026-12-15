use super::*;
use input::Target;

#[derive(Default)]
pub(super) struct Browser {
    pub frozen: Option<Arc<Sample>>,
    pub menu: Option<Menu>,
    pub marker: Option<Id>,
    pub departed: Vec<(Id, Arc<Sample>)>,
}
pub(super) struct Menu {
    target: Target,
    at: (i32, i32),
    source: Arc<Sample>,
}

const COMMANDS: [(char, &str); 8] = [
    ('i', "View profile"),
    ('g', "View family"),
    ('l', "Find in village"),
    ('v', "Watch lifetime"),
    ('y', "Watch app"),
    ('f', "Favorite name"),
    ('p', "Copy PID"),
    ('s', "Copy readings"),
];

impl Stage {
    pub(super) fn freeze(&mut self) {
        self.invalidate();
        if self.browser.frozen.take().is_none() {
            self.browser.frozen = Some(self.sample.clone());
        }
        self.dirty_list = true;
        self.rows();
    }
    pub(super) fn context(&mut self, pointer: bool) {
        if self.tab != Tab::Tree {
            return;
        }
        if self.browser.menu.take().is_some() {
            self.invalidate();
            return;
        }
        let target = if pointer {
            self.hit_action().and_then(|a| self.target(a))
        } else if !self.input.lost {
            self.row_target(self.row)
        } else {
            None
        };
        let Some(target @ (Target::Process(_) | Target::Family(_))) = target else {
            return;
        };
        let source = self
            .input
            .painted
            .as_ref()
            .or(self.browser.frozen.as_ref())
            .unwrap_or(&self.sample)
            .clone();
        self.invalidate();
        self.typing = false;
        // A menu needs the chrome that frames it, so it brings zen back.
        self.zen = false;
        self.browser.menu = Some(Menu {
            target,
            at: if pointer { self.cursor } else { (110, 96) },
            source,
        });
    }
    pub(super) fn draw_menu(&mut self, b: &mut Canvas) {
        let Some(Menu {
            ref target,
            at: (x, y),
            ..
        }) = self.browser.menu
        else {
            return;
        };
        let group = matches!(target, Target::Family(_));
        let title = match target {
            Target::Process(id) => format!("PID {}", id.pid),
            _ => "Application".into(),
        };
        let items = if group { 2 } else { 8 };
        let height = items * 17 + 28;
        let x = x.clamp(6, b.w - 159);
        let y = y.clamp(30, b.h - height - 31);
        self.hits.clear();
        self.hit(0, 0, b.w, b.h, Action::Close);
        b.panel(x, y, 153, height, MILK);
        b.bold(x + 9, y + 8, &title, MOSS);
        let mut j = y + 23;
        for (k, text) in COMMANDS {
            if group && !matches!(k, 'i' | 'y') {
                continue;
            }
            let label = if group && k == 'i' {
                "Fold / expand"
            } else {
                text
            };
            let available = (!self.historical() || matches!(k, 'i' | 'g' | 'l'))
                && (k != 'f' || self.cfg.history);
            let hit = Hit {
                i: x + 6,
                j,
                w: 141,
                h: 16,
                action: Action::Menu(k),
            };
            b.fill(
                x + 6,
                j,
                141,
                16,
                if hit.contains(self.cursor) && available {
                    GOLD
                } else {
                    PAPER
                },
            );
            b.text(
                x + 10,
                j + 4,
                &format!("{}  {label}", k.to_ascii_uppercase()),
                if available { INK } else { SHADE },
            );
            self.hits.push(hit);
            j += 17;
        }
    }
    pub(super) fn menu_key(&mut self, k: char) {
        let Some(Menu { target, source, .. }) = self.browser.menu.take() else {
            return;
        };
        self.invalidate();
        if self.sample.boot != source.boot || self.stale && !self.historical() {
            return self.alert("Wait for a fresh observation.");
        }
        if self.historical() && !matches!(k, 'i' | 'g' | 'l') {
            return self.alert("This is a recorded observation.");
        }
        if let Target::Family(key) = target {
            if k == 'i' {
                self.perform(Target::Family(key))
            } else if k == 'y' {
                self.watch_key(key)
            }
            return;
        }
        let Target::Process(id) = target else { return };
        let Some(current) = self.sample.procs.iter().find(|p| p.id == id && !p.stale) else {
            return self.alert("This resident is no longer observed.");
        };
        let Some(p) = source.procs.iter().find(|p| p.id == id && !p.stale) else {
            return self.alert("No reliable observation.");
        };
        if matches!(k, 'y' | 'f' | 's') && !same_attribution(p, current) {
            return self.alert("Resident identity changed. Refresh before using this action.");
        }
        match k {
            'i' => self.select(id),
            'g' => {
                self.select(id);
                if self.selected == Some(id) {
                    self.key('g')
                }
            }
            'l' => {
                if let Some(actor) = self
                    .world
                    .visible(self.ms(), true)
                    .iter()
                    .find(|a| a.id == id || a.members.contains(&id))
                {
                    self.open(Tab::Field);
                    self.browser.marker = Some(actor.id);
                    self.focus = Some((actor.x, actor.y));
                    if actor.count > 1 {
                        self.alert("Highlighted the group containing this resident.")
                    }
                } else {
                    self.alert("Not visible in this scene.")
                }
            }
            'f' if self.cfg.history => self.request(Job::Star(p.name.clone())),
            'f' => self.alert("Favorites require the local Petdex."),
            'v' => self.watch_lifetime(id),
            'y' => {
                if let Some(app) = &p.app {
                    self.watch_key(app.key.clone())
                } else {
                    self.alert("Application identity unavailable.")
                }
            }
            'p' => self.request(Job::Copy(id.pid.to_string())),
            's' => {
                let cpu = p
                    .cpu
                    .map_or_else(|| "unknown".into(), |v| format!("{v:.1}% of one core"));
                self.request(Job::Copy(format!(
                    "PID {} | start {} ticks | state {} | CPU {} | RSS {}",
                    id.pid,
                    id.start,
                    p.state,
                    cpu,
                    profile::memory(p.rss)
                )))
            }
            _ => (),
        }
    }
    pub(super) fn last_observed(&mut self) {
        let mut seen: HashSet<_> = self.sample.procs.iter().map(|p| p.id).collect();
        for pair in self.trail.iter().rev().zip(self.trail.iter().rev().skip(1)) {
            let (later, earlier) = pair;
            if later.has_gap() || later.boot != earlier.boot || later.enumeration_incomplete {
                break;
            }
            for p in &earlier.procs {
                if seen.insert(p.id)
                    && !p.stale
                    && later
                        .activity
                        .iter()
                        .any(|e| e.id == Some(p.id) && matches!(e.evidence, Evidence::LastSeen))
                {
                    self.browser.departed.push((p.id, earlier.clone()));
                    if self.browser.departed.len() >= 24 {
                        return;
                    }
                }
            }
        }
    }
    pub(super) fn past_profile(&mut self, id: Id) {
        let Some((_, s)) = self.browser.departed.iter().find(|(known, _)| *known == id) else {
            return;
        };
        let frame = s.clone();
        let mut points = vec![];
        for sample in self
            .trail
            .iter()
            .rev()
            .skip_while(|s| !Arc::ptr_eq(s, &frame))
        {
            points.push(
                sample
                    .procs
                    .iter()
                    .find(|p| p.id == id && !p.stale)
                    .and_then(|p| p.cpu),
            );
            if sample.has_gap() {
                break;
            }
        }
        points.reverse();
        self.replay = true;
        self.history.clear();
        self.frame_key = None;
        self.apply(frame, true);
        self.select(id);
        self.past_cpu = points;
    }
    pub(super) fn departed(&mut self, b: &mut Canvas, x: i32, y: i32, w: i32) {
        self.button(b, x + w - 130, y + 6, "Residents", Action::Key('2'), MINT);
        let l = x + 12;
        b.wrap(
            l,
            y + 31,
            "Recently absent from live scans, not confirmed exits. Choose a last observation.",
            MOSS,
            w - 24,
            2,
        );
        let n = self.browser.departed.len();
        if n == 0 {
            b.text(
                l,
                y + 68,
                "No departures in the recent sample window.",
                SHADE,
            )
        }
        self.row = self.row.min(n.saturating_sub(1));
        let count = ((b.h - y - 100) / 22).max(1) as usize;
        let start = self
            .row
            .saturating_sub(count / 2)
            .min(n.saturating_sub(count));
        for (i, (id, s)) in self
            .browser
            .departed
            .iter()
            .enumerate()
            .skip(start)
            .take(count)
        {
            let Some(p) = s.procs.iter().find(|p| p.id == *id) else {
                continue;
            };
            let j = y + 58 + (i - start) as i32 * 22;
            let hit = Hit {
                i: l,
                j,
                w: w - 24,
                h: 21,
                action: Action::Row(i),
            };
            b.fill(
                l,
                j,
                w - 24,
                21,
                if i == self.row {
                    GOLD
                } else if hit.contains(self.cursor) {
                    MINT
                } else {
                    PAPER
                },
            );
            self.hits.push(hit);
            b.stamp(
                l + 2,
                j,
                20,
                &art::sprite(p.kind, world::seed(*id), 0, true, 0),
            );
            b.label(
                l + 27,
                j + 7,
                &format!(
                    "{}  /  PID {}  /  {}s ago  /  {} RSS",
                    p.display_name(),
                    id.pid,
                    self.sample.time.saturating_sub(s.time),
                    profile::memory(p.rss)
                ),
                INK,
                1,
                w - 58,
            );
        }
    }
}
pub(super) fn same_attribution(a: &Proc, b: &Proc) -> bool {
    a.name == b.name && a.app.as_ref().map(|v| &v.key) == b.app.as_ref().map(|v| &v.key)
}
