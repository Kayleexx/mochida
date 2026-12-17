use crate::model::{Id, Proc, SPECIES, Sample};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Arrival,
    Departure,
    Resource,
    Health,
    Diagnostic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Evidence {
    Discovered(usize),
    FirstSeen,
    LastSeen,
    Renamed(String),
    Parent {
        from: u32,
        to: u32,
    },
    Species {
        from: u8,
        to: u8,
    },
    State {
        from: char,
        to: char,
    },
    Rss {
        from: u64,
        to: u64,
    },
    Cpu {
        from: f32,
        to: f32,
    },
    SustainedCpu {
        median: f32,
        floor: f32,
        minimum: f32,
    },
    Growth {
        from: u64,
        to: u64,
    },
    Storage {
        floor: u64,
        minimum: u64,
    },
    Churn(usize),
    Weather {
        from: String,
        to: String,
        reading: Option<(String, f32)>,
    },
    Discontinuity,
    Degraded,
    Recovered,
    Unreadable {
        restricted: usize,
        invalid: usize,
    },
    Missing {
        restricted: bool,
    },
    VisibleAgain,
    Omitted(usize),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub time: u64,
    pub id: Option<Id>,
    pub name: String,
    pub category: Category,
    pub severity: Severity,
    pub evidence: Evidence,
}

pub(crate) fn clean(text: &str, limit: usize) -> String {
    if text.contains(['/', '\\']) {
        return "[redacted]".into();
    }
    text.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
        .take(limit)
        .collect()
}

impl Activity {
    pub fn new(time: u64, p: Option<&Proc>, evidence: Evidence) -> Self {
        use Evidence::*;
        let category = match evidence {
            Discovered(_) | FirstSeen => Category::Arrival,
            LastSeen => Category::Departure,
            Cpu { .. } | Rss { .. } | Growth { .. } | Storage { .. } | SustainedCpu { .. } => {
                Category::Resource
            }
            Weather { .. } | Churn(_) => Category::Health,
            _ => Category::Diagnostic,
        };
        let severity = match evidence {
            Growth { .. }
            | Storage { .. }
            | SustainedCpu { .. }
            | Churn(_)
            | Discontinuity
            | Degraded
            | Unreadable { .. }
            | Missing { .. }
            | Omitted(_) => Severity::Warning,
            _ => Severity::Info,
        };
        let mut activity = Self {
            time,
            id: p.map(|p| p.id),
            name: p.map(|p| clean(&p.name, 128)).unwrap_or_default(),
            category,
            severity,
            evidence,
        };
        activity.sanitize_evidence();
        activity
    }

    pub fn sanitize(&mut self) {
        self.name = clean(&self.name, 128);
        self.sanitize_evidence();
    }

