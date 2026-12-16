use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use std::f64::consts::TAU;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const RATE: usize = 48_000;
const FRAMES: usize = RATE / 100;
const WAIT_MS: u32 = 20;
/// How long each effect rings, in samples: a plucked note is short, the village
/// bell is allowed to die away slowly.
fn cue_len(kind: u8) -> usize {
    match kind {
        0 => RATE * 3 / 10,
        1 => RATE * 2 / 5,
        2 => RATE * 3 / 10,
        _ => RATE * 14 / 10,
    }
}

/// Four effects can ring at once: a treat is two notes, and a reader can pet a
/// creature while the bell of the last one is still sounding.
const VOICES: usize = 4;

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
    /// Zero is idle. Other values encode one pending cue and its kind.
    cue: AtomicU32,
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
            let mut levels = controls.levels.load(Ordering::Acquire).to_le_bytes();
            levels[3] = controls.cue.load(Ordering::Acquire) as u8;
            levels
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
                .cue
                .store(u32::from(kind) + 1, Ordering::Release);
            worker.handle.thread().unpark();
        }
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
    let buffer = params.get_buffer_size()?;
    drop(params);
    let software = pcm.sw_params_current()?;
    software.set_avail_min(FRAMES as _)?;
    software.set_start_threshold(buffer.min((3 * FRAMES) as _))?;
    pcm.sw_params(&software)?;
    drop(software);
    Ok(pcm)
}

fn run(controls: &Controls) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let levels = controls.levels.load(Ordering::Acquire);
        if levels == 0 {
            return Ok(());
        }
        if levels.to_le_bytes()[0] == 0 && controls.cue.load(Ordering::Acquire) == 0 {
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
    let buffer_frames = pcm.hw_params_current()?.get_buffer_size()?;
    let mut tail_frames = 0;
    loop {
        let [ambient, effects, rain, _] = controls.levels.load(Ordering::Acquire).to_le_bytes();
        if ambient == 0 && effects == 0 {
            return Ok(());
        }
        let cue = controls.cue.swap(0, Ordering::AcqRel);
        if effects == 0 {
            synth.voices.fill(Voice::default());
        } else if cue != 0 {
            synth.cue((cue - 1) as u8);
        }
        if ambient != 0 || synth.ringing() {
            tail_frames = buffer_frames;
        } else if tail_frames > 0 {
            tail_frames -= FRAMES as alsa::pcm::Frames;
        } else {
            return Ok(());
        }
        for frame in samples.as_chunks_mut::<2>().0 {
            frame.fill(synth.next(ambient, effects, rain != 0));
        }
        let mut remaining = samples.as_slice();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !remaining.is_empty() {
            if controls.levels.load(Ordering::Acquire) == 0 {
                return Ok(());
            }
            match io.writei(remaining) {
                Ok(n) if n > 0 => {
                    remaining = &remaining[n * 2..];
                    continue;
                }
                Ok(_) => {}
                Err(error) => recover(pcm, error)?,
            }
            if Instant::now() >= deadline {
                return Err("output stalled".into());
            }
            if let Err(error) = pcm.wait(Some(WAIT_MS)) {
                recover(pcm, error)?;
            }
        }
    }
}

fn recover(pcm: &PCM, error: alsa::Error) -> alsa::Result<()> {
    if std::io::Error::from_raw_os_error(error.errno()).kind() == ErrorKind::WouldBlock {
        Ok(())
    } else {
        pcm.recover(-error.errno(), true)
    }
}

/// One effect sounding on its own clock.
#[derive(Clone, Copy, Default)]
struct Voice {
    kind: u8,
    note: u8,
    start: usize,
    len: usize,
}

impl Voice {
    /// A scheduled note occupies its slot until it finishes.
    fn busy(&self, frame: usize) -> bool {
        self.len != 0 && frame < self.start + self.len
    }
}

/// The village's whole sound: a meadow bed that breathes, rain when it rains,
/// and short warm effects for the four ways a reader can touch a creature.
/// Every sample is made here, so the app ships no audio files and needs no
/// decoder: nothing is streamed, nothing grows, and it all works offline.
struct Synth {
    frame: usize,
    noise: u32,
    wind: f64,
    hiss: f64,
    rain_gain: f64,
    voices: [Voice; VOICES],
}

