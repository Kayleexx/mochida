use super::*;

pub(super) fn state(code: char) -> &'static str {
    match code {
        'S' => "Sleeping",
        'R' => "Running / runnable",
        'D' => "Waiting on kernel",
        'T' | 't' => "Stopped",
        'Z' => "Zombie",
        'I' => "Idle",
        'X' | 'x' => "Exited",
        'P' => "Parked",
        _ => "Other",
    }
}
pub(super) fn age(t: u64) -> String {
    match t {
        0..=59 => format!("{t}s"),
        60..=3599 => format!("{}m {}s", t / 60, t % 60),
        3600..=86399 => format!("{}h {}m", t / 3600, t / 60 % 60),
        _ => format!("{}d {}h", t / 86400, t / 3600 % 24),
    }
}
/// One of a thing, or several, without ever writing "1 things".
pub(super) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
pub(super) fn memory(n: u64) -> String {
    let (unit, size) = if n >= 1 << 30 {
        ("GiB", 1 << 30)
    } else if n >= 1 << 20 {
        ("MiB", 1 << 20)
    } else if n >= 1024 {
        ("KiB", 1024)
    } else {
        return format!("{n} B");
    };
    format!("{:.1} {unit}", n as f64 / size as f64)
}
fn ms(us: u64) -> String {
    format!("{:.2} ms", us as f64 / 1000.)
}
/// A value, or why the collector could not read it. An unavailable reading is
/// never rounded to zero and never guessed: the reason is what makes `--` honest.
fn value_or_why<T: ToString>(v: Option<T>, why: &str) -> String {
    v.map_or_else(|| format!("-- ({why})"), |n| n.to_string())
}
fn graph(b: &mut Canvas, x: i32, y: i32, series: &[Option<f32>]) {
    if !series.iter().any(Option::is_some) {
        b.text(x, y + 8, "Waiting for CPU observations", SHADE);
        return;
    }
    let peak = series.iter().flatten().copied().fold(0f32, f32::max);
    b.text(x, y, &format!("Recent CPU   /   peak {peak:.1}%"), MOSS);
    for (i, n) in series.iter().rev().take(24).enumerate() {
        let left = x + 206 - i as i32 * 9;
        if let Some(v) = n {
            let h = (v / peak.max(f32::EPSILON) * 17.) as i32;
            b.fill(left, y + 27 - h, 6, h + 1, MOSS)
        } else {
            b.fill(left + 2, y + 30, 2, 1, SHADE)
        }
    }
}
impl Stage {
    pub(super) fn inspector(&mut self, b: &mut Canvas, id: Id) {
        self.hits.retain(|h| h.j >= b.h - 27 || h.j < 26);
        let span = b.w / self.zoom;
        let origin = (self.center.0 - span / 2).clamp(0, (960 - span).max(0));
        let right = self
            .world
            .position(id)
            .is_some_and(|(x, _)| (x - origin) * self.zoom > b.w - 263);
        let x = if right { 8 } else { b.w - 248 };
        let height = if self.advanced {
            (b.h - 64).min(281)
        } else {
            211.min(b.h - 64)
        };
        let y = ((b.h - height) / 2).max(30);
        b.panel(x, y, 240, height, MILK);
        b.fill(x + 2, y + 3, 236, 40, PAPER);
        self.button(b, x + 215, y + 6, "X", Action::Close, PINK);
        let Some(p) = self.sample.procs.iter().find(|p| p.id == id) else {
            b.text(x + 12, y + 14, "No longer observed", INK);
            b.stamp(x + 85, y + 65, 66, &art::sprite(8, id.start, 0, false, 0));
            b.text(x + 30, y + 155, "Last seen in an earlier sample", SHADE);
            return;
        };
        let tile = self.pixels(p, world::seed(id), 0, p.state == 'S', 0);
        b.stamp(x + 5, y + 1, 43, &tile);
        let species = SPECIES.get(p.kind as usize).copied().unwrap_or("Resident");
        // The name a person recognises leads; what kind of creature it is and
        // any nickname they gave it follow underneath.
        let name = p
            .app
            .as_ref()
            .map_or_else(|| p.name.clone(), |a| a.label.clone());
        let under = match self.nick(p) {
            Some(nick) => format!("{species} / {nick}"),
            None if name == p.name => species.to_string(),
            None => format!("{species} / {}", p.name),
        };
        b.bold(x + 52, y + 9, &name, MOSS);
        b.label(x + 52, y + 25, &under, INK, 1, 175);
        let left = x + 11;
        if self.advanced {
            let mut lines = Vec::with_capacity(16);
            lines.push(format!("PID {}   Parent {}", id.pid, p.parent));
            lines.push(format!(
                "State {}   UID {}",
                p.state,
                value_or_why(p.uid, "no permission")
            ));
            lines.push(format!(
                "PSS: {}",
                value_or_why(p.pss.map(memory), "needs the same user or root")
            ));
            lines.push(format!(
                "Disk I/O: {}",
                value_or_why(
                    p.io.map(|n| format!("{}/s", memory(n))),
                    "needs root for /proc/PID/io"
                )
            ));
            lines.push(format!(
                "GPU: {}",
                value_or_why(
                    p.gpu
                        .map(|n| format!("{:.2} ms / last DRM poll", n as f64 / 1e6)),
                    "no per-process GPU counter here"
                )
            ));
            lines.push(if p.stale || (!self.replay && self.stale) {
                "Stale / last observation".into()
            } else if self.replay {
                "Recorded observation".into()
            } else {
                format!("Sample received {}s ago", self.received.elapsed().as_secs())
            });
            if p.kind == 7 && !self.replay {
                let m = &self.workers.stats;
                lines.extend([
                    format!("{:.1} FPS   Frame {}", self.fps, ms(self.draw_us)),
                    format!(
                        "Scan {}   {} seen",
                        ms(self.sample.latency_us),
                        self.sample.procs.len()
                    ),
                    format!(
                        "{} visible   Disk {}",
                        self.visible,
                        memory(m.bytes.load(Relaxed))
                    ),
                    format!("Storage queue: {} of 6", m.queued.load(Relaxed)),
                    format!("Samples not saved: {}", m.lost.load(Relaxed)),
                    format!("Updates skipped by UI: {}", m.skipped.load(Relaxed)),
                    if self.cfg.low_power {
                        "Low power"
                    } else if self.slow && self.cfg.adaptive {
                        "CPU guard: slower animation"
                    } else {
                        "Normal mode"
                    }
                    .into(),
                ]);
            } else {
                lines.push(plural(self.branch.len(), "descendant", "descendants"));
                lines.push(format!("Start tick: {}", p.id.start));
                if let Some(a) = &p.app {
                    lines.push(format!(
                        "{}: {}",
                        if a.verified { "Verified" } else { "Likely" },
                        a.evidence
                    ));
                    lines.push(format!("Process: {}", p.name));
                } else {
                    lines.push("Application unknown".into())
                }
                for dev in &self.sample.devices {
                    for (context, rows) in [("compute", &dev.compute), ("graphics", &dev.graphics)]
                    {
                        if let Some((_, n)) = rows
                            .as_ref()
                            .and_then(|v| v.iter().find(|(key, _)| *key == id))
                        {
                            lines.push(format!(
                                "NV{} {context}: {}",
                                dev.index,
                                value_or_why(n.map(memory), "not measured")
                            ));
                        }
                    }
                }
            }
            if lines.len() > 13 {
                lines.truncate(12);
                lines.push("More in headless JSON".into())
            }
            let step = ((height - 78) / lines.len() as i32).clamp(10, 14);
            for (i, line) in lines.iter().enumerate() {
                b.label(left, y + 50 + step * i as i32, line, INK, 1, 219)
            }
        } else {
            let stale = p.stale || (!self.replay && self.stale);
            let activity = if stale {
                "Stale observation"
            } else {
                state(p.state)
            };
            b.bold(left, y + 51, activity, MOSS);
            if self.replay {
                b.text(x + 174, y + 51, "Recorded", SHADE)
            }
            b.text(left, y + 70, "CPU / one core", SHADE);
            b.text(left + 119, y + 70, "Memory usage", SHADE);
            b.bold(
                left,
                y + 82,
                &value_or_why(p.cpu.map(|n| format!("{n:.1}%")), "no CPU reading"),
                INK,
            );
            b.bold(left + 119, y + 82, &memory(p.rss), INK);
            b.text(
                left,
                y + 101,
                &format!(
                    "Age {}       {}",
                    age(p.age),
                    plural(p.threads as usize, "thread", "threads")
                ),
                INK,
            );
            if self.replay {
                graph(b, left, y + 118, &self.past_cpu)
            } else {
                let mut values = [None; 24];
                for (slot, s) in values.iter_mut().rev().zip(self.trail.iter().rev()) {
                    *slot = s
                        .procs
                        .iter()
                        .find(|q| q.id == id && !q.stale)
                        .and_then(|q| q.cpu)
                }
                graph(b, left, y + 118, &values);
            }
            b.label(
                left,
                y + 159,
                if self.replay {
                    "Recorded / no live controls"
                } else if p.kind == 7 {
                    "Performance in Details"
                } else {
                    "Memory can include shared pages."
                },
                SHADE,
                1,
                218,
            );
        }
        let bottom = y + height - 26;
        let a = self.button(
            b,
            left,
            bottom,
            if self.advanced { "Profile" } else { "Details" },
            Action::Key('i'),
            GOLD,
        );
        let a = self.button(b, a, bottom, "Family", Action::Key('g'), PAPER);
        if !self.historical() {
            let a = self.button(b, a, bottom, "Pin", Action::Key('c'), PAPER);
            self.button(b, a, bottom, "Watch", Action::Watch(false), MINT);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_metrics() {
        assert_eq!(ms(7913), "7.91 ms");
        assert_eq!(memory(13789 * 1024), "13.5 MiB");
        assert_eq!(state('S'), "Sleeping");
        assert_eq!(age(3721), "1h 2m");
        assert_eq!(value_or_why(None::<u64>, "reason"), "-- (reason)");
        assert_eq!(value_or_why(Some(7u64), "reason"), "7");
    }
}