    fn sanitize_evidence(&mut self) {
        match &mut self.evidence {
            Evidence::Renamed(old) => *old = clean(old, 128),
            Evidence::Weather { from, to, reading } => {
                *from = clean(from, 32);
                *to = clean(to, 32);
                if let Some((source, _)) = reading {
                    *source = if source == "load1/CPU proxy" {
                        "load1 per CPU proxy".into()
                    } else {
                        clean(source, 64)
                    };
                }
            }
            Evidence::State { from, to } => {
                for c in [from, to] {
                    if !c.is_ascii_alphabetic() {
                        *c = '?'
                    }
                }
            }
            _ => (),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Story {
    pub time: u64,
    pub boot: String,
    pub id: Option<Id>,
    pub title: String,
    pub summary: String,
    pub detail: String,
    pub category: Category,
    pub severity: Severity,
    family: Option<(String, u64, u32)>,
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / 1048576.0
}

fn species(index: u8) -> &'static str {
    SPECIES.get(index as usize).copied().unwrap_or("unknown")
}

fn state_label(state: char) -> &'static str {
    match state {
        'R' => "running",
        'S' => "sleeping",
        'D' => "uninterruptible wait",
        'T' => "stopped",
        't' => "tracing stop",
        'Z' => "zombie",
        'I' => "idle",
        'X' | 'x' => "dead",
        _ => "other",
    }
}

fn story(boot: &str, a: &Activity) -> Option<Story> {
    use Evidence::*;
    let name = clean(&a.name, 48);
    let resident = if name == "[redacted]" || name.is_empty() {
        "A resident"
    } else {
        &name
    };
    let (title, summary, detail): (&str, String, String) = match &a.evidence {
        Discovered(n) => (
            "The village wakes up",
            format!("{n} residents were here at the first count."),
            "Already present at the first scan.".into(),
        ),
        FirstSeen => (
            "A new face in the village",
            format!("{resident} appeared in this scan for the first time."),
            "It may have started between scans.".into(),
        ),
        LastSeen => (
            "A quiet farewell",
            format!("{resident} was no longer visible on this round."),
            "This does not confirm an exit.".into(),
        ),
        Renamed(old) if *old == name => return None,
        Renamed(old) => (
            "Name changed",
            format!("Previously {}", clean(old, 128)),
            "Same process identity.".into(),
        ),
        Parent { from, to } => (
            "Parent changed",
            format!("Parent PID {from} -> {to}"),
            "Observed parent IDs only.".into(),
        ),
        Species { from, to } => (
            "Species changed",
            format!("{} -> {}", species(*from), species(*to)),
            "Classification is an estimate.".into(),
        ),
        State { from, to } if ['Z', 'T', 't', 'D'].iter().any(|c| c == from || c == to) => (
            "State changed",
            format!("{} -> {}", state_label(*from), state_label(*to)),
            "A snapshot of the kernel state at each scan.".into(),
        ),
        State { .. } => return None,
        Cpu { from, to } => (
            if to > from {
                "Picking up the pace"
            } else {
                "Slowing down"
            },
            format!("{resident} went from {from:.1}% to {to:.1}% of one logical CPU."),
            "Measured between process scans.".into(),
        ),
        Rss { from, to } => (
            "A change in size",
            format!(
                "{resident} went from {:.1} to {:.1} MiB resident memory.",
                mib(*from),
                mib(*to)
            ),
            "RSS includes shared memory.".into(),
        ),
        SustainedCpu {
            median,
            floor,
            minimum,
        } => (
            "Working steadily",
            format!("{resident} used at least {minimum:.1}% of one CPU for four samples."),
            format!("Prior median {median:.1}%; threshold {floor:.1}% of one logical CPU."),
        ),
        Growth { from, to } => (
            "A resident is growing",
            format!(
                "{resident} went from {:.1} to {:.1} MiB RSS over eight samples.",
                mib(*from),
                mib(*to)
            ),
            "Includes shared pages. Growth alone does not mean a leak.".into(),
        ),
        Storage { minimum, floor } => (
            "Sustained disk activity",
            format!("At least {:.1} MiB/s for 4 samples", mib(*minimum)),
            format!("Read + write threshold: {:.1} MiB/s.", mib(*floor)),
        ),
        Churn(count) => (
            "Frequent departures",
            format!("{count} disappearances over 4 scans"),
            "Last observed age under 10 seconds; exits are not confirmed.".into(),
        ),
        Weather { from, to, reading } => (
            if to == "Clear" {
                "Clear skies again"
            } else {
                "The weather is changing"
            },
            format!("{} -> {}", clean(from, 32), clean(to, 32)),
            reading
                .as_ref()
                .map(|(source, value)| {
                    format!("{} {value:.2}; weather uses smoothing.", clean(source, 64))
                })
                .unwrap_or_else(|| "No pressure indicators available.".into()),
        ),
        Discontinuity => (
            "Observation gap",
            "Sampling baseline reset".into(),
            "Changes during the gap are unknown.".into(),
        ),
        Degraded => (
            "Partial observations",
            "Some indicators unavailable".into(),
            "Missing data is not a zero reading.".into(),
        ),
        Recovered => (
            "Collection recovered",
            "Full sampling resumed".into(),
            "Optional metrics may still be unavailable.".into(),
        ),
        Unreadable {
            restricted,
            invalid,
        } => (
            "Unreadable records",
            format!("{restricted} restricted, {invalid} invalid or failed"),
            "Process records may be stale or absent.".into(),
        ),
        Missing { restricted } => (
            "Record unavailable",
            if *restricted {
                "Access restricted"
            } else {
                "Could not read this process"
            }
            .into(),
            "The last observation is stale.".into(),
        ),
        VisibleAgain => (
            "Visible again",
            "Record readable again".into(),
            "Rates need a new baseline.".into(),
        ),
        Omitted(count) => (
            "Busy scan",
            format!("{count} more events omitted"),
            "Only a bounded set of changes is stored.".into(),
        ),
    };
    let title = if a.id.is_some()
        && !matches!(
            a.evidence,
            FirstSeen | LastSeen | Cpu { .. } | Rss { .. } | SustainedCpu { .. } | Growth { .. }
        ) {
        format!("{resident}: {title}")
    } else {
        title.into()
    };
    Some(Story {
        family: matches!(a.evidence, FirstSeen | LastSeen).then_some((name, a.time, 1)),
        time: a.time,
        boot: clean(boot, 128),
        id: a.id,
        title,
        summary,
        detail,
        category: a.category,
        severity: a.severity,
    })
}

#[derive(Default)]
pub struct Feed {
    entries: VecDeque<Story>,
}

impl Feed {
    pub fn entries(&self) -> &VecDeque<Story> {
        &self.entries
    }

    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, Story> {
        self.entries.iter()
    }

