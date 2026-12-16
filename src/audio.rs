use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use std::f64::consts::TAU;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const RATE: usize = 48_000;
const FRAMES: usize = RATE / 100;
const BLOCK: Duration = Duration::from_millis(10);
const CUE_FRAMES: usize = RATE / 2;

#[derive(Default)]
pub struct Audio {
    worker: Option<Worker>,
    startup_error: Option<String>,
}

struct Worker {
    controls: Arc<Controls>,
    handle: JoinHandle<()>,
}

#[derive(Default)]
struct Controls {
    levels: AtomicU32,
    cue: AtomicBool,
    /// Which sound to strike: petting, a treat, the ball and the bell each have
    /// their own note, so a reader can tell them apart with their eyes shut.
    kind: AtomicU32,
    error: OnceLock<String>,
}

impl Audio {
    #[cfg(test)]
    pub(crate) fn has_worker(&self) -> bool {
        self.worker.is_some()
    }

    #[cfg(test)]
    pub(crate) fn with_probe() -> (Self, impl Fn() -> [u8; 4]) {
        let controls = Arc::new(Controls::default());
        let worker = Worker {
            controls: Arc::clone(&controls),
            handle: thread::spawn(|| {}),
        };
        let audio = Self {
            worker: Some(worker),
            startup_error: None,
        };
        (audio, move || {
            controls.levels.load(Ordering::Acquire).to_le_bytes()
        })
    }

    pub fn set(&mut self, ambient: u8, effects: u8, rain: bool) {
        let levels = levels(ambient, effects, rain);
        if levels == 0 {
            self.worker = None;
            self.startup_error = None;
        } else if let Some(worker) = &self.worker {
            if worker.controls.levels.swap(levels, Ordering::Release) != levels {
                worker.handle.thread().unpark();
            }
        } else if self.startup_error.is_none() {
            match Worker::start(levels) {
                Ok(worker) => self.worker = Some(worker),
                Err(error) => self.startup_error = Some(format!("Audio thread: {error}")),
            }
        }
    }

    /// Strike the bell for one interaction. `kind` picks the note: 0 a pet,
    /// 1 a treat, 2 the ball, 3 the village bell.
    pub fn cue(&self, kind: u8) {
        if let Some(worker) = &self.worker
            && worker.controls.levels.load(Ordering::Acquire).to_le_bytes()[1] != 0
        {
            worker
                .controls
                .kind
                .store(u32::from(kind), Ordering::Release);
            worker.controls.cue.store(true, Ordering::Release);
            worker.handle.thread().unpark();
        }
    }

    /// Try to make a sound on the spot and say why if it cannot: the settings
    /// panel offers this so an unavailable device is a sentence, not silence.
    pub fn test(&mut self, kind: u8) -> Option<String> {
        self.cue(kind);
        if self.worker.is_none() && self.startup_error.is_none() {
            return Some("Sound is off in the settings.".into());
        }
        self.error()
    }

    pub fn error(&self) -> Option<String> {
        self.startup_error
            .as_ref()
            .or_else(|| self.worker.as_ref()?.controls.error.get())
            .cloned()
    }
}

fn levels(ambient: u8, effects: u8, rain: bool) -> u32 {
    u32::from_le_bytes([
        ambient.min(100),
        effects.min(100),
        u8::from(rain && ambient != 0),
        0,
    ])
}

impl Worker {
    fn start(levels: u32) -> std::io::Result<Self> {
        let controls = Arc::new(Controls::default());
        controls.levels.store(levels, Ordering::Release);
        let shared = Arc::clone(&controls);
        let handle = thread::Builder::new()
            .name("mochida-audio".into())
            .spawn(move || {
                if let Err(error) = run(&shared) {
                    let _ = shared.error.set(format!("Audio playback: {error}"));
                }
            })?;
        Ok(Self { controls, handle })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.controls.levels.store(0, Ordering::Release);
        self.handle.thread().unpark();
    }
}