impl Default for Synth {
    fn default() -> Self {
        Self {
            frame: 0,
            noise: 0x2f6e_2b6d,
            wind: 0.0,
            hiss: 0.0,
            rain_gain: 0.0,
            voices: [Voice::default(); VOICES],
        }
    }
}

impl Synth {
    /// Start the notes of one effect, replacing the oldest voice if full.
    fn cue(&mut self, kind: u8) {
        let notes: u8 = if kind == 1 { 2 } else { 1 };
        for note in 0..notes {
            let slot = self
                .voices
                .iter()
                .position(|v| !v.busy(self.frame))
                .or_else(|| {
                    self.voices
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, v)| v.start)
                        .map(|(i, _)| i)
                })
                .unwrap_or(0);
            let delay = usize::from(note) * RATE / 12;
            self.voices[slot] = Voice {
                kind,
                note,
                start: self.frame + delay,
                len: cue_len(kind),
            };
        }
    }

    fn ringing(&self) -> bool {
        self.voices.iter().any(|v| v.busy(self.frame))
    }

    /// One stereo frame: the bed, and every effect still sounding on top of it.
    fn next(&mut self, ambient: u8, effects: u8, rain: bool) -> i16 {
        let mut mix = 0.0;
        if ambient != 0 {
            mix += self.ambience(ambient, rain);
        }
        if effects != 0 && self.ringing() {
            let level = effects as f64 / 100.0;
            let frame = self.frame;
            for voice in &mut self.voices {
                mix += voice.sample(frame) * level;
            }
        }
        // Every voice and the bed share one clock, so muting a bus never makes
        // the other skip in time.
        self.frame += 1;
        (mix.clamp(-1.0, 1.0) * i16::MAX as f64) as i16
    }

    /// The meadow: a slow wind that swells and settles, plus rain on top when
    /// the weather view says it is raining. Quiet by design; this is a room
    /// tone, not a soundtrack.
    fn ambience(&mut self, ambient: u8, rain: bool) -> f64 {
        self.noise = self
            .noise
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let white = self.noise as i32 as f64 / i32::MAX as f64;
        // Smooth the wind and rain separately. Keep the wet layer quiet and
        // fade it over several weather frames.
        self.wind += 0.004 * (white - self.wind);
        self.hiss += 0.055 * (white - self.hiss);
        let t = self.frame as f64 / RATE as f64;
        let swell = (TAU * 0.07 * t).sin() * 0.5 + 0.5;
        self.rain_gain += 0.000035 * (f64::from(rain) - self.rain_gain);
        let bed = self.wind * (0.55 + 0.35 * swell) + self.rain_gain * self.hiss * 0.075;
        bed * ambient as f64 / 100.0
    }
}

impl Voice {
    /// The note as it stands at this instant: silent before its start, then a
    /// quick soft attack and an exponential die-away, which is what makes a
    /// struck note sound struck rather than switched on.
    fn sample(&self, frame: usize) -> f64 {
        if frame < self.start {
            return 0.0;
        }
        let index = frame - self.start;
        if index >= self.len {
            return 0.0;
        }
        let t = index as f64 / RATE as f64;
        let tau = match self.kind {
            0 => 0.26,
            1 => 0.20,
            2 => 0.22,
            _ => 0.85,
        };
        let attack = (t / 0.005).min(1.0);
        let tail = ((self.len - index) as f64 / (0.045 * RATE as f64)).min(1.0);
        let env = attack * tail * (-t / tau).exp();
        let note = |hz: f64| (TAU * hz * t).sin();
        let tone = match self.kind {
            // A pet: one warm plucked note, like a thumb on a kalimba.
            0 => note(523.25) + 0.30 * note(1046.5) + 0.10 * note(1574.0),
            // A treat: two marimba notes a fifth apart, the second a beat later.
            1 => {
                let base = if self.note == 0 { 659.25 } else { 987.77 };
                note(base) + 0.22 * note(base * 3.93) + 0.06 * note(base * 2.0)
            }
            // The ball: a small pluck that falls in pitch as it drops.
            2 => {
                let glide = 0.18;
                let fall = t.min(glide);
                let cycles = 760.0 * fall - 200.0 * fall.powi(3) / (3.0 * glide * glide)
                    + 560.0 * (t - fall);
                (TAU * cycles).sin() + 0.18 * (TAU * cycles * 2.01).sin()
            }
            // The bell: tubular partials, inharmonic and slow to fade.
            _ => {
                note(523.25)
                    + 0.34 * note(523.25 * 2.76)
                    + 0.16 * note(523.25 * 5.40)
                    + 0.07 * note(523.25 * 8.93)
            }
        };
        // A struck note swells for a few milliseconds and never clips: the
        // whole effect is scaled to leave the bed room underneath it.
        tone * env * 0.22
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
        synth.cue(3);
        let len = cue_len(3);
        let samples: Vec<_> = (0..len + FRAMES)
            .map(|_| synth.next(0, 100, true))
            .collect();
        assert!(samples.iter().any(|&s| s > 0));
        assert!(samples.iter().any(|&s| s < 0));
        // A note is silent once its own length has passed, so an effects-only
        // worker can stop instead of ringing a note that has finished.
        assert!(samples[len..].iter().all(|&s| s == 0));
        assert!(!synth.ringing());
    }

