use crate::{
    art,
    config::*,
    history::Entry,
    model::*,
    packs::Pack,
    paint::*,
    runtime::*,
    world::{self, World},
};
use softbuffer::{Context, Rect, Surface};
use std::{
    collections::{HashSet, VecDeque},
    num::NonZeroU32,
    path::PathBuf,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId, WindowLevel},
};
#[cfg(all(test, feature = "audio"))]
mod audio_tests;
mod context;
mod explorer;
mod health;
mod input;
mod journal;
mod monitor;
use crate::{
    diagnostics::{Finding, RESOURCES, Resource},
    residents::{Listing, Mode, Sort},
};
mod nav;
mod profile;
mod replay;
#[cfg(test)]
mod tests;
mod trace;
mod view;
use crate::activity::{Feed, Story};
use journal::Destination;
const MINT: u32 = 0xaad6ae;
type Screen = Surface<Arc<Window>, Arc<Window>>;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Redraw {
    #[default]
    Idle,
    Input,
    Pending,
    ZeroSize,
}

impl Redraw {
    fn input(&mut self) {
        if *self == Self::Idle {
            *self = Self::Input;
        }
    }

    fn deadline(
        self,
        last: Instant,
        ambient: Option<u32>,
        burst: bool,
        ceiling: u32,
    ) -> Option<Instant> {
        let rate = match self {
            Self::Input => ceiling,
            Self::Idle if burst => ceiling,
            Self::Idle => ambient?,
            Self::Pending | Self::ZeroSize => return None,
        };
        Some(last + Duration::from_micros(1_000_000 / u64::from(rate)))
    }

    fn schedule(
        &mut self,
        window: &Window,
        now: Instant,
        deadline: Option<Instant>,
        wake: &mut Instant,
    ) {
        if let Some(deadline) = deadline {
            if now >= deadline {
                *self = Self::Pending;
                window.request_redraw();
            } else {
                *wake = (*wake).min(deadline);
            }
        }
    }
}

#[test]
fn input_bypasses_ambient_guard_without_a_followup_frame() {
    let last = Instant::now();
    let mut redraw = Redraw::default();
    assert_eq!(redraw.deadline(last, None, false, 30), None);
    assert_eq!(
        redraw.deadline(last, Some(4), false, 30),
        Some(last + Duration::from_millis(250))
    );
    redraw.input();
    redraw.input();
    let input = Some(last + Duration::from_micros(33_333));
    assert_eq!(redraw.deadline(last, Some(4), false, 30), input);
    assert_eq!(redraw.deadline(last, None, false, 30), input);
    // The ceiling is the frame rate the person configured, not a fixed thirty.
    assert_eq!(
        redraw.deadline(last, None, false, 60),
        Some(last + Duration::from_micros(16_666))
    );
}

#[test]
fn the_ambient_rate_follows_the_measured_frame_cost() {
    let balanced = crate::config::Pace::Balanced.share_us();
    assert_eq!(ambient_frames(30, 300, true, 30, balanced), 30);
    assert_eq!(ambient_frames(30, 800, true, 30, balanced), 11);
    assert_eq!(
        ambient_frames(30, 5_000, true, 30, balanced),
        4,
        "never below the floor"
    );
    assert_eq!(
        ambient_frames(12, 100, true, 30, balanced),
        12,
        "never above the ceiling"
    );
    assert_eq!(
        ambient_frames(30, 100, true, 6, balanced),
        6,
        "the cap wins"
    );
    assert_eq!(
        ambient_frames(30, 300, true, 30, crate::config::Pace::Eco.share_us()),
        10,
        "eco spends half the second's frames"
    );
    assert_eq!(
        ambient_frames(30, 100, false, 4, crate::config::Pace::Eco.share_us()),
        30,
        "adaptive off means the ceiling, cap and all"
    );
    assert_eq!(
        ambient_frames(60, 600, true, 60, crate::config::Pace::Smooth.share_us()),
        60,
        "a sixty-frame display gets sixty frames when the budget affords them"
    );
    assert_eq!(
        ambient_frames(60, 2_000, true, 60, crate::config::Pace::Smooth.share_us()),
        24,
        "and steps down when it does not"
    );
}

#[test]
fn an_interaction_keeps_full_rate_only_briefly() {
    let last = Instant::now();
    let redraw = Redraw::Idle;
    assert_eq!(
        redraw.deadline(last, Some(6), true, 30),
        Some(last + Duration::from_micros(33_333))
    );
    assert_eq!(
        redraw.deadline(last, Some(6), false, 30),
        Some(last + Duration::from_micros(166_666))
    );
}

#[test]
fn waiting_for_present_or_resize_never_arms_a_frame_timer() {
    for mut redraw in [Redraw::Pending, Redraw::ZeroSize] {
        redraw.input();
        assert_eq!(redraw.deadline(Instant::now(), Some(30), false, 30), None);
    }
}

fn resident(sample: &Sample, pinned: Option<Id>) -> Option<&Proc> {
    sample.procs.iter().find(|p| match pinned {
        Some(id) => p.id == id,
        None => p.kind == 7,
    })
}

fn pocket_rate(cfg: &Config, slow: bool) -> u32 {
    if cfg.low_power {
        cfg.companion_fps.min(3)
    } else if cfg.adaptive && slow {
        cfg.companion_fps.min(4)
    } else {
        cfg.companion_fps
    }
}

#[test]
fn detached_pin_never_follows_a_reused_pid() {
    let old = Id { pid: 1, start: 10 };
    let sample = Sample {
        procs: vec![Proc {
            id: Id { pid: 1, start: 11 },
            kind: 7,
            ..Proc::default()
        }],
        ..Sample::default()
    };
    assert!(resident(&sample, Some(old)).is_none());
    assert_eq!(resident(&sample, None).map(|p| p.id.start), Some(11));
}

#[test]
fn pocket_honors_power_and_user_ceilings() {
    let mut cfg = Config {
        companion_fps: 13,
        ..Config::default()
    };
    assert_eq!(pocket_rate(&cfg, false), 13);
    assert_eq!(pocket_rate(&cfg, true), 4);
    cfg.low_power = true;
    assert_eq!(pocket_rate(&cfg, false), 3);
    cfg.companion_fps = 1;
    assert_eq!(pocket_rate(&cfg, true), 1);
}

struct Pocket {
    shown: Option<(String, Id)>,
    pressed: Option<Option<(String, Id)>>,
    window: Arc<Window>,
    surface: Screen,
    canvas: Canvas,
    last: Instant,
    redraw: Redraw,
    hidden: bool,
    dirty: bool,
    floating: bool,
}

fn level(floating: bool) -> WindowLevel {
    if floating {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    }
}

fn present(
    window: &Window,
    surface: &mut Screen,
    canvas: &Canvas,
    w: NonZeroU32,
    h: NonZeroU32,
    scale: u32,
) -> Result<()> {
    present_damage(
        Frame {
            window,
            surface,
            canvas,
            w,
            h,
            scale,
        },
        &[],
        true,
    )
}

/// Whether the present verifier is on. It is a diagnostic, so the release path
/// only pays one relaxed load rather than an environment lookup per frame.
/// How many partial presents the verifier has compared, so a harness can prove
/// the check actually ran instead of passing because nothing happened.
static VERIFIED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn verifying() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MOCHIDA_VERIFY_PRESENT").is_some())
}

/// Compare the buffer about to be presented with a full expansion of the same
/// canvas, so a partial present can be proven to leave no stale pixel behind.
/// Diagnostics only: it walks the whole frame, so it is gated behind an
/// environment variable.
fn verify_present(buf: &[u32], canvas: &Canvas, stride: usize, k: usize) {
    let mut reference = vec![0; buf.len()];
    canvas.expand(&mut reference, stride, k);
    let mut count = 0usize;
    let mut box4 = (usize::MAX, usize::MAX, 0usize, 0usize);
    for (at, (want, got)) in reference.iter().zip(buf).enumerate() {
        if want == got {
            continue;
        }
        count += 1;
        let (x, y) = (at % stride, at / stride);
        box4 = (box4.0.min(x), box4.1.min(y), box4.2.max(x), box4.3.max(y));
    }
    if count > 0 {
        eprintln!(
            "present mismatch {count} px, box {}..{} x {}..{} (canvas {}x{} scale {k})",
            box4.0, box4.2, box4.1, box4.3, canvas.w, canvas.h
        );
    }
}

/// Push the frame to the window. A frame that touched part of the canvas is
/// expanded and handed over only there, so a village that merely stepped is
/// not copied across the whole window every tick.
struct Frame<'a> {
    window: &'a Window,
    surface: &'a mut Screen,
    canvas: &'a Canvas,
    w: NonZeroU32,
    h: NonZeroU32,
    scale: u32,
}

fn present_damage(frame: Frame<'_>, bands: &[(i32, i32, i32, i32)], whole: bool) -> Result<()> {
    let Frame {
        window,
        surface,
        canvas,
        w,
        h,
        scale,
    } = frame;
    surface.resize(w, h)?;
    let mut buf = surface.buffer_mut()?;
    window.pre_present_notify();
    // A buffer that does not hold the previous frame cannot be patched in
    // place, whatever the damage says.
    let whole = whole || bands.is_empty() || buf.age() != 1;
    if whole || bands.is_empty() {
        canvas.expand(&mut buf, w.get() as usize, scale as usize);
        buf.present()?;
        return Ok(());
    }
    let stride = w.get() as usize;
    let k = scale as usize;
    let mut damage = Vec::with_capacity(bands.len());
    for band in bands {
        canvas.expand_band(&mut buf, stride, k, *band);
        let (x0, y0, x1, y1) = *band;
        let left = (x0.max(0) as u32) * scale;
        let top = (y0.max(0) as u32) * scale;
        let right = ((x1.min(canvas.w) as u32) * scale).min(w.get());
        let bottom = ((y1.min(canvas.h) as u32) * scale).min(h.get());
        if right <= left || bottom <= top {
            continue;
        }
        if let (Some(width), Some(height)) =
            (NonZeroU32::new(right - left), NonZeroU32::new(bottom - top))
        {
            damage.push(Rect {
                x: left,
                y: top,
                width,
                height,
            })
        }
    }
    if verifying() {
        let seen = VERIFIED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if seen == 1 || seen.is_multiple_of(60) {
            eprintln!("verified {seen} partial presents");
        }
        verify_present(&buf, canvas, stride, k);
    }
    if damage.is_empty() {
        buf.present()?;
    } else {
        buf.present_with_damage(&damage)?;
    }
    Ok(())
}

impl Pocket {
    fn new(el: &ActiveEventLoop, floating: bool) -> Result<Self> {
        let attrs = Window::default_attributes()
            .with_title("mochida pocket")
            .with_inner_size(PhysicalSize::new(336, 148))
            .with_resizable(false)
            .with_active(false)
            .with_window_level(level(floating));
        let window = Arc::new(el.create_window(attrs)?);
        let context = Context::new(window.clone())?;
        let surface = Surface::new(&context, window.clone())?;
        Ok(Self {
            shown: None,
            pressed: None,
            window,
            surface,
            canvas: Canvas::new(1, 1),
            last: Instant::now(),
            redraw: Redraw::Input,
            hidden: false,
            dirty: true,
            floating,
        })
    }

    fn visible(&self) -> bool {
        !self.hidden && self.redraw != Redraw::ZeroSize
    }

    fn schedule(&mut self, ui: &Stage, now: Instant, wake: &mut Instant) {
        let animated = !ui.cfg.reduced_motion && !ui.historical();
        let rate = (!ui.resting && (self.dirty || animated)).then(|| pocket_rate(&ui.cfg, ui.slow));
        if self.visible() {
            let deadline =
                self.redraw
                    .deadline(self.last, rate, false, pocket_rate(&ui.cfg, ui.slow));
            self.redraw.schedule(&self.window, now, deadline, wake);
        }
    }

