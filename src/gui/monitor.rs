use super::*;
use crate::watch::Rules;

fn toggle<T: PartialEq>(items: &mut Vec<T>, key: T) {
    if let Some(i) = items.iter().position(|k| *k == key) {
        items.remove(i);
    } else {
        items.push(key)
    }
}
fn cycle(value: &str, choices: &[&str]) -> String {
    choices[choices
        .iter()
        .position(|v| *v == value)
        .map_or(0, |i| (i + 1) % choices.len())]
    .into()
}
impl Stage {
    pub(super) fn inspect_system(&mut self) {
        self.links = if self.tab == Tab::Overview {
            self.resource.consumers(&self.sample, 12)
        } else {
            let frames = if self.historical() {
                vec![]
            } else {
                self.trail.iter().map(AsRef::as_ref).collect()
            };
            crate::diagnostics::explain(&self.sample, &frames)
        };
    }
    pub(super) fn dismiss_guide(&mut self) {
        if self.welcome {
            self.welcome = false;
            self.request(Job::Dismiss)
        }
    }
    pub(super) fn save_preferences(&mut self) {
        if self.config_confirm {
            self.config_confirm = false;
            self.request(Job::Save(Box::new(self.cfg.clone())))
        } else {
            self.config_confirm = true;
            self.alert("Save again to rewrite config.toml, including current settings.")
        }
    }
    fn change_rules(&mut self, r: Rules) {
        if self.historical() {
            self.alert("Return to live before editing watches.")
        } else if !r.validate() {
            self.alert("Invalid watch or list full.")
        } else if self.workers.update_rules(r.clone()) {
            self.cfg.watch = r;
            self.config_confirm = false;
            self.alert("Watches updated for this session. 8 > Save to keep.")
        } else {
            self.alert("Sampler busy. Try again.")
        }
    }
    pub(super) fn toggle_watch(&mut self, app: bool) {
        if self.stale {
            return self.alert("Wait for a fresh observation.");
        }
        if self.tab == Tab::Tree && self.input.lost {
            return self.alert("Choose a resident first.");
        }
        let row = self
            .list
            .rows
            .get(self.row)
            .filter(|_| self.tab == Tab::Tree);
        let id = self.selected.or_else(|| row.and_then(|v| v.id));
        let p = self
            .sample
            .procs
            .iter()
            .find(|p| Some(p.id) == id && !p.stale);
        if app {
            if let Some(p) = p
                && let Some(source) = self.input.painted.as_ref().or(self.browser.frozen.as_ref())
                && !source
                    .procs
                    .iter()
                    .any(|v| v.id == p.id && !v.stale && context::same_attribution(v, p))
            {
                return self.alert("Application changed. Refresh the list.");
            }
            let Some(key) = row
                .and_then(|v| v.key.clone())
                .or_else(|| p?.app.as_ref().map(|a| a.key.clone()))
            else {
                return self.alert("No application evidence for a family watch.");
            };
            self.watch_key(key)
        } else if let Some(p) = p {
            self.watch_lifetime(p.id)
        } else {
            self.alert("Expand a family and choose an observed process.");
        }
    }
    pub(super) fn watch_key(&mut self, key: String) {
        if !self
            .sample
            .procs
            .iter()
            .any(|p| !p.stale && p.app.as_ref().is_some_and(|a| a.key == key))
        {
            return self.alert("This family is no longer identified.");
        }
        let mut r = self.cfg.watch.clone();
        toggle(&mut r.families, key);
        self.change_rules(r)
    }
    pub(super) fn watch_lifetime(&mut self, id: Id) {
        let mut r = self.cfg.watch.clone();
        toggle(&mut r.lifetimes, (self.sample.boot.clone(), id));
        self.change_rules(r)
    }
    pub(super) fn pressure_watch(&mut self) {
        let mut r = self.cfg.watch.clone();
        r.pressure = !r.pressure;
        self.change_rules(r)
    }
    pub(super) fn remove_watch(&mut self, i: usize) {
        let mut r = self.cfg.watch.clone();
        if i < r.families.len() {
            r.families.remove(i);
        } else if i - r.families.len() < r.lifetimes.len() {
            r.lifetimes.remove(i - r.families.len());
        } else {
            return;
        }
        self.change_rules(r)
    }
    pub(super) fn preference(&mut self, i: usize) {
        self.config_confirm = false;
        let c = &mut self.cfg;
        if matches!(i, 8 | 9) {
            let level = if i == 8 {
                &mut c.ambient
            } else {
                &mut c.effects
            };
            *level = if *level >= 100 {
                0
            } else {
                (*level + 10).min(100)
            };
            return self.sync_audio();
        }
        let mut r = c.watch.clone();
        match i {
            0 => {
                c.default_view = cycle(
                    &c.default_view,
                    &[
                        "village",
                        "applications",
                        "residents",
                        "services",
                        "petdex",
                        "journal",
                    ],
                )
            }
            1 => {
                c.columns = cycle(
                    &c.columns.join(","),
                    &[
                        "pid,state,cpu,rss",
                        "cpu,rss,io,gpu",
                        "pid,age,threads,cpu,rss",
                    ],
                )
                .split(',')
                .map(String::from)
                .collect()
            }
            2 => {
                let next = cycle(
                    &c.indicators.join(","),
                    &[
                        "cpu,ram",
                        "disk,network",
                        "gpu,temp,battery",
                        "cpu,ram,swap",
                        "",
                    ],
                );
                c.indicators = next.split_terminator(',').map(String::from).collect()
            }
            3 => c.hotspots = !c.hotspots,
            4 => {
                c.session.power = None;
                c.auto_power = !c.auto_power
            }
            5 => c.floating = !c.floating,
            6 => {
                c.days = match c.days {
                    7 => 14,
                    14 => 30,
                    _ => 7,
                }
            }
            7 => {
                c.mib = match c.mib {
                    100 => 256,
                    256 => 32,
                    _ => 100,
                }
            }
            10 => r.notify = !r.notify,
            11 => {
                r.cpu_percent = match r.cpu_percent {
                    90 => 150,
                    150 => 50,
                    _ => 90,
                }
            }
            12 => {
                r.rss_mib = match r.rss_mib {
                    1024 => 2048,
                    2048 => 512,
                    _ => 1024,
                }
            }
            13 => {
                r.samples = match r.samples {
                    4 => 8,
                    8 => 16,
                    _ => 4,
                }
            }
            14 => {
                c.dense = !c.dense;
                return;
            }
            15 => {
                c.pace = c.pace.next();
                return;
            }
            _ => return,
        }
        if i >= 10 {
            self.change_rules(r)
        }
    }
    pub(super) fn preferences(&self) -> Vec<String> {
        let c = &self.cfg;
        let r = &c.watch;
        vec![
            format!("Start in  /  {}", c.default_view),
            format!(
                "Columns  /  {}",
                c.columns
                    .iter()
                    .map(|c| column_label(c))
                    .collect::<Vec<_>>()
                    .join("  ")
            ),
            format!("Village indicators  /  {}", c.indicators.join("  ")),
            format!("Highlight 90% core or 1 GiB memory  /  {}", c.hotspots),
            format!("Automatic eco on battery  /  {}", c.auto_power),
            format!("Floating pocket on open  /  {}", c.floating),
            format!("Retention on restart  /  {} days", c.days),
            format!("Storage on restart  /  {} MiB", c.mib),
            format!("Ambient volume  /  {}", c.ambient),
            format!("Effect volume  /  {}", c.effects),
            format!("Desktop notifications  /  {}", r.notify),
            format!("Watch CPU per core  /  {}%", r.cpu_percent),
            format!("Watch memory  /  {} MiB", r.rss_mib),
            format!("Watch duration  /  {} scans", r.samples),
            format!("Dense resident rows  /  {}", c.dense),
            format!(
                "Animation pace  /  {} ({} ms/s of frames, {} ms of full rate after input)",
                c.pace.label(),
                c.pace.share_us() / 1_000,
                c.pace.burst_ms()
            ),
        ]
    }
    #[cfg(test)]
    pub(super) fn care_rows(&self) -> Vec<String> {
        vec![
            format!(
                "Pet tool  /  {}",
                if self.village.tool == Tool::Pet {
                    "on - click a resident"
                } else {
                    "off"
                }
            ),
            format!(
                "Drop a treat  /  {} on the meadow",
                self.village.treats.len()
            ),
            format!(
                "Ball  /  {}",
                if self.village.toys.is_empty() {
                    "put down a ball"
                } else {
                    "move the ball here"
                }
            ),
            "Ring the village bell  /  gather nearby residents".to_string(),
        ]
    }
    fn watches(&self) -> Vec<String> {
        let r = &self.cfg.watch;
        let mut rows = vec![];
        for key in &r.families {
            let label = self
                .sample
                .procs
                .iter()
                .find(|p| p.app.as_ref().is_some_and(|a| &a.key == key))
                .map_or(key.as_str(), Proc::display_name);
            rows.push(format!("Family   {label}"))
        }
        for (boot, id) in &r.lifetimes {
            let name = self
                .sample
                .procs
                .iter()
                .find(|p| p.id == *id && *boot == self.sample.boot && !p.stale)
                .map_or("not observed", |p| p.name.as_str());
            rows.push(format!(
                "Lifetime   {name}   PID {}   start {} ticks",
                id.pid, id.start
            ))
        }
        rows
    }
    fn resource_panel(&mut self, b: &mut Canvas, x: i32, y: i32, w: i32) -> i32 {
        let mut a = x;
        for r in RESOURCES {
            a = self.button(
                b,
                a,
                y,
                r.name(),
                Action::Metric(r),
                if self.resource == r { GOLD } else { PAPER },
            )
        }
        let r = self.resource;
        let s = &self.sample;
        b.bold(x, y + 28, &r.format(r.value(s)), MOSS);
        if !self.historical() {
            let high = self
                .trail
                .iter()
                .filter_map(|f| r.value(f))
                .fold(1f32, f32::max);
            let mut at = x + w - 4;
            for f in self.trail.iter().rev().take(24) {
                if f.boot != s.boot {
                    break;
                }
                if let Some(v) = r.value(f) {
                    let h = (v / high * 18.).round() as i32;
                    b.fill(at, y + 40 - h, 3, h.max(1), MOSS)
                }
                if f.has_gap() {
                    break;
                }
                at -= 5;
            }
            b.text(x + w - 223, y + 28, "Recent / auto", MOSS)
        }
        let bottom = b.wrap(x, y + 49, &r.details(s), INK, w, 3);
        b.label(
            x,
            bottom + 5,
            if self.links.is_empty() {
                "No attributable consumer readings."
            } else {
                "Observed consumers   /   Enter to inspect"
            },
            MOSS,
            1,
            w,
        );
        bottom + 19
    }
    pub(super) fn monitor(&mut self, b: &mut Canvas, x: i32, y: i32, width: i32) {
        let l = x + 11;
        let w = width - 22;
        let mut top = y + 32;
        let rows = match self.tab {
            Tab::Overview => {
                self.button(
                    b,
                    x + width - 96,
                    y + 6,
                    "Health",
                    Action::Open(Tab::Diagnosis),
                    MINT,
                );
                top = self.resource_panel(b, l, top, w);
                self.links.iter().map(|v| v.text.clone()).collect()
            }
            Tab::Diagnosis => return self.health(b, x, y, width),
            Tab::Summary => {
                b.label(
                    l,
                    top,
                    "Recorded checkpoints only. Choose an entry to replay.",
                    MOSS,
                    1,
                    w,
                );
                top += 16;
                self.summary.iter().map(|v| v.1.clone()).collect()
            }
            Tab::Watches => {
                let a = self.button(
                    b,
                    l,
                    top,
                    if self.cfg.watch.pressure {
                        "Pressure: on"
                    } else {
                        "Pressure: off"
                    },
                    Action::WatchPressure,
                    MINT,
                );
                let a = self.button(
                    b,
                    a,
                    top,
                    "Thresholds",
                    Action::Open(Tab::Preferences),
                    PAPER,
                );
                self.button(b, a, top, "Journal", Action::Open(Tab::Feed), PAPER);
                b.label(
                    l,
                    top + 25,
                    "Select to remove. In Residents: V lifetime, Y family. 8 to save.",
                    MOSS,
                    1,
                    w,
                );
                top += 40;
                if self.cfg.watch.pressure {
                    let rules = &self.cfg.watch;
                    b.label(
                        l,
                        top,
                        &format!(
                            "Pressure for {} scans   CPU >= {}%   RAM >= {}%   IO >= {}%",
                            rules.samples, rules.cpu_psi, rules.mem_psi, rules.io_psi
                        ),
                        MOSS,
                        1,
                        w,
                    );
                    top += 16;
                }
                self.watches()
            }
            Tab::Preferences => {
                let a = self.button(
                    b,
                    x + width - 205,
                    y + 6,
                    "Watches",
                    Action::Open(Tab::Watches),
                    PAPER,
                );
                self.button(
                    b,
                    a,
                    y + 6,
                    if self.config_confirm {
                        "Confirm"
                    } else {
                        "Save"
                    },
                    Action::Save,
                    MINT,
                );
                b.label(
                    l,
                    top,
                    "Enter to cycle. Save writes current settings and window size.",
                    MOSS,
                    1,
                    w,
                );
                b.label(
                    l,
                    top + 11,
                    "Capabilities show detected state; unverified needs a real device.",
                    MOSS,
                    1,
                    w,
                );
                top += 30;
                let mut rows = self.preferences();
                rows.push(String::new());
                rows.push("Capabilities".into());
                for cap in &self.caps {
                    rows.push(format!(
                        "{}  /  {}  /  {}",
                        cap.name,
                        cap.state.label(),
                        cap.detail
                    ))
                }
                rows
            }
            _ => {
                for line in [
                    "Creatures represent observed processes. Busy ones move faster; groups share a badge. Click to inspect or follow their family.",
                    "Residents includes everyone observed, even off the map. Apps group by evidence, not similar names. Expand with Enter.",
                    "Choose a metric for a graph. CPU in the village covers all cores; a process can use over 100%. Memory can include shared pages.",
                    "Weather reflects pressure or a load proxy, not a diagnosis. Health shows the evidence. Journal replays recorded samples.",
                ] {
                    top = b.wrap(l, top, line, INK, w, 3) + 7;
                }
                self.button(b, l, b.h - 60, "Explore", Action::Close, MINT);
                return;
            }
        };
        let step = if matches!(self.tab, Tab::Summary | Tab::Diagnosis) {
            26
        } else {
            17
        };
        let per = ((b.h - 39 - top) / step).max(1) as usize;
        self.row = self.row.min(rows.len().saturating_sub(1));
        let start = self
            .row
            .saturating_sub(per / 2)
            .min(rows.len().saturating_sub(per));
        if rows.is_empty() && self.tab != Tab::Overview {
            let empty = if self.tab == Tab::Watches {
                "No family or lifetime watches."
            } else {
                "No entries yet."
            };
            b.text(l, top + 6, empty, MOSS)
        }
        for (i, text) in rows.iter().enumerate().skip(start).take(per) {
            let j = top + (i - start) as i32 * step;
            let action = match self.tab {
                Tab::Preferences => Action::Preference(i),
                Tab::Watches => Action::Row(i),
                _ => Action::Row(i),
            };
            let hit = Hit {
                i: l,
                j,
                w,
                h: step,
                action,
            };
            b.fill(
                l,
                j,
                w,
                step - 1,
                if i == self.row {
                    GOLD
                } else if hit.contains(self.cursor) {
                    MINT
                } else {
                    PAPER
                },
            );
            self.hits.push(hit);
            let linked = self.links.get(i).is_some_and(|f| f.id.is_some())
                && matches!(self.tab, Tab::Diagnosis | Tab::Overview);
            b.wrap(
                l + 5,
                j + 4,
                text,
                if linked { MOSS } else { INK },
                w - 10,
                if step == 26 { 2 } else { 1 },
            );
        }
    }
}