    #[test]
    fn every_effect_is_a_short_warm_note() {
        // Each of the four interactions sounds on its own, without a note
        // lasting longer than its own length or drifting into the next effect.
        for kind in 0..4_u8 {
            let mut synth = Synth::default();
            synth.cue(kind);
            let len = cue_len(kind) + RATE / 12;
            let samples: Vec<_> = (0..len + FRAMES)
                .map(|_| synth.next(0, 100, false))
                .collect();
            let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            assert!(peak > 600, "kind {kind} is audible");
            assert!(peak < 22_000, "kind {kind} leaves headroom");
            assert!(samples[len..].iter().all(|&s| s == 0), "kind {kind} ends");
            // A struck note starts quiet and rises before it falls: no clicks.
            assert!(samples[0].unsigned_abs() < peak / 2, "kind {kind} fades in");
        }
    }

    #[test]
    fn a_treat_sounds_two_notes_and_muting_stops_every_voice() {
        let mut synth = Synth::default();
        synth.cue(1);
        assert_eq!(synth.voices.iter().filter(|v| v.len > 0).count(), 2);
        let first: Vec<_> = (0..RATE / 20).map(|_| synth.next(0, 100, false)).collect();
        let second: Vec<_> = (0..RATE / 10).map(|_| synth.next(0, 100, false)).collect();
        assert!(first.iter().any(|&s| s != 0), "the first note sounds");
        let delayed = synth.voices.iter().find(|v| v.kind == 1 && v.note == 1);
        assert!(delayed.is_some_and(|v| v.sample(RATE / 10) != 0.0));
        assert!(second.iter().any(|&s| s != 0), "the second note follows");
        synth.cue(3);
        let silent: Vec<_> = (0..FRAMES).map(|_| synth.next(0, 0, false)).collect();
        assert!(silent.iter().all(|&s| s == 0), "effects at zero are silent");
    }

    #[test]
    fn rain_only_sounds_when_it_rains_and_stays_under_the_bed() {
        let mut dry = Synth::default();
        let mut wet = Synth::default();
        let mut dry_peak = 0_u16;
        let mut wet_peak = 0_u16;
        for _ in 0..RATE {
            dry_peak = dry_peak.max(dry.next(100, 0, false).unsigned_abs());
            wet_peak = wet_peak.max(wet.next(100, 0, true).unsigned_abs());
        }
        assert!(wet_peak > dry_peak, "rain adds something");
        assert!(
            wet_peak < 14_000,
            "the bed stays quiet: {wet_peak} of 32767"
        );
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

#[cfg(test)]
mod hardware {
    /// Rings all four effects and the bed on the machine's real device when a
    /// person asks for it, so release verification hears the result.
    #[test]
    fn every_effect_reaches_the_device() {
        if std::env::var_os("MOCHIDA_AUDIO_HARDWARE_TEST").is_none() {
            return;
        }
        let mut audio = super::Audio::default();
        audio.set(28, 50, true);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        for kind in 0..4 {
            audio.cue(kind);
            std::thread::sleep(std::time::Duration::from_millis(700));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(
            audio.error().is_none(),
            "audio reported {:?}",
            audio.error()
        );
    }
}