    fn render(&mut self, ui: &Stage) -> Result<()> {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            self.redraw = Redraw::ZeroSize;
            return Ok(());
        };
        if u64::from(size.width) * u64::from(size.height) > 40_000_000 {
            return Err("pocket exceeds pixel budget".into());
        }
        let scale = (size.width / 168).min(size.height / 74).clamp(1, 4);
        let cw = size.width.div_ceil(scale) as i32;
        let ch = size.height.div_ceil(scale) as i32;
        if self.canvas.w != cw || self.canvas.h != ch {
            self.canvas = Canvas::new(cw, ch);
        }
        ui.draw_pocket(&mut self.canvas);
        self.shown = ui.pocket_target();
        present(&self.window, &mut self.surface, &self.canvas, w, h, scale)?;
        self.last = Instant::now();
        self.redraw = Redraw::Idle;
        self.dirty = false;
        Ok(())
    }
}

impl Stage {
    fn pocket_target(&self) -> Option<(String, Id)> {
        let sample = if self.historical() {
            self.trail.back()?
        } else {
            &self.sample
        };
        Some((sample.boot.clone(), self.pocket_resident()?.id))
    }
    fn pocket_resident(&self) -> Option<&Proc> {
        let sample = if self.historical() {
            self.trail.back()?
        } else {
            &self.sample
        };
        resident(sample, self.pinned)
    }

    fn inspect_pocket(&mut self) {
        let id = self.pocket_resident().map(|p| p.id);
        if self.historical() {
            self.live();
        }
        if let Some(id) = id {
            self.select(id);
        }
    }

    fn draw_pocket(&self, b: &mut Canvas) {
        let (x, y) = ((b.w - 168) / 2, (b.h - 74) / 2);
        b.data.fill(MOSS);
        if self.resting {
            b.text(x + 24, y + 32, "Resting / H to wake", MILK);
            return;
        }
        let (bg, fg) = if self.cfg.night {
            (INK, MILK)
        } else {
            (MILK, INK)
        };
        b.panel(x + 2, y + 2, 164, 55, bg);
        let Some(p) = self.pocket_resident() else {
            b.stamp(x + 8, y + 9, 40, &art::sprite(8, 0, 0, false, 0));
            b.text(x + 51, y + 25, "No longer observed", fg);
            b.text(x + 8, y + 62, "Click to return", MILK);
            return;
        };
        let frame = if self.cfg.reduced_motion || self.historical() {
            0
        } else {
            (self.ms() / 250 % 4) as u8
        };
        b.stamp(
            x + 5,
            y + 5,
            48,
            &self.pixels(p, p.id.start, frame, p.state == 'S', 0),
        );
        b.label(x + 56, y + 10, &p.name, fg, 1, 104);
        if p.stale || self.stale {
            b.text(x + 56, y + 31, "Stale reading", fg);
        } else {
            let cpu = p.cpu.map_or_else(|| "--".into(), |v| format!("{v:.1}%"));
            b.label(x + 56, y + 25, &format!("CPU  {cpu}"), fg, 1, 104);
            b.label(
                x + 56,
                y + 39,
                &format!("RSS  {}", profile::memory(p.rss)),
                fg,
                1,
                104,
            );
        }
        b.text(
            x + 8,
            y + 62,
            if self.historical() { "Live" } else { "Pinned" },
            GOLD,
        );
        b.text(x + 62, y + 62, "Click to inspect", MILK);
    }
}

#[test]
fn pocket_stays_live_without_disturbing_replay() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cfg = Config {
        history: false,
        reduced_motion: true,
        ..Config::default()
    };
    let mut ui = initial_stage(cfg, dir.path().into(), false, true)?;
    let id = Id { pid: 12, start: 9 };
    let sample = |name: &str| {
        Arc::new(Sample {
            procs: vec![Proc {
                id,
                name: name.into(),
                ..Proc::default()
            }],
            ..Sample::default()
        })
    };
    ui.pinned = Some(id);
    ui.replay = true;
    ui.sample = sample("past");
    ui.trail.push_back(sample("live"));
    let mut canvas = Canvas::new(168, 74);
    ui.draw_pocket(&mut canvas);
    assert_eq!(ui.pocket_resident().map(|p| p.name.as_str()), Some("live"));
    assert!(ui.replay && ui.selected.is_none() && !ui.companion);
    let normal = canvas.data.clone();
    ui.stale = true;
    ui.draw_pocket(&mut canvas);
    assert!(canvas.data != normal);
    ui.resting = true;
    ui.draw_pocket(&mut canvas);
    let resting = canvas.data.clone();
    ui.trail.clear();
    ui.draw_pocket(&mut canvas);
    assert!(canvas.data == resting);
    ui.resting = false;
    ui.trail.push_back(sample("live"));
    ui.inspect_pocket();
    assert!(!ui.replay && ui.selected == Some(id));
    assert_eq!(ui.pocket_resident().map(|p| p.name.as_str()), Some("live"));
    Ok(())
}

struct App {
    ui: Stage,
    pocket: Option<Pocket>,
    window: Option<Arc<Window>>,
    surface: Option<Screen>,
    canvas: Canvas,
    scale: u32,
    next: Instant,
    last: Instant,
    stamp: Instant,
    frames: u32,
    timings: Option<Vec<u64>>,
    shows: Vec<u64>,
    painted: bool,
    cover: (usize, i64),
    pace: FramePace,
    slot: Option<(Instant, Duration)>,
    requested: Option<(Instant, Duration)>,
    detailed_timing: bool,
    last_poll_us: u64,
    burst: Option<Instant>,
    input_at: Option<Instant>,
    latency: Option<u64>,
    hidden: bool,
    dirty: bool,
    redraw: Redraw,
    restore_size: PhysicalSize<u32>,
    compact: bool,
    drag: Option<((i32, i32), (i32, i32))>,
    moved: bool,
    error: Option<String>,
}
impl App {
    fn paused(&self) -> bool {
        self.ui.resting || (self.hidden() && !self.pocket.as_ref().is_some_and(Pocket::visible))
    }

    fn hidden(&self) -> bool {
        self.hidden || self.redraw == Redraw::ZeroSize
    }

    fn visibility_changed(&mut self) {
        self.next = Instant::now();
        self.ui.audio_update(self.paused());
        self.drag = None;
        // A window that was unmapped may come back with undefined contents, so
        // the next frame is uploaded whole rather than as a band.
        self.painted = false;
        self.slot = None;
        self.requested = None;
    }

