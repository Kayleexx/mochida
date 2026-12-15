use crate::model::{Id, Proc, Sample};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Apps,
    Processes,
    Services,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Tree,
    Cpu,
    Rss,
    Io,
    Gpu,
    Pid,
    Age,
    Threads,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "Name",
            Self::Cpu => "CPU",
            Self::Rss => "RAM",
            Self::Io => "Disk",
            Self::Gpu => "GPU",
            Self::Pid => "PID",
            Self::Age => "Age",
            Self::Threads => "Threads",
        }
    }
}

#[derive(Debug, Default)]
pub struct Listing {
    pub mode: Mode,
    pub sort: Sort,
    pub rows: Vec<Row>,
    pub cursor: usize,
    boot: String,
    open: HashSet<String>,
}

#[derive(Debug, Default)]
pub struct Row {
    pub kind: u8,
    pub scope: Option<String>,
    pub uncertain: bool,
    pub id: Option<Id>,
    pub key: Option<String>,
    pub name: String,
    pub depth: usize,
    pub count: usize,
    pub expanded: bool,
    pub cpu: Option<f32>,
    pub rss: Option<u64>,
    pub io: Option<u64>,
    pub gpu: Option<u64>,
    pub age: Option<u64>,
    pub threads: Option<u64>,
    pub state: char,
}

impl Row {
    fn process(p: &Proc, depth: usize) -> Self {
        let mut row = Self {
            kind: p.kind,
            uncertain: p.kind != 5 && p.kind != 7 && p.app.as_ref().is_none_or(|a| !a.verified),
            id: Some(p.id),
            name: p.name.clone(),
            depth,
            ..Self::default()
        };
        row.include(p);
        row
    }

    fn include(&mut self, p: &Proc) {
        self.count += 1;
        self.state = if p.stale || self.state == '!' {
            '!'
        } else if self.count == 1 || self.state == p.state {
            p.state
        } else {
            '-'
        };
        if p.stale {
            return;
        }
        if let Some(cpu) = p.cpu.filter(|v| v.is_finite() && *v >= 0.) {
            self.cpu = Some((self.cpu.unwrap_or_default() + cpu).min(f32::MAX));
        }
        for (total, value) in [
            (&mut self.rss, Some(p.rss)),
            (&mut self.io, p.io),
            (&mut self.gpu, p.gpu),
            (&mut self.threads, Some(u64::from(p.threads))),
        ] {
            if let Some(value) = value {
                *total = Some(total.unwrap_or_default().saturating_add(value));
            }
        }
        self.age = self.age.max(Some(p.age));
    }
}

impl Sort {
    fn compare(self, a: &Row, b: &Row) -> Ordering {
        match self {
            Self::Tree => a.name.cmp(&b.name),
            Self::Cpu => b.cpu.partial_cmp(&a.cpu).unwrap_or(Ordering::Equal),
            Self::Rss => b.rss.cmp(&a.rss),
            Self::Io => b.io.cmp(&a.io),
            Self::Gpu => b.gpu.cmp(&a.gpu),
            Self::Pid => Ordering::Equal,
            Self::Age => b.age.cmp(&a.age),
            Self::Threads => b.threads.cmp(&a.threads),
        }
    }

    fn processes(self, rows: &mut [Row]) {
        rows.sort_unstable_by(|a, b| self.compare(a, b).then_with(|| a.id.cmp(&b.id)));
    }
}

struct Group {
    header: Row,
    first: Id,
    children: Vec<Row>,
}

impl Listing {
    pub fn toggle(&mut self) {
        if let Some(key) = self.rows.get(self.cursor).and_then(|r| r.key.as_ref())
            && !self.open.remove(key)
        {
            self.open.insert(key.clone());
        }
    }

