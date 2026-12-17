//! Deterministic, bounded cosmetic behaviour for village residents.
//!
//! Nothing here reads the clock, allocates per frame or knows about windows:
//! the world calls it with an explicit monotonic millisecond value and the
//! resident's last telemetry state. Every decision is a pure function of the
//! resident's stable seed, its personality and the current state, so a replay
//! or a resumed window cannot invent a different history.

use crate::model::Id;

/// Cheap deterministic mixing used for personalities and decisions.
pub fn mix(mut n: u64) -> u64 {
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ (n >> 31)
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Personality {
    pub curious: u8,
    pub shy: u8,
    pub playful: u8,
    pub sleepy: u8,
    pub sociable: u8,
    pub energetic: u8,
}

impl Personality {
    /// Traits are nibbles of one hash, so the same identity always produces
    /// the same character across restarts and toolchains.
    pub fn of(seed: u64) -> Self {
        let mut h = mix(seed ^ 0x5065_7273_6f6e_616c);
        let mut nibble = || {
            let v = (h & 0xf) as u8;
            h = mix(h);
            v
        };
        Self {
            curious: nibble(),
            shy: nibble(),
            playful: nibble(),
            sleepy: nibble(),
            sociable: nibble(),
            energetic: nibble(),
        }
    }
}

/// What a resident is doing right now. The names are cosmetic: they never
/// claim that the represented process is doing the same thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routine {
    Idle,
    Wander,
    Rest,
    Nap,
    Work,
    Explore,
    Play,
    Eat,
    Greet,
}

impl Routine {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Wander => "wandering",
            Self::Rest => "resting",
            Self::Nap => "napping",
            Self::Work => "working",
            Self::Explore => "exploring",
            Self::Play => "playing",
            Self::Eat => "nibbling",
            Self::Greet => "greeting",
        }
    }
    pub fn mood(self) -> u8 {
        match self {
            Self::Eat => 2,
            Self::Play | Self::Greet => 1,
            _ => 0,
        }
    }
    fn moves(self) -> bool {
        matches!(self, Self::Wander | Self::Explore | Self::Play)
    }
}

/// A bounded amount of state per visible representative. No allocation, no
/// per-frame clock, no growth with process count.
#[derive(Clone, Copy, Debug)]
pub struct Mind {
    pub routine: Routine,
    pub target: Option<(i32, i32)>,
    pub from: (i32, i32),
    pub start: u64,
    pub until: u64,
    pub next: u64,
    pub mood: u8,
    pub mood_until: u64,
    /// Walking pace for this stretch, in pixels per second.
    pub pace: f32,
}

/// How hard a resident may change its speed, in pixels per second squared.
pub const ACCEL: f32 = 150.0;

/// Fraction of a walk covered after `t` seconds: accelerate, cruise, decelerate.
/// Never exceeds one, and never runs ahead of a walk of that length.
pub fn profile(distance: f32, t: f32, pace: f32, accel: f32) -> f32 {
    if distance <= 0.0 || t <= 0.0 {
        return 0.0;
    }
    let pace = pace.max(1.0);
    let accel = accel.max(1.0);
    let to_cruise = pace / accel;
    let cruise_need = accel * to_cruise * to_cruise;
    let (to_cruise, total) = if cruise_need <= distance {
        (to_cruise, 2.0 * to_cruise + (distance - cruise_need) / pace)
    } else {
        let peak = (distance * accel).sqrt();
        (peak / accel, 2.0 * peak / accel)
    };
    let t = t.min(total);
    let covered = if t <= to_cruise {
        0.5 * accel * t * t
    } else if 2.0 * to_cruise >= total {
        // Triangular: the second half is the mirror of the first.
        let left = total - t;
        distance - 0.5 * accel * left * left
    } else {
        let cruise = (distance - accel * to_cruise * to_cruise) / pace;
        if t - to_cruise <= cruise {
            0.5 * accel * to_cruise * to_cruise + pace * (t - to_cruise)
        } else {
            distance - 0.5 * accel * (total - t).max(0.0).powi(2)
        }
    };
    (covered / distance).clamp(0.0, 1.0)
}