    fn render(&mut self) -> Result<()> {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return Ok(());
        };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            self.redraw = Redraw::ZeroSize;
            self.visibility_changed();
            return Ok(());
        };
        if size.width as u64 * size.height as u64 > 40_000_000 {
            return Err("window exceeds pixel budget".into());
        }
        let start = Instant::now();
        let target = if self.compact {
            2
        } else if self.ui.cfg.scale > 0 {
            self.ui.cfg.scale
        } else {
            (size.width / 610).clamp(2, 4)
        };
        self.scale = if self.compact {
            target
        } else {
            target.min(size.width / 450).min(size.height / 285).max(1)
        };
        let cw = size.width.div_ceil(self.scale) as i32;
        let ch = size.height.div_ceil(self.scale) as i32;
        if self.canvas.w != cw || self.canvas.h != ch {
            self.canvas = Canvas::new(cw, ch);
            self.painted = false
        }
        let sim_start = Instant::now();
        let scene_ms = self.ui.ms();
        if !self.compact && !self.ui.resting && !self.ui.cfg.reduced_motion && !self.ui.historical()
        {
            self.ui.world.simulate(scene_ms);
            self.ui.update_care(scene_ms);
        }
        let simulation = sim_start.elapsed().as_micros();
        self.canvas.next_frame();
        let mut whole = !self.painted;
        if self.ui.resting {
            self.canvas.data.fill(MOSS);
            self.canvas.text(8, 9, "Resting / H to wake", MILK);
            whole = true;
        } else {
            self.ui.draw_scene(&mut self.canvas, scene_ms);
        }
        let drawn = start.elapsed().as_micros() as u64;
        let bands = self.canvas.bands();
        let covered: i64 = bands
            .iter()
            .map(|(x0, y0, x1, y1)| i64::from((x1 - x0) * (y1 - y0)))
            .sum();
        let total = i64::from(self.canvas.w) * i64::from(self.canvas.h);
        if bands.is_empty() || covered * 20 > total * 17 {
            whole = true;
        }
        self.cover = (
            bands.len(),
            (covered * 100).checked_div(total.max(1)).unwrap_or(0),
        );
        if whole {
            present_damage(
                Frame {
                    window,
                    surface,
                    canvas: &self.canvas,
                    w,
                    h,
                    scale: self.scale,
                },
                &[],
                true,
            )?;
        } else {
            present_damage(
                Frame {
                    window,
                    surface,
                    canvas: &self.canvas,
                    w,
                    h,
                    scale: self.scale,
                },
                &bands,
                false,
            )?;
        }
        self.painted = true;
        let submitted = Instant::now();
        if let Some(trace) = &mut self.ui.trace {
            trace.submit(
                crate::diagnostics::monotonic_us(),
                self.scale,
                w.get(),
                h.get(),
            );
        }
        let input = self
            .input_at
            .take()
            .map(|at| submitted.duration_since(at).as_micros());
        if let Some(latency) = input {
            self.latency = Some(latency as u64);
        }
        let work = submitted.duration_since(start).as_micros() as u64;
        let shown = work.saturating_sub(drawn);
        let mut late = 0;
        let mut missed = 0;
        self.slot = self.requested.take().map(|(due, period)| {
            let elapsed = start.saturating_duration_since(due);
            late = elapsed.as_micros();
            missed = late / period.as_micros();
            let remaining = period.as_micros() - late % period.as_micros();
            (start + Duration::from_micros(remaining as u64), period)
        });
        self.pace
            .observe(work, self.ui.cfg.pace.share_us(), self.ui.cfg.fps);
        if self.detailed_timing {
            eprintln!(
                "frame us t={} interval={} work={work} sim={simulation} draw={} submit={shown} late={late} missed={missed} input={} poll={}",
                crate::diagnostics::monotonic_us(),
                start.saturating_duration_since(self.last).as_micros(),
                drawn.saturating_sub(simulation as u64),
                input.map_or(-1, |at| at as i64),
                std::mem::take(&mut self.last_poll_us)
            );
        }
        self.dirty = false;
        if let Some(line) = self.ui.mem_line.take() {
            eprintln!("{line}");
        }
        if self.frames == 0
            && self.stamp == self.ui.boot
            && std::env::var_os("MOCHIDA_TIMING").is_some()
        {
            eprintln!("first present {} us", self.ui.boot.elapsed().as_micros())
        }
        self.ui.draw_us = work;
        if let Some(times) = &mut self.timings {
            times.push(self.ui.draw_us);
            self.shows.push(shown);
            if times.len() >= 32 {
                times.sort_unstable();
                let mut present = std::mem::take(&mut self.shows);
                present.sort_unstable();
                if let Some(parts) = &mut self.ui.parts {
                    eprintln!(
                        "parts us/frame: field {} (terrain {} walk {} ambience {}), book {}, bar {}, rows {}",
                        parts[0] / 32,
                        parts[6] / 32,
                        parts[2] / 32,
                        parts[7] / 32,
                        parts[3] / 32,
                        parts[4] / 32,
                        parts[5] / 32
                    );
                    *parts = [0; 8];
                }
                if let Some(latency) = self.latency {
                    eprintln!("input to present {latency} us");
                }
                eprintln!(
                    "damage bands {} covering {}% of the canvas",
                    self.cover.0, self.cover.1
                );
                eprintln!(
                    "32 frames: p50 {} us p95 {} us (draw {} / present {}), {:.1} fps, queue {} dropped {}",
                    times[times.len() / 2],
                    times[times.len() * 95 / 100],
                    times[times.len() / 2].saturating_sub(present[present.len() / 2]),
                    present[present.len() / 2],
                    self.ui.fps,
                    self.ui.workers.stats.queued.load(Relaxed),
                    self.ui.workers.stats.lost.load(Relaxed)
                );
                times.clear();
                present.clear();
                self.shows = present;
            }
        }
        self.frames += 1;
        if self.stamp.elapsed() >= Duration::from_secs(1) {
            self.ui.fps = self.frames as f32 / self.stamp.elapsed().as_secs_f32();
            self.frames = 0;
            self.stamp = start;
        }
        self.last = start;
        Ok(())
    }
    fn resize(&mut self) {
        if self.compact == self.ui.companion {
            return;
        }
        self.compact = self.ui.companion;
        self.drag = None;
        if let Some(w) = &self.window {
            if self.compact {
                let size = w.inner_size();
                if size.width >= 450 && size.height >= 285 {
                    self.restore_size = size;
                }
            }
            w.set_min_inner_size(Some(if self.compact {
                PhysicalSize::new(260, 144)
            } else {
                PhysicalSize::new(450, 285)
            }));
            let _ = w.request_inner_size(if self.compact {
                PhysicalSize::new(288, 148)
            } else {
                self.restore_size
            });
            w.set_window_level(level(self.ui.cfg.floating && self.compact));
        }
    }
    fn navigate(&mut self, x: i32, y: i32) {
        let u = &mut self.ui;
        if u.tab != Tab::Field {
            u.input.lost = false;
            u.row = u.row.saturating_add_signed(y as isize);
        } else if u.replay && x != 0 {
            u.playing = false;
            u.seek(u.at.saturating_add_signed(x as isize))
        } else {
            u.focus = None;
            u.center.0 += x * 24;
            u.center.1 += y * 24;
        }
    }
    fn keyboard(&mut self, el: &ActiveEventLoop, key: Key) {
        match key {
            Key::Named(NamedKey::F1) => self.ui.key('?'),
            Key::Named(NamedKey::PageUp) => self.navigate(0, -5),
            Key::Named(NamedKey::PageDown) => self.navigate(0, 5),
            Key::Named(NamedKey::Escape) if self.ui.naming.is_some() => {
                self.ui.naming = None;
                self.ui.name_buffer.clear();
                self.ui.alert("Name cancelled.");
            }
            Key::Named(NamedKey::Escape) => self.ui.escape(),
            Key::Named(NamedKey::Enter) if self.ui.naming.is_some() => {
                self.ui.commit_name();
            }
            Key::Named(NamedKey::Backspace) if self.ui.naming.is_some() => {
                self.ui.name_buffer.pop();
                self.ui.name_prompt()
            }
            Key::Named(NamedKey::Enter) => {
                self.ui.typing = false;
                self.ui.activate()
            }
            Key::Named(NamedKey::Backspace) if self.ui.typing => {
                self.ui.invalidate();
                self.ui.query.pop();
                self.ui.row = 0
            }
            Key::Named(NamedKey::ArrowDown) => self.navigate(0, 1),
            Key::Named(NamedKey::ArrowUp) => self.navigate(0, -1),
            Key::Named(NamedKey::ArrowLeft) => self.navigate(-1, 0),
            Key::Named(NamedKey::ArrowRight) => self.navigate(1, 0),
            Key::Named(NamedKey::Space) => {
                if self.ui.naming.is_some() {
                    Stage::push_name_into(&mut self.ui.name_buffer, ' ');
                    self.ui.name_prompt()
                } else if self.ui.typing {
                    self.ui.invalidate();
                    if self.ui.query.len() < 48 {
                        self.ui.query.push(' ')
                    }
                } else {
                    self.ui.key(' ')
                }
            }
            Key::Character(c) if self.ui.naming.is_some() => {
                for ch in c.chars() {
                    Stage::push_name_into(&mut self.ui.name_buffer, ch);
                }
                self.ui.name_prompt();
            }
            Key::Character(c) if self.ui.typing => {
                self.ui.invalidate();
                if self.ui.query.len() < 48 {
                    self.ui.query.push_str(&c);
                    self.ui.row = 0
                }
            }
            Key::Character(c) => {
                if let Some(k) = c.to_lowercase().chars().next() {
                    if k == 'q' { el.exit() } else { self.ui.key(k) }
                }
            }
            _ => (),
        }
    }
    fn fail(&mut self, el: &ActiveEventLoop, e: impl ToString) {
        self.error = Some(e.to_string());
        el.exit()
    }

    /// Record that the person just acted, so the next second of frames runs at
    /// full rate before the ambient guard takes over again.
    fn touched(&mut self) {
        let now = Instant::now();
        self.burst = Some(now);
        self.input_at = Some(now)
    }

    fn toggle_rest(&mut self) {
        self.ui.resting = !self.ui.resting;
        // Wake straight away rather than waiting out the rest poll interval.
        self.next = Instant::now();
        if !self.ui.resting && !self.ui.historical() && self.ui.tab == Tab::Field {
            self.ui.note(Note::Wake);
        }
        self.ui.playing = false;
        if let Some(pocket) = &mut self.pocket {
            pocket.redraw.input();
        }
        self.touched();
        self.redraw.input();
        self.visibility_changed();
    }

    fn close_pocket(&mut self) {
        self.ui.detached = false;
        self.pocket = None;
        self.visibility_changed();
        self.redraw.input();
    }

    fn sync_pocket(&mut self, el: &ActiveEventLoop) {
        if self.ui.detached && self.pocket.is_none() {
            match Pocket::new(el, self.ui.cfg.floating) {
                Ok(pocket) => {
                    self.pocket = Some(pocket);
                    self.visibility_changed();
                }
                Err(_) => self.pocket_failed(),
            }
        } else if !self.ui.detached && self.pocket.is_some() {
            self.close_pocket();
        } else if let Some(pocket) = &mut self.pocket
            && pocket.floating != self.ui.cfg.floating
        {
            pocket.floating = self.ui.cfg.floating;
            pocket.window.set_window_level(level(pocket.floating));
        }
    }

    fn pocket_failed(&mut self) {
        self.close_pocket();
        self.ui.alert("Pocket unavailable - try C for compact mode");
    }

    fn pocket_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(pocket) = self.pocket.as_mut().filter(|p| p.window.id() == id) else {
            return;
        };
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => self.close_pocket(),
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && !event.repeat =>
            {
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => self.close_pocket(),
                    Key::Character(k) if k.eq_ignore_ascii_case("k") => self.close_pocket(),
                    Key::Character(k) if k.eq_ignore_ascii_case("h") => self.toggle_rest(),
                    Key::Character(k) if k.eq_ignore_ascii_case("q") && !self.ui.resting => {
                        el.exit()
                    }
                    _ => (),
                }
            }
            WindowEvent::Occluded(hidden) => {
                pocket.hidden = hidden;
                if pocket.redraw != Redraw::ZeroSize {
                    pocket.redraw = Redraw::Input;
                }
                self.visibility_changed();
            }
            WindowEvent::Resized(size) => {
                pocket.redraw = if size.width == 0 || size.height == 0 {
                    Redraw::ZeroSize
                } else {
                    Redraw::Input
                };
                self.visibility_changed();
            }
            WindowEvent::RedrawRequested if pocket.visible() => {
                if pocket.render(&self.ui).is_err() {
                    self.pocket_failed();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if !self.ui.resting => {
                if state.is_pressed() {
                    pocket.pressed = Some(pocket.shown.clone());
                    return;
                }
                let Some(target) = pocket.pressed.take() else {
                    return;
                };
                if pocket.shown != target || self.ui.pocket_target() != target {
                    self.ui.alert("Pocket resident changed. Select again.");
                    self.redraw.input();
                    return;
                }
                self.ui.companion = false;
                self.resize();
                self.ui.inspect_pocket();
                if let Some(w) = &self.window {
                    w.set_minimized(false);
                    w.focus_window();
                }
                self.redraw.input();
            }
            _ => (),
        }
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let rgba = art::sprite(7, 0, 0, false, 0)
            .into_iter()
            .flat_map(|rgb| {
                [
                    (rgb >> 16) as u8,
                    (rgb >> 8) as u8,
                    rgb as u8,
                    if rgb == 0 { 0 } else { 255 },
                ]
            })
            .collect();
        let attr = Window::default_attributes()
            .with_window_icon(winit::window::Icon::from_rgba(rgba, 24, 24).ok())
            .with_title("mochida")
            .with_inner_size(self.restore_size)
            .with_min_inner_size(PhysicalSize::new(450, 285));
        let result = (|| -> Result<()> {
            let w = Arc::new(el.create_window(attr)?);
            let context = Context::new(w.clone())?;
            self.surface = Some(Surface::new(&context, w.clone())?);
            self.window = Some(w);
            self.resize();
            Ok(())
        })();
        if let Err(e) = result {
            self.fail(el, e)
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.window.as_ref().is_none_or(|w| w.id() != id) {
            self.pocket_event(el, id, event);
            return;
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Occluded(b) => {
                if self.hidden == b {
                    return;
                }
                self.hidden = b;
                if self.redraw == Redraw::Pending {
                    self.redraw = Redraw::Idle;
                }
                self.visibility_changed();
            }
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    self.redraw = Redraw::ZeroSize;
                    self.visibility_changed();
                    return;
                }
                if self.redraw == Redraw::ZeroSize {
                    self.redraw = Redraw::Idle;
                    self.visibility_changed();
                }
                if !self.compact
                    && size.width >= 450
                    && size.height >= 285
                    && self
                        .window
                        .as_ref()
                        .is_some_and(|w| !w.is_maximized() && w.fullscreen().is_none())
                {
                    self.ui.cfg.width = size.width;
                    self.ui.cfg.height = size.height;
                    self.restore_size = size;
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => (),
            WindowEvent::RedrawRequested => {
                if self.hidden() {
                    return;
                }
                self.redraw = Redraw::Idle;
                if let Err(e) = self.render() {
                    self.fail(el, e)
                }
                return;
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed()
                    && !event.repeat
                    && (self.ui.resting || (!self.ui.typing && self.ui.naming.is_none()))
                    && event.logical_key == Key::Character("h".into()) =>
            {
                self.toggle_rest();
            }
            _ if self.ui.resting => return,
            WindowEvent::KeyboardInput { event, .. }
                if event.repeat
                    && (matches!(&event.logical_key, Key::Named(NamedKey::Enter))
                        || (!self.ui.typing
                            && self.ui.naming.is_none()
                            && matches!(&event.logical_key, Key::Character(_)))) =>
            {
                return;
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                self.keyboard(el, event.logical_key)
            }
            WindowEvent::CursorMoved {
                position: PhysicalPosition { x, y },
                ..
            } => {
                let p = (x as i32 / self.scale as i32, y as i32 / self.scale as i32);
                let old = std::mem::replace(&mut self.ui.cursor, p);
                if old == p {
                    return;
                }
                if let Some(((sx, sy), (cx, cy))) = self.drag {
                    self.moved |= (p.0 - sx).abs() + (p.1 - sy).abs() > 3;
                    if self.moved
                        && self.ui.tab == Tab::Field
                        && !self.compact
                        && self.ui.selected.is_none()
                    {
                        self.ui.focus = None;
                        self.ui.center = (
                            cx + (sx - p.0) / self.ui.zoom,
                            cy + (sy - p.1) / self.ui.zoom,
                        )
                    }
                } else if !self
                    .ui
                    .hits
                    .iter()
                    .any(|h| h.contains(old) != h.contains(p))
                {
                    return;
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.ui.cursor = (-1, -1);
            }
            WindowEvent::Focused(false) => {
                self.drag = None;
                return;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state: ElementState::Pressed,
                ..
            } if self.ui.tab == Tab::Tree && !self.compact => {
                self.drag = None;
                self.ui.context(true);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    self.ui.press();
                    self.drag = Some((self.ui.cursor, self.ui.center));
                    self.moved = false;
                    return;
                } else if self.drag.take().is_some() && !self.moved {
                    if self.compact {
                        self.ui.companion = false;
                        let down = self.ui.input.compact_down.take();
                        if down == self.ui.input.compact
                            && down == self.ui.pocket_target()
                            && let Some((_, id)) = down
                        {
                            self.ui.select(id)
                        }
                    } else {
                        self.ui.release()
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.compact || self.ui.browser.menu.is_some() {
                    return;
                }
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if y == 0. {
                    return;
                }
                if self.ui.tab != Tab::Field {
                    self.navigate(0, if y > 0. { -1 } else { 1 })
                } else if self.ui.selected.is_none() {
                    self.ui.key(if y > 0. { '+' } else { '-' })
                }
            }
            _ => return,
        }
        self.resize();
        self.sync_pocket(el);
        self.touched();
        self.redraw.input();
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        // A notice lives for four seconds, whatever else the loop is doing.
        // Expiring it only on the sample poll left it on screen indefinitely
        // whenever frames were due every tick, and in zen, where nothing else
        // asks for the surface, it sat over the village forever.
        if !self.ui.notice.is_empty() && now > self.ui.until {
            self.ui.notice.clear();
            self.ui.quiet = false;
            self.dirty = true;
        }
        let frame_due = self.frame_deadline(now).is_some_and(|(at, _)| now >= at);
        if now >= self.next && !frame_due {
            let begin = Instant::now();
            let changed = self.ui.poll(self.paused());
            self.last_poll_us = begin.elapsed().as_micros() as u64;
            self.dirty |= changed && !self.ui.resting;
            if let Some(pocket) = &mut self.pocket {
                pocket.dirty |= changed && !self.ui.resting;
            }
            self.next = now
                + Duration::from_millis(if self.paused() {
                    // Resting is the cheapest state there is: the sample cadence
                    // is already stretched to at least five seconds, so checking
                    // every two seconds loses nothing.
                    2_000
                } else if !self.hidden() && self.ui.focus.is_some() {
                    30
                } else {
                    120
                });
        }
        let mut wake = self.next;
        if let Some(pocket) = &mut self.pocket {
            pocket.schedule(&self.ui, now, &mut wake);
        }
        if let Some(w) = &self.window {
            let deadline = self.frame_deadline(now);
            if let Some((at, period)) = deadline
                && now >= at
            {
                self.requested = Some((at, period));
            }
            self.redraw
                .schedule(w, now, deadline.map(|(at, _)| at), &mut wake);
        }
        el.set_control_flow(ControlFlow::WaitUntil(wake))
    }
}

/// Frames per second the measured frame cost can afford, never above the
/// ceiling the user set and never below a visible floor.
fn ambient_frames(ceiling: u32, frame_us: u64, adaptive: bool, cap: u32, share: u64) -> u32 {
    let ceiling = ceiling.max(RATE_FLOOR);
    if !adaptive {
        return ceiling;
    }
    let affordable = share / frame_us.clamp(40, share);
    let affordable = affordable.min(u64::from(cap));
    u32::try_from(affordable)
        .unwrap_or(RATE_FLOOR)
        .clamp(RATE_FLOOR, ceiling)
}
const RATE_FLOOR: u32 = 4;

/// A frame budget is per second of rendering work. Changes require sustained
/// pressure or headroom, so one expensive frame cannot move the cadence.
struct FramePace {
    cost: u64,
    share: u64,
    rate: u32,
    ceiling: u32,
    pressure: i8,
}

impl FramePace {
    fn new(share: u64, ceiling: u32) -> Self {
        let ceiling = ceiling.max(RATE_FLOOR);
        Self {
            cost: 800,
            share,
            rate: ambient_frames(ceiling, 800, true, ceiling, share),
            ceiling,
            pressure: 0,
        }
    }

    fn observe(&mut self, work: u64, share: u64, ceiling: u32) {
        let ceiling = ceiling.max(RATE_FLOOR);
        self.cost = (self.cost * 15 + work.clamp(1, 16_000)) / 16;
        if share != self.share || ceiling != self.ceiling {
            self.share = share;
            self.ceiling = ceiling;
            self.rate = ambient_frames(ceiling, self.cost, true, ceiling, share);
            self.pressure = 0;
        }
        let cost = self.cost.max(40);
        let load = cost * u64::from(self.rate);
        let next = cost * u64::from((self.rate + 1).min(self.ceiling));
        if load * 10 > share * 11 {
            self.pressure = self.pressure.max(0) + 1;
        } else if self.rate < self.ceiling && next * 10 <= share * 9 {
            self.pressure = self.pressure.min(0) - 1;
        } else {
            self.pressure = 0;
        }
        if self.pressure >= 16 {
            self.rate =
                ambient_frames(self.ceiling, cost, true, self.ceiling, share).min(self.rate);
            self.pressure = 0;
        } else if self.pressure <= -32 {
            self.rate = ambient_frames(self.ceiling, cost, true, self.ceiling, share * 9 / 10)
                .max(self.rate);
            self.pressure = 0;
        }
    }
}

impl App {
    fn frame_deadline(&self, now: Instant) -> Option<(Instant, Duration)> {
        if self.hidden() || self.window.is_none() {
            return None;
        }
        let last = self.last;
        let nominal = self.redraw.deadline(
            last,
            self.ambient_rate(),
            self.bursting(now),
            self.ui.cfg.fps.max(RATE_FLOOR),
        )?;
        let period = nominal.duration_since(last);
        let at = self
            .slot
            .filter(|(_, previous)| *previous == period)
            .map_or(nominal, |(at, _)| at);
        Some((at, period))
    }

    fn ambient_rate(&self) -> Option<u32> {
        let u = &self.ui;
        let active = !u.resting
            && (self.compact || u.tab == Tab::Field)
            && !u.cfg.reduced_motion
            && (!u.replay || u.playing);
        if self.redraw != Redraw::Idle || !(active || self.dirty) {
            return None;
        }
        let ceiling = if self.compact {
            pocket_rate(&u.cfg, u.slow)
        } else if u.cfg.low_power {
            u.cfg.fps.min(6)
        } else {
            u.cfg.fps
        };
        Some(if self.compact {
            ceiling
        } else {
            if u.cfg.adaptive {
                self.pace.rate.min(ceiling)
            } else {
                ceiling
            }
        })
    }
    /// Interaction keeps the full rate briefly, then the ambient guard resumes.
    fn bursting(&self, now: Instant) -> bool {
        let window = Duration::from_millis(self.ui.cfg.pace.burst_ms());
        self.burst
            .is_some_and(|at| now.saturating_duration_since(at) < window)
    }
}
fn initial_stage(cfg: Config, data: PathBuf, companion: bool, silent: bool) -> Result<Stage> {
    let boot = Instant::now();
    let workers = Workers::new(&cfg, data)?;
    if cfg.history {
        workers.ask(Job::Recent);
        workers.ask(Job::Dex);
    }
    let zone = jiff::tz::TimeZone::try_system().unwrap_or(jiff::tz::TimeZone::UTC);
    let start = cfg.default_view.clone();
    let mut stage = Stage {
        world: World::default(),
        sample: Arc::default(),
        selected: None,
        advanced: false,
        story: None,
        feed: Feed::default(),
        category: 0,
        awards: vec![],
        favorite: HashSet::new(),
        frame_key: None,
        jump: None,
        past_cpu: vec![],
        previous_land: None,
        sprites: std::collections::HashMap::new(),
        land_key: None,
        land_weather: None,
        chrome_from: i32::MAX,

        trace: trace::Presented::open(),
        left_village: None,
        noted_slow: None,

        parts: std::env::var_os("MOCHIDA_TIMING").map(|_| [0; 8]),
        lookup: std::collections::HashMap::new(),
        lookup_sample: None,
        branch: Vec::new(),
        members: vec![],
        closed: HashSet::new(),
        tab: Tab::Field,
        query: String::new(),
        typing: false,
        row: 0,
        list: Listing::default(),
        list_query: String::new(),
        dirty_list: true,
        resource: Resource::Cpu,
        links: vec![],
        summary: vec![],
        detached: false,
        welcome: false,
        config_confirm: false,
        filter: 0,
        zoom: 1,
        center: (480, 270),
        focus: None,
        zone,
        history: vec![],
        at: 0,
        replay: false,
        playing: false,
        speed: 1,
        next: boot,
        pending: None,
        waited: None,
        dex: vec![],
        journal: vec![],
        packs: vec![],
        active: None,
        trail: VecDeque::new(),
        companion,
        resting: false,
        return_tab: None,
        pinned: None,
        boot,
        visible: 0,
        workers,
        land: art::landscape(cfg.night),
        cfg,
        hits: vec![],
        input: input::Input::default(),
        browser: Default::default(),
        health_details: false,
        cursor: (-1, -1),
        notice: String::new(),
        quiet: false,
        until: boot,
        stale: false,
        received: boot,
        fps: 0.,
        draw_us: 0,
        slow: false,
        budget: 0,
        #[cfg(feature = "audio")]
        audio: Default::default(),
        audio_paused: false,
        sound: false,
        silent: silent || !cfg!(feature = "audio"),
        caps: Vec::new(),
        village: Village::default(),
        naming: None,
        name_buffer: String::new(),
        zen: false,
        mem_at: None,
        mem_line: None,
        view: (0, 0, 1, 0, 0),
    };
    match start.as_str() {
        "residents" => stage.mode(Mode::Processes),
        "applications" => stage.mode(Mode::Apps),
        "services" => stage.mode(Mode::Services),
        "journal" => stage.open(Tab::Feed),
        "petdex" => stage.open(Tab::Dex),
        _ => (),
    }
    Ok(stage)
}
pub fn run(cfg: Config, data: PathBuf, companion: bool, silent: bool) -> Result<()> {
    let ui = initial_stage(cfg, data, companion, silent)?;
    let boot = ui.boot;
    let pace = FramePace::new(ui.cfg.pace.share_us(), ui.cfg.fps);
    let el = EventLoop::new()?;
    let mut app = App {
        restore_size: PhysicalSize::new(ui.cfg.width, ui.cfg.height),
        pocket: None,
        ui,
        window: None,
        surface: None,
        canvas: Canvas::new(1, 1),
        scale: 1,
        next: boot,
        last: boot,
        stamp: boot,
        frames: 0,
        timings: std::env::var_os("MOCHIDA_TIMING").map(|_| Vec::with_capacity(100)),
        shows: Vec::with_capacity(100),
        painted: false,
        cover: (0, 0),
        pace,
        slot: None,
        requested: None,
        detailed_timing: std::env::var_os("MOCHIDA_FRAME_TIMING").is_some(),
        last_poll_us: 0,
        burst: None,
        input_at: None,
        latency: None,
        hidden: false,
        dirty: true,
        redraw: Redraw::default(),
        compact: false,
        drag: None,
        moved: false,
        error: None,
    };
    el.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e.into());
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Departed,
    Overview,
    Diagnosis,
    Summary,
    Preferences,
    Watches,
    Guide,
    Field,
    Tree,
    Dex,
    Diary,
    Packs,
    Options,
    Events,
    Help,
    Feed,
    Awards,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Dismiss,
    Menu(char),
    Idle,
    Bound(u64, usize),
    Metric(Resource),
    Mode(Mode),
    Column(Sort),
    Preference(usize),
    Care(u8),
    Save,
    Watch(bool),
    WatchPressure,
    Key(char),
    Select(Id),
    Group(Id),
    Landmark(u8),
    Filter(u8),
    Row(usize),
    Seek(usize),
    Close,
    Open(Tab),
    Focus,
}
struct Hit {
    i: i32,
    j: i32,
    w: i32,
    h: i32,
    action: Action,
}
impl Hit {
    fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.i && x < self.i + self.w && y >= self.j && y < self.j + self.h
    }
}
/// Which pointer action the village expects. Inspection stays the default so a
/// plain click never turns into an ambiguous cosmetic action.
/// What the mascot talks about. Each kind draws from its own list, so a line
/// never claims a state the observation does not show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    /// A resident was greeted or petted.
    Friend,
    /// Arriving back at the village.
    Return,
    /// Coming back from resting or low power.
    Wake,
    /// The ambient guard lowered the frame rate to protect the budget.
    Slow,
    /// A capability the machine does not offer was asked for.
    Missing,
}