    pub fn refresh(
        &mut self,
        s: &Sample,
        query: &str,
        members: &[Id],
        filter: u8,
        closed: &HashSet<Id>,
    ) {
        if self.boot != s.boot {
            self.open.clear();
            self.rows.clear();
            self.boot.clone_from(&s.boot);
        }
        let selected = self.rows.get(self.cursor).map(|r| (r.id, r.key.clone()));
        self.rows.clear();
        if !self.open.is_empty() {
            let keys: HashSet<_> = s
                .procs
                .iter()
                .filter_map(|p| p.app.as_ref().map(|a| a.key.as_str()))
                .collect();
            self.open.retain(|key| keys.contains(key.as_str()));
        }
        let query = query.trim().to_lowercase();
        let members: HashSet<_> = members.iter().copied().collect();
        let mut seen = HashSet::with_capacity(s.procs.len());
        let mut matches = |p: &Proc| {
            seen.insert(p.id)
                && (members.is_empty() || members.contains(&p.id))
                && (filter == 0 || p.kind.checked_add(1) == Some(filter))
                && (query.is_empty()
                    || p.name.to_lowercase().contains(&query)
                    || p.id.pid.to_string().contains(&query)
                    || p.app.as_ref().is_some_and(|app| {
                        app.label.to_lowercase().contains(&query)
                            || app
                                .service
                                .as_ref()
                                .is_some_and(|s| s.to_lowercase().contains(&query))
                    }))
        };
        if self.mode == Mode::Processes && self.sort == Sort::Tree {
            if query.is_empty() && members.is_empty() && filter == 0 {
                for (i, depth) in crate::world::tree(s, closed) {
                    let p = &s.procs[i];
                    if matches(p) {
                        self.rows.push(Row::process(p, depth));
                    }
                }
            } else {
                self.filtered_tree(s, matches);
            }
        } else {
            let procs = s.procs.iter().filter(|p| matches(p));
            if self.mode == Mode::Processes {
                self.rows.extend(procs.map(|p| Row::process(p, 0)));
                self.sort.processes(&mut self.rows);
            } else {
                self.group(procs);
            }
        }
        self.cursor = selected
            .and_then(|(id, key)| self.rows.iter().position(|r| r.id == id && r.key == key))
            .unwrap_or_default();
    }

    fn filtered_tree(&mut self, s: &Sample, mut matches: impl FnMut(&Proc) -> bool) {
        let mut path = Vec::new();
        let mut visible = Vec::new();
        for (i, depth) in crate::world::tree(s, &HashSet::new()) {
            path.truncate(depth);
            if !matches(&s.procs[i]) {
                path.push(None);
                continue;
            }
            let (root, level) = path.last().copied().flatten().unwrap_or((visible.len(), 0));
            visible.push((root, i, level));
            path.push(Some((root, level + 1)));
        }
        visible.sort_by_key(|&(root, _, _)| root);
        self.rows.extend(
            visible
                .into_iter()
                .map(|(_, i, depth)| Row::process(&s.procs[i], depth)),
        );
    }