    pub fn diagnostic(&mut self, time: u64, title: &str, text: &str) {
        self.insert(
            Story {
                family: None,
                time,
                boot: String::new(),
                id: None,
                title: clean(title, 96),
                summary: clean(text, 256),
                detail: String::new(),
                category: Category::Diagnostic,
                severity: Severity::Warning,
            },
            30,
        );
    }

    fn insert(&mut self, mut story: Story, interval: u64) {
        if self.entries.iter().any(|old| {
            old.boot == story.boot
                && old.id == story.id
                && old.title == story.title
                && old.time.abs_diff(story.time) < interval
                && (old.summary == story.summary
                    || story.category == Category::Resource && story.severity == Severity::Info)
        }) {
            return;
        }
        if let Some((name, start, n)) = &mut story.family
            && !name.is_empty()
            && name != "[redacted]"
            && let Some(index) = self.entries.iter().position(|old| {
                old.category == story.category
                    && old.boot == story.boot
                    && old.family.as_ref().is_some_and(|(other, since, _)| {
                        other == name && story.time >= *since && story.time - *since < 15
                    })
            })
            && let Some((_, since, total)) = self.entries.remove(index).and_then(|s| s.family)
        {
            *start = since;
            *n = total.saturating_add(1);
            story.title = if story.category == Category::Arrival {
                "New faces in the village"
            } else {
                "A group moved on"
            }
            .into();
            let change = if story.category == Category::Arrival {
                "first seen"
            } else {
                "no longer visible"
            };
            story.summary = format!("{name}: {n} processes {change} in {}s.", story.time - since);
            story.detail="Grouped by short name. The scene links to the latest observation, not a confirmed start or exit.".into();
            story.id = None;
        }
        let at = self.entries.partition_point(|s| s.time > story.time);
        self.entries.insert(at, story);
        self.entries.truncate(150);
    }