/// How many lines each list holds, so the pick can avoid repeating the last.
const NOTES: usize = 6;

fn note_lines(note: Note) -> [&'static str; NOTES] {
    match note {
        Note::Friend => [
            "henlo, {name}! that was nice.",
            "{name} looks happy now.",
            "taking a little note: {name} says thanks.",
            "{name} wiggles back at you.",
            "the village noticed your visit.",
            "{name} has decided you are trustworthy.",
        ],
        Note::Return => [
            "you are back! the meadow kept your seat.",
            "welcome back. {name} was showing off again.",
            "the lanterns stayed lit while you were away.",
            "nothing was asked of you while you were gone.",
            "the village is the same size. the residents disagree.",
            "back again. the river never hurried.",
        ],
        Note::Wake => [
            "waking up. the frames can come back now.",
            "nap finished. nothing was missed.",
            "resting is a feature, not a punishment.",
            "awake, and the village did not mind waiting.",
            "{name} heard you wake up.",
            "the low power nap is over, gently.",
        ],
        Note::Slow => [
            "drawing fewer frames so the machine stays yours.",
            "the frame rate stepped down to hold the budget.",
            "slow ticks, same observations.",
            "the meadow is calm; so is the frame pacing.",
            "fewer frames while things are busy.",
            "the budget guard trimmed the animation, not the data.",
        ],
        Note::Missing => [
            "this machine does not offer that; nothing was faked.",
            "no reading for that capability here.",
            "that part is unavailable on this machine.",
            "the village cannot see that on this system.",
            "unsupported here, and it says so.",
            "that capability is absent; the panel shows it.",
        ],
    }
}

