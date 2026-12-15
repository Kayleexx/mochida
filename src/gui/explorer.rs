use super::*;
use crate::residents::Row;

pub(super) fn next_sort(s: Sort) -> Sort {
    match s {
        Sort::Tree => Sort::Cpu,
        Sort::Cpu => Sort::Rss,
        Sort::Rss => Sort::Io,
        Sort::Io => Sort::Gpu,
        Sort::Gpu => Sort::Pid,
        Sort::Pid => Sort::Age,
        Sort::Age => Sort::Threads,
        Sort::Threads => Sort::Tree,
    }
}

fn column(name: &str) -> (&'static str, Option<Sort>, i32) {
    match name {
        "pid" => ("PID", Some(Sort::Pid), 55),
        "state" => ("S", None, 24),
        "cpu" => ("CPU %", Some(Sort::Cpu), 57),
        "rss" => ("RSS MiB", Some(Sort::Rss), 69),
        "io" => ("MiB/s", Some(Sort::Io), 63),
        "gpu" => ("DRM ms", Some(Sort::Gpu), 63),
        "age" => ("Age", Some(Sort::Age), 55),
        _ => ("Threads", Some(Sort::Threads), 58),
    }
}
fn value(r: &Row, col: &str) -> String {
    match col {
        "pid" => r.id.map(|v| v.pid.to_string()),
        "state" => Some(r.state.to_string()),
        "cpu" => r.cpu.map(|n| format!("{n:.1}")),
        "rss" => r.rss.map(|n| format!("{:.1}", n as f64 / 1048576.)),
        "io" => r.io.map(|n| format!("{:.2}", n as f64 / 1048576.)),
        "gpu" => r.gpu.map(|n| format!("{:.2}", n as f64 / 1e6)),
        "age" => r.age.map(|n| match n {
            0..60 => format!("{n}s"),
            60..3600 => format!("{}m", n / 60),
            3600..86400 => format!("{}h", n / 3600),
            _ => format!("{}d", n / 86400),
        }),
        _ => r.threads.map(|n| n.to_string()),
    }
    .unwrap_or_else(|| "--".into())
}
impl Stage {
    pub(super) fn mode(&mut self, m: Mode) {
        self.open(Tab::Tree);
        self.list.mode = m;
    }
    pub(super) fn fold(&mut self) {
        self.rows();
        self.list.cursor = self.row;
        if let Some(id) = self.list.rows.get(self.row).and_then(|r| r.id) {
            if self.list.mode != Mode::Processes || self.list.sort != Sort::Tree {
                return;
            }
            if !self.closed.remove(&id) {
                self.closed.insert(id);
            }
        } else {
            self.list.toggle()
        }
        self.dirty_list = true;
    }
    pub(super) fn explorer(&mut self, b: &mut Canvas, x: i32, y: i32, w: i32) {
        let mut a = x + w - 232;
        for (mode, label) in [
            (Mode::Apps, "Apps"),
            (Mode::Processes, "Processes"),
            (Mode::Services, "Services"),
        ] {
            a = self.button(
                b,
                a,
                y + 6,
                label,
                Action::Mode(mode),
                if self.list.mode == mode { GOLD } else { PAPER },
            );
        }
        let n = self.rows().len();
        self.row = self.row.min(n.saturating_sub(1));
        let l = x + 10;
        let right = x + w - 10;
        let controls = right - 199;
        b.panel(
            l,
            y + 30,
            controls - l - 4,
            17,
            if self.typing { GOLD } else { PAPER },
        );
        let prompt = if self.query.is_empty() && !self.typing {
            "Find app, name or PID  /".into()
        } else {
            format!("{}{}", self.query, if self.typing { "_" } else { "" })
        };
        b.label(l + 5, y + 35, &prompt, INK, 1, controls - l - 14);
        self.hit(l, y + 30, controls - l - 4, 17, Action::Focus);
        let a = self.button(b, controls, y + 30, "Watch", Action::Watch(false), MINT);
        let a = self.button(b, a, y + 30, "Family", Action::Watch(true), MINT);
        let a = self.button(b, a, y + 30, "List", Action::Open(Tab::Watches), PAPER);
        self.button(b, a, y + 30, "Cols", Action::Open(Tab::Preferences), PAPER);
        let mut cx = right;
        let mut cols = vec![];
        for name in self.cfg.columns.iter().rev() {
            let (label, sort, width) = column(name);
            if cx - width < l + 100 {
                break;
            }
            cx -= width;
            if sort == Some(self.list.sort) {
                b.fill(cx - 2, y + 51, width - 3, 13, MINT)
            }
            b.text(cx, y + 54, label, MOSS);
            if let Some(s) = sort {
                self.hits.push(Hit {
                    i: cx - 2,
                    j: y + 50,
                    w: width - 3,
                    h: 15,
                    action: Action::Column(s),
                })
            }
            cols.push((name, cx, width));
        }
        b.label(
            l + 3,
            y + 54,
            &format!("{} rows / {:?}  T", n, self.list.sort),
            MOSS,
            1,
            cx - l - 5,
        );
        self.hits.push(Hit {
            i: l,
            j: y + 50,
            w: cx - l - 4,
            h: 15,
            action: Action::Column(Sort::Tree),
        });
        let top = y + 67;
        let count = ((b.h - 58 - top) / 17).max(1) as usize;
        let start = self
            .row
            .saturating_sub(count / 2)
            .min(n.saturating_sub(count));
        if n == 0 {
            b.text(
                l,
                top + 8,
                "No matches in this view. Try Processes or clear search.",
                MOSS,
            )
        }
        for (i, r) in self.list.rows.iter().enumerate().skip(start).take(count) {
            let j = top + (i - start) as i32 * 17;
            let hit = Hit {
                i: l,
                j,
                w: right - l,
                h: 17,
                action: Action::Row(i),
            };
            if i == self.row || hit.contains(self.cursor) || i % 2 == 1 {
                b.fill(
                    l,
                    j,
                    right - l,
                    16,
                    if i == self.row {
                        GOLD
                    } else if hit.contains(self.cursor) {
                        MINT
                    } else {
                        PAPER
                    },
                )
            }
            self.hits.push(hit);
            let indent = r.depth.min(6) as i32 * 8;
            let name = if r.key.is_some() {
                format!(
                    "{} {} ({})",
                    if r.expanded { "-" } else { "+" },
                    r.name,
                    r.count
                )
            } else if r.id.is_some_and(|id| self.closed.contains(&id)) {
                format!("+ {}", r.name)
            } else {
                r.name.clone()
            };
            b.label(l + 4 + indent, j + 5, &name, INK, 1, cx - l - 9 - indent);
            for (col, pos, width) in &cols {
                b.label(*pos, j + 5, &value(r, col), INK, 1, width - 4)
            }
        }
        let filter = self
            .filter
            .checked_sub(1)
            .and_then(|k| SPECIES.get(k as usize))
            .copied()
            .unwrap_or("All");
        b.label(
            l,
            b.h - 49,
            &format!("F: {filter}  X: fold  Observed sums; RSS can double-count pages."),
            MOSS,
            1,
            right - l,
        );
    }
}