/// How long a walk of this length takes at this pace.
pub fn walk_ms(from: (i32, i32), to: (i32, i32), pace: f32) -> u64 {
    let dx = (to.0 - from.0) as f32;
    let dy = (to.1 - from.1) as f32;
    let distance = (dx * dx + dy * dy).sqrt();
    let pace = pace.max(1.0);
    let to_cruise = pace / ACCEL;
    let cruise_need = ACCEL * to_cruise * to_cruise;
    let seconds = if cruise_need <= distance {
        2.0 * to_cruise + (distance - cruise_need) / pace
    } else {
        2.0 * (distance * ACCEL).sqrt() / ACCEL
    };
    (seconds * 1000.0).round() as u64
}

impl Default for Mind {
    fn default() -> Self {
        Self {
            routine: Routine::Idle,
            target: None,
            from: (0, 0),
            start: 0,
            until: 0,
            next: 0,
            mood: 0,
            mood_until: 0,
            pace: 0.0,
        }
    }
}

impl Mind {
    /// Place an anchor without inventing motion, used when a resident is first
    /// observed or its cosmetic state must not be carried over.
    pub fn settled(seed: u64, at: (i32, i32), now: u64) -> Self {
        Self {
            from: at,
            target: None,
            start: now,
            until: now,
            next: now.saturating_add(stagger(seed, 0)),
            routine: Routine::Idle,
            mood: 0,
            mood_until: 0,
            pace: 0.0,
        }
    }

    /// A cosmetic reaction (petting, a shared treat) on top of a routine.
    pub fn react(&mut self, mood: u8, now: u64, hold_ms: u64) {
        self.mood = mood;
        self.mood_until = now.saturating_add(hold_ms);
    }

    pub fn current_mood(&self, now: u64) -> u8 {
        if now < self.mood_until { self.mood } else { 0 }
    }

    /// Cosmetic position at `now`, from a distance-limited walk with bounded
    /// acceleration: a resident eases away, holds a walking pace that depends on
    /// how far it has to go and how busy it is, then eases to a stop. It is a
    /// function of elapsed time only, so a slow frame cannot make a step longer
    /// than the walk allows.
    pub fn position(&self, now: u64, _home: (i32, i32)) -> (i32, i32) {
        let Some(target) = self.target else {
            return self.from;
        };
        if now <= self.start {
            return self.from;
        }
        let dx = (target.0 - self.from.0) as f32;
        let dy = (target.1 - self.from.1) as f32;
        let distance = (dx * dx + dy * dy).sqrt();
        if distance < 0.5 {
            return target;
        }
        let travelled = profile(
            distance,
            (now - self.start) as f32 / 1000.0,
            self.pace,
            ACCEL,
        );
        (
            self.from.0 + (dx * travelled).round() as i32,
            self.from.1 + (dy * travelled).round() as i32,
        )
    }

    pub fn walking(&self, now: u64) -> bool {
        self.target.is_some() && now < self.until
    }
}

/// A sleeping resident stirs for `STIR_S` seconds out of every `STIR_CYCLE_S`
/// cycle: long enough to walk somewhere and settle again, rare enough that a
/// sleeping resident still reads as calm.
const STIR_S: u64 = 6;
const STIR_CYCLE_S: u64 = 30;

/// Per-resident decision cadence, spread so residents never act in lockstep.
pub fn stagger(seed: u64, step: u64) -> u64 {
    600 + (mix(seed ^ step.wrapping_mul(0x9e37_79b9_7f4a_7c15)) % 1_400)
}

/// A resident's telemetry-driven situation, reduced to what cosmetic behaviour
/// may look at. The names deliberately avoid claiming kernel semantics.
#[derive(Clone, Copy, Debug, Default)]
pub struct Situation {
    pub busy: bool,
    pub storage: bool,
    pub compute: bool,
    pub sleeping: bool,
    pub waiting: bool,
    pub stopped: bool,
    pub zombie: bool,
    pub growth: bool,
}