/// The devices tried in turn: a plain ALSA default first, then the two sound
/// servers a Linux desktop may route through. A machine whose `default` alias
/// is broken still makes a sound instead of reporting silence.
const DEVICES: [&std::ffi::CStr; 3] = [c"default", c"pipewire", c"pulse"];

fn open() -> alsa::Result<PCM> {
    let mut last = alsa::Error::unsupported("no audio device");
    for device in DEVICES {
        let opened = PCM::open(device, Direction::Playback, true).and_then(tune);
        match opened {
            Ok(pcm) => return Ok(pcm),
            Err(error) => last = error,
        }
    }
    Err(last)
}

fn tune(pcm: PCM) -> alsa::Result<PCM> {
    let params = HwParams::any(&pcm)?;
    params.set_access(Access::RWInterleaved)?;
    params.set_format(Format::s16())?;
    params.set_channels(2)?;
    params.set_rate(RATE as u32, ValueOr::Nearest)?;
    params.set_period_size_near(FRAMES as _, ValueOr::Nearest)?;
    params.set_buffer_size_near((4 * FRAMES) as _)?;
    pcm.hw_params(&params)?;
    drop(params);
    Ok(pcm)
}

fn run(controls: &Controls) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let levels = controls.levels.load(Ordering::Acquire);
        if levels == 0 {
            return Ok(());
        }
        if levels.to_le_bytes()[0] == 0 && !controls.cue.load(Ordering::Acquire) {
            thread::park();
            continue;
        }
        let pcm = open()?;
        play(&pcm, controls)?;
        pcm.drop()?;
    }
}

fn play(pcm: &PCM, controls: &Controls) -> Result<(), Box<dyn std::error::Error>> {
    let io = pcm.io_i16()?;
    let mut synth = Synth::default();
    let mut samples = [0_i16; FRAMES * 2];
    let mut deadline = Instant::now();
    loop {
        let [ambient, effects, rain, _] = controls.levels.load(Ordering::Acquire).to_le_bytes();
        if ambient == 0 && effects == 0 {
            return Ok(());
        }
        let cue = controls.cue.swap(false, Ordering::AcqRel);
        if effects == 0 {
            synth.cue_frame = None;
        } else if cue {
            synth.cue_kind = controls.kind.load(Ordering::Acquire) as u8;
            synth.cue_frame = Some(0);
        }
        if ambient == 0 && synth.cue_frame.is_none() {
            return Ok(());
        }
        for frame in samples.as_chunks_mut::<2>().0 {
            frame.fill(synth.next(ambient, effects, rain != 0));
        }
        let mut remaining = samples.as_slice();
        while !remaining.is_empty() {
            if controls.levels.load(Ordering::Acquire) == 0 {
                return Ok(());
            }
            match io.writei(remaining) {
                Ok(0) => {}
                Ok(n) => {
                    remaining = &remaining[n * 2..];
                    continue;
                }
                Err(error) => {
                    if std::io::Error::from_raw_os_error(error.errno()).kind()
                        != ErrorKind::WouldBlock
                    {
                        pcm.recover(-error.errno(), true)?;
                    }
                }
            }
            if deadline.elapsed() > Duration::from_secs(2) {
                return Err("output stalled".into());
            }
            thread::sleep(Duration::from_millis(2));
        }
        deadline += BLOCK;
        let now = Instant::now();
        if deadline > now {
            thread::sleep(deadline - now);
        } else if now.duration_since(deadline) > BLOCK {
            deadline = now;
        }
    }
}

#[derive(Default)]
struct Synth {
    frame: usize,
    noise: u32,
    filtered: f64,
    cue_frame: Option<usize>,
    cue_kind: u8,
}