/// Short, deterministic mascot lines. Nothing here claims a system state.
fn mascot_line(key: u64, name: &str, note: Note) -> String {
    let line = &note_lines(note)[(key ^ u64::from(note as u8)) as usize % NOTES];
    line.replace("{name}", name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Inspect,
    Pet,
}

impl Tool {
    fn hint(self) -> &'static str {
        match self {
            Self::Inspect => "Click a resident to inspect. O opens Village care.",
            Self::Pet => "Pet tool: click a resident. Esc returns to inspection.",
        }
    }
}

/// A resident's observation, resolved through the frame's index.
fn observed<'a>(
    index: &std::collections::HashMap<Id, u32>,
    sample: &'a Option<std::sync::Arc<Sample>>,
    id: Id,
) -> Option<&'a Proc> {
    let n = *index.get(&id)?;
    sample.as_ref()?.procs.get(n as usize)
}

/// The band of the landscape that care actions may be placed in.
fn meadow(at: (i32, i32)) -> bool {
    (150..=810).contains(&at.0) && (250..=540).contains(&at.1)
}

/// Bounded cosmetic state: pets, treats, one or two toys, hearts and one
/// gathering. Nothing here grows with process count or time.
pub(super) struct Village {
    tool: Tool,
    pets: std::collections::HashMap<u64, Instant>,
    treats: Vec<crate::behaviour::Prop>,
    toys: Vec<crate::behaviour::Prop>,
    motes: Vec<crate::behaviour::Mote>,
    gather: Option<(Instant, (i32, i32), usize)>,
    aim: Option<(i32, i32)>,
    popover: bool,
    notice: bool,
    next: u64,
}

impl Default for Village {
    fn default() -> Self {
        Self {
            tool: Tool::Inspect,
            pets: std::collections::HashMap::new(),
            treats: Vec::new(),
            toys: Vec::new(),
            motes: Vec::new(),
            gather: None,
            aim: None,
            popover: false,
            notice: false,
            next: 1,
        }
    }
}

struct Stage {
    world: World,
    sample: Arc<Sample>,
    selected: Option<Id>,
    /// Where Escape goes after inspecting a resident picked from a list.
    return_tab: Option<Tab>,
    advanced: bool,
    story: Option<Story>,
    feed: Feed,
    category: u8,
    awards: Vec<String>,
    favorite: HashSet<String>,
    frame_key: Option<i64>,
    jump: Option<Destination>,
    past_cpu: Vec<Option<f32>>,
    previous_land: Option<(Vec<u32>, Instant)>,
    sprites: std::collections::HashMap<[u64; 5], [u32; 576]>,
    land_key: Option<(i32, i32, i32, i32, i32, bool)>,
    trace: Option<trace::Presented>,
    left_village: Option<Instant>,
    noted_slow: Option<Instant>,

    parts: Option<[u64; 8]>,
    lookup: std::collections::HashMap<Id, u32>,
    lookup_sample: Option<std::sync::Arc<Sample>>,
    branch: Vec<Id>,
    members: Vec<Id>,
    closed: HashSet<Id>,
    tab: Tab,
    query: String,
    typing: bool,
    row: usize,
    list: Listing,
    list_query: String,
    dirty_list: bool,
    resource: Resource,
    links: Vec<Finding>,
    summary: Vec<(i64, String)>,
    detached: bool,
    welcome: bool,
    config_confirm: bool,
    filter: u8,
    zoom: i32,
    center: (i32, i32),
    focus: Option<(i32, i32)>,
    zone: jiff::tz::TimeZone,
    history: Vec<replay::Frame>,
    at: usize,
    replay: bool,
    playing: bool,
    speed: u32,
    next: Instant,
    pending: Option<i64>,
    waited: Option<Instant>,
    dex: Vec<Entry>,
    journal: Vec<(i64, String)>,
    packs: Vec<Pack>,
    active: Option<String>,
    trail: VecDeque<Arc<Sample>>,
    companion: bool,
    resting: bool,
    pinned: Option<Id>,
    boot: Instant,
    visible: usize,
    workers: Workers,
    cfg: Config,
    land: Vec<u32>,
    land_weather: Option<String>,
    /// Canvas row where the bottom chrome (navigation bar, care popover and
    /// notice band) begins. Care aimed below it belongs to the panel.
    chrome_from: i32,

    hits: Vec<Hit>,
    input: input::Input,
    browser: context::Browser,
    health_details: bool,
    cursor: (i32, i32),
    notice: String,
    /// The notice belongs in the header strip, not over the landscape.
    quiet: bool,
    until: Instant,
    stale: bool,
    received: Instant,
    fps: f32,
    draw_us: u64,
    slow: bool,
    budget: i8,
    #[cfg(feature = "audio")]
    audio: crate::audio::Audio,
    audio_paused: bool,
    sound: bool,
    silent: bool,
    caps: Vec<crate::capability::Capability>,
    village: Village,
    naming: Option<Id>,
    name_buffer: String,
    zen: bool,
    mem_at: Option<Instant>,
    mem_line: Option<String>,
    view: (i32, i32, i32, i32, i32),
}
impl Stage {
    /// Section timers for `MOCHIDA_TIMING`, so a slow frame can be attributed
    /// to the layer that caused it instead of guessed at.
    pub(super) fn part(&mut self, slot: usize, started: std::time::Instant) {
        if let Some(parts) = &mut self.parts
            && let Some(at) = parts.get_mut(slot)
        {
            *at = at.saturating_add(started.elapsed().as_micros() as u64);
        }
    }

    /// The process index for the observation on screen. It is rebuilt only
    /// when a new sample arrives, so a frame resolves each resident with two
    /// hash lookups instead of a scan of every process.
    fn refresh_lookup(&mut self) {
        if self
            .lookup_sample
            .as_ref()
            .is_some_and(|held| std::sync::Arc::ptr_eq(held, &self.sample))
        {
            return;
        }
        self.lookup.clear();
        for (n, p) in self.sample.procs.iter().enumerate() {
            self.lookup.insert(p.id, n as u32);
        }
        self.lookup_sample = Some(self.sample.clone());
    }

    fn name_prompt(&mut self) {
        let text = self.name_buffer.clone();
        self.alert(format!("Name: {text}"));
        self.invalidate()
    }
    /// Save the nickname being typed against the family it belongs to, or drop
    /// a now empty one so the family returns to its own name.
    fn commit_name(&mut self) {
        let Some(id) = self.naming.take() else { return };
        let name = self.name_buffer.trim().to_string();
        self.name_buffer.clear();
        let Some(p) = self.sample.procs.iter().find(|p| p.id == id).cloned() else {
            self.alert("That process went away.");
            return;
        };
        let key = Self::family_of(&p);
        if name.is_empty() {
            self.cfg.nicknames.remove(&key);
            self.alert(format!("{} goes by its own name again.", p.display_name()));
        } else {
            if self.cfg.nicknames.len() >= 64 && !self.cfg.nicknames.contains_key(&key) {
                self.alert("Sixty-four names is the most this village keeps.");
                return;
            }
            let mut next = self.cfg.clone();
            next.nicknames.insert(key, name.clone());
            if next.validate().is_err() {
                self.alert("That name cannot be saved.");
                return;
            }
            self.cfg = next;
            self.alert(format!("{} is now {name}.", p.display_name()));
        }
        self.config_confirm = false;
        self.request(Job::Save(Box::new(self.cfg.clone())))
    }
    fn alert(&mut self, text: impl Into<String>) {
        self.village.notice = false;
        self.notice = text.into();
        self.quiet = false;
        self.until = Instant::now() + Duration::from_secs(4)
    }

    /// Say something small in the header instead of a toast over the meadow:
    /// frame pacing notices should not cover the village they are about.
    fn alert_quiet(&mut self, text: impl Into<String>) {
        self.village.notice = false;
        self.notice = text.into();
        self.quiet = true;
        self.until = Instant::now() + Duration::from_secs(4)
    }
    fn request(&mut self, j: Job) {
        if !self.workers.ask(j) {
            self.pending = None;
            self.waited = None;
            self.playing = false;
            self.alert("Archive busy - try again")
        }
    }
    fn historical(&self) -> bool {
        self.replay || self.pending.is_some()
    }
    fn seek(&mut self, n: usize) {
        self.invalidate();
        self.village.treats.clear();
        self.village.toys.clear();
        self.village.motes.clear();
        self.village.gather = None;
        if let Some(&(key, _, _)) = self.history.get(n) {
            self.at = n;
            self.pending = Some(key);
            self.waited = Some(Instant::now());
            self.request(Job::Frame(key))
        }
    }
    /// Append one character to a nickname, counted in bytes so the buffer can never
    /// exceed what `Config::validate` accepts. Control characters are dropped.
    pub(super) fn push_name_into(buffer: &mut String, ch: char) {
        const LIMIT: usize = 16;
        if !ch.is_control() && buffer.len() + ch.len_utf8() <= LIMIT {
            buffer.push(ch)
        }
    }

    /// The key a nickname hangs on: the application family when the process
    /// carries one, otherwise its own name, so a nickname survives restarts and
    /// PID reuse but never follows a different program.
    fn family_of(p: &Proc) -> String {
        p.app
            .as_ref()
            .map(|a| a.key.clone())
            .filter(|key| !key.is_empty())
            .unwrap_or_else(|| format!("name:{}", p.name))
    }
    fn nick(&self, p: &Proc) -> Option<String> {
        self.cfg.nicknames.get(&Self::family_of(p)).cloned()
    }
    fn label_of(&self, p: &Proc) -> String {
        self.nick(p).unwrap_or_else(|| p.display_name().to_string())
    }