/// Choose the next routine and, if it moves, a destination from `nodes`.
///
/// `nodes` are pre-validated walkable points for this habitat. `taken` holds
/// points already claimed by other residents so two creatures never share a
/// pixel; when every candidate is taken the resident stays where it is.
pub fn decide(
    seed: u64,
    personality: Personality,
    situation: Situation,
    now: u64,
    at: (i32, i32),
    nodes: &[(i32, i32)],
    taken: &[(i32, i32)],
) -> Mind {
    let roll = mix(seed ^ now.rotate_left(17)) % 100;
    let mut routine = if situation.zombie || situation.stopped {
        Routine::Idle
    } else if situation.waiting {
        Routine::Rest
    } else if situation.sleeping {
        // A sleeping process is a calm creature, not a statue. Most of its time
        // is still a nap, but each resident keeps a seeded stir in every cycle:
        // a few seconds in which it stretches and shifts its spot, so the meadow
        // never settles into a field of frozen bodies. The phase is derived from
        // the seed, so every resident stirs on its own schedule and none of them
        // acts in lockstep.
        let phase = (now / 1_000 + mix(seed) % STIR_CYCLE_S) % STIR_CYCLE_S;
        if phase < STIR_S {
            if phase * 2 < STIR_S {
                Routine::Wander
            } else {
                Routine::Explore
            }
        } else if roll < 45 + u64::from(personality.sleepy) * 2 {
            Routine::Nap
        } else if roll < 70 {
            Routine::Rest
        } else {
            Routine::Idle
        }
    } else if situation.busy || situation.storage || situation.compute {
        if roll < 60 + u64::from(personality.energetic) * 2 {
            Routine::Work
        } else {
            Routine::Idle
        }
    } else if roll < 30 + u64::from(personality.curious) * 2 {
        Routine::Wander
    } else if roll < 55 {
        Routine::Rest
    } else if roll < 70 + u64::from(personality.playful) {
        Routine::Play
    } else if roll < 84 {
        Routine::Explore
    } else if roll < 92 + u64::from(personality.sociable) {
        Routine::Greet
    } else {
        Routine::Idle
    };
    // An energetic resident that is neither asleep nor busy drifts off more
    // often; a sleepy one keeps still.
    let calm = !situation.busy
        && !situation.storage
        && !situation.compute
        && !situation.sleeping
        && !situation.waiting
        && !situation.stopped
        && !situation.zombie;
    if calm && routine == Routine::Idle && personality.energetic > 10 && roll.is_multiple_of(3) {
        routine = Routine::Wander;
    }
    let target = if routine.moves() && !nodes.is_empty() {
        let want = (mix(seed ^ now) as usize) % nodes.len();
        (0..nodes.len())
            .map(|i| nodes[(want + i) % nodes.len()])
            .find(|p| !taken.contains(p) && *p != at)
    } else {
        None
    };
    let hold = 900 + (mix(seed ^ now.rotate_left(7)) % 2_600);
    let mood = routine.mood();
    let mood_until = if mood == 0 {
        now
    } else {
        now.saturating_add(700)
    };
    let until = now.saturating_add(hold);
    Mind {
        routine,
        target,
        from: at,
        start: now,
        until,
        next: until.saturating_add(stagger(seed, now / 1_000)),
        mood,
        mood_until,
        pace: 0.0,
    }
}

/// Cosmetic walk length for a segment, bounded so movement stays gentle.
pub fn travel_ms(from: (i32, i32), to: (i32, i32)) -> u64 {
    let dx = (to.0 - from.0).unsigned_abs() as u64;
    let dy = (to.1 - from.1).unsigned_abs() as u64;
    let distance = dx + dy * 2;
    (distance * 26).clamp(700, 6_000)
}

/// One bounded heart/particle: no allocation, no unbounded history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mote {
    pub anchor: (crate::model::Id, u64),
    pub x: i32,
    pub y: i32,
    pub born: u64,
    pub seed: u64,
}

pub const MOTE_MS: u64 = 900;
pub const MAX_MOTES: usize = 32;

/// Adds a mote, dropping the oldest when the budget is full.
pub fn push_mote(motes: &mut Vec<Mote>, mote: Mote, now: u64) {
    motes.retain(|m| now.saturating_sub(m.born) < MOTE_MS);
    if motes.len() >= MAX_MOTES {
        motes.remove(0);
    }
    motes.push(mote);
}

/// A cosmetic treat or toy, bounded and expiring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prop {
    pub claimed: bool,
    pub roll: i32,
    pub id: u64,
    pub x: i32,
    pub y: i32,
    pub born: u64,
    pub until: u64,
}

