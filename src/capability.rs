use crate::model::Sample;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Available,
    Degraded,
    Unavailable,
    Unsupported,
    Unverified,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Degraded => "degraded",
            Self::Unavailable => "unavailable",
            Self::Unsupported => "unsupported",
            Self::Unverified => "unverified",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Capability {
    pub name: &'static str,
    pub state: State,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct Context {
    /// False while a recorded frame is on screen: the capabilities of *this*
    /// machine cannot be read from an archive.
    pub live: bool,
    pub display: String,
    pub recording: bool,
    pub journal: usize,
    pub audio: Option<String>,
    pub notifications: Option<String>,
}

fn row(name: &'static str, state: State, detail: impl Into<String>) -> Capability {
    Capability {
        name,
        state,
        detail: detail.into(),
    }
}

fn notifications() -> Capability {
    let client = ["/usr/bin/notify-send", "/bin/notify-send"]
        .iter()
        .any(|p| Path::new(p).is_file());
    if !client {
        return row(
            "Notifications",
            State::Unsupported,
            "no desktop notification client installed",
        );
    }
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return row(
            "Notifications",
            State::Unavailable,
            "no session bus in this environment",
        );
    }
    row(
        "Notifications",
        State::Unverified,
        "client and session bus found; delivery not confirmed",
    )
}

impl Default for Context {
    fn default() -> Self {
        Self {
            live: true,
            display: String::new(),
            recording: false,
            journal: 0,
            audio: None,
            notifications: None,
        }
    }
}

pub fn inspect(s: &Sample, c: &Context) -> Vec<Capability> {
    if !c.live {
        return vec![row(
            "Capabilities",
            State::Unverified,
            "a recorded frame is on screen; return live to inspect this machine",
        )];
    }
    let unreadable = s.unreadable_pids.len();
    let collector = if s.degraded || s.enumeration_incomplete {
        row(
            "Process collector",
            State::Degraded,
            format!(
                "{} processes, {} unreadable records",
                s.procs.len(),
                unreadable
            ),
        )
    } else {
        row(
            "Process collector",
            State::Available,
            format!(
                "{} processes, {} unreadable records",
                s.procs.len(),
                unreadable
            ),
        )
    };
    let visibility = if s.identity_incomplete {
        row(
            "Executable identity",
            State::Degraded,
            "some executables are unreadable and stay inferred",
        )
    } else {
        row(
            "Executable identity",
            State::Available,
            "executable links readable for observed processes",
        )
    };
    let display = row(
        "Display",
        if c.display.is_empty() {
            State::Unavailable
        } else {
            State::Available
        },
        if c.display.is_empty() {
            "no window backend".to_string()
        } else {
            c.display.clone()
        },
    );
    let gpu = if !cfg!(feature = "nvml") {
        row(
            "GPU provider",
            State::Unsupported,
            "built without the optional NVML feature",
        )
    } else if s.devices.is_empty() {
        row(
            "GPU provider",
            State::Unverified,
            "NVML enabled, no supported device reported",
        )
    } else {
        let busy = s
            .devices
            .iter()
            .filter(|d| d.busy_percent.is_some())
            .count();
        row(
            "GPU provider",
            if busy == 0 {
                State::Degraded
            } else {
                State::Available
            },
            format!("{} devices, {} with utilisation", s.devices.len(), busy),
        )
    };
    let psi = [s.system.cpu_psi, s.system.mem_psi, s.system.io_psi]
        .iter()
        .filter(|v| v.is_some())
        .count();
    let pressure = row(
        "Pressure telemetry",
        if psi == 0 {
            State::Unsupported
        } else if psi == 3 {
            State::Available
        } else {
            State::Degraded
        },
        format!("{psi} of 3 pressure sources"),
    );
    let temp = row(
        "Temperature",
        if s.system.temp.is_some() {
            State::Available
        } else {
            State::Unavailable
        },
        match s.system.temp {
            Some(t) => format!("{t:.0} C"),
            None => "no readable sensor".into(),
        },
    );
    let battery = row(
        "Battery",
        if s.system.battery.is_some() {
            State::Available
        } else {
            State::Unavailable
        },
        match (s.system.battery, s.system.on_battery) {
            (Some(v), Some(true)) => format!("{v:.0}% on battery"),
            (Some(v), Some(false)) => format!("{v:.0}% on external power"),
            (Some(v), None) => format!("{v:.0}%"),
            (None, _) => "no battery reported".into(),
        },
    );
    let audio = if !cfg!(feature = "audio") {
        row(
            "Audio",
            State::Unsupported,
            "built without the optional audio feature",
        )
    } else if let Some(e) = c.audio.clone() {
        row("Audio", State::Degraded, e)
    } else {
        row(
            "Audio",
            State::Unverified,
            "device opened; output quality not verified",
        )
    };
    let history = row(
        "History storage",
        if !c.recording {
            State::Unavailable
        } else {
            State::Available
        },
        if c.recording {
            format!("recording, {} recent entries", c.journal)
        } else {
            "recording off for this session".into()
        },
    );
    vec![
        collector,
        visibility,
        display,
        gpu,
        pressure,
        temp,
        battery,
        audio,
        c.notifications
            .clone()
            .map_or_else(notifications, |d| row("Notifications", State::Degraded, d)),
        history,
    ]
}

