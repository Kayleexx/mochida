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
use softbuffer::{Context, Surface};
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
mod journal;
mod nav;
mod profile;
mod replay;
#[cfg(test)]
mod tests;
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

    fn deadline(self, last: Instant, ambient: Option<u32>) -> Option<Instant> {
        let rate = match self {
            Self::Input => 30,
            Self::Idle => ambient?,
            Self::Pending | Self::ZeroSize => return None,
        };
        Some(last + Duration::from_micros(1_000_000 / u64::from(rate)))
    }
}

#[test]
fn input_bypasses_ambient_guard_without_a_followup_frame() {
    let last = Instant::now();
    let mut redraw = Redraw::default();
    assert_eq!(redraw.deadline(last, None), None);
    assert_eq!(
        redraw.deadline(last, Some(4)),
        Some(last + Duration::from_millis(250))
    );
    redraw.input();
    redraw.input();
    let input = Some(last + Duration::from_micros(33_333));
    assert_eq!(redraw.deadline(last, Some(4)), input);
    assert_eq!(redraw.deadline(last, None), input);
}

#[test]
fn waiting_for_present_or_resize_never_arms_a_frame_timer() {
    for mut redraw in [Redraw::Pending, Redraw::ZeroSize] {
        redraw.input();
        assert_eq!(redraw.deadline(Instant::now(), Some(30)), None);
    }
}

struct App {
    ui: Stage,
    window: Option<Arc<Window>>,
    surface: Option<Screen>,
    canvas: Canvas,
    scale: u32,
    next: Instant,
    last: Instant,
    stamp: Instant,
    frames: u32,
    timings: Option<Vec<u64>>,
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
    fn hidden(&self) -> bool {
        self.hidden || self.redraw == Redraw::ZeroSize
    }