pub const MAX_TREATS: usize = 8;
pub const TREAT_MS: u64 = 45_000;
pub const MAX_TOYS: usize = 2;
pub const TOY_MS: u64 = 90_000;

pub fn expire(props: &mut Vec<Prop>, now: u64) {
    props.retain(|p| now < p.until);
}

/// Distance used for "nearby" checks; no spatial index needed at village scale.
pub fn near(a: (i32, i32), b: (i32, i32), radius: i32) -> bool {
    (a.0 - b.0).abs() <= radius && (a.1 - b.1).abs() <= radius
}

/// Identity of a resident for cosmetic bookkeeping. Uses the same stable
/// process identity the rest of the program uses, never a list index.
pub fn key(id: Id) -> u64 {
    mix(id.start ^ u64::from(id.pid).rotate_left(32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes() -> Vec<(i32, i32)> {
        vec![(400, 318), (443, 317), (511, 315), (604, 278)]
    }

    #[test]
    fn personality_is_stable_and_varies() {
        let a = Personality::of(41);
        assert_eq!(a, Personality::of(41));
        assert_ne!(a, Personality::of(42));
        let distinct = (0..64u64)
            .map(Personality::of)
            .collect::<std::collections::HashSet<_>>();
        assert!(distinct.len() > 50, "personalities should not collapse");
    }

    #[test]
    fn decisions_are_deterministic_and_bounded() {
        let p = Personality::of(7);
        let s = Situation::default();
        let a = decide(7, p, s, 10_000, (400, 318), &nodes(), &[]);
        let b = decide(7, p, s, 10_000, (400, 318), &nodes(), &[]);
        assert_eq!(a.routine, b.routine);
        assert_eq!(a.target, b.target);
        assert!(a.until >= 10_000 + 900 && a.until <= 10_000 + 3_500);
        assert!(a.next > a.until);
    }

    #[test]
    fn a_sleeping_resident_stirs_instead_of_standing_still_forever() {
        // Most processes sleep most of the time, so a sleeping resident is the
        // common case. It must stay calm without turning the village into a
        // field of statues: over a minute every seed moves at least once, and
        // most decisions are still a nap or a rest.
        let asleep = Situation {
            sleeping: true,
            ..Situation::default()
        };
        for seed in 0..48u64 {
            let personality = Personality::of(seed);
            let mut still = 0;
            let mut stirred = 0;
            for step in 0..60u64 {
                let now = step * 1_000;
                let mind = decide(seed, personality, asleep, now, (400, 318), &nodes(), &[]);
                match mind.routine {
                    Routine::Wander | Routine::Explore | Routine::Play => stirred += 1,
                    _ => still += 1,
                }
            }
            assert!(
                stirred >= 6,
                "seed {seed} never stirred in a minute of sleeping"
            );
            assert!(
                still * 100 >= 60 * 70,
                "seed {seed} stopped being calm: {stirred} moving decisions in 60"
            );
        }
    }

    #[test]
    fn a_stir_never_forgets_which_routines_move() {
        assert!(Routine::Wander.moves() && Routine::Explore.moves() && Routine::Play.moves());
        assert!(!Routine::Nap.moves() && !Routine::Rest.moves() && !Routine::Idle.moves());
    }

    #[test]
    fn movement_respects_claimed_points_and_never_targets_the_current_one() {
        let p = Personality::of(99);
        let taken = nodes();
        let mut moved = 0;
        for step in 0..200u64 {
            let now = step * 1_000;
            let mind = decide(
                99,
                p,
                Situation::default(),
                now,
                (400, 318),
                &nodes(),
                &taken,
            );
            assert!(mind.target.is_none(), "every candidate is claimed");
            let free = decide(99, p, Situation::default(), now, (400, 318), &nodes(), &[]);
            if let Some(t) = free.target {
                assert_ne!(t, (400, 318));
                assert!(nodes().contains(&t));
                moved += 1;
            }
        }
        assert!(moved > 0, "an unclaimed resident should sometimes move");
    }

    #[test]
    fn telemetry_shapes_the_routine_without_claiming_kernel_semantics() {
        let p = Personality {
            energetic: 15,
            ..Personality::of(3)
        };
        let busy = Situation {
            busy: true,
            ..Situation::default()
        };
        let sleeping = Situation {
            sleeping: true,
            ..Situation::default()
        };
        let waiting = Situation {
            waiting: true,
            ..Situation::default()
        };
        let stopped = Situation {
            stopped: true,
            ..Situation::default()
        };
        let busy_routines: Vec<_> = (0..40u64)
            .map(|n| decide(3, p, busy, n * 1_000, (400, 318), &nodes(), &[]).routine)
            .collect();
        assert!(busy_routines.contains(&Routine::Work));
        assert!(!busy_routines.contains(&Routine::Play));
        // A sleeping process stays calm — naps, rests and idles for most of the
        // minute — but it is not a statue: the seeded stir moves it a few
        // seconds at a time.
        let mut calm = 0;
        let mut stirred = 0;
        let mut unexpected = 0;
        for n in 0..60u64 {
            let s = decide(3, p, sleeping, n * 1_000, (400, 318), &nodes(), &[]);
            if matches!(s.routine, Routine::Nap | Routine::Rest | Routine::Idle) {
                calm += 1;
            } else if matches!(s.routine, Routine::Wander | Routine::Explore) {
                stirred += 1;
            } else {
                unexpected += 1;
            }
            let w = decide(3, p, waiting, n * 1_000, (400, 318), &nodes(), &[]);
            assert_eq!(w.routine, Routine::Rest);
            let z = decide(3, p, stopped, n * 1_000, (400, 318), &nodes(), &[]);
            assert_eq!(z.routine, Routine::Idle);
        }
        assert_eq!(
            unexpected, 0,
            "a sleeping resident only naps, rests, idles, wanders or explores"
        );
        assert!(
            calm > stirred * 2,
            "sleeping stays calm: {calm} calm, {stirred} stirred"
        );
        assert!(stirred > 0, "and it still stirs");
    }

    #[test]
    fn positions_are_clamped_inside_the_segment() {
        let walk = walk_ms((400, 300), (500, 400), 30.0);
        let mind = Mind {
            routine: Routine::Wander,
            target: Some((500, 400)),
            from: (400, 300),
            start: 1_000,
            until: walk + 1_000,
            next: u64::MAX,
            mood: 0,
            mood_until: 0,
            pace: 30.0,
        };
        assert_eq!(mind.position(0, (0, 0)), (400, 300));
        assert_eq!(mind.position(u64::MAX, (0, 0)), (500, 400));
        let mid = mind.position((1_000 + mind.until) / 2, (0, 0));
        assert!(mid.0 > 400 && mid.0 < 500 && mid.1 > 300 && mid.1 < 400);
        // A walk never runs ahead of itself, however long the gap between two
        // frames: two seconds of a slow walk cannot cover a fast one's ground.
        let slow = Mind { pace: 12.0, ..mind };
        let after = slow.position(1_000 + 2_000, (0, 0));
        let covered = (after.0 - 400).abs() + (after.1 - 300).abs();
        assert!(
            covered <= 40,
            "a slow walk covers {covered} px in two seconds"
        );
        assert!(walk_ms((0, 0), (20, 20), 60.0) < walk_ms((0, 0), (900, 900), 60.0));
        assert!(travel_ms((0, 0), (0, 0)) >= 700);
    }

    #[test]
    fn motive_budget_is_bounded() {
        let mut motes = Vec::new();
        for n in 0..200u64 {
            push_mote(
                &mut motes,
                Mote {
                    anchor: Default::default(),
                    x: 0,
                    y: 0,
                    born: n,
                    seed: n,
                },
                n,
            );
            assert!(motes.len() <= MAX_MOTES);
        }
        let mut treats = vec![Prop {
            claimed: false,
            roll: 0,
            id: 0,
            x: 0,
            y: 0,
            born: 0,
            until: 10,
        }];
        expire(&mut treats, 11);
        assert!(treats.is_empty());
        assert!(near((10, 10), (14, 6), 5));
        assert!(!near((10, 10), (30, 10), 5));
        assert_ne!(key(Id { pid: 1, start: 1 }), key(Id { pid: 1, start: 2 }));
        assert_eq!(key(Id { pid: 9, start: 4 }), key(Id { pid: 9, start: 4 }));
    }
}