impl Synth {
    fn next(&mut self, ambient: u8, effects: u8, rain: bool) -> i16 {
        let mut mix = 0.0;
        if ambient != 0 {
            let t = self.frame as f64 / RATE as f64;
            self.frame = (self.frame + 1) % (20 * RATE);
            let wave = |hz: f64| (TAU * hz * t).sin();
            let swell = wave(0.15);
            let pad = 0.08 * wave(220.0)
                + (0.05 + 0.03 * swell) * wave(329.65)
                + (0.04 - 0.03 * swell) * wave(440.25);
            let mut bed = pad;
            if rain {
                self.noise = self
                    .noise
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                let white = self.noise as i32 as f64 / i32::MAX as f64;
                self.filtered += 0.18 * (white - self.filtered);
                bed += (0.16 + 0.045 * wave(0.25)) * self.filtered;
            }
            mix += bed * ambient as f64 / 100.0;
        }
        if let Some(frame) = self.cue_frame {
            let t = frame as f64 / RATE as f64;
            let strike = (t * 150.0).min(1.0) * (1.0 - t * 2.5).max(0.0).powi(3);
            let (low, high) = match self.cue_kind {
                0 => (520.0, 780.0),
                1 => (620.0, 930.0),
                2 => (740.0, 1_110.0),
                _ => (660.0, 990.0),
            };
            let bell = 0.24 * (TAU * low * t).sin() + 0.09 * (TAU * high * t).sin();
            mix += bell * strike * effects as f64 / 100.0;
            self.cue_frame = (frame + 1 < CUE_FRAMES).then_some(frame + 1);
        }
        (mix * i16::MAX as f64) as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_settings_and_cues_stay_dormant() {
        let mut audio = Audio::default();
        audio.cue(3);
        audio.set(0, 0, true);
        assert!(audio.worker.is_none());
        assert_eq!(audio.error(), None);
        assert_eq!(levels(200, 255, true).to_le_bytes(), [100, 100, 1, 0]);
    }

    #[test]
    fn muting_releases_an_idle_effects_worker() -> Result<(), &'static str> {
        let mut audio = Audio::default();
        audio.set(0, 25, false);
        let worker = audio.worker.as_ref().ok_or("worker failed to start")?;
        let controls = Arc::clone(&worker.controls);
        audio.set(0, 50, true);
        assert_eq!(
            controls.levels.load(Ordering::Acquire),
            levels(0, 50, false)
        );
        audio.set(0, 0, false);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Arc::strong_count(&controls) > 1 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(Arc::strong_count(&controls), 1);
        assert_eq!(controls.error.get(), None);
        Ok(())
    }

    #[test]
    fn cue_is_finite_and_independent_of_ambient() {
        let mut synth = Synth::default();
        assert_eq!(synth.next(0, 100, true), 0);
        synth.cue_frame = Some(0);
        let samples: Vec<_> = (0..CUE_FRAMES).map(|_| synth.next(0, 100, true)).collect();
        assert!(samples.iter().any(|&s| s > 0));
        assert!(samples.iter().any(|&s| s < 0));
        assert!(samples[CUE_FRAMES - FRAMES..].iter().all(|&s| s == 0));
        assert_eq!(synth.cue_frame, None);
        assert_eq!(synth.frame, 0);
    }

    #[test]
    fn rain_changes_the_pad_and_full_mix_has_headroom() {
        let mut dry = Synth::default();
        let mut wet = Synth::default();
        assert_ne!(dry.next(100, 0, false), wet.next(100, 0, true));
        wet.cue_frame = Some(0);
        let peak = (0..RATE)
            .map(|_| wet.next(100, 100, true).unsigned_abs())
            .max();
        assert!(matches!(peak, Some(1000..30000)));
    }

    #[test]
    fn ambient_gain_scales_without_a_cue() {
        let mut quiet = Synth::default();
        let mut loud = Synth::default();
        let mut audible = false;
        for _ in 0..FRAMES {
            let half = quiet.next(50, 100, false);
            let full = loud.next(100, 0, false);
            audible |= full != 0;
            assert_eq!(half, full / 2);
        }
        assert!(audible);
    }
}