pub fn display_backend() -> String {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        "Wayland session (environment)".into()
    } else if std::env::var_os("DISPLAY").is_some() {
        "X11 session (environment)".into()
    } else {
        String::new()
    }
}

pub fn report(s: &Sample, c: &Context) -> String {
    let mut out = format!(
        "mochida capabilities\nbuild: gui={} audio={} nvml={}\nkernel: {}\n",
        cfg!(feature = "gui"),
        cfg!(feature = "audio"),
        cfg!(feature = "nvml"),
        std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|k| k.trim().to_string())
            .unwrap_or_else(|_| "unknown".into())
    );
    out.push_str("privacy: no process names, paths, command lines, machine ids or user names\n\n");
    for cap in inspect(s, c) {
        out.push_str(&format!(
            "{:<22} {:<12} {}\n",
            cap.name,
            cap.state.label(),
            cap.detail
        ));
    }
    out.push_str(
        "\nunverified means the interface exists but this machine cannot prove the result.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Device;

    #[test]
    fn states_separate_detection_from_verification() {
        let mut s = Sample::default();
        let caps = inspect(&s, &Context::default());
        assert_eq!(caps.len(), 10);
        assert!(caps.iter().any(|c| c.name == "GPU provider"
            && if cfg!(feature = "nvml") {
                c.state == State::Unverified
            } else {
                c.state == State::Unsupported
            }));
        assert!(
            caps.iter()
                .any(|c| c.name == "Temperature" && c.state == State::Unavailable)
        );
        s.devices.push(Device {
            index: 0,
            busy_percent: None,
            used_bytes: None,
            total_bytes: None,
            compute: None,
            graphics: None,
        });
        s.system.temp = Some(41.5);
        s.degraded = true;
        let caps = inspect(&s, &Context::default());
        let gpu = caps.iter().find(|c| c.name == "GPU provider");
        assert!(gpu.is_some_and(|c| if cfg!(feature = "nvml") {
            c.state == State::Degraded && c.detail.contains("0 with")
        } else {
            c.state == State::Unsupported
        }));
        assert!(
            caps.iter()
                .any(|c| c.name == "Process collector" && c.state == State::Degraded)
        );
        assert!(
            caps.iter().any(|c| c.name == "Temperature"
                && c.state == State::Available
                && c.detail == "42 C")
        );
    }

    #[test]
    fn report_stays_free_of_process_detail() {
        let mut s = Sample::default();
        s.procs.push(crate::model::Proc {
            name: "secret-command-line".into(),
            ..crate::model::Proc::default()
        });
        let text = report(&s, &Context::default());
        assert!(!text.contains("secret-command-line"));
        assert!(text.contains("capabilities") && text.contains("privacy"));
    }
}