    /// Say something in the mascot's voice, choosing a resident the person can
    /// actually see so the line refers to the village in front of them.
    fn note(&mut self, note: Note) {
        let name = self
            .world
            .visible(self.ms(), self.cfg.reduced_motion)
            .iter()
            .find(|a| a.kind != 8)
            .and_then(|a| self.sample.procs.iter().find(|p| p.id == a.id))
            .map_or_else(|| "a resident".to_string(), |p| self.label_of(p));
        let key = self.sample.time ^ self.village.next;
        let line = mascot_line(key, &name, note);
        if matches!(note, Note::Slow) {
            self.alert_quiet(line)
        } else {
            self.alert(line)
        }
    }

    fn open(&mut self, t: Tab) {
        // A destination needs its chrome, so opening one leaves zen first.
        self.zen = false;
        let was = self.tab;
        self.invalidate();
        self.browser = Default::default();
        self.health_details = false;
        self.input.lost = false;
        self.config_confirm = false;
        self.dirty_list = true;
        self.list.rows.clear();
        self.filter = if t == Tab::Tree {
            self.cfg.species_filter
        } else {
            0
        };
        if t == Tab::Tree {
            self.list.sort = self.cfg.sort
        }
        self.advanced = false;
        self.story = None;
        self.selected = None;
        self.return_tab = None;
        if t != Tab::Field {
            self.village.popover = false
        }
        self.tab = t;
        if t == Tab::Field && was != Tab::Field {
            let away = self
                .left_village
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(60));
            if away && !self.resting && !self.historical() {
                self.note(Note::Return);
                self.left_village = None;
            }
        } else if t != Tab::Field && was == Tab::Field {
            self.left_village = Some(Instant::now());
        }
        self.row = 0;
        self.typing = false;
        self.members.clear();
        self.query.clear();
        self.playing = false;
        match t {
            Tab::Departed => self.last_observed(),
            Tab::Overview | Tab::Diagnosis => self.inspect_system(),
            Tab::Summary => {
                self.summary.clear();
                self.request(Job::Summary)
            }
            Tab::Guide | Tab::Help => self.dismiss_guide(),
            Tab::Dex => self.request(Job::Dex),
            Tab::Awards => self.request(Job::Awards),
            Tab::Diary => self.request(Job::Journal),
            Tab::Packs => self.request(Job::Packs),
            Tab::Preferences => self.refresh_capabilities(),
            _ => (),
        }
    }
    fn refresh_capabilities(&mut self) {
        let context = crate::capability::Context {
            live: !self.historical(),
            display: crate::capability::display_backend(),
            recording: self.cfg.history,
            journal: self.journal.len(),
            #[cfg(feature = "audio")]
            audio: self.audio.error(),
            #[cfg(not(feature = "audio"))]
            audio: None,
            notifications: None,
        };
        self.caps = crate::capability::inspect(&self.sample, &context);
    }
    fn ms(&self) -> u64 {
        self.boot.elapsed().as_millis() as u64
    }
    /// With `MOCHIDA_MEM` set, hand the diagnostics line to the next present so
    /// nothing reads procfs inside the paint callback. The counters themselves
    /// are the app's own bounded collections, printed beside its resident size.
    fn mem_probe(&mut self) {
        if std::env::var_os("MOCHIDA_MEM").is_none() {
            return;
        }
        if self
            .mem_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        self.mem_at = Some(Instant::now());
        let rss = std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|t| t.split_whitespace().nth(1)?.parse::<u64>().ok())
            .map_or(0, |pages| pages * 4);
        self.mem_line = Some(format!(
            "mem t={} rss={rss} trail={} sprites={} history={} dex={} journal={} live={} pets={} motes={}",
            self.boot.elapsed().as_secs(),
            self.trail.len(),
            self.sprites.len(),
            self.history.len(),
            self.dex.len(),
            self.journal.len(),
            self.world.residents(),
            self.village.pets.len(),
            self.village.motes.len(),
        ))
    }
    fn apply(&mut self, s: Arc<Sample>, reset: bool) {
        self.mem_probe();
        if self.historical() {
            // History is a recording, so live props and hearts stop here.
            self.village.treats.clear();
            self.village.toys.clear();
            self.village.motes.clear();
            self.village.gather = None;
        }
        if self.browser.frozen.is_none() {
            self.dirty_list = true;
        }
        self.sample_changed();
        if reset || self.sample.boot != s.boot {
            self.browser = Default::default();
            self.dirty_list = true;
            self.invalidate();
            self.list.rows.clear();
            self.input.lost = self.tab == Tab::Tree;
            self.world = World::default();
            self.selected = None;
            self.closed.clear();
            self.members.clear()
        }
        if self.browser.frozen.is_none() && !self.closed.is_empty() {
            let ids: HashSet<_> = s.procs.iter().map(|p| p.id).collect();
            self.closed.retain(|id| ids.contains(id));
        }
        let pack = self
            .packs
            .iter()
            .find(|p| Some(&p.id) == self.active.as_ref());
        self.world.place(&s, self.ms(), |p| {
            if p.kind < 5
                && let Some(a) = pack
                && a.matches(&p.name)
            {
                [2, 1, 0, 3, 6, 4, 5][a.habitat() as usize]
            } else {
                p.kind
            }
        });
        self.sample = s;
        if matches!(self.tab, Tab::Overview | Tab::Diagnosis) {
            self.inspect_system()
        }
        if let Some(id) = self.selected {
            self.branch = world::descendants(&self.sample, id)
        }
        if self.companion && self.pinned.is_none() {
            self.pinned = self.sample.procs.iter().find(|p| p.kind == 7).map(|p| p.id)
        }
    }
    fn live(&mut self) {
        self.frame_key = None;
        self.jump = None;
        self.pending = None;
        self.replay = false;
        self.playing = false;
        self.history.clear();
        self.open(Tab::Field);
        if let Some(s) = self.trail.back() {
            self.apply(s.clone(), true)
        }
        self.sync_audio();
    }
    fn audio_update(&mut self, paused: bool) {
        self.audio_paused = paused;
        self.sync_audio()
    }
    fn sync_audio(&mut self) {
        #[cfg(feature = "audio")]
        if self.sound && !self.audio_paused {
            self.audio.set(
                self.cfg.ambient,
                self.cfg.effects,
                self.cfg.weather && self.trail.back().unwrap_or(&self.sample).weather == "Rain",
            )
        } else {
            self.audio.set(0, 0, false)
        }
    }
    fn poll(&mut self, hidden: bool) -> bool {
        let mut dirty = false;
        self.workers
            .stats
            .period
            .store(self.cfg.period(hidden), Relaxed);
        if let Some(result) = self.workers.take() {
            dirty = true;
            match result {
                Ok(s) => {
                    if self.cfg.auto_power
                        && let Some(value) = s.system.on_battery
                    {
                        self.cfg.low_power = value
                    }
                    self.feed.push(&s);
                    self.stale = false;
                    self.received = Instant::now();
                    let guard = self.slow;
                    if let Some(cpu) = s.procs.iter().find(|p| p.kind == 7).and_then(|p| p.cpu) {
                        self.budget = (self.budget
                            + if cpu > 2. {
                                1
                            } else if cpu < 1. {
                                -1
                            } else {
                                0
                            })
                        .clamp(-6, 6);
                        if self.budget >= 5 {
                            self.slow = true
                        } else if self.budget <= -5 {
                            self.slow = false
                        }
                    }
                    if guard != self.slow && self.slow && self.companion {
                        let quiet = self
                            .noted_slow
                            .is_none_or(|at| at.elapsed() >= Duration::from_secs(300));
                        if quiet {
                            self.noted_slow = Some(Instant::now());
                            self.note(Note::Slow);
                        }
                    }
                    if guard != self.slow
                        && (self.companion || self.detached)
                        && self.cfg.adaptive
                        && !self.cfg.low_power
                    {
                        self.feed.diagnostic(
                            s.time,
                            if self.slow {
                                "A little nap"
                            } else {
                                "Back to the meadow"
                            },
                            if self.slow {
                                "Ambient frames reduced to save CPU."
                            } else {
                                "The CPU guard restored normal animation."
                            },
                        );
                    }
                    if self.trail.back().is_some_and(|last| last.boot != s.boot) {
                        self.pinned = None;
                        self.trail.clear()
                    }
                    // The trail is what the CPU graphs, the resource history and
                    // the "last seen" walk read, so it keeps a full window; the
                    // cap bounds resident bytes rather than the sample count.
                    while self.trail.len() >= (24000 / s.procs.len().max(1)).clamp(2, 24) {
                        self.trail.pop_front();
                    }
                    let weather_changed = self
                        .trail
                        .back()
                        .is_none_or(|prev| prev.weather != s.weather);
                    self.trail.push_back(s.clone());
                    if !self.replay {
                        self.apply(s, false);
                    }
                    if weather_changed && self.sound {
                        self.audio_update(hidden)
                    }
                }
                Err(e) => {
                    self.stale = true;
                    self.alert(e)
                }
            }
        }
        while let Ok(r) = self.workers.replies.try_recv() {
            dirty = true;
            match r {
                Reply::Message(msg) => self.alert(msg),
                Reply::Summary(lines) => self.summary = lines,
                Reply::Welcome => self.welcome = true,
                Reply::Dex(v) => {
                    self.favorite = v
                        .iter()
                        .filter(|e| e.favorite)
                        .map(|e| e.name.clone())
                        .collect();
                    self.dex = v
                }
                Reply::Awards(v) => self.awards = v,
                Reply::Recent(recent) => {
                    let mut feed = Feed::default();
                    for s in &recent {
                        feed.push(s)
                    }
                    for s in &self.trail {
                        if recent
                            .last()
                            .is_none_or(|last| last.boot != s.boot || last.time < s.time)
                        {
                            feed.push(s)
                        }
                    }
                    self.feed = feed;
                }
                Reply::Trail(id, key, v) => {
                    if self.selected == Some(id) && self.frame_key == Some(key) {
                        self.past_cpu = v
                    }
                }
                Reply::Journal(v) => self.journal = v,
                Reply::Packs(p, a) => {
                    self.packs = p;
                    if a != self.active {
                        self.active = a;
                        self.apply(self.sample.clone(), false);
                    }
                }
                Reply::Frame(k, s) => {
                    if self.pending == Some(k) {
                        self.pending = None;
                        self.waited = None;
                        if let Some(Destination::Story(story)) = &self.jump
                            && !story.boot.is_empty()
                            && s.boot != story.boot
                        {
                            self.jump = None;
                            self.alert("This timestamp belongs to another boot.");
                            continue;
                        }
                        self.frame_key = Some(k);
                        if s.has_gap() || s.clock_break {
                            self.playing = false;
                        }
                        self.apply(s, true);
                        self.replay = true;
                        if let Some(Destination::Story(story)) = self.jump.take() {
                            if self.sample.boot == story.boot
                                && let Some(id) = story.id
                                && self.sample.procs.iter().any(|p| p.id == id)
                            {
                                self.select(id);
                            } else if story.id.is_some() {
                                self.alert("This resident was absent from the recorded scene.")
                            }
                        }
                        if self.playing {
                            self.schedule()
                        }
                    }
                }
                Reply::Timeline(t) => {
                    if self.pending == Some(-1) {
                        self.pending = None;
                        self.waited = None;
                        if t.is_empty() {
                            self.jump = None;
                            self.alert("No recorded frames yet")
                        } else {
                            self.history = t;
                            let dest = match &self.jump {
                                None => Some(self.history.len().saturating_sub(10)),
                                Some(Destination::Key(k)) => {
                                    self.history.iter().position(|v| v.0 == *k)
                                }
                                Some(Destination::Story(story)) => {
                                    let mut matches = self
                                        .history
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, v)| v.1 == story.time);
                                    matches
                                        .next()
                                        .map(|(i, _)| i)
                                        .filter(|_| matches.next().is_none())
                                }
                            };
                            if let Some(n) = dest {
                                self.seek(n)
                            } else {
                                self.jump = None;
                                self.alert("No unique checkpoint for this event.")
                            }
                        }
                    }
                }
                Reply::Error(e) => {
                    self.jump = None;
                    self.playing = false;
                    self.pending = None;
                    self.alert(e)
                }
            }
        }
        if self.playing && self.pending.is_none() && self.next <= Instant::now() {
            if self.at + 1 >= self.history.len() {
                self.playing = false
            } else {
                self.seek(self.at + 1)
            }
            dirty = true
        }
        if !self.stale
            && (self.workers.failed()
                || self.received.elapsed().as_secs() > self.cfg.period(hidden) * 2 + 2)
        {
            self.stale = true;
            dirty = true
        }
        if let Some((x, y)) = self.focus.take() {
            let dx = x - self.center.0;
            let dy = y - self.center.1;
            if self.cfg.reduced_motion || dx.abs() + dy.abs() < 6 {
                self.center = (x, y)
            } else {
                self.center.0 += dx / 3;
                self.center.1 += dy / 3;
                self.focus = Some((x, y))
            }
            dirty = true
        }
        dirty
    }
    fn rows(&mut self) -> &[crate::residents::Row] {
        if self.dirty_list || self.query != self.list_query {
            self.list.cursor = self.row;
            if self.list_query != self.query {
                self.input.lost = false;
                self.list.rows.clear();
                self.list_query.clone_from(&self.query)
            }
            let previous = self.list.rows.get(self.row).map(|r| (r.id, r.key.clone()));
            self.list.refresh(
                self.browser.frozen.as_deref().unwrap_or(&self.sample),
                &self.query,
                &self.members,
                self.filter,
                &self.closed,
            );
            self.row = self.list.cursor;
            if let Some((id, key)) = previous
                && !self
                    .list
                    .rows
                    .get(self.row)
                    .is_some_and(|r| r.id == id && r.key == key)
            {
                self.input.lost = true;
            }
            self.dirty_list = false;
        }
        &self.list.rows
    }
    fn select(&mut self, id: Id) {
        if self.village.tool == Tool::Pet && self.tab == Tab::Field && self.pending.is_none() {
            return self.pet(id);
        }
        if self.pending.is_some() || !self.sample.procs.iter().any(|p| p.id == id && !p.stale) {
            return self.alert("This resident is no longer observed.");
        }
        self.invalidate();
        self.browser = Default::default();
        self.advanced = false;
        self.past_cpu.clear();
        if self.replay
            && let Some(key) = self.frame_key
        {
            self.request(Job::Trail(id, self.sample.boot.clone(), key));
        }
        self.branch = world::descendants(&self.sample, id);
        self.playing = false;
        self.return_tab = (self.tab == Tab::Tree).then_some(Tab::Tree);
        self.selected = Some(id);
        self.typing = false;
        self.tab = Tab::Field;
        if let Some((x, y)) = self.world.position(id) {
            self.focus = Some((x + 130 / self.zoom, y))
        }
    }
    fn discoveries(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.dex
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (q.is_empty() || e.name.to_lowercase().contains(&q)).then_some(i))
            .collect()
    }
    fn care(&mut self, tool: Tool) {
        if self.historical() {
            return self.alert("Cosmetic care is paused in replay.");
        }
        self.invalidate();
        self.village.tool = tool;
        if tool == Tool::Inspect {
            return;
        }
        self.typing = false;
        self.care_notice(tool.hint());
    }

    fn care_notice(&mut self, text: impl Into<String>) {
        self.alert(text);
        self.village.notice = true;
    }

    /// The pointer in landscape coordinates, with no memory of earlier aims.
    fn pointer_landscape(&self) -> Option<(i32, i32)> {
        let (cx, cy) = self.cursor;
        if cx <= 0 || cy <= 24 {
            return None;
        }
        let (ox, oy, z, mx, my) = self.view;
        if z <= 0 {
            return None;
        }
        Some(((cx - mx) / z + ox, (cy - my) / z + oy))
    }

    /// Where care lands: the point under the pointer while it is over the
    /// meadow, otherwise the last meadow point the pointer was over.
    /// True while the pointer rests on a control drawn over the village, such
    /// as the care popover or the navigation bar.
    fn over_ui(&self) -> bool {
        if self.cursor.1 >= self.chrome_from {
            return true;
        }
        self.hits.iter().any(|h| {
            h.contains(self.cursor)
                && matches!(
                    h.action,
                    Action::Care(_)
                        | Action::Idle
                        | Action::Open(_)
                        | Action::Key(_)
                        | Action::Save
                        | Action::Watch(_)
                        | Action::WatchPressure
                        | Action::Metric(_)
                )
        })
    }
    fn world_cursor(&self) -> Option<(i32, i32)> {
        // The care popover sits over the meadow, so the point under its buttons
        // is not where the caretaker was looking: fall back to the last open
        // meadow aim rather than dropping a treat behind the panel.
        let over_ui = self.over_ui();
        self.pointer_landscape()
            .filter(|_| !over_ui)
            .filter(|at| meadow(*at))
            .or(self.village.aim)
    }

    fn pet(&mut self, id: Id) {
        if self.historical() {
            return self.alert("Cosmetic care is paused in replay.");
        }
        if !self.sample.procs.iter().any(|p| p.id == id && !p.stale) {
            return self.alert("This resident is no longer observed.");
        }
        let now = Instant::now();
        let key = crate::behaviour::key(id);
        if self
            .village
            .pets
            .get(&key)
            .is_some_and(|last| now.duration_since(*last) < Duration::from_millis(1_200))
        {
            return;
        }
        if self.village.pets.len() > 64 {
            self.village
                .pets
                .retain(|_, at| now.duration_since(*at) < Duration::from_secs(8));
        }
        let ms = self.ms();
        let Some(anchor) = self.world.pet(id, ms) else {
            return self.alert("That resident is busy or out of reach.");
        };
        self.village.pets.insert(key, now);
        self.care_hearts(anchor, ms, key);
        self.invalidate();
        #[cfg(feature = "audio")]
        self.audio.cue(0);
        let name = self
            .sample
            .procs
            .iter()
            .find(|p| p.id == id)
            .map_or("friend".to_string(), |p| self.label_of(p));
        self.care_notice(mascot_line(key, &name, Note::Friend));
    }

    fn care_hearts(&mut self, anchor: (Id, u64), ms: u64, seed: u64) {
        for n in 0..2u64 {
            crate::behaviour::push_mote(
                &mut self.village.motes,
                crate::behaviour::Mote {
                    anchor,
                    x: n as i32 * 15 - 7,
                    y: 0,
                    born: ms + n * 210,
                    seed: seed ^ n,
                },
                ms,
            );
        }
    }

    fn invite_care(&mut self, kind: world::CareKind, token: u64, at: (i32, i32), ms: u64) -> usize {
        if self.cfg.reduced_motion {
            return 0;
        }
        self.world.invite(kind, token, at, ms, |id| {
            self.sample.procs.iter().any(|p| p.id == id && !p.stale)
        })
    }

    /// Consume contact results outside paint. An unrelated sprite passing
    /// through the prop cannot eat it or move it.
    fn update_care(&mut self, ms: u64) {
        use world::CareKind::{Ball, Treat};
        let mut eaten = None;
        self.village.treats.retain(|prop| {
            if let Some((id, body, _)) = self.world.care_contact(Treat, prop.id) {
                eaten = Some(((id, body), prop.id));
                false
            } else {
                ms < prop.until && (!prop.claimed || self.world.care_pending(Treat, prop.id))
            }
        });
        if let Some((anchor, seed)) = eaten {
            self.care_hearts(anchor, ms, seed);
            self.care_notice("A resident ate the treat.");
        }
        let mut played = None;
        self.village.toys.retain_mut(|toy| {
            if let Some((id, body, from)) = self.world.care_contact(Ball, toy.id) {
                let start = (toy.x, toy.y);
                let direction = if from.0 <= toy.x { 1 } else { -1 };
                toy.roll = [direction * 30, -direction * 25, direction * 15]
                    .into_iter()
                    .find(|dx| {
                        crate::terrain::reachable(start, (toy.x + dx, toy.y))
                            && (0..crate::terrain::W).contains(&(toy.x + dx))
                    })
                    .unwrap_or(0);
                toy.x += toy.roll;
                toy.born = ms;
                toy.claimed = false;
                played = Some(((id, body), toy.id));
            }
            ms < toy.until && (!toy.claimed || self.world.care_pending(Ball, toy.id))
        });
        if let Some((anchor, seed)) = played {
            self.care_hearts(anchor, ms, seed);
            self.care_notice("A resident played with the ball.");
        }
    }

    fn drop_treat(&mut self) {
        if self.historical() {
            return self.alert("Cosmetic care is paused in replay.");
        }
        let Some((x, y)) = self.world_cursor() else {
            return self.alert("Point at the meadow first.");
        };
        let ms = self.ms();
        crate::behaviour::expire(&mut self.village.treats, ms);
        if self.village.treats.len() >= crate::behaviour::MAX_TREATS {
            return self.alert("That is enough food for now.");
        }
        let id = self.village.next;
        self.village.next += 1;
        let claimed = self.invite_care(world::CareKind::Treat, id, (x, y), ms) > 0;
        self.village.treats.push(crate::behaviour::Prop {
            id,
            x,
            y,
            born: ms,
            until: ms + crate::behaviour::TREAT_MS,
            claimed,
            roll: 0,
        });
        self.invalidate();
        #[cfg(feature = "audio")]
        self.audio.cue(1);
        self.care_notice("Placed a treat.");
    }

    fn place_toy(&mut self) {
        if self.historical() {
            return self.alert("Cosmetic care is paused in replay.");
        }
        let Some((x, y)) = self.world_cursor() else {
            return self.alert("Point at the meadow first.");
        };
        let ms = self.ms();
        crate::behaviour::expire(&mut self.village.toys, ms);
        let at = (x, y);
        let old = self.village.toys.pop();
        if let Some(toy) = old {
            self.world.cancel_care(world::CareKind::Ball, toy.id, ms);
        }
        let id = old.map_or_else(
            || {
                let id = self.village.next;
                self.village.next += 1;
                id
            },
            |toy| toy.id,
        );
        let claimed = self.invite_care(world::CareKind::Ball, id, at, ms) > 0;
        self.village.toys.push(crate::behaviour::Prop {
            id,
            x,
            y,
            born: ms,
            until: ms + crate::behaviour::TOY_MS,
            claimed,
            roll: 0,
        });
        let moved = old.is_some();
        self.invalidate();
        #[cfg(feature = "audio")]
        self.audio.cue(2);
        self.care_notice(if moved {
            "Moved the ball."
        } else {
            "Put down the ball."
        });
    }

    fn ring_bell(&mut self) {
        if self.historical() {
            return self.alert("The bell is quiet in replay.");
        }
        let ms = self.ms();
        if self
            .village
            .gather
            .as_ref()
            .is_some_and(|(at, _, _)| at.elapsed() < Duration::from_secs(8))
        {
            return self.alert("The bell is still echoing.");
        }
        let Some(at) = self.world_cursor() else {
            return self.alert("Point at the meadow first.");
        };
        let count = self.invite_care(world::CareKind::Bell, 0, at, ms);
        self.village.gather = Some((Instant::now(), at, count));
        self.invalidate();
        #[cfg(feature = "audio")]
        self.audio.cue(3);
        self.care_notice(if count == 0 {
            "You rang the bell."
        } else {
            "You rang the bell. A few residents wander over."
        });
    }

    fn escape(&mut self) {
        self.invalidate();
        if self.zen {
            self.zen = false;
            self.alert("Interface restored.");
            return;
        }
        if self.village.popover {
            self.village.popover = false;
            self.village.tool = Tool::Inspect;
            return;
        }
        if self.browser.menu.take().is_some() {
            return;
        }

        if self.companion {
            self.companion = false;
        } else if self.advanced {
            self.advanced = false
        } else if self.story.is_some() {
            self.story = None
        } else if self.typing {
            self.typing = false
        } else if self.selected.take().is_some() {
            let back = self.return_tab.take().unwrap_or(Tab::Field);
            self.open(back)
        } else if self.tab != Tab::Field {
            self.open(Tab::Field)
        } else if self.village.tool != Tool::Inspect {
            self.village.tool = Tool::Inspect;
        } else if self.historical() {
            self.live()
        } else {
            self.dismiss_guide()
        }
    }
    fn action(&mut self, a: Action) {
        match a {
            Action::Dismiss => self.dismiss_guide(),
            Action::Menu(k) => self.menu_key(k),
            Action::Bound(..) => self.bound(a),
            Action::Care(0) => {
                let tool = if self.village.tool == Tool::Pet {
                    Tool::Inspect
                } else {
                    Tool::Pet
                };
                self.care(tool);
                self.open(Tab::Field);
            }
            Action::Care(1) => {
                self.village.popover = false;
                self.village.tool = Tool::Inspect;
                self.open(Tab::Field);
                self.drop_treat()
            }
            Action::Care(2) => {
                self.village.popover = false;
                self.village.tool = Tool::Inspect;
                self.open(Tab::Field);
                self.place_toy()
            }
            Action::Care(3) => {
                self.village.popover = false;
                self.village.tool = Tool::Inspect;
                self.open(Tab::Field);
                self.ring_bell()
            }
            Action::Care(_) | Action::Idle | Action::Row(_) => (),
            Action::Mode(m) => self.mode(m),
            Action::Column(sort) => {
                self.invalidate();
                self.cfg.sort = sort;
                self.list.sort = sort;
                self.dirty_list = true;
                self.typing = false
            }
            Action::Metric(r) => {
                self.resource = r;
                self.open(Tab::Overview)
            }
            Action::Save => self.save_preferences(),
            Action::Preference(i) => self.preference(i),
            Action::Watch(app) => self.toggle_watch(app),
            Action::WatchPressure => self.pressure_watch(),
            Action::Key(k) => self.key(k),
            Action::Open(t) => self.open(t),
            Action::Filter(c) => {
                self.invalidate();
                self.category = c;
                self.row = 0;
                self.story = None
            }
            Action::Select(id) => self.select(id),
            Action::Group(id) => {
                if self.input.group_changed {
                    return self.alert("Group changed. Choose it again.");
                }
                let actors = self.world.visible(self.ms(), self.cfg.reduced_motion);
                if let Some(actor) = actors.iter().find(|a| a.id == id && a.count > 1) {
                    self.open(Tab::Tree);
                    self.members = actor.members.clone();
                    self.filter = 0;
                    self.list.mode = Mode::Processes;
                    self.list.sort = Sort::Tree;
                }
            }
            Action::Close => {
                self.typing = false;
                self.advanced = false;
                self.escape()
            }
            Action::Landmark(k) => {
                self.open(Tab::Tree);
                self.list.mode = Mode::Processes;
                self.list.sort = Sort::Tree;
                self.filter = k + 1;
                self.closed.clear();
            }
            Action::Focus => self.typing = true,
            Action::Seek(i) => {
                self.playing = false;
                self.seek(i)
            }
        }
    }
    fn key(&mut self, k: char) {
        if self.companion && !matches!(k, 'c' | 'k') {
            return;
        }
        if self.browser.menu.is_some() {
            self.menu_key(k);
            return;
        }
        match k {
            ' ' if self.tab == Tab::Tree && !self.historical() => self.freeze(),
            'o' if self.tab == Tab::Tree => self.context(false),
            'n' if self.selected.is_some() && self.naming.is_none() => {
                self.naming = self.selected;
                self.name_buffer.clear();
                self.alert("Name this family. Enter saves, Esc cancels.")
            }
            'o' if self.tab == Tab::Field => {
                self.village.popover = !self.village.popover;
                if !self.village.popover {
                    self.village.tool = Tool::Inspect;
                }
                self.zen = false;
                self.invalidate()
            }
            '1'..='4' if self.tab == Tab::Field && self.village.popover => {
                let slot = k as u8 - b'1';
                self.action(Action::Care(slot))
            }
            'j' if self.tab == Tab::Tree && !self.historical() => self.open(Tab::Departed),
            'i' if self.tab == Tab::Diagnosis => {
                self.health_details = !self.health_details;
                self.invalidate();
                self.row = 0
            }
            'd' if self.tab == Tab::Tree => self.cfg.dense = !self.cfg.dense,
            'a' if self.tab == Tab::Tree => self.action(Action::Column(Sort::Cpu)),
            'm' if self.tab == Tab::Tree => self.action(Action::Column(Sort::Rss)),
            'k' if !self.historical() => {
                self.pinned = self.selected.or(self.pinned);
                self.detached = !self.detached
            }
            '.' => {
                self.zen = !self.zen;
                if self.zen {
                    self.village.popover = false;
                    self.selected = None;
                }
                self.alert(if self.zen {
                    "Zen mode. . or Esc brings the interface back."
                } else {
                    "Interface restored."
                })
            }
            'z' => self.open(Tab::Diagnosis),
            'e' => self.open(Tab::Overview),
            '9' => self.open(Tab::Watches),
            '8' => self.open(Tab::Preferences),
            '!' => self.open(Tab::Summary),
            '0' if self.tab == Tab::Preferences => self.save_preferences(),
            'b' if self.tab == Tab::Tree => self.mode(match self.list.mode {
                Mode::Apps => Mode::Processes,
                Mode::Processes => Mode::Services,
                Mode::Services => Mode::Apps,
            }),
            'v' if !self.historical() && (self.tab == Tab::Tree || self.selected.is_some()) => {
                self.toggle_watch(false)
            }
            'y' if self.tab == Tab::Tree || self.selected.is_some() => self.toggle_watch(true),
            '?' => self.open(Tab::Help),
            'i' if self.selected.is_some() => self.advanced = !self.advanced,
            'g' if self.selected.is_some() => {
                if let Some(p) = self
                    .sample
                    .procs
                    .iter()
                    .find(|p| Some(p.id) == self.selected)
                {
                    let id = p.id;
                    let parent = world::parent(&self.sample, p);
                    self.open(Tab::Tree);
                    self.members = std::mem::take(&mut self.branch);
                    self.members.push(id);
                    self.members.extend(parent);
                    self.list.mode = Mode::Processes;
                    self.list.sort = Sort::Tree;
                    self.filter = 0;
                    self.closed.clear();
                }
            }
            'o' if self.tab == Tab::Feed => self.follow_story(),
            'u' => self.open(Tab::Diary),
            'y' => self.open(Tab::Awards),
            'd' if self.selected.is_some() && !self.branch.is_empty() => {
                self.open(Tab::Tree);
                self.list.mode = Mode::Processes;
                self.filter = 0;
                self.members = std::mem::take(&mut self.branch);
                self.typing = true;
            }
            '1' => self.open(Tab::Field),
            '2' => self.open(Tab::Tree),
            '3' => self.open(Tab::Dex),
            '4' => self.open(Tab::Feed),
            '5' => self.open(Tab::Packs),
            '6' => self.open(Tab::Options),
            '7' => self.open(Tab::Events),
            '/' => {
                self.invalidate();
                self.input.lost = false;
                if self.tab != Tab::Dex && self.tab != Tab::Tree {
                    self.mode(Mode::Processes)
                }
                self.query.clear();
                self.row = 0;
                self.filter = 0;
                self.dirty_list = true;
                self.typing = true
            }
            't' if self.tab == Tab::Tree => {
                self.action(Action::Column(explorer::next_sort(self.list.sort)))
            }
            'f' if self.tab == Tab::Feed => {
                self.invalidate();
                self.category = (self.category + 1) % 6;
                self.row = 0;
                self.story = None;
            }
            'f' if self.tab == Tab::Tree => {
                self.invalidate();
                self.input.lost = false;
                self.list.rows.clear();
                self.filter = (self.filter + 1) % 9;
                self.cfg.species_filter = self.filter;
                self.dirty_list = true;
                self.row = 0
            }
            'x' if self.tab == Tab::Tree => self.fold(),
            'r' => {
                if self.historical() {
                    self.live()
                } else {
                    self.rewind(None)
                }
            }
            ' ' if self.replay && !self.history.is_empty() => {
                self.playing = !self.playing;
                if self.playing {
                    self.schedule()
                }
            }
            'v' => {
                self.speed = if self.speed == 4 { 1 } else { self.speed * 2 };
                if self.playing {
                    self.schedule()
                }
            }
            '[' | ']' if self.replay && self.at < self.history.len() => {
                let n = if k == '[' {
                    (0..self.at).rev().find(|&i| self.history[i].2)
                } else {
                    (self.at + 1..self.history.len()).find(|&i| self.history[i].2)
                };
                if let Some(n) = n {
                    self.seek(n)
                } else {
                    self.alert("No more marked events")
                }
            }
            'p' if self.cfg.history => {
                if self.workers.stats.paused.swap(true, Relaxed) {
                    self.request(Job::Resume)
                }
            }
            'l' => {
                self.cfg.session.power = None;
                self.cfg.auto_power = false;
                self.cfg.low_power = !self.cfg.low_power
            }
            'm' => {
                self.cfg.session.motion = None;
                self.cfg.reduced_motion = !self.cfg.reduced_motion
            }
            'n' => {
                self.cfg.night = !self.cfg.night;
                self.land_weather = None;
                let old = std::mem::replace(&mut self.land, art::landscape(self.cfg.night));
                self.previous_land =
                    (!self.cfg.reduced_motion && !self.cfg.low_power && !self.replay)
                        .then(|| (old, Instant::now()))
            }
            'w' => {
                self.cfg.weather = !self.cfg.weather;
                self.sync_audio();
            }
            'a' => self.cfg.adaptive = !self.cfg.adaptive,
            's' => {
                if !self.silent {
                    self.sound = !self.sound;
                    self.sync_audio();
                    if self.sound {
                        self.alert("Sound on. Use Preferences to adjust the levels.");
                    }
                } else if cfg!(feature = "audio") {
                    self.alert("Sound disabled for this run")
                } else {
                    self.note(Note::Missing)
                }
            }
            'c' if !self.historical() => {
                self.invalidate();
                self.typing = false;
                self.input.compact = None;
                self.pinned = self
                    .selected
                    .or(self.pinned)
                    .or_else(|| self.sample.procs.iter().find(|p| p.kind == 7).map(|p| p.id));
                self.companion = !self.companion
            }
            'b' | 'j' => {
                if let Some(p) = self
                    .sample
                    .procs
                    .iter()
                    .find(|p| Some(p.id) == self.selected)
                {
                    let id = if k == 'b' {
                        world::parent(&self.sample, p)
                    } else {
                        self.sample
                            .procs
                            .iter()
                            .find(|q| {
                                q.parent == p.id.pid && world::parent(&self.sample, q) == Some(p.id)
                            })
                            .map(|q| q.id)
                    };
                    if let Some(id) = id {
                        self.select(id)
                    } else {
                        self.alert("No observed relative")
                    }
                }
            }
            '+' | '=' => self.zoom = 2,
            '-' => self.zoom = 1,
            '0' => {
                self.center = (480, 270);
                self.zoom = 1;
                self.focus = None
            }
            _ => (),
        }
    }
    fn schedule(&mut self) {
        if let Some(next) = self.history.get(self.at + 1) {
            if let Some(wait) = replay::delay(self.sample.time, next.1, self.speed) {
                self.next = Instant::now() + wait;
            } else {
                self.playing = false;
                self.alert("Time discontinuity. Step right to continue.");
            }
        } else {
            self.playing = false;
            self.alert("Latest recorded moment")
        }
    }
}