    pub fn push(&mut self, s: &Sample) {
        for alert in &s.watches {
            let mut alert = alert.clone();
            alert.sanitize();
            self.insert(
                Story {
                    time: alert.time,
                    boot: s.boot.clone(),
                    id: alert.id,
                    title: alert.title,
                    summary: alert
                        .detail
                        .chars()
                        .filter(|ch| !ch.is_control())
                        .take(160)
                        .collect(),
                    detail:
                        "Watch condition met at this observation. This does not diagnose a fault."
                            .into(),
                    // A watch alarm belongs with the other health readings in
                    // the journal, not among byte counters.
                    category: Category::Health,
                    severity: Severity::Warning,
                    family: None,
                },
                1,
            );
        }
        for category in [Category::Arrival, Category::Departure] {
            let mut burst = s.activity.iter().filter(|a| {
                a.category == category
                    && matches!(a.evidence, Evidence::FirstSeen | Evidence::LastSeen)
            });
            let count = burst.clone().count();
            if count > 3 {
                let names = burst
                    .by_ref()
                    .take(3)
                    .map(|a| clean(&a.name, 48))
                    .collect::<Vec<_>>()
                    .join(", ");
                let action = if category == Category::Arrival {
                    "first observed"
                } else {
                    "no longer observed"
                };
                self.insert(
                    Story {
                        family: None,
                        time: s.time,
                        boot: clean(&s.boot, 128),
                        id: None,
                        title: format!("{count} processes {action}"),
                        summary: format!("{names} and {} more", count - 3),
                        detail: "Changes observed in one scan.".into(),
                        category,
                        severity: Severity::Info,
                    },
                    1,
                );
            } else {
                for a in burst {
                    if let Some(item) = story(&s.boot, a) {
                        self.insert(item, 1);
                    }
                }
            }
        }
        for a in &s.activity {
            if matches!(a.evidence, Evidence::FirstSeen | Evidence::LastSeen) {
                continue;
            }
            let interval = match a.evidence {
                Evidence::Unreadable { .. } | Evidence::Omitted(_) => 30,
                Evidence::Cpu { .. } | Evidence::Rss { .. } | Evidence::State { .. } => 10,
                _ => 1,
            };
            if let Some(item) = story(&s.boot, a) {
                self.insert(item, interval)
            }
        }
        if s.gap > 0 {
            self.insert(
                Story {
                    family: None,
                    time: s.time,
                    boot: clean(&s.boot, 128),
                    id: None,
                    title: "Recording gap".into(),
                    summary: if s.gap == 1 {
                        "1 observation not recorded".into()
                    } else {
                        format!("{} observations not recorded", s.gap)
                    },
                    detail: "The archive is incomplete.".into(),
                    category: Category::Diagnostic,
                    severity: Severity::Warning,
                },
                1,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watch_alarm_lands_in_health() {
        let mut feed = Feed::default();
        let mut s = Sample {
            time: 40,
            ..Sample::default()
        };
        s.watches = vec![crate::watch::Alert {
            time: 40,
            id: None,
            title: "CPU pressure".into(),
            detail: "PSI some avg10 >= 15% for 4 scans, now 47.06%.".into(),
        }];
        feed.push(&s);
        let (category, title) = match feed.iter().next() {
            Some(story) => (story.category, story.title.clone()),
            None => (Category::Diagnostic, String::new()),
        };
        assert_eq!(category, Category::Health);
        assert_eq!(title, "CPU pressure");
    }

    fn process(pid: u32) -> Proc {
        Proc {
            id: Id { pid, start: 12 },
            name: format!("worker-{pid}"),
            ..Proc::default()
        }
    }

    #[test]
    fn legacy_frames_are_readable_but_not_interpreted() -> serde_json::Result<()> {
        let json = r#"{"time":54,"boot":"old","procs":[],"weather":"Clear","reason":"",
            "events":["first observed 30:12","alert churn","observation gap"],
            "degraded":false,"latency_us":10}"#;
        let mut sample: Sample = serde_json::from_str(json)?;
        assert!(!sample.has_gap());
        assert_eq!(sample.events.len(), 3);
        let encoded = serde_json::to_value(&sample)?;
        assert!(encoded.get("activity").is_none() && encoded.get("gap").is_none());
        let mut feed = Feed::default();
        feed.push(&sample);
        assert!(feed.entries().is_empty());
        sample.gap = 4;
        assert!(sample.has_gap());
        feed.push(&sample);
        assert_eq!(feed.entries()[0].summary, "4 observations not recorded");
        sample.gap = 0;
        sample
            .activity
            .push(Activity::new(sample.time, None, Evidence::Discontinuity));
        let restored: Sample = serde_json::from_slice(&serde_json::to_vec(&sample)?)?;
        assert!(restored.has_gap());
        assert_eq!(restored.activity, sample.activity);
        Ok(())
    }

    #[test]
    fn bursts_are_grouped_without_hiding_health_warnings() {
        let mut sample = Sample {
            time: 32,
            boot: "session".into(),
            ..Sample::default()
        };
        for pid in 10..20 {
            sample
                .activity
                .push(Activity::new(32, Some(&process(pid)), Evidence::FirstSeen));
        }
        sample
            .activity
            .push(Activity::new(32, None, Evidence::Churn(19)));
        let mut feed = Feed::default();
        feed.push(&sample);
        feed.push(&sample);
        assert_eq!(feed.entries().len(), 2);
        let warning = &feed.entries()[0];
        assert_eq!(
            (warning.category, warning.severity),
            (Category::Health, Severity::Warning)
        );
        assert!(warning.summary.contains("19 disappearances"));
        let burst = &feed.entries()[1];
        assert!(burst.title.contains("10 processes"));
        assert!(burst.summary.contains("worker-10"));
        assert_eq!(burst.id, None);
    }

    #[test]
    fn repeated_short_names_group_for_one_bounded_interval() {
        let mut feed = Feed::default();
        for time in [1, 2, 5, 17] {
            let mut p = process(time as u32);
            p.name = "worker".into();
            feed.push(&Sample {
                time,
                boot: "one".into(),
                activity: vec![Activity::new(time, Some(&p), Evidence::FirstSeen)],
                ..Sample::default()
            });
        }
        assert_eq!(feed.entries().len(), 2);
        assert_eq!(feed.entries()[1].id, None);
        assert!(feed.entries()[1].summary.contains("3 processes first seen"));
    }

    #[test]
    fn cpu_throttle_respects_start_and_boot_and_retains_newest_first() {
        let mut feed = Feed::default();
        let mut proc = process(22);
        for (boot, time, start) in [
            ("a", 13, 12),
            ("a", 14, 12),
            ("a", 15, 14),
            ("b", 16, 14),
            ("a", 3, 12),
        ] {
            proc.id.start = start;
            feed.push(&Sample {
                time,
                boot: boot.into(),
                activity: vec![Activity::new(
                    time,
                    Some(&proc),
                    Evidence::Cpu {
                        from: 0.0,
                        to: 100.0 + time as f32,
                    },
                )],
                ..Sample::default()
            });
        }
        assert_eq!(
            feed.iter().map(|s| s.time).collect::<Vec<_>>(),
            [16, 15, 13, 3]
        );
        assert_eq!(feed.entries()[0].boot, "b");
        assert_eq!(feed.entries()[1].id, Some(Id { pid: 22, start: 14 }));
        assert!(feed.entries()[1].summary.contains("115.0%"));
    }

    #[test]
    fn diagnostics_are_sanitized_throttled_and_bounded() {
        let mut feed = Feed::default();
        feed.diagnostic(3, "Disk\n\u{202e}error", "cannot open /private/name");
        feed.diagnostic(32, "Diskerror", "cannot open /private/name");
        assert_eq!(feed.entries().len(), 1);
        assert_eq!(feed.entries()[0].title, "Diskerror");
        assert_eq!(feed.entries()[0].summary, "[redacted]");
        for i in 1..=151 {
            feed.diagnostic(i * 30, "Probe", "Unavailable");
        }
        assert_eq!(feed.entries().len(), 150);
        assert_eq!(feed.entries()[0].time, 151 * 30);
        assert_eq!(feed.entries()[149].time, 60);
    }

    #[test]
    fn embedded_names_and_old_names_are_clean_on_capture_and_replay() {
        let mut p = process(99);
        p.name = "a\n\u{2066}b".into();
        let mut activity = Activity::new(23, Some(&p), Evidence::Renamed("../private".into()));
        assert_eq!(activity.name, "ab");
        assert_eq!(activity.evidence, Evidence::Renamed("[redacted]".into()));
        activity.name = "C:\\private".into();
        activity.sanitize();
        assert_eq!(activity.name, "[redacted]");
    }

    #[test]
    fn state_noise_is_hidden_while_weather_and_zombies_have_context() {
        let p = process(19);
        let sample = Sample {
            time: 100,
            activity: vec![
                Activity::new(100, Some(&p), Evidence::State { from: 'S', to: 'R' }),
                Activity::new(100, Some(&p), Evidence::State { from: 'R', to: 'Z' }),
                Activity::new(
                    100,
                    None,
                    Evidence::Weather {
                        from: "Clear".into(),
                        to: "Wind".into(),
                        reading: Some(("load1/CPU proxy".into(), 1.37)),
                    },
                ),
            ],
            ..Sample::default()
        };
        let mut feed = Feed::default();
        feed.push(&sample);
        assert_eq!(feed.entries().len(), 2);
        assert!(
            feed.entries()[0]
                .detail
                .contains("load1 per CPU proxy 1.37")
        );
        assert_eq!(feed.entries()[1].summary, "running -> zombie");
    }
}