    fn visibility_changed(&mut self) {
        self.next = Instant::now();
        self.ui.audio_update(self.hidden() || self.ui.resting);
        self.drag = None;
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
            self.canvas = Canvas::new(cw, ch)
        }
        if self.ui.resting {
            self.canvas.data.fill(MOSS);
            self.canvas.text(8, 9, "Resting / H to wake", MILK);
        } else {
            self.ui.draw(&mut self.canvas);
        }
        surface.resize(w, h)?;
        let mut buf = surface.buffer_mut()?;
        self.canvas
            .expand(&mut buf, size.width as usize, self.scale as usize);
        window.pre_present_notify();
        buf.present()?;
        self.dirty = false;
        if self.frames == 0
            && self.stamp == self.ui.boot
            && std::env::var_os("MOCHIDA_TIMING").is_some()
        {
            eprintln!("first present {} us", self.ui.boot.elapsed().as_micros())
        }
        self.ui.draw_us = start.elapsed().as_micros() as u64;
        if let Some(times) = &mut self.timings {
            times.push(self.ui.draw_us);
            if times.len() >= 100 {
                times.sort_unstable();
                eprintln!(
                    "100 frames: p50 {} us p95 {} us, {:.1} fps, queue {} dropped {}",
                    times[50],
                    times[95],
                    self.ui.fps,
                    self.ui.workers.stats.queued.load(Relaxed),
                    self.ui.workers.stats.lost.load(Relaxed)
                );
                times.clear();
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
            w.set_window_level(if self.ui.cfg.floating && self.compact {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        }
    }
    fn navigate(&mut self, x: i32, y: i32) {
        let u = &mut self.ui;
        if u.tab != Tab::Field {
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
            Key::Named(NamedKey::Escape) => self.ui.escape(),
            Key::Named(NamedKey::Enter) => {
                self.ui.typing = false;
                self.ui.activate()
            }
            Key::Named(NamedKey::Backspace) if self.ui.typing => {
                self.ui.query.pop();
                self.ui.row = 0
            }
            Key::Named(NamedKey::ArrowDown) => self.navigate(0, 1),
            Key::Named(NamedKey::ArrowUp) => self.navigate(0, -1),
            Key::Named(NamedKey::ArrowLeft) => self.navigate(-1, 0),
            Key::Named(NamedKey::ArrowRight) => self.navigate(1, 0),
            Key::Named(NamedKey::Space) => {
                if self.ui.typing {
                    if self.ui.query.len() < 48 {
                        self.ui.query.push(' ')
                    }
                } else {
                    self.ui.key(' ')
                }
            }
            Key::Character(c) if self.ui.typing => {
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
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let rgba = art::sprite(7, 0, 0, false)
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
            .with_inner_size(PhysicalSize::new(1280, 720))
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
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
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
                    && !self.ui.typing
                    && event.logical_key == Key::Character("h".into()) =>
            {
                self.ui.resting = !self.ui.resting;
                self.ui.playing = false;
                self.visibility_changed();
            }
            _ if self.ui.resting => return,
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
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    self.drag = Some((self.ui.cursor, self.ui.center));
                    self.moved = false;
                    return;
                } else if self.drag.take().is_some() && !self.moved {
                    if self.compact {
                        self.ui.companion = false;
                        if let Some(id) = self.ui.pinned {
                            self.ui.select(id)
                        }
                    } else if let Some(hit) = self
                        .ui
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.contains(self.ui.cursor))
                    {
                        self.ui.action(hit.action)
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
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
        self.redraw.input();
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next {
            let changed = self.ui.poll(self.hidden() || self.ui.resting);
            self.dirty |= changed && !self.ui.resting;
            self.next = now
                + Duration::from_millis(if self.hidden() || self.ui.resting {
                    500
                } else if self.ui.focus.is_some() {
                    30
                } else {
                    120
                });
        }
        let mut wake = self.next;
        if !self.hidden()
            && let Some(w) = &self.window
            && let Some(deadline) = self.redraw.deadline(self.last, self.ambient_rate())
        {
            if now >= deadline {
                self.redraw = Redraw::Pending;
                w.request_redraw();
            } else {
                wake = wake.min(deadline);
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(wake))
    }
}

impl App {
    fn ambient_rate(&self) -> Option<u32> {
        let u = &self.ui;
        let active = !u.resting
            && (self.compact || u.tab == Tab::Field)
            && !u.cfg.reduced_motion
            && !u.replay;
        if self.redraw != Redraw::Idle || !(active || self.dirty) {
            return None;
        }
        Some(if self.compact {
            u.cfg.companion_fps
        } else if u.cfg.low_power {
            u.cfg.fps.min(6)
        } else if u.cfg.adaptive && u.slow {
            u.cfg.fps.min(4)
        } else if u
            .sample
            .procs
            .iter()
            .any(|p| p.cpu.unwrap_or_default() > 20.)
        {
            u.cfg.fps
        } else {
            u.cfg.fps.min(7)
        })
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
    Ok(Stage {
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
        branch: Vec::new(),
        members: vec![],
        closed: HashSet::new(),
        tab: Tab::Field,
        query: String::new(),
        typing: false,
        row: 0,
        sort: 0,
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
        dex: vec![],
        journal: vec![],
        packs: vec![],
        active: None,
        trail: VecDeque::new(),
        companion,
        resting: false,
        pinned: None,
        boot,
        visible: 0,
        workers,
        land: art::landscape(cfg.night),
        cfg,
        hits: vec![],
        cursor: (-1, -1),
        notice: String::new(),
        until: boot,
        stale: false,
        received: boot,
        fps: 0.,
        draw_us: 0,
        slow: false,
        budget: 0,
        #[cfg(feature = "audio")]
        audio: Default::default(),
        sound: false,
        silent: silent || !cfg!(feature = "audio"),
    })
}
pub fn run(cfg: Config, data: PathBuf, companion: bool, silent: bool) -> Result<()> {
    let ui = initial_stage(cfg, data, companion, silent)?;
    let boot = ui.boot;
    let el = EventLoop::new()?;
    let mut app = App {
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
        hidden: false,
        dirty: true,
        redraw: Redraw::default(),
        restore_size: PhysicalSize::new(1280, 720),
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
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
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
#[derive(Clone, Copy)]
enum Action {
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
struct Stage {
    world: World,
    sample: Arc<Sample>,
    selected: Option<Id>,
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
    branch: Vec<Id>,
    members: Vec<Id>,
    closed: HashSet<Id>,
    tab: Tab,
    query: String,
    typing: bool,
    row: usize,
    sort: u8,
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
    hits: Vec<Hit>,
    cursor: (i32, i32),
    notice: String,
    until: Instant,
    stale: bool,
    received: Instant,
    fps: f32,
    draw_us: u64,
    slow: bool,
    budget: i8,
    #[cfg(feature = "audio")]
    audio: crate::audio::Audio,
    sound: bool,
    silent: bool,
}
impl Stage {
    fn alert(&mut self, text: impl Into<String>) {
        self.notice = text.into();
        self.until = Instant::now() + Duration::from_secs(4)
    }
    fn request(&mut self, j: Job) {
        if !self.workers.ask(j) {
            self.pending = None;
            self.playing = false;
            self.alert("Archive busy - try again")
        }
    }
    fn historical(&self) -> bool {
        self.replay || self.pending.is_some()
    }
    fn seek(&mut self, n: usize) {
        if let Some(&(key, _, _)) = self.history.get(n) {
            self.at = n;
            self.pending = Some(key);
            self.request(Job::Frame(key))
        }
    }
    fn open(&mut self, t: Tab) {
        self.advanced = false;
        self.story = None;
        self.selected = None;
        self.tab = t;
        self.row = 0;
        self.typing = false;
        self.members.clear();
        self.query.clear();
        self.playing = false;
        match t {
            Tab::Dex => self.request(Job::Dex),
            Tab::Awards => self.request(Job::Awards),
            Tab::Diary => self.request(Job::Journal),
            Tab::Packs => self.request(Job::Packs),
            _ => (),
        }
    }
    fn ms(&self) -> u64 {
        self.boot.elapsed().as_millis() as u64
    }
    fn apply(&mut self, s: Arc<Sample>, reset: bool) {
        if reset || self.sample.boot != s.boot {
            self.world = World::default();
            self.selected = None;
            self.closed.clear();
            self.members.clear()
        }
        if !self.closed.is_empty() {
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
    }
    fn audio_update(&mut self, hidden: bool) {
        #[cfg(feature = "audio")]
        if self.sound && !hidden {
            self.audio.set(
                self.cfg.ambient,
                self.cfg.effects,
                self.sample.weather == "Rain",
            )
        } else {
            self.audio.set(0, 0, false)
        }
        #[cfg(not(feature = "audio"))]
        let _ = hidden;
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
                    if guard != self.slow && self.cfg.adaptive && !self.cfg.low_power {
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
                        self.trail.clear()
                    }
                    while self.trail.len() >= (24000 / s.procs.len().max(1)).clamp(2, 24) {
                        self.trail.pop_front();
                    }
                    self.trail.push_back(s.clone());
                    if !self.replay {
                        let weather_changed = self.sample.weather != s.weather;
                        self.apply(s, false);
                        if weather_changed && self.sound {
                            self.audio_update(hidden)
                        }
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
                        self.world = World::default();
                        self.apply(self.sample.clone(), false);
                    }
                }
                Reply::Frame(k, s) => {
                    if self.pending == Some(k) {
                        self.pending = None;
                        if let Some(Destination::Story(story)) = &self.jump
                            && !story.boot.is_empty()
                            && s.boot != story.boot
                        {
                            self.jump = None;
                            self.alert("This timestamp belongs to another boot.");
                            continue;
                        }
                        self.frame_key = Some(k);
                        if s.has_gap() {
                            self.playing = false;
                        }
                        self.apply(Arc::new(s), true);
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
        if !self.notice.is_empty() && Instant::now() > self.until {
            self.notice.clear();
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
    fn rows(&self) -> Vec<usize> {
        let s = &self.sample;
        let mut rows: Vec<usize> =
            if self.sort == 0 && self.query.is_empty() && self.members.is_empty() {
                world::tree(s, &self.closed)
                    .into_iter()
                    .map(|p| p.0)
                    .collect()
            } else {
                (0..s.procs.len()).collect()
            };
        let group: HashSet<Id> = self.members.iter().copied().collect();
        let q = self.query.to_lowercase();
        rows.retain(|i| {
            let p = &s.procs[*i];
            (group.is_empty() || group.contains(&p.id))
                && (self.filter == 0 || self.filter == p.kind.saturating_add(1))
                && (q.is_empty()
                    || p.name.to_lowercase().contains(&q)
                    || p.id.pid.to_string().contains(&q))
        });
        match self.sort {
            1 => rows.sort_by(|a, b| {
                s.procs[*b]
                    .cpu
                    .partial_cmp(&s.procs[*a].cpu)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            2 => rows.sort_by_key(|i| std::cmp::Reverse(s.procs[*i].rss)),
            _ => (),
        }
        rows
    }
    fn select(&mut self, id: Id) {
        self.advanced = false;
        self.past_cpu.clear();
        if self.replay
            && let Some(key) = self.frame_key
        {
            self.request(Job::Trail(id, self.sample.boot.clone(), key));
        }
        self.branch = world::descendants(&self.sample, id);
        self.playing = false;
        self.selected = Some(id);
        self.typing = false;
        self.tab = Tab::Field;
        if let Some((x, y)) = self.world.position(id) {
            self.focus = Some((x + 130 / self.zoom, y))
        }
    }
    fn activate(&mut self) {
        match self.tab {
            Tab::Tree => {
                if let Some(&i) = self.rows().get(self.row) {
                    self.select(self.sample.procs[i].id)
                }
            }
            Tab::Dex => {
                if let Some(e) = self.dex.get(self.row) {
                    self.request(Job::Star(e.name.clone()))
                }
            }
            Tab::Packs => {
                if let Some(p) = self.packs.get(self.row) {
                    self.request(Job::Activate(
                        (self.active.as_ref() != Some(&p.id)).then(|| p.id.clone()),
                    ))
                }
            }
            Tab::Diary => {
                if let Some(&(key, _)) = self.journal.get(self.row) {
                    self.rewind(Some(Destination::Key(key)))
                }
            }
            Tab::Feed => {
                if self.story.is_some() {
                    self.follow_story()
                } else {
                    let story = self.filtered().nth(self.row).cloned();
                    self.story = story
                }
            }
            Tab::Options => {
                if let Some(&k) = view::OPTIONS.get(self.row) {
                    self.key(k)
                }
            }
            _ => (),
        }
    }
    fn escape(&mut self) {
        if self.companion {
            self.companion = false;
        } else if self.advanced {
            self.advanced = false
        } else if self.story.is_some() {
            self.story = None
        } else if self.typing {
            self.typing = false
        } else if self.selected.take().is_some() || self.tab != Tab::Field {
            self.open(Tab::Field)
        } else if self.historical() {
            self.live()
        }
    }
    fn action(&mut self, a: Action) {
        #[cfg(feature = "audio")]
        if self.sound {
            self.audio.cue()
        }
        match a {
            Action::Key(k) => self.key(k),
            Action::Open(t) => self.open(t),
            Action::Filter(c) => {
                self.category = c;
                self.row = 0;
                self.story = None
            }
            Action::Select(id) => self.select(id),
            Action::Group(id) => {
                let actors = self.world.visible(self.ms(), self.cfg.reduced_motion);
                if let Some(actor) = actors.iter().find(|a| a.id == id && a.count > 1) {
                    self.open(Tab::Tree);
                    self.members = actor.members.clone();
                    self.filter = 0;
                    self.sort = 0;
                }
            }
            Action::Row(i) => {
                self.row = i;
                self.activate()
            }
            Action::Close => {
                self.typing = false;
                self.advanced = false;
                self.escape()
            }
            Action::Landmark(k) => {
                self.open(Tab::Tree);
                self.sort = 0;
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
        match k {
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
                    self.sort = 0;
                    self.filter = 0;
                    self.closed.clear();
                }
            }
            'o' if self.tab == Tab::Feed => self.follow_story(),
            'u' => self.open(Tab::Diary),
            'y' => self.open(Tab::Awards),
            'd' if self.selected.is_some() && !self.branch.is_empty() => {
                self.open(Tab::Tree);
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
                self.open(Tab::Tree);
                self.filter = 0;
                self.typing = true
            }
            't' => {
                self.sort = (self.sort + 1) % 3;
                self.row = 0
            }
            'f' if self.tab == Tab::Feed => {
                self.category = (self.category + 1) % 6;
                self.row = 0;
                self.story = None;
            }
            'f' => {
                self.filter = (self.filter + 1) % 9;
                self.row = 0
            }
            'x' if self.tab == Tab::Tree => {
                if let Some(&i) = self.rows().get(self.row) {
                    let id = self.sample.procs[i].id;
                    if !self.closed.remove(&id) {
                        self.closed.insert(id);
                    }
                }
            }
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
                self.workers.stats.paused.fetch_xor(true, Relaxed);
            }
            'l' => self.cfg.low_power = !self.cfg.low_power,
            'm' => self.cfg.reduced_motion = !self.cfg.reduced_motion,
            'n' => {
                self.cfg.night = !self.cfg.night;
                let old = std::mem::replace(&mut self.land, art::landscape(self.cfg.night));
                self.previous_land =
                    (!self.cfg.reduced_motion && !self.cfg.low_power && !self.replay)
                        .then(|| (old, Instant::now()))
            }
            'w' => self.cfg.weather = !self.cfg.weather,
            'a' => self.cfg.adaptive = !self.cfg.adaptive,
            's' => {
                if !self.silent {
                    self.sound = !self.sound;
                    self.audio_update(false)
                } else {
                    self.alert("Sound disabled for this run")
                }
            }
            'c' if !self.historical() => {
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