    fn group<'a>(&mut self, procs: impl Iterator<Item = &'a Proc>) {
        let mut groups = Vec::new();
        let mut index = HashMap::new();
        for p in procs {
            if self.mode == Mode::Services && !p.app.as_ref().is_some_and(|a| a.service.is_some()) {
                if p.kind == 5 {
                    let mut header = Row::process(p, 0);
                    header.scope = Some("Kernel".into());
                    groups.push(Group {
                        header,
                        first: p.id,
                        children: vec![],
                    });
                }
                continue;
            }
            let Some(app) = p.app.as_ref().filter(|a| !a.key.is_empty()) else {
                // An application view is a list of applications. A process the
                // identity evidence cannot name belongs in Processes, where
                // every individual is listed, not in the short list above it.
                if self.mode == Mode::Apps {
                    continue;
                }
                groups.push(Group {
                    header: Row::process(p, 0),
                    first: p.id,
                    children: Vec::new(),
                });
                continue;
            };
            let i = *index.entry(app.key.as_str()).or_insert_with(|| {
                let i = groups.len();
                groups.push(Group {
                    header: Row {
                        key: Some(app.key.clone()),
                        kind: p.kind,
                        scope: app.service.clone(),
                        name: p.display_name().into(),
                        expanded: self.open.contains(&app.key),
                        ..Row::default()
                    },
                    first: p.id,
                    children: Vec::new(),
                });
                i
            });
            let group = &mut groups[i];
            group.header.uncertain |= !app.verified;
            group.first = group.first.min(p.id);
            group.header.include(p);
            if group.header.expanded {
                group.children.push(Row::process(p, 1));
            }
        }
        groups.sort_unstable_by(|a, b| {
            self.sort
                .compare(&a.header, &b.header)
                .then_with(|| a.first.cmp(&b.first))
        });
        for mut group in groups {
            self.rows.push(group.header);
            if !group.children.is_empty() {
                self.sort.processes(&mut group.children);
                self.rows.extend(group.children);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::AppId;

    fn process(pid: u32, key: &str) -> Proc {
        Proc {
            id: Id {
                pid,
                start: u64::from(pid),
            },
            parent: pid / 2,
            name: format!("worker-{pid}"),
            state: 'S',
            cpu: Some(pid as f32),
            io: Some(u64::from(pid)),
            gpu: Some(u64::from(pid)),
            rss: u64::from(pid) * 4096,
            age: u64::from(pid),
            threads: pid,
            app: Some(AppId {
                key: key.into(),
                label: "Editor".into(),
                ..AppId::default()
            }),
            ..Proc::default()
        }
    }

    fn refresh(list: &mut Listing, s: &Sample) {
        list.refresh(s, "", &[], 0, &HashSet::new());
    }

    #[test]
    fn distinct_keys_even_for_same_label_and_exactly_one_membership() {
        let a = process(1, "one");
        let mut b = process(2, "one");
        b.state = 'R';
        b.io = None;
        b.gpu = Some(u64::MAX);
        let mut c = process(3, "two");
        c.stale = true;
        let s = Sample {
            procs: vec![a.clone(), b, c, a],
            ..Sample::default()
        };
        let mut list = Listing::default();
        refresh(&mut list, &s);
        assert_eq!(list.rows.len(), 2);
        let r = &list.rows[0];
        assert_eq!((r.id, r.key.as_deref(), r.count), (None, Some("one"), 2));
        assert_eq!((r.cpu, r.io, r.rss), (Some(3.), Some(1), Some(12288)));
        assert_eq!((r.age, r.threads, r.state), (Some(2), Some(3), '-'));
        assert_eq!(r.gpu, Some(u64::MAX));
        let stale = &list.rows[1];
        assert_eq!((stale.state, stale.rss, stale.gpu), ('!', None, None));
        list.toggle();
        refresh(&mut list, &s);
        assert_eq!(list.rows.len(), 4);
        assert!(list.rows[0].expanded);
        assert_eq!(list.rows[0].count, 2);
        assert_eq!(list.rows[1].depth, 1);
        assert_eq!(list.rows[2].id, Some(s.procs[1].id));
        list.toggle();
        refresh(&mut list, &s);
        assert_eq!(list.rows.len(), 2);
    }

    #[test]
    fn filters_apply_to_members_before_subtotals_and_do_not_guess_services() {
        let mut s = Sample {
            procs: vec![process(1, "a"), process(2, "a"), process(3, "b")],
            ..Sample::default()
        };
        s.procs[1].kind = 2;
        s.procs[2].app = None;
        let mut list = Listing::default();
        let closed = HashSet::from([s.procs[0].id]);
        list.refresh(&s, "eDiTor", &[], 3, &closed);
        assert_eq!(list.rows.len(), 1);
        assert_eq!(list.rows[0].cpu, Some(2.));
        list.refresh(&s, "worker-1", &[s.procs[1].id], 0, &closed);
        assert!(list.rows.is_empty());
        // The unnamed process is listed in Processes, and the application view
        // leaves it out because it is not an application.
        assert!(list.rows.is_empty(), "apps holds named applications only");
        list.mode = Mode::Processes;
        list.refresh(&s, "3", &[], 0, &closed);
        assert_eq!(list.rows[0].id, Some(s.procs[2].id));
        list.mode = Mode::Apps;
        list.mode = Mode::Services;
        refresh(&mut list, &s);
        assert!(list.rows.is_empty());
        if let Some(app) = &mut s.procs[1].app {
            app.service = Some("User service".into());
        }
        list.refresh(&s, "USER SERVICE", &[], 0, &closed);
        assert_eq!(list.rows.len(), 1);
        assert_eq!(list.rows[0].count, 1);
        list.mode = Mode::Processes;
        list.refresh(&s, "", &[], 0, &closed);
        assert_eq!(list.rows.len(), 1);
        list.refresh(&s, "", &[s.procs[1].id], 0, &closed);
        assert_eq!(list.rows[0].id, Some(s.procs[1].id));
        list.refresh(&s, "2", &[], 0, &closed);
        assert_eq!(list.rows[0].id, Some(s.procs[1].id));
    }

    #[test]
    fn scoped_tree_keeps_visible_parents_but_not_unrelated_indent() {
        let mut s = Sample {
            procs: (1..=7).map(|pid| process(pid, "a")).collect(),
            ..Sample::default()
        };
        let members = [1, 2, 4, 7].map(|pid| s.procs[pid - 1].id);
        s.procs.reverse();
        let mut list = Listing {
            mode: Mode::Processes,
            ..Listing::default()
        };
        list.refresh(&s, "", &members, 0, &HashSet::from([members[0]]));
        assert_eq!(list.rows.len(), 4);
        assert!(list.rows.iter().filter_map(|row| row.id).eq(members));
        for row in &list.rows {
            let depth = match row.id.map(|id| id.pid) {
                Some(2) => 1,
                Some(4) => 2,
                _ => 0,
            };
            assert_eq!(row.depth, depth);
        }
    }

    #[test]
    fn selection_follows_group_then_child_not_pid_or_boot_reuse() {
        let mut s = Sample {
            procs: vec![process(1, "a"), process(2, "b"), process(3, "b")],
            ..Sample::default()
        };
        let mut list = Listing::default();
        refresh(&mut list, &s);
        list.cursor = 1;
        list.toggle();
        list.sort = Sort::Cpu;
        refresh(&mut list, &s);
        assert_eq!(list.cursor, 0);
        assert_eq!(list.rows[0].key.as_deref(), Some("b"));
        list.cursor = 1;
        let selected = s.procs[2].id;
        list.sort = Sort::Pid;
        s.procs.reverse();
        refresh(&mut list, &s);
        assert_eq!(list.cursor, 3);
        assert_eq!(list.rows[list.cursor].id, Some(selected));
        s.procs[0].id.start += 1;
        refresh(&mut list, &s);
        assert_eq!(list.cursor, 0);
        list.cursor = 3;
        s.boot = "another".into();
        refresh(&mut list, &s);
        assert_eq!(list.cursor, 0);
        assert_eq!(list.rows.len(), 2);
    }

    #[test]
    fn resource_sorts_keep_unknown_after_zero_and_break_ties_by_identity() {
        let mut s = Sample {
            procs: vec![
                process(2, "b"),
                process(3, "c"),
                process(1, "a"),
                process(4, "d"),
            ],
            ..Sample::default()
        };
        s.procs[0].stale = true;
        s.procs[2].cpu = Some(0.);
        s.procs[2].io = Some(0);
        s.procs[2].gpu = Some(0);
        s.procs[3].cpu = Some(3.);
        let mut list = Listing::default();
        for mode in [Mode::Processes, Mode::Apps] {
            list.mode = mode;
            for sort in [
                Sort::Cpu,
                Sort::Rss,
                Sort::Gpu,
                Sort::Io,
                Sort::Threads,
                Sort::Age,
            ] {
                list.sort = sort;
                refresh(&mut list, &s);
                assert_eq!(list.rows[3].state, '!');
                assert_eq!(list.rows[2].cpu, Some(0.));
                assert_eq!(
                    list.rows[0].age,
                    Some(if sort == Sort::Cpu { 3 } else { 4 })
                );
            }
        }
    }

    #[test]
    #[ignore = "synthetic timing; run in release mode with --ignored --nocapture"]
    fn benchmark_10k() {
        let s = Sample {
            procs: (1..=10_000)
                .map(|pid| process(pid, &format!("app-{}", pid % 100)))
                .collect(),
            ..Sample::default()
        };
        let mut list = Listing::default();
        for (mode, sort, expanded, expected) in [
            (Mode::Apps, Sort::Cpu, false, 100),
            (Mode::Apps, Sort::Cpu, true, 10_100),
            (Mode::Processes, Sort::Tree, false, 10_000),
            (Mode::Processes, Sort::Cpu, false, 10_000),
        ] {
            list.mode = mode;
            list.sort = sort;
            list.open.clear();
            if expanded {
                list.open.extend((0..100).map(|n| format!("app-{n}")));
            }
            let mut times = Vec::new();
            for _ in 0..40 {
                let start = std::time::Instant::now();
                refresh(&mut list, std::hint::black_box(&s));
                times.push(start.elapsed());
                assert_eq!(list.rows.len(), expected);
            }
            times.sort_unstable();
            println!(
                "{mode:?} {sort:?} {expected} rows: p50 {:?} p95 {:?}",
                times[20], times[38]
            );
        }
    }
}
