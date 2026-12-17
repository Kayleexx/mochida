use crate::behaviour::{self, Mind, Personality, Routine, Situation};
use crate::model::*;
use std::collections::{HashMap, HashSet, VecDeque};

const LIVE: usize = 36;
/// Bodies the cosmetic layer keeps room for: the living population plus the
/// ones still walking out of it. Every body in the village is stepped and drawn,
/// so nothing can be left standing in a frame without being kept apart.
const BODIES: usize = LIVE + 12;
/// How much ground a body keeps clear around the spot it has claimed.
const RESERVE: i32 = 22;
/// The closest two bodies may stand, in either axis, before one of them makes
/// room. Wider than the clearance a reader can see by a comfortable margin.
const SPACE: i32 = 24;
const EXIT_PACE: f32 = 110.0;
/// The furthest a body may step aside from the walk it is on.
const MAX_NUDGE: i32 = 40;

/// How much of that step aside is given back on a frame where it is not needed.
const RELAX: i32 = 5;

fn relax(v: i32) -> i32 {
    if v.abs() <= RELAX {
        0
    } else {
        v - RELAX * v.signum()
    }
}
const SPIRITS: usize = 32;
const MOLE: u8 = 5;
const MASCOT: u8 = 7;
const FAREWELL: u8 = 8;
const FAREWELL_MS: u64 = 1500;
/// Ghosts are drawn but are not bodies, so they carry their own id space.
const GHOST: u64 = 1 << 62;

/// Where a body is in its own life. A body is never created in the middle of
/// the meadow and never removed between two frames: it walks in, it lives, and
/// it walks out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life {
    Arriving,
    Active,
    Departing,
}

impl Life {
    pub fn index(self) -> u8 {
        match self {
            Self::Arriving => 0,
            Self::Active => 1,
            Self::Departing => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub id: Id,
    /// The body this actor is, stable for as long as the creature exists, so a
    /// trace can follow one creature even when the process behind it changes.
    pub body: u64,
    /// Accepted standing position and the emitting body for a farewell.
    pub ground: (i32, i32),
    pub origin: u64,
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    /// Cosmetic expression: 0 neutral, 1 happy, 2 eating, 3 surprised.
    pub mood: u8,
    /// Cosmetic routine index, for tooltips only.
    pub routine: u8,
    pub size: i32,
    pub frame: u8,
    pub sleep: bool,
    pub seed: u64,
    pub count: usize,
    pub io: bool,
    pub gpu: bool,
    pub life: Life,
    pub members: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CareKind {
    Pet,
    Treat,
    Ball,
    Bell,
}

impl CareKind {
    fn arrival(self) -> &'static str {
        match self {
            Self::Pet => "care: pet",
            Self::Treat => "care: treat ate",
            Self::Ball => "care: ball played",
            Self::Bell => "care: bell arrived",
        }
    }

    fn reaction(self) -> (u8, u64) {
        match self {
            Self::Pet => (1, 950),
            Self::Treat => (2, 1_300),
            Self::Ball => (3, 950),
            Self::Bell => (1, 1_150),
        }
    }
}

#[derive(Clone, Copy)]
struct Care {
    kind: CareKind,
    token: u64,
    until: u64,
    arrived: bool,
    reported: bool,
    walked: u32,
    replanned: bool,
}

#[derive(Clone)]
struct Resident {
    /// A body's own identity, kept across every change of the process or face
    /// that stands behind it. It is what a reader is watching.
    body: u64,
    actor: Actor,
    /// The application family this body stands for, when it stands for one. A
    /// family outlives the process that happened to be its oldest member, so
    /// the body follows the family rather than the id.
    family: Option<String>,
    state: char,
    cpu: f32,
    phase: f32,
    leader: Option<(u64, i32)>,
    life: Life,
    /// Remaining turns on the accepted walk around an obstacle.
    waypoints: VecDeque<(i32, i32)>,
    last_progress: u64,
    /// Set when a prior frame showed the body at the edge of the village.
    exit_seen: bool,
    mind: Mind,
    care: Option<Care>,
    /// Where the body was actually drawn last, so the next frame can only be a
    /// walking step away: nothing ever snaps across the meadow.
    at: Option<(i32, i32)>,
    travel_fraction: f32,
    home: (i32, i32),
    /// Whether this body belongs to the caves rather than the meadow. The
    /// habitat a body has been given, not where it is drawn, so a walk down to
    /// the caves is one decision rather than a new one on every sample.
    band: bool,
    /// The ground this body has claimed to stand on, if any. A claim outlives
    /// every sample: two bodies can never decide to settle on one spot.
    slot: Option<(i32, i32)>,
    /// How far this body has been pushed aside to keep room around it. It is
    /// part of the simulation, not of one frame's drawing, so it survives every
    /// sample and never jitters.
    nudge: (i32, i32),
    personality: Personality,
}

#[derive(Default)]
pub struct World {
    last: Option<(String, u64, u64)>,
    live: Vec<Resident>,
    positions: Vec<(Id, usize)>,
    /// Counter for bodies, so each one has an identity of its own.
    bodies: u64,
    /// Counter for farewell ghosts, which are drawn but are not bodies.
    ghosts: u64,
    /// When the cosmetic simulation last advanced, so avoidance runs at the
    /// frame rate rather than at the sampling rate.
    simulated: u64,
    /// Bodies reused from the last update, so a face change is not a new body.
    carried: HashSet<Id>,
    /// Why each body left the picture, for the trace: (ms, body, reason).
    events: Vec<(u64, u64, &'static str)>,
    spirits: VecDeque<(u64, Actor)>,
}

pub(crate) fn sprite_style(seed: u64) -> u64 {
    let hash = seed.wrapping_mul(0x9e3779b97f4a7c15);
    hash ^ (hash >> 47) ^ (hash >> 23)
}
pub fn seed(id: Id) -> u64 {
    let mut n = id.start ^ u64::from(id.pid).rotate_left(32);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ (n >> 31)
}

fn app_key(p: &Proc) -> Option<&str> {
    p.app
        .as_ref()
        .map(|app| app.key.as_str())
        .filter(|key| !key.is_empty())
}

fn app_seed(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

pub fn accessory(p: &Proc) -> Option<u32> {
    let hash = sprite_style(app_seed(app_key(p)?));
    Some(0x505050 + (hash as u32 & 0x9f9f9f))
}

#[derive(Default)]
struct Crowd<'a> {
    individuals: Vec<usize>,
    apps: HashMap<&'a str, usize>,
    families: Vec<Family>,
}

enum Family {
    One(usize),
    Many(Vec<usize>),
}

impl<'a> Crowd<'a> {
    fn add(&mut self, key: Option<&'a str>, index: usize) {
        let Some(key) = key else {
            self.individuals.push(index);
            return;
        };
        let group = *self.apps.entry(key).or_insert(self.families.len());
        match self.families.get_mut(group) {
            None => self.families.push(Family::One(index)),
            Some(Family::One(first)) => self.families[group] = Family::Many(vec![*first, index]),
            Some(Family::Many(ps)) => ps.push(index),
        }
    }
}

/// Slots per species: a cold start uses the demand split directly, and a warm
/// village keeps what it already shows unless its own demand fell, so a crowd
/// does not blink out when another species briefly needs one more spot.
fn slots(demand: [usize; 8], previous: &[usize; 8]) -> [usize; 8] {
    let mut target = demand.map(|n| usize::from(n != 0));
    for _ in target.iter().sum::<usize>()..LIVE {
        let Some(i) = (0..8)
            .filter(|&i| target[i] < demand[i] && (i != usize::from(MOLE) || target[i] < 12))
            .max_by_key(|&i| demand[i].saturating_mul(100) / (target[i] + 1))
        else {
            break;
        };
        target[i] += 1;
    }
    if previous.iter().all(|&n| n == 0) {
        return target;
    }
    let mut slots: [usize; 8] = std::array::from_fn(|i| previous[i].min(demand[i]));
    let mut total: usize = slots.iter().sum();
    // A kind the village has never shown still gets a body, paid for by the
    // kind that is holding the most slots beyond what it needs.
    for i in 0..8 {
        if demand[i] == 0 || slots[i] > 0 {
            continue;
        }
        if total < LIVE {
            slots[i] = 1;
            total += 1;
        } else if let Some(j) = (0..8)
            .filter(|&j| slots[j] > target[j].max(1))
            .max_by_key(|&j| slots[j] - target[j])
        {
            slots[j] -= 1;
            slots[i] = 1;
        }
    }
    while total < LIVE {
        let Some(i) = (0..8)
            .filter(|&i| slots[i] < demand[i] && (i != usize::from(MOLE) || slots[i] < 12))
            .max_by_key(|&i| target[i].saturating_sub(slots[i]))
        else {
            break;
        };
        if target[i] <= slots[i] {
            break;
        }
        slots[i] += 1;
        total += 1;
    }
    // Extreme churn can ask for every species at once; the village is still
    // bounded, and the kind holding the most gives a slot back.
    while slots.iter().sum::<usize>() > LIVE {
        let Some(j) = (0..8).filter(|&j| slots[j] > 1).max_by_key(|&j| slots[j]) else {
            break;
        };
        slots[j] -= 1;
    }
    debug_assert!(slots.iter().sum::<usize>() <= LIVE);
    slots
}

fn groups(sample: &Sample, previous: &[usize; 8]) -> Vec<(u8, Vec<usize>)> {
    let mut species: [Crowd; 8] = Default::default();
    for (index, p) in sample.procs.iter().enumerate() {
        let i = usize::from(p.kind);
        let crowd = &mut species[if i < 8 { i } else { 0 }];
        crowd.add(app_key(p), index);
    }
    let demand = species
        .each_ref()
        .map(|c| c.individuals.len() + c.apps.len());
    let slots = slots(demand, previous);
    let mut result = Vec::with_capacity(LIVE);
    let age = |&j: &usize| {
        let id = sample.procs[j].id;
        (id.start, id.pid)
    };
    for (i, crowd) in species.into_iter().enumerate() {
        if slots[i] == 0 {
            continue;
        }
        let mut ps = crowd.individuals;
        let mut families = Vec::new();
        for family in crowd.families {
            match family {
                Family::One(j) => ps.push(j),
                Family::Many(mut group) => {
                    group.sort_unstable_by_key(age);
                    families.push(group);
                }
            }
        }
        families.sort_unstable_by_key(|v| (std::cmp::Reverse(v.len()), age(&v[0])));
        let mut remaining = slots[i];
        for family in families {
            if remaining > 1 || demand[i] <= slots[i] {
                result.push((i as u8, family));
                remaining -= 1;
            } else {
                ps.extend(family);
            }
        }
        if ps.is_empty() {
            continue;
        }
        ps.sort_unstable_by_key(age);
        for _ in 1..remaining {
            if let Some(p) = ps.pop() {
                result.push((i as u8, vec![p]));
            }
        }
        result.push((i as u8, ps));
    }
    result
}

#[rustfmt::skip]
const MEADOW: &[(i32, i32)] = &[
    (431, 283), (468, 280), (604, 278),
    (408, 318), (443, 317), (511, 315),
    (204, 336), (238, 331), (273, 333), (310, 328), (344, 332),
    (193, 369), (227, 368), (261, 367), (295, 365), (329, 365),
    (363, 364), (397, 365), (431, 363), (465, 366), (499, 361),
    (211, 406), (245, 401), (279, 403), (313, 398), (347, 403),
    (381, 396), (415, 402), (449, 398), (551, 395),
    (687, 353), (723, 359), (762, 352),
    (709, 393), (741, 399), (773, 406),
];

/// Underground grid used for moles, mirroring `pick_spot`.
const MOLE_MEADOW: &[(i32, i32)] = &[
    (194, 462),
    (227, 462),
    (260, 462),
    (293, 462),
    (326, 462),
    (359, 462),
    (392, 462),
    (425, 462),
    (458, 462),
    (491, 462),
    (524, 462),
    (557, 462),
    (590, 462),
    (623, 462),
    (656, 462),
    (689, 462),
    (722, 462),
    (755, 462),
    (210, 504),
    (243, 504),
    (276, 504),
    (309, 504),
    (342, 504),
    (375, 504),
    (408, 504),
    (441, 504),
    (474, 504),
    (507, 504),
    (540, 504),
    (573, 504),
    (606, 504),
    (639, 504),
    (672, 504),
    (705, 504),
    (738, 504),
    (771, 504),
];

/// The candidates a kind may stand on, before jitter.
fn candidates(kind: u8) -> Vec<(i32, i32)> {
    if kind == MOLE {
        return (0..2)
            .flat_map(|row| (0..18).map(move |col| (194 + col * 33 + row * 16, 462 + row * 42)))
            .collect();
    }
    MEADOW.to_vec()
}

fn centroid(kind: u8) -> (i32, i32) {
    match kind {
        1 => (660, 330),
        2 => (260, 300),
        3 => (590, 285),
        4 => (710, 375),
        MOLE => (480, 480),
        6 => (260, 380),
        _ => (440, 330),
    }
}

/// A spot off the lattice the meadow is anchored on: the anchors keep every
/// resident on walkable ground, the jitter keeps them out of rows, and the
/// choice prefers room around the body so two creatures do not stand in one
/// place.
/// Pull a cosmetic destination onto navigable ground: the same authored terrain
/// the picture is drawn from, so nobody stands in the river, in a house or in
/// the sky.
/// The next point to walk to. A destination that a straight walk cannot reach
/// is approached through the bridge, so a creature crosses where a reader can
/// see it cross instead of grinding against the river bank.
fn step_toward(at: (i32, i32), to: (i32, i32), underground: bool) -> (i32, i32) {
    if crate::terrain::reachable(at, to) || underground {
        return to;
    }
    // Walk to the bridge end on this side, then to the end on the other side,
    // and only then head for the destination. Nothing is ever sent at a target
    // it cannot reach, and no creature walks into the river.
    let (bx, by) = (crate::terrain::BRIDGE_X, crate::terrain::BRIDGE_Y);
    let left_end = walkable(bx - 52, by, false);
    let right_end = walkable(bx + 52, by, false);
    let (near, far) = if at.0 < bx {
        (left_end, right_end)
    } else {
        (right_end, left_end)
    };
    if at == far {
        return if crate::terrain::reachable(at, to) {
            to
        } else {
            at
        };
    }
    if crate::terrain::reachable(at, near) && near != at {
        return near;
    }
    if crate::terrain::reachable(at, far) && far != at {
        return far;
    }
    at
}

fn walkable(x: i32, y: i32, underground: bool) -> (i32, i32) {
    crate::terrain::settle(x, y, underground)
}

/// Minimum spacing between entrances on the same side of the picture.
const LANE: i32 = 32;
/// How many lanes one side of the village has. Bounded, so a crowd queues.
const LANES: i32 = 6;

/// The nearest unoccupied entrance at this edge of the village.
fn free_lane(taken: &[(bool, i32)], left: bool, want: i32) -> Option<i32> {
    let low = crate::terrain::GRASS_TOP + 12;
    let high = crate::terrain::CAVE_BOTTOM - 12;
    let want = want.clamp(low, high);
    let free = |y: i32| {
        taken
            .iter()
            .all(|&(side, ly)| side != left || (ly - y).abs() >= LANE)
    };
    for step in 0..LANES {
        for y in [want + step * LANE, want - step * LANE] {
            if (low..=high).contains(&y) && free(y) {
                return Some(y);
            }
        }
    }
    None
}

/// Prefer a straight walk on the body's own row, then the nearest dry
/// diagonal to the edge. The bridge and cave floor can both carry a walk.
fn exit_target(
    from: (i32, i32),
    left: bool,
    size: i32,
    available: impl Fn(i32) -> bool,
) -> Option<((i32, i32), bool)> {
    use crate::terrain::{CAVE_BOTTOM, CAVE_TOP, GRASS_TOP, W, offstage, sprite_supported};
    let direct = offstage(from.1, left);
    let dx = (direct.0 - from.0).abs().max(1);
    let mut alternate = None;
    for delta in 0..=CAVE_BOTTOM - GRASS_TOP {
        for y in [direct.1 + delta, direct.1 - delta] {
            if !(GRASS_TOP + 6..=CAVE_BOTTOM - 6).contains(&y)
                || (from.1 >= CAVE_TOP) != (y >= CAVE_TOP)
                || !available(y)
            {
                continue;
            }
            alternate.get_or_insert(((direct.0, y), true));
            let columns = if left { 0..=from.0 } else { from.0..=W - 1 };
            if columns.filter(|x| (0..W).contains(x)).all(|x| {
                let rise = (x - from.0).abs() * (y - from.1);
                let row = from.1 + (rise + rise.signum() * (dx / 2)) / dx;
                sprite_supported(x, row, size)
            }) {
                return Some(((direct.0, y), false));
            }
        }
    }
    alternate
}

fn pick_spot(kind: u8, seed: u64, taken: &HashSet<(i32, i32)>, nearby: Option<i32>) -> (i32, i32) {
    let (center, cy) = centroid(kind);
    let cx = nearby.unwrap_or(center);
    if kind == MASCOT && !taken.contains(&(480, 320)) {
        return (480, 320);
    }
    // Room is measured as the gap in both axes, the same distance a reader sees
    // between two creatures, so a jitter can never put two of them in a pile.
    let room = |p: (i32, i32)| {
        taken
            .iter()
            .map(|t| (t.0 - p.0).abs().max((t.1 - p.1).abs()))
            .min()
            .unwrap_or(120)
            .min(120)
    };
    let mut best: Option<((i32, i32), i64)> = None;
    for (n, node) in candidates(kind).into_iter().enumerate() {
        let jitter = behaviour::mix(seed ^ (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let point = (
            node.0 + (jitter % 25) as i32 - 12,
            node.1 + ((jitter >> 21) % 17) as i32 - 8,
        );
        let point = walkable(point.0, point.1, kind == MOLE);
        if !crate::terrain::standable(point.0, point.1) {
            continue;
        }
        let gap = room(point);
        // A jittered spot that crowds a neighbour is no better than the anchor
        // it came from, so it is weighed down until nothing better is left.
        let point = if gap >= 31 || taken.contains(&node) {
            point
        } else {
            node
        };
        if taken.contains(&point) {
            continue;
        }
        let gap = if nearby.is_some() {
            room(point).min(31)
        } else {
            room(point)
        };
        let near = (point.0 - cx).abs() + (point.1 - cy).abs();
        let score = i64::from(gap) * 1_000 - i64::from(near);
        if best.is_none_or(|(_, seen)| score > seen) {
            best = Some((point, score));
        }
    }
    best.map_or((cx, cy), |(point, _)| point)
}

impl Resident {
    fn new(s: &Sample, kind: u8, group: &[usize], (x, y): (i32, i32)) -> Self {
        let rep = &s.procs[group[0]];
        let id = rep.id;
        let seed = seed(id);
        let mut members = if group.len() > 1 {
            Vec::with_capacity(group.len())
        } else {
            Vec::new()
        };
        let mut rss = 0;
        let mut cpu = 0.0_f32;
        let mut io = false;
        let mut gpu = false;
        let mut state = rep.state;
        for &index in group {
            let p = &s.procs[index];
            if group.len() > 1 {
                members.push(p.id);
            }
            rss = rss.max(p.rss);
            if !p.stale {
                cpu = cpu.max(p.cpu.unwrap_or_default()).min(400.0);
                io |= p.io > Some(0);
                gpu |= p.gpu > Some(0);
            }
            if p.state == 'R' || (state != 'R' && p.state == 'D') {
                state = p.state;
            }
        }
        let actor = Actor {
            id,
            body: 0,
            ground: (x, y),
            origin: 0,
            kind,
            x,
            y,
            size: 20 + ((rss >> 20).checked_ilog2().unwrap_or_default() as i32).min(11),
            frame: 0,
            sleep: matches!(state, 'S' | 'I'),
            seed,
            count: group.len(),
            io,
            gpu,
            mood: 0,
            routine: 0,
            life: Life::Active,
            members,
        };
        Self {
            body: 0,
            actor,
            family: rep
                .app
                .as_ref()
                .map(|a| a.key.clone())
                .filter(|k| !k.is_empty()),
            state,
            cpu,
            phase: (seed % 1000) as f32 / 1000.0,
            leader: None,
            life: Life::Active,
            waypoints: VecDeque::new(),
            last_progress: 0,
            exit_seen: false,
            mind: Mind::settled(seed, (x, y), 0),
            home: (x, y),
            band: false,
            slot: None,
            at: None,
            travel_fraction: 0.0,
            care: None,
            nudge: (0, 0),
            personality: Personality::of(seed),
        }
    }

    fn continue_from(&mut self, prev: &Self, elapsed: u64, _ms: u64) {
        let blend = elapsed as f32 / (elapsed as f32 + 700.0);
        self.cpu = prev.cpu + (self.cpu - prev.cpu) * blend;
        self.actor.size = self
            .actor
            .size
            .clamp(prev.actor.size - 1, prev.actor.size + 1);
        self.phase = prev.phase_at(elapsed);
    }

    /// The lane a body uses to come and go: off the picture entirely, at its own
    /// depth, so nothing appears or vanishes while a reader is watching.
    fn edge(&self, from: (i32, i32)) -> (i32, i32) {
        let jitter = (behaviour::mix(self.body.wrapping_add(self.actor.seed)) >> 11) % 130;
        self.edge_at(from, from.1 + jitter as i32 - 35)
    }

    /// The point on the edge of the village at a given lane, on the side of the
    /// river the body lives on, so its lane never has to cross water.
    fn edge_at(&self, from: (i32, i32), lane: i32) -> (i32, i32) {
        let (centre, _) = crate::terrain::river(from.1);
        crate::terrain::offstage(lane, from.0 < centre)
    }

    /// A body that has just come into being walks in from the edge of the
    /// village instead of appearing in the middle of the meadow.
    fn begin_arrival(&mut self, ms: u64, lane: i32) {
        let from = self.edge_at(self.home, lane);
        self.life = Life::Arriving;
        // The placement anchor stays where the body belongs; the walk in lives
        // in the mind, so reduced motion still shows the creature in its place
        // rather than pinned at the edge of the meadow.
        self.actor.x = self.home.0;
        self.actor.y = self.home.1;
        self.nudge = (0, 0);
        self.mind = Mind::settled(self.actor.seed, from, ms);
        self.mind.target = Some(self.home);
        self.mind.pace = 62.0;
        self.mind.start = ms;
        // The walk ends when the body arrives, not when a fixed timer says so:
        // a long lane takes as long as it takes.
        self.mind.until = ms.saturating_add(behaviour::walk_ms(from, self.home, self.mind.pace));
        self.mind.next = u64::MAX;
    }

    /// Wait for an exit at the last drawn position.
    fn queue_departure(&mut self, ms: u64) {
        self.care = None;
        let from = self.drawn(ms);
        self.life = Life::Departing;
        self.actor.x = from.0;
        self.actor.y = from.1;
        self.nudge = (0, 0);
        self.slot = None;
        self.waypoints.clear();
        self.mind = Mind::settled(self.actor.seed, from, ms);
    }

    fn walking_out(&self) -> bool {
        self.life == Life::Departing && self.mind.target.is_some()
    }

    fn begin_departure(&mut self, ms: u64, exit: (i32, i32), wide_exit: bool) {
        let from = self.drawn(ms);
        self.nudge = (0, 0);
        self.waypoints = if wide_exit {
            crate::terrain::route(from, exit, self.actor.size, |_| true).into()
        } else {
            VecDeque::new()
        };
        self.last_progress = ms;
        self.exit_seen = false;
        self.mind = Mind::settled(self.actor.seed, from, ms);
        self.mind.target = Some(exit);
        self.mind.pace = EXIT_PACE;
        self.mind.until =
            ms.saturating_add(behaviour::walk_ms(from, exit, self.mind.pace).max(700));
        self.mind.next = u64::MAX;
    }

    /// Cosmetic state survives a telemetry update. A process update is not a
    /// reason to teleport a resident or restart its routine.
    /// Movement state survives a telemetry update. A body that is matched to
    /// the one drawn last frame keeps its position, its walk, its phase and its
    /// reaction, whatever process now stands behind it: a sample is not a
    /// reason to teleport a resident or restart its routine.
    fn carry(&mut self, prev: &Self) {
        self.actor.seed = prev.actor.seed;
        self.mind = prev.mind;
        self.care = prev.care;
        self.home = prev.home;
        self.personality = prev.personality;
        self.life = prev.life;
        self.nudge = prev.nudge;
        self.at = prev.at;
        self.travel_fraction = prev.travel_fraction;
        self.waypoints.clone_from(&prev.waypoints);
        self.last_progress = prev.last_progress;
        self.exit_seen = prev.exit_seen;
        self.slot = prev.slot;
        self.band = prev.band;
        self.actor.mood = prev.actor.mood;
        self.actor.routine = prev.actor.routine;
    }

    /// Half the width of the ground a sprite covers where it meets the meadow.
    fn footprint(&self) -> i32 {
        (self.actor.size + 1) / 2
    }

    /// Where the body is drawn right now: the same point paint and the pointer
    /// both use.
    /// The position the walk is asking for, before the speed limit.
    fn wanted_at(&self, ms: u64) -> (i32, i32) {
        let at = self.mind.position(ms, self.home);
        if self.walking_out() {
            return at;
        }
        let x = at.0 + self.nudge.0;
        let y = at.1 + self.nudge.1;
        if !(0..crate::terrain::W).contains(&x) {
            return (x, y);
        }
        // Whatever the walk is doing, what is drawn stands on ground a creature
        // may stand on: never inside a wall and never in the river.
        crate::terrain::settle_sprite(x, y, y > 430, self.actor.size)
    }

    /// Where the body actually is: the last accepted position, which is never
    /// more than a walking step from the one before it.
    fn drawn(&self, ms: u64) -> (i32, i32) {
        self.at.unwrap_or_else(|| self.wanted_at(ms))
    }

    /// Whether any part of this body could still be seen. Nothing else decides
    /// when a body is drawn: a creature is in the village's frames until its
    /// whole footprint has left the picture.
    fn on_picture(&self, ms: u64) -> bool {
        if !self.walking_out() || ms < self.mind.start.saturating_add(700) {
            return true;
        }
        let (x, _) = self.drawn(ms);
        let f = self.footprint();
        x + f > 0 && x - f < crate::terrain::W
    }

    /// Retired only once the whole footprint is outside the picture. A timer
    /// never retires a creature a reader can still see.
    fn retired(&self, ms: u64) -> bool {
        self.life == Life::Departing && !self.on_picture(ms)
    }

    /// Where the body is in its life at this instant. A walk-in ends when its
    /// walk ends, whether or not a fresh sample has arrived since.
    fn life_at(&self, ms: u64) -> Life {
        if self.life == Life::Arriving && ms >= self.mind.until && self.fully_inside(ms) {
            Life::Active
        } else {
            self.life
        }
    }

    fn fully_inside(&self, ms: u64) -> bool {
        let edge = self.footprint();
        (edge..crate::terrain::W - edge).contains(&self.drawn(ms).0)
    }

    fn situation(&self) -> Situation {
        Situation {
            busy: self.cpu >= 12.0 && !self.actor.sleep,
            storage: self.actor.io,
            compute: self.actor.gpu,
            sleeping: matches!(self.state, 'S' | 'I'),
            waiting: self.state == 'D',
            stopped: matches!(self.state, 'T' | 't'),
            zombie: self.state == 'Z' || self.actor.kind == 6,
            growth: false,
        }
    }

    fn speed(&self) -> f32 {
        match self.state {
            'T' | 't' => 0.0,
            'D' => 0.6,
            // A sleeping process still has an awake-looking creature: the pace
            // of the walk is cosmetic, not a claim about the process state.
            _ => 1.25 + self.cpu.sqrt() * 0.22,
        }
    }

    /// Walking pace in pixels per second: unhurried, a little faster when the
    /// process behind it is busy.
    fn pace(&self) -> f32 {
        16.0 + 20.0 * self.speed()
    }

    fn start_care(
        &mut self,
        kind: CareKind,
        token: u64,
        target: (i32, i32),
        now: u64,
        route: Vec<(i32, i32)>,
    ) {
        let from = self.drawn(now);
        self.at = Some(from);
        self.nudge = (0, 0);
        self.travel_fraction = 0.0;
        self.waypoints = route.into();
        self.last_progress = now;
        self.slot = Some(target);
        self.mind = Mind::settled(self.actor.seed, from, now);
        self.mind.routine = Routine::Greet;
        self.mind.target = Some(target);
        self.mind.pace = 56.0;
        self.mind.until = now + behaviour::walk_ms(from, target, self.mind.pace);
        self.mind.next = u64::MAX;
        self.care = Some(Care {
            kind,
            token,
            until: now + 5_500,
            arrived: false,
            reported: false,
            walked: 0,
            replanned: false,
        });
    }

    fn finish_care(&mut self, ms: u64) {
        let at = self.drawn(ms);
        self.care = None;
        self.waypoints.clear();
        self.nudge = (0, 0);
        self.mind = Mind::settled(self.actor.seed, at, ms);
        self.mind.next = ms + 350;
        self.slot = Some(at);
    }

    fn reach_care(&mut self, ms: u64, at: (i32, i32)) -> Option<&'static str> {
        let care = self.care.as_mut()?;
        if care.arrived {
            return None;
        }
        care.arrived = true;
        let (mood, duration) = care.kind.reaction();
        care.until = ms + duration;
        self.mind.from = at;
        self.mind.target = None;
        self.mind.until = ms;
        self.mind.react(mood, ms, duration);
        Some(care.kind.arrival())
    }

    fn phase_at(&self, elapsed: u64) -> f32 {
        (self.phase + elapsed as f32 * 0.001 * self.speed()).fract()
    }

    fn display_pose(&self, elapsed: u64, ms: u64) -> (i32, i32) {
        let (x, y) = self.drawn(ms);
        let phase = self.care.map_or_else(
            || self.phase_at(elapsed),
            |care| (care.walked % 16) as f32 / 16.0,
        );
        let wave = (phase - 0.5).abs() * 4.0 - 1.0;
        let bob = match self.state {
            _ if self.care.is_some_and(|care| care.arrived) => 0,
            _ if self.care.is_some() => -(wave.abs() * 1.3).round() as i32,
            'T' | 't' | 'D' => 0,
            _ if self.actor.sleep => (wave * 0.8).round() as i32,
            _ if self.mind.walking(ms) => -(wave.abs() * 1.4).round() as i32,
            _ => (wave * 0.6).round() as i32,
        };
        (x, y + bob)
    }

    fn draw(&self, elapsed: u64, ms: u64, reduced: bool, details: bool) -> Actor {
        let mut a = Actor {
            members: if details {
                self.actor.members.clone()
            } else {
                Vec::new()
            },
            ..self.actor
        };
        a.life = self.life_at(ms);
        a.body = self.body;
        a.ground = if reduced { (a.x, a.y) } else { self.drawn(ms) };
        if reduced {
            return a;
        }
        let phase = self.phase_at(elapsed);
        a.frame = (phase * 4.0) as u8;
        let (x, y) = self.display_pose(elapsed, ms);
        a.x = x;
        a.y = y;
        a.routine = self.mind.routine as u8;
        let blink = (ms.wrapping_add(a.seed % 3_600)) % 4_300 < 140;
        a.mood = match self.mind.current_mood(ms) {
            0 if blink && !a.sleep && !matches!(self.state, 'T' | 't' | 'Z') => 1,
            other => other,
        };
        match self.state {
            'T' | 't' => a.frame = 0,
            'D' => a.frame %= 2,
            _ if !a.sleep && self.mind.walking(ms) => a.frame = ((ms / 170) % 4) as u8,
            _ => (),
        }
        if let Some(care) = self.care {
            a.sleep = false;
            a.frame = if care.arrived {
                0
            } else {
                (care.walked / 4 % 4) as u8
            };
        }
        a
    }
}

impl World {
    pub fn update(&mut self, s: &Sample, ms: u64) {
        self.place(s, ms, |p| p.kind)
    }

    fn start_departures(&mut self, ms: u64) {
        if !self
            .live
            .iter()
            .any(|r| r.life == Life::Departing && !r.walking_out())
        {
            return;
        }
        // Each exit owns its edge lane until the whole sprite is out.
        // The simulation protects occupied space further inland.
        let mut claimed = [(false, 0); BODIES];
        let mut count = 0;
        for r in &self.live {
            if let Some(exit) = r.mind.target
                && r.walking_out()
                && !r.retired(ms)
            {
                claimed[count] = (exit.0 < 0, exit.1);
                count += 1;
            }
        }
        let mut pending = std::array::from_fn::<_, BODIES, _>(|i| i);
        pending[..self.live.len()].sort_unstable_by_key(|&i| {
            let (x, _) = self.live[i].drawn(ms);
            x.min(crate::terrain::W - x)
        });
        for &i in &pending[..self.live.len()] {
            let r = &mut self.live[i];
            if r.life != Life::Departing || r.walking_out() || ms < r.mind.start {
                continue;
            }
            let from = r.drawn(ms);
            let middle = if from.1 >= crate::terrain::CAVE_TOP {
                crate::terrain::W / 2
            } else {
                crate::terrain::river(from.1).0
            };
            let left = from.0 < middle;
            let free = |y: i32| {
                claimed[..count]
                    .iter()
                    .all(|&(side, row)| side != left || (row - y).abs() >= LANE)
            };
            if let Some((exit, detour)) = exit_target(from, left, r.actor.size, free) {
                self.events.push((ms, r.body, "departing: lane claimed"));
                r.begin_departure(ms, exit, detour);
                claimed[count] = (left, exit.1);
                count += 1;
            }
        }
    }

    /// Advance the cosmetic simulation to `ms`. This runs on every drawn frame,
    /// so creatures make room for each other over time instead of only when a
    /// sample arrives. It reads and writes cosmetic state only.
    pub fn simulate(&mut self, ms: u64) {
        if self.last.is_none() || ms <= self.simulated {
            return;
        }
        for resident in &mut self.live {
            if resident.walking_out()
                && let Some((x, _)) = resident.at
                && !(6..crate::terrain::W - 6).contains(&x)
            {
                resident.exit_seen = true;
            }
        }
        // Cover up to three short steps after a slow redraw, so the village
        // behind a panel keeps moving without catching up in a single jump.
        const WALK_STEP_MS: u64 = 120;
        let frame_start =
            std::array::from_fn::<_, BODIES, _>(|i| self.live.get(i).and_then(|r| r.at));
        let mut at = self.simulated.max(ms.saturating_sub(WALK_STEP_MS * 3));
        while at < ms {
            let dt = (ms - at).min(WALK_STEP_MS);
            at += dt;
            self.simulate_step(at, dt, &frame_start);
        }
        self.simulated = ms;
    }

    fn simulate_step(&mut self, ms: u64, dt: u64, frame_start: &[Option<(i32, i32)>; BODIES]) {
        self.start_departures(ms);
        let count = self.live.len().min(BODIES);
        if count == 0 {
            return;
        }
        for resident in &mut self.live {
            if let Some(care) = resident.care
                && ms >= care.until
            {
                resident.finish_care(ms);
                self.events.push((
                    ms,
                    resident.body,
                    if care.arrived {
                        "care: finished"
                    } else {
                        "care: timed out"
                    },
                ));
            }
        }
        let mut walked = [(0i32, 0i32); BODIES];
        let mut offset = [(0i32, 0i32); BODIES];
        let mut gap = [0i32; BODIES];
        let mut grounded = [false; BODIES];
        let mut current = [(0, 0); BODIES];
        let mut sizes = [0; BODIES];
        let mut exiting = [false; BODIES];
        for (slot, resident) in self.live.iter().take(count).enumerate() {
            current[slot] = resident.drawn(ms);
            sizes[slot] = resident.actor.size;
            exiting[slot] = resident.walking_out();
            walked[slot] = if exiting[slot] || resident.care.is_some() {
                current[slot]
            } else {
                resident.mind.position(ms, resident.home)
            };
            // Room made in an earlier frame is given back a little at a time:
            // a body only steps aside for as long as somebody is in its way,
            // and never keeps a shove that a new walk no longer needs.
            offset[slot] = (relax(resident.nudge.0), relax(resident.nudge.1));
            gap[slot] = (resident.actor.size * 3 / 4).clamp(12, 26);
            // Inside the picture every body keeps its footing; off it, on a
            // lane, there is no ground to keep to.
            grounded[slot] = (0..crate::terrain::W).contains(&walked[slot].0);
        }
        // Everyone steps out of everyone else's way, a few times over, until
        // the crowd settles: one pass leaves a pair that a third body pushed
        // back into each other, and that pair is what a reader sees standing in
        // one place. Bounded at ten rounds and two axes of clearance.
        for _ in 0..10 {
            let mut moved = false;
            for i in 0..count {
                for j in (i + 1)..count {
                    let need = ((gap[i] + gap[j]) / 2).max(SPACE);
                    let (xi, yi) = (walked[i].0 + offset[i].0, walked[i].1 + offset[i].1);
                    let (xj, yj) = (walked[j].0 + offset[j].0, walked[j].1 + offset[j].1);
                    let dx = xj - xi;
                    let dy = yj - yi;
                    if dx.abs() >= need || dy.abs() >= need {
                        continue;
                    }
                    // Step apart along the axis that is already the more open
                    // one, so making room costs the least movement. Each round
                    // moves both bodies, and the rounds repeat until the pair is
                    // clear or nothing moves any more.
                    let across = dx.abs() >= dy.abs();
                    let (seen, dir) = if across {
                        (dx.abs(), if dx >= 0 { 1 } else { -1 })
                    } else {
                        (dy.abs(), if dy >= 0 { 1 } else { -1 })
                    };
                    let push = need - seen;
                    let (ux, uy) = if across { (dir, 0) } else { (0, dir) };
                    for (i, j, dir) in [(i, j, -1), (j, i, 1)] {
                        if !exiting[i] {
                            let step = if exiting[j] { push } else { (push + 1) / 2 };
                            let old = offset[i];
                            offset[i].0 = (old.0 + dir * ux * step).clamp(-MAX_NUDGE, MAX_NUDGE);
                            offset[i].1 = (old.1 + dir * uy * step).clamp(-MAX_NUDGE, MAX_NUDGE);
                            moved |= offset[i] != old;
                        }
                    }
                }
            }
            if !moved {
                break;
            }
        }
        if let Some(path) = std::env::var_os("MOCHIDA_SIM_TRACE") {
            use std::io::Write as _;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                for i in 0..count {
                    for j in (i + 1)..count {
                        let dx = (walked[j].0 + offset[j].0 - walked[i].0 - offset[i].0).abs();
                        let dy = (walked[j].1 + offset[j].1 - walked[i].1 - offset[i].1).abs();
                        if dx < 9 && dy < 9 {
                            let _ = writeln!(
                                file,
                                "{ms} deep {} {:?} life {} nudge {:?} walk {:?} ground {} | {} {:?} life {} nudge {:?} walk {:?} ground {}",
                                self.live[i].body,
                                offset[i],
                                self.live[i].life.index(),
                                self.live[i].nudge,
                                walked[i],
                                u8::from(grounded[i]),
                                self.live[j].body,
                                offset[j],
                                self.live[j].life.index(),
                                self.live[j].nudge,
                                walked[j],
                                u8::from(grounded[j])
                            );
                        }
                    }
                }
            }
        }
        let step = (dt as i32 * 90 / 1000).clamp(1, 12);
        for (slot, resident) in self.live.iter_mut().take(count).enumerate() {
            if exiting[slot] || resident.care.is_some() {
                continue;
            }
            let want = (
                offset[slot].0.clamp(-MAX_NUDGE, MAX_NUDGE),
                offset[slot].1.clamp(-MAX_NUDGE, MAX_NUDGE),
            );
            resident.nudge.0 += (want.0 - resident.nudge.0).clamp(-step, step);
            resident.nudge.1 += (want.1 - resident.nudge.1).clamp(-step, step);
            if !grounded[slot] {
                continue;
            }
            // Whatever ground the step aside lands on is where the body stands:
            // beside water the step follows the bank instead of being dropped,
            // which is what left a pair standing in one place before. A body
            // whose walk crosses a house is put back on the ground it may stand
            // on, so nothing is ever drawn inside a wall.
            let walk = walked[slot];
            let wanted = (walk.0 + resident.nudge.0, walk.1 + resident.nudge.1);
            let landed = walkable(wanted.0, wanted.1, walk.1 > 430);
            resident.nudge.0 = (landed.0 - walk.0).clamp(-MAX_NUDGE, MAX_NUDGE);
            resident.nudge.1 = (landed.1 - walk.1).clamp(-MAX_NUDGE, MAX_NUDGE);
        }
        // Every body advances by at most a walking step, whatever the walk or a
        // deadline says: a creature never jumps across the meadow, and one on
        // its way out keeps walking until its whole footprint is off the
        // picture rather than snapping to the edge when a timer runs out.
        // Bodies on their way in or out are placed first, so a resident makes
        // room for a walk that is already under way rather than blocking it.
        let mut order = std::array::from_fn::<_, BODIES, _>(|i| i);
        order[..count].sort_unstable_by_key(|&i| {
            let resident = &self.live[i];
            (
                !exiting[i],
                resident.life != Life::Arriving,
                resident.life != Life::Departing,
                resident.body,
            )
        });
        let mut replanned = false;
        let mut placed = [(0, 0); BODIES];
        for (index, &slot) in order[..count].iter().enumerate() {
            let resident = &mut self.live[slot];
            if resident.at.is_none() {
                let from = if resident.life == Life::Arriving || resident.walking_out() {
                    resident.mind.from
                } else {
                    resident.wanted_at(ms.saturating_sub(dt))
                };
                resident.at = Some(from);
            }
            if resident.care.is_some_and(|care| care.arrived) {
                placed[index] = current[slot];
                continue;
            }
            let want = resident
                .waypoints
                .front()
                .copied()
                .unwrap_or_else(|| resident.wanted_at(ms));
            let pace = if resident.care.is_some() {
                let from = current[slot];
                let away = (want.0 - from.0).abs().max((want.1 - from.1).abs());
                let elapsed = ms.saturating_sub(resident.mind.start);
                let ramp = (elapsed as f32 / 280.0).clamp(0.25, 1.0);
                let arrival = if resident.waypoints.len() == 1 {
                    (away as f32 / 14.0).clamp(0.25, 1.0)
                } else {
                    1.0
                };
                resident.mind.pace * ramp.min(arrival)
            } else {
                resident.mind.pace.max(resident.pace()).max(36.0)
            };
            let distance = (pace * dt as f32 / 1000.0 + resident.travel_fraction).min(40.0);
            let step = distance as i32;
            resident.travel_fraction = distance.fract();
            if step == 0 {
                placed[index] = resident.drawn(ms);
                continue;
            }
            let next = match resident.at {
                None => want,
                Some(old) => {
                    let dx = want.0 - old.0;
                    let dy = want.1 - old.1;
                    let far = dx.abs().max(dy.abs());
                    if far <= step {
                        want
                    } else {
                        (old.0 + dx * step / far, old.1 + dy * step / far)
                    }
                }
            };
            // Whatever route the step took, it lands on ground a creature may
            // stand on: never inside a wall, never in the river.
            // Which half of the village the body belongs to is its habitat, not
            // the row it happens to be crossing: a meadow creature near the
            // cave line is not pulled down into the caves.
            let underground = resident.band || resident.home.1 > 430;
            let (top, bottom) = if underground {
                (crate::terrain::CAVE_TOP, crate::terrain::CAVE_BOTTOM)
            } else {
                (crate::terrain::GRASS_TOP, crate::terrain::CAVE_TOP - 2)
            };
            let stands =
                |p: (i32, i32)| crate::terrain::sprite_supported(p.0, p.1, resident.actor.size);
            let ground = |p: (i32, i32)| {
                if stands(p) {
                    p
                } else {
                    crate::terrain::settle_sprite(p.0, p.1, underground, resident.actor.size)
                }
            };
            let clear_segment = |from: (i32, i32), to: (i32, i32)| {
                let dx = to.0 - from.0;
                let dy = to.1 - from.1;
                let distance = dx.abs().max(dy.abs());
                stands(to)
                    && (1..distance)
                        .all(|i| stands((from.0 + dx * i / distance, from.1 + dy * i / distance)))
            };
            let clear_space = |from: (i32, i32), to: (i32, i32)| {
                current[..count].iter().enumerate().all(|(other, &p)| {
                    if other == slot {
                        return true;
                    }
                    let gap = |a: (i32, i32)| (a.0 - p.0).abs().max((a.1 - p.1).abs());
                    // Give each pair enough ground for both bodies, plus
                    // the vertical pixel animation on their displayed poses.
                    let clearance = ((sizes[slot] + sizes[other]) * 3 + 7) / 8 + 2;
                    gap(to) >= clearance.max(17) || gap(to) >= gap(from)
                })
            };
            let clear_step = |from, to| {
                clear_segment(from, to)
                    && frame_start[slot]
                        .is_none_or(|start| start == from || clear_segment(start, to))
                    && clear_space(from, to)
            };
            let landed = ground(next);
            let next = if let Some(old) = resident.at {
                let dx = landed.0 - old.0;
                let dy = landed.1 - old.1;
                let distance = dx.abs().max(dy.abs()).max(step);
                let x = old.0 + dx * step / distance;
                let y = old.1 + dy * step / distance;
                [(x, y), (x, old.1), (old.0, y)]
                    .into_iter()
                    .find(|&position| position != old && clear_step(old, position))
                    .unwrap_or(old)
            } else {
                landed
            };
            let next = if !exiting[slot]
                && resident.care.is_none()
                && let Some(old) = resident.at
            {
                let penalty = |p: (i32, i32)| {
                    placed[..index]
                        .iter()
                        .map(|q| {
                            let gap = (q.0 - p.0).abs().max((q.1 - p.1).abs());
                            (SPACE - gap).max(0).pow(2)
                        })
                        .sum::<i32>()
                };
                let gap = penalty(next);
                if gap == 0 {
                    next
                } else {
                    // Give way to bodies already placed, even if a short step
                    // only makes the overlap smaller this frame.
                    let mut best = old;
                    let mut lowest = penalty(old);
                    if gap <= lowest {
                        best = next;
                        lowest = gap;
                    }
                    let stride = step;
                    let top = top.min(old.1);
                    let bottom = bottom.max(old.1);
                    for (dx, dy) in [
                        (0, -stride),
                        (0, stride),
                        (-stride, 0),
                        (stride, 0),
                        (-stride, -stride),
                        (-stride, stride),
                        (stride, -stride),
                        (stride, stride),
                    ] {
                        let p = (old.0 + dx, (old.1 + dy).clamp(top, bottom));
                        if (0..crate::terrain::W).contains(&old.0)
                            && !(0..crate::terrain::W).contains(&p.0)
                        {
                            continue;
                        }
                        let score = penalty(p);
                        if score < lowest && clear_step(old, p) {
                            best = p;
                            lowest = score;
                        }
                    }
                    best
                }
            } else {
                next
            };
            // A body on its way out only ever gets closer to its edge. Two
            // steps forward and one back is what a creature that cannot make up
            // its mind looks like, and the small steps also hid a real stall
            // from the no-progress check below: every wobble read as progress.
            let next = match (exiting[slot], resident.mind.target, resident.at) {
                (true, Some(exit), Some(old)) => {
                    let step = next.0 - old.0;
                    let toward = (exit.0 - old.0).signum();
                    if toward != 0 && step != 0 && step.signum() != toward {
                        old
                    } else {
                        next
                    }
                }
                _ => next,
            };
            // A departure gets a rendered frame at the edge even when this
            // redraw advances several steps of the walk.
            let next = if exiting[slot] && !resident.exit_seen {
                let foot = resident.footprint();
                (next.0.clamp(1 - foot, crate::terrain::W + foot - 1), next.1)
            } else {
                next
            };
            if (exiting[slot] || !resident.waypoints.is_empty())
                && let Some(old) = resident.at
            {
                if next != old {
                    resident.last_progress = ms;
                } else if !replanned
                    && resident.care.is_none_or(|care| !care.replanned)
                    && ms.saturating_sub(resident.last_progress) >= 600
                    && let Some(target) = resident.mind.target
                {
                    replanned = true;
                    if let Some(care) = &mut resident.care {
                        care.replanned = true;
                    }
                    resident.last_progress = ms;
                    let route = crate::terrain::route(old, target, resident.actor.size, |p| {
                        clear_space(old, p)
                    });
                    if route.is_empty() && exiting[slot] {
                        // Another queued creature can have the clearer way.
                        // Release the lane and retry from this accepted pose.
                        resident.queue_departure(ms);
                        resident.mind.start = ms + 900;
                    } else if !route.is_empty() {
                        resident.waypoints = route.into();
                    }
                }
            }
            if let Some(care) = &mut resident.care {
                care.walked += (next.0 - current[slot].0)
                    .abs()
                    .max((next.1 - current[slot].1).abs()) as u32;
            }
            placed[index] = next;
            current[slot] = next;
            resident.at = Some(next);
            if resident.waypoints.front() == Some(&next) {
                resident.waypoints.pop_front();
                if resident.waypoints.is_empty()
                    && let Some(event) = resident.reach_care(ms, next)
                {
                    self.events.push((ms, resident.body, event));
                }
            }
        }
    }
    pub fn place(&mut self, s: &Sample, ms: u64, habitat: impl Fn(&Proc) -> u8) {
        if self
            .last
            .as_ref()
            .is_some_and(|(boot, time, at)| boot != &s.boot || s.time < *time || ms < *at)
        {
            *self = Self::default();
        }
        if self.last.is_some()
            && (s.degraded
                || s.enumeration_incomplete
                || (s.identity_incomplete && s.procs.is_empty()))
        {
            // Membership in a partial snapshot cannot confirm an exit. Hold
            // the current identities while the village continues to animate.
            self.trace(s.time, ms);
            return;
        }
        self.farewells(s, ms);
        #[cfg(debug_assertions)]
        let leaving: Vec<(u64, (i32, i32))> = self
            .live
            .iter()
            .filter(|r| r.life == Life::Departing && !r.retired(ms))
            .map(|r| (r.body, r.drawn(ms)))
            .collect();
        // A body that has finished walking out is gone; until then it is still
        // part of the village and still holds its place in the population.
        self.live
            // A body leaves the village when it has walked off the picture, not
            // when a timer says its walk should have ended: stepping around
            // somebody on the way out may take a little longer, and a departure
            // that ends in the middle of the meadow is a disappearance.
            .retain(|r| {
                let gone = r.retired(ms);
                if gone {
                    self.events.push((ms, r.body, "retired: walked out"));
                }
                !gone
            });
        let elapsed = self.last.as_ref().map_or(0, |last| ms - last.2);
        let mut occupied = HashSet::with_capacity(LIVE);
        let mut batches = Vec::with_capacity(LIVE);
        let previous: [usize; 8] = std::array::from_fn(|k| {
            self.live
                .iter()
                .filter(|r| r.life != Life::Departing && usize::from(r.actor.kind) == k)
                .count()
        });
        for (kind, mut ps) in groups(s, &previous) {
            // A group keeps the member that already had a body when that member
            // is still there, so growing or shrinking a crowd never swaps the
            // creature standing in the village for a different one. Choosing the
            // face before the lookup is what lets it carry its routine over.
            if ps.len() > 1
                && let Some(at) = ps.iter().position(|&i| {
                    self.live
                        .iter()
                        .any(|r| r.actor.kind == kind && r.actor.id == s.procs[i].id)
                })
            {
                ps.swap(0, at);
            }
            batches.push((kind, habitat(&s.procs[ps[0]]), ps));
        }
        // Bodies are matched in strict order of confidence: the process that
        // already owns a body first, then its application family, and only then
        // a crowd that shares members. Later groups can never take a body that
        // an earlier group owns by identity.
        let mut matched: Vec<Option<usize>> = vec![None; batches.len()];
        let mut taken: HashSet<u64> = HashSet::with_capacity(LIVE);
        for (bi, (_, _, ps)) in batches.iter().enumerate() {
            let face = s.procs[ps[0]].id;
            if let Some(at) = (0..self.live.len()).find(|&i| {
                let r = &self.live[i];
                !taken.contains(&r.body) && r.life != Life::Departing && r.actor.id == face
            }) {
                matched[bi] = Some(at);
                taken.insert(self.live[at].body);
            }
        }
        for (bi, (_, _, ps)) in batches.iter().enumerate() {
            if matched[bi].is_some() {
                continue;
            }
            let Some(key) = app_key(&s.procs[ps[0]]) else {
                continue;
            };
            if let Some(at) = (0..self.live.len()).find(|&i| {
                let r = &self.live[i];
                !taken.contains(&r.body)
                    && r.life != Life::Departing
                    && r.family.as_deref() == Some(key)
            }) {
                matched[bi] = Some(at);
                taken.insert(self.live[at].body);
            }
        }
        // A crowd of unresolved processes has no family to follow, so it follows
        // the members it shares with a body already drawn: the face can change
        // without the creature moving.
        for (bi, (_, _, ps)) in batches.iter().enumerate() {
            if matched[bi].is_some() || ps.len() > 512 {
                continue;
            }
            let mut best: Option<(usize, usize)> = None;
            for (i, r) in self.live.iter().enumerate() {
                if taken.contains(&r.body)
                    || r.life == Life::Departing
                    || r.actor.members.len() > 512
                {
                    continue;
                }
                let shared = ps
                    .iter()
                    .filter(|j| r.actor.members.contains(&s.procs[**j].id))
                    .count();
                if shared * 2 <= r.actor.members.len().max(ps.len()) {
                    continue;
                }
                if best.is_none_or(|(_, seen)| shared > seen) {
                    best = Some((i, shared));
                }
            }
            if let Some((i, _)) = best {
                matched[bi] = Some(i);
                taken.insert(self.live[i].body);
            }
        }
        let batches: Vec<_> = batches
            .into_iter()
            .zip(matched)
            .map(|((kind, home, ps), at)| (kind, home, ps, at.map(|i| &self.live[i])))
            .collect();
        for (_, _, _, old) in &batches {
            if let Some(r) = old {
                occupied.insert((r.actor.x, r.actor.y));
            }
        }
        // A body near the edge owns room for its current walk, whether it
        // is entering or preparing to clear the picture.
        let mut lanes = Vec::with_capacity(BODIES);
        for resident in &self.live {
            let (x, y) = resident.drawn(ms);
            if (60..crate::terrain::W - 60).contains(&x) {
                continue;
            }
            if resident.life_at(ms) == Life::Arriving {
                let (x, y) = resident.mind.from;
                lanes.push((x <= 0, y));
            } else if resident.walking_out() {
                lanes.push((x <= crate::terrain::W / 2, y));
            }
        }
        let mut carried = HashSet::with_capacity(LIVE);
        let mut population = self.live.len();
        let mut positions = vec![(Id::default(), 0); s.procs.len()];
        let mut live = Vec::with_capacity(batches.len());
        let mut representatives = Vec::with_capacity(batches.len());
        for (kind, home, ps, old) in batches {
            let rep = &s.procs[ps[0]];
            let id = rep.id;
            let (x, y) = old
                .map(|r| (r.actor.x, r.actor.y))
                .or_else(|| {
                    self.position(id).filter(|p| {
                        !occupied.contains(p)
                            && (p.1 > 430) == (home == MOLE)
                            && (*p != (480, 320) || home == MASCOT)
                    })
                })
                .unwrap_or_else(|| {
                    let target = app_key(rep).map_or_else(|| seed(id), app_seed);
                    pick_spot(home, target, &occupied, None)
                });
            occupied.insert((x, y));
            for &i in &ps {
                positions[i] = (s.procs[i].id, live.len());
            }
            let mut resident = Resident::new(s, kind, &ps, (x, y));
            resident.band = home == MOLE;
            // Only a new body needs a settled anchor here. Matched bodies
            // keep their own claims until a habitat change reserves a new one.
            if old.is_none() {
                let spot = crate::terrain::settle_sprite(x, y, home == MOLE, resident.actor.size);
                occupied.insert(spot);
                resident.mind.from = spot;
                resident.home = spot;
                resident.actor.x = spot.0;
                resident.actor.y = spot.1;
            }
            resident.body = old.map_or_else(
                || {
                    self.bodies = self.bodies.wrapping_add(1);
                    self.bodies
                },
                |prev| prev.body,
            );
            if let Some(prev) = old {
                carried.insert(prev.actor.id);
                resident.continue_from(prev, elapsed, ms);
                resident.carry(prev);
                let reclassified = prev.actor.kind != kind || prev.band != (home == MOLE);
                if resident.care.is_some()
                    && (reclassified
                        || id != prev.actor.id
                        || resident.actor.members != prev.actor.members)
                {
                    resident.finish_care(ms);
                    self.events
                        .push((ms, resident.body, "care: identity changed"));
                }
                if reclassified {
                    // The village classifies this process differently now, but
                    // it is the same body: it keeps its identity, its place in
                    // the frame, its walk, its mood and its reactions, and it
                    // walks to where its new kind lives rather than jumping.
                    // The walk is chosen once, from where the body is drawn, so
                    // a sample arriving mid-walk does not restart it.
                    let at = resident.drawn(ms);
                    let moving_habitat = prev.band != (home == MOLE);
                    let spot = pick_spot(
                        home,
                        resident.actor.seed,
                        &occupied,
                        moving_habitat.then_some(at.0),
                    );
                    let spot = crate::terrain::settle_sprite(
                        spot.0,
                        spot.1,
                        home == MOLE,
                        resident.actor.size,
                    );
                    occupied.insert(spot);
                    resident.actor.kind = kind;
                    resident.home = spot;
                    resident.slot = None;
                    resident.band = home == MOLE;
                    let target = spot;
                    resident.waypoints =
                        crate::terrain::route(at, target, resident.actor.size, |_| true).into();
                    resident.last_progress = ms;
                    resident.mind.from = at;
                    resident.mind.target = Some(target);
                    resident.mind.pace =
                        resident
                            .pace()
                            .max(if moving_habitat { 104.0 } else { 58.0 });
                    resident.mind.start = ms;
                    resident.mind.until =
                        ms.saturating_add(behaviour::walk_ms(at, target, resident.mind.pace));
                    resident.mind.next = resident.mind.until;
                }
            } else if self.last.is_some() {
                // A new body walks in from the edge of the village. Only the
                // very first sample places a village in one go, and that is the
                // moment the window opens rather than a change while watching.
                if population >= BODIES {
                    // The meadow is full. This one waits off the picture for a
                    // place, rather than pushing a body out of the village.
                    for &i in &ps {
                        positions[i].1 = usize::MAX;
                    }
                    continue;
                }
                let natural = resident.edge(resident.home);
                let Some(lane) = free_lane(&lanes, natural.0 <= 0, natural.1) else {
                    // Every lane on that side is busy: this creature waits its
                    // turn off the picture instead of sharing somebody's road.
                    for &i in &ps {
                        positions[i].1 = usize::MAX;
                    }
                    continue;
                };
                lanes.push((natural.0 <= 0, lane));
                resident.begin_arrival(ms, lane);
                population += 1;
            }
            representatives.push(ps[0]);
            live.push(resident);
        }
        // A creature that is not in the village yet answers no lookups.
        positions.retain(|e| e.1 != usize::MAX);
        let sorted = positions
            .windows(2)
            .all(|pair| pair[0].0.pid < pair[1].0.pid);
        if !sorted {
            positions.sort_unstable_by_key(|v| v.0);
        }
        let mut links = (!sorted).then(|| parents(s));
        let centers: Vec<_> = live.iter().map(|r| (r.actor.x, r.actor.y)).collect();
        for (resident, process) in live.iter_mut().zip(representatives) {
            let a = &resident.actor;
            let parent = representative_parent(s, process, &mut links)
                .map(|i| s.procs[i].id)
                .and_then(|id| index(&positions, id).map(|i| (id, centers[i])))
                .filter(|&(_, (px, py))| (px, py) != (a.x, a.y) && (py > 430) == (a.y > 430));
            if let Some((id, (px, py))) = parent
                && (px - a.x).abs() <= 100
                && (py - a.y).abs() <= 50
            {
                resident.leader = Some((seed(id), (px - a.x).signum()));
            }
        }
        self.behave(&mut live, ms);
        let visible_positions = positions.len();
        // A body losing its place still owns its identity and population slot.
        // An arrival completes its walk before joining the departure queue.
        for prev in &self.live {
            if live.iter().any(|r| r.body == prev.body) {
                continue;
            }
            let entering =
                prev.life == Life::Arriving && !(0..crate::terrain::W).contains(&prev.drawn(ms).0);
            let unreadable = |id: Id| s.unreadable_pids.binary_search(&id.pid).is_ok();
            let unobserved =
                unreadable(prev.actor.id) || prev.actor.members.iter().copied().any(unreadable);
            if unobserved {
                // Restore the non-observed rows without replacing any address
                // that this sample assigned to another represented body.
                for id in std::iter::once(prev.actor.id).chain(prev.actor.members.iter().copied()) {
                    if index(&positions[..visible_positions], id).is_none()
                        && !positions[visible_positions..]
                            .iter()
                            .any(|&(seen, _)| seen == id)
                    {
                        positions.push((id, live.len()));
                    }
                }
                live.push(prev.clone());
            } else if prev.life == Life::Departing || entering {
                live.push(prev.clone());
            } else {
                let mut waiting = prev.clone();
                if waiting.care.is_some() {
                    self.events
                        .push((ms, waiting.body, "care: resident departed"));
                }
                waiting.queue_departure(ms);
                self.events.push((ms, waiting.body, "queued: process gone"));
                live.push(waiting);
            }
        }
        #[cfg(debug_assertions)]
        for (body, at) in &leaving {
            assert!(
                live.iter().any(|r| r.body == *body),
                "a body on its way out at {at:?} was dropped from the village"
            );
        }
        // Arrivals are admitted only when the village has room and only from a
        // free lane, and exits are booked through the same lanes, so the list is
        // bounded by construction: no visible body is ever deleted to make room.
        debug_assert!(live.len() <= BODIES, "the village outgrew its bounds");
        if positions.len() != visible_positions {
            positions.sort_unstable_by_key(|p| p.0);
        }
        self.positions = positions;
        self.live = live;
        self.start_departures(ms);
        self.carried = carried;
        if self.events.len() > BODIES * 8 {
            self.events.drain(..self.events.len() - BODIES * 8);
        }
        self.trace(s.time, ms);
        self.last = Some((s.boot.clone(), s.time, ms));
    }

    /// One JSON line per update when MOCHIDA_TRACE names a file: which bodies
    /// are drawn, which members they stand for, and which are drifting away.
    /// Only diagnostics; nothing in the village reads it.
    /// Why bodies left the picture since the last call, drained for the frame
    /// trace so a disappearance can be explained and not merely counted.
    pub fn take_events(&mut self) -> Vec<(u64, u64, &'static str)> {
        std::mem::take(&mut self.events)
    }

    fn trace(&mut self, time: u64, ms: u64) {
        let Some(path) = std::env::var_os("MOCHIDA_TRACE") else {
            return;
        };
        use std::fmt::Write as _;
        use std::io::Write as _;
        let mut line = format!("{{\"time\":{time},\"ms\":{ms},\"live\":[");
        for (i, r) in self.live.iter().enumerate() {
            if i > 0 {
                line.push(',');
            }
            let a = &r.actor;
            let _ = write!(
                line,
                "{{\"body\":{},\"pid\":{},\"start\":{},\"kind\":{},\"count\":{},\"x\":{},\"y\":{},\"members\":{}}}",
                r.body,
                a.id.pid,
                a.id.start,
                a.kind,
                a.count,
                a.x,
                a.y,
                a.members.len()
            );
        }
        line.push_str("],\"leaving\":[");
        for (i, (_, a)) in self.spirits.iter().enumerate() {
            if i > 0 {
                line.push(',');
            }
            let _ = write!(line, "{{\"pid\":{},\"start\":{}}}", a.id.pid, a.id.start);
        }
        line.push_str("],\"events\":[");
        for (i, (at, body, why)) in self.events.iter().enumerate() {
            if i > 0 {
                line.push(',');
            }
            let _ = write!(line, "[{at},{body},\"{why}\"]");
        }
        line.push_str("]}\n");
        self.events.clear();
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }

    /// Staggered cosmetic decisions. Every resident keeps its own cadence, so
    /// the village never moves in lockstep, and no decision looks at any state
    /// that is not already part of the observation or the cosmetic layer.
    fn behave(&mut self, live: &mut [Resident], ms: u64) {
        if live.is_empty() {
            return;
        }
        let mut settled = [(0, 0); BODIES];
        let mut claimed: [Option<(i32, i32)>; BODIES] = [None; BODIES];
        let count = live.len().min(BODIES);
        for (slot, resident) in live.iter().take(count).enumerate() {
            settled[slot] = resident
                .mind
                .target
                .unwrap_or_else(|| resident.mind.position(ms, resident.home));
            claimed[slot] = resident.slot;
        }
        for (i, resident) in live.iter_mut().enumerate() {
            // A body that is still walking in or out follows the path it was
            // given; it does not take a new decision on the way.
            if resident.life != Life::Active {
                if resident.life_at(ms) == Life::Active {
                    resident.life = Life::Active;
                    resident.mind.next = resident
                        .mind
                        .until
                        .saturating_add(behaviour::stagger(resident.actor.seed, ms / 1_000));
                }
                continue;
            }
            if resident.care.is_some() || ms < resident.mind.next || !resident.waypoints.is_empty()
            {
                continue;
            }
            let at = resident.mind.position(ms, resident.home);
            let at_now = resident.mind.position(ms, resident.home);
            let underground = resident.actor.kind == MOLE || at_now.1 > 430;
            let nodes: &[(i32, i32)] = if underground { MOLE_MEADOW } else { MEADOW };
            let mut mind = behaviour::decide(
                resident.actor.seed,
                resident.personality,
                resident.situation(),
                ms,
                at,
                nodes,
                &settled[..count],
            );
            if let Some(picked) = mind.target {
                // The anchors say where a resident may stand; the jitter keeps
                // them off the lattice, and a spot already crowded by a
                // neighbour is passed over so nobody walks into somebody's
                // place and stands on them. A destination on the far bank is
                // reached by walking to the bridge first, so a body never
                // stands still rejecting places it cannot get to.
                // A resident only ever settles on ground nobody else has
                // claimed, and the claim is kept until it decides to move on.
                let mut target = at;
                let mut claim = None;
                for attempt in 0..6 {
                    let salt =
                        behaviour::mix(resident.actor.seed ^ ms.rotate_left(23) ^ (attempt as u64));
                    let spot = walkable(
                        picked.0 + (salt % 19) as i32 - 9,
                        picked.1 + ((salt >> 17) % 13) as i32 - 6,
                        underground,
                    );
                    let step = step_toward(at, spot, underground);
                    let free = (0..count).all(|other| match claimed[other] {
                        None => true,
                        Some(taken) => {
                            (taken.0 - spot.0).abs() >= RESERVE
                                || (taken.1 - spot.1).abs() >= RESERVE
                        }
                    });
                    if free {
                        claim = Some(spot);
                    }
                    target = step;
                    if step != at {
                        break;
                    }
                }
                if let Some(spot) = claim {
                    // The claim is the place, even if this step only walks
                    // towards the bridge to get there.
                    resident.slot = Some(spot);
                    claimed[i] = Some(spot);
                    if target != spot && crate::terrain::reachable(at, spot) {
                        target = spot;
                    }
                }
                mind.target = Some(target);
                mind.pace = resident.pace();
                mind.until = ms.saturating_add(behaviour::walk_ms(at, target, mind.pace));
            }
            // Keep an active reaction (petting, a treat) alive across a
            // routine change.
            let mood = resident.mind.current_mood(ms);
            if mood != 0 {
                mind.react(mood, ms, resident.mind.mood_until.saturating_sub(ms));
            }
            resident.mind = mind;
            resident.mind.next = resident.mind.next.max(ms.saturating_add(400));
            // Reserve the destination of the walk that was just decided, so a
            // resident deciding later in this same pass cannot choose it too.
            settled[i] = resident
                .mind
                .target
                .unwrap_or_else(|| resident.mind.position(ms, resident.home));
        }
    }

    fn farewells(&mut self, sample: &Sample, ms: u64) {
        let present: HashSet<_> = sample.procs.iter().map(|p| p.id).collect();
        self.spirits
            .retain(|(at, a)| ms - at < FAREWELL_MS && !present.contains(&a.id));
        if !sample.degraded && !sample.enumeration_incomplete {
            let mut departures: [Option<Id>; BODIES] = [None; BODIES];
            for &(id, group) in &self.positions {
                if !present.contains(&id)
                    && sample.unreadable_pids.binary_search(&id.pid).is_err()
                    && departures[group].is_none_or(|old| id.start < old.start)
                {
                    departures[group] = Some(id);
                }
            }
            for (r, departed) in self.live.iter().zip(departures) {
                let (x, y) = r.display_pose(
                    ms.saturating_sub(self.last.as_ref().map_or(ms, |p| p.2)),
                    ms,
                );
                if let Some(id) = departed
                    && r.on_picture(ms)
                    && (1 - r.footprint()..crate::terrain::W + r.footprint()).contains(&x)
                {
                    if self.spirits.len() == SPIRITS {
                        self.spirits.pop_front();
                    }
                    self.ghosts = self.ghosts.wrapping_add(1);
                    self.spirits.push_back((
                        ms,
                        Actor {
                            id,
                            body: GHOST | self.ghosts,
                            ground: (x, y),
                            origin: r.body,
                            kind: FAREWELL,
                            x,
                            y,
                            mood: 1,
                            routine: 8,
                            size: 20,
                            frame: 0,
                            sleep: false,
                            seed: seed(id),
                            count: 1,
                            io: false,
                            gpu: false,
                            life: Life::Departing,
                            members: Vec::new(),
                        },
                    ));
                }
            }
        }
    }

    /// Hold a pet reaction on the body that was clicked, at its accepted pose.
    pub fn pet(&mut self, id: Id, now: u64) -> Option<(Id, u64)> {
        let resident = self.live.get_mut(index(&self.positions, id)?)?;
        if resident.life_at(now) != Life::Active || resident.care.is_some() {
            return None;
        }
        let at = resident.drawn(now);
        resident.start_care(CareKind::Pet, 0, at, now, Vec::new());
        if let Some(event) = resident.reach_care(now, at) {
            self.events.push((now, resident.body, event));
        }
        Some((resident.actor.id, resident.body))
    }

    /// Offer care once to each visible body, preferring nearby eligible
    /// residents and reserving distinct reachable standing positions.
    pub fn invite(
        &mut self,
        kind: CareKind,
        token: u64,
        at: (i32, i32),
        now: u64,
        eligible: impl Fn(Id) -> bool,
    ) -> usize {
        const CONTACT: [(i32, i32); 5] = [(0, 0), (-10, 0), (10, 0), (0, -10), (0, 10)];
        const RING: [(i32, i32); 8] = [
            (-42, 0),
            (42, 0),
            (0, -37),
            (0, 37),
            (-38, -34),
            (38, -34),
            (-38, 34),
            (38, 34),
        ];
        let bell = kind == CareKind::Bell;
        let distance = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        let mut choices: Vec<_> = self
            .live
            .iter()
            .enumerate()
            .filter_map(|(slot, r)| {
                let from = r.drawn(now);
                let d = distance(from, at);
                (r.life_at(now) == Life::Active
                    && r.care.is_none()
                    && from.1 < crate::terrain::CAVE_TOP
                    && d <= if bell { 150 } else { 105 }
                    && eligible(r.actor.id))
                .then_some((d, r.body, slot))
            })
            .collect();
        choices.sort_unstable();
        let mut count = 0;
        for (_, _, slot) in choices {
            let r = &self.live[slot];
            let from = r.drawn(now);
            let size = r.actor.size;
            let offsets = if bell { &RING[..] } else { &CONTACT[..] };
            let mut targets: Vec<_> = offsets.iter().map(|&(x, y)| (at.0 + x, at.1 + y)).collect();
            targets.sort_by_key(|&p| distance(from, p));
            let route = targets.into_iter().find_map(|target| {
                if target.1 >= crate::terrain::CAVE_TOP
                    || !crate::terrain::sprite_supported(target.0, target.1, size)
                    || !self.live.iter().enumerate().all(|(n, other)| {
                        n == slot || {
                            let clearance = ((size + other.actor.size) * 3 + 7) / 8 + 5;
                            distance(other.drawn(now), target) >= clearance
                                && other.slot.is_none_or(|p| distance(p, target) >= clearance)
                        }
                    })
                {
                    return None;
                }
                // Near-side slots are attempted first. A long bridge detour
                // is unsuitable for a quick care reaction.
                let route = crate::terrain::route(from, target, size, |_| true);
                let length: i32 = std::iter::once(from)
                    .chain(route.iter().copied())
                    .zip(route.iter().copied())
                    .map(|(a, b)| distance(a, b))
                    .sum();
                (!route.is_empty() && length <= if bell { 140 } else { 90 })
                    .then_some((target, route))
            });
            if let Some((target, route)) = route {
                let r = &mut self.live[slot];
                r.start_care(kind, token, target, now, route);
                self.events.push((now, r.body, "care: approaching"));
                count += 1;
                if count == if bell { 4 } else { 1 } {
                    break;
                }
            }
        }
        count
    }

    pub fn care_pending(&self, kind: CareKind, token: u64) -> bool {
        self.live.iter().any(|r| {
            r.care
                .is_some_and(|care| care.kind == kind && care.token == token)
        })
    }

    pub fn care_contact(&mut self, kind: CareKind, token: u64) -> Option<(Id, u64, (i32, i32))> {
        self.live.iter_mut().find_map(|r| {
            let care = r.care.as_mut()?;
            if care.kind != kind || care.token != token || !care.arrived || care.reported {
                return None;
            }
            care.reported = true;
            Some((r.actor.id, r.body, r.at.unwrap_or(r.mind.from)))
        })
    }

    pub fn cancel_care(&mut self, kind: CareKind, token: u64, now: u64) {
        for r in &mut self.live {
            if r.care
                .is_some_and(|care| care.kind == kind && care.token == token)
            {
                r.finish_care(now);
                self.events.push((now, r.body, "care: cancelled"));
            }
        }
    }

    /// Where the sprite actually is on screen, which is what a pointer hits.
    /// Reduced motion pins a sprite to its placement, so the cosmetic layer
    /// reports the same point the paint path draws rather than the hidden
    /// position the mind keeps advancing.
    pub fn cosmetic(&self, ms: u64, reduced: bool, id: Id) -> Option<(i32, i32)> {
        let index = index(&self.positions, id)?;
        let resident = self.live.get(index)?;
        if reduced {
            return Some((resident.actor.x, resident.actor.y));
        }
        let elapsed = self.last.as_ref().map_or(0, |p| ms.saturating_sub(p.2));
        Some(resident.display_pose(elapsed, ms))
    }

    #[cfg(feature = "gui")]
    pub(crate) fn initialized(&self) -> bool {
        self.last.is_some()
    }

    pub fn residents(&self) -> usize {
        self.live.len()
    }
    pub fn position(&self, id: Id) -> Option<(i32, i32)> {
        let a = &self.live[index(&self.positions, id)?].actor;
        Some((a.x, a.y))
    }

    pub fn visible(&self, ms: u64, reduced: bool) -> Vec<Actor> {
        self.frame(ms, reduced, true)
    }

    /// The processes behind a displayed actor, so a tooltip can say what a
    /// crowd has in common without copying membership into every frame.
    pub fn members(&self, id: Id) -> &[Id] {
        self.live
            .iter()
            .find(|r| r.actor.id == id)
            .map_or(&[], |r| r.actor.members.as_slice())
    }

    pub fn display(&self, ms: u64, reduced: bool) -> Vec<Actor> {
        self.frame(ms, reduced, false)
    }

    fn frame(&self, ms: u64, reduced: bool, details: bool) -> Vec<Actor> {
        let elapsed = self
            .last
            .as_ref()
            .map_or(0, |last| ms.saturating_sub(last.2));
        let mut actors = Vec::with_capacity(self.live.len() + self.spirits.len());
        actors.extend(
            // A body is drawn for as long as any of it could be on the
            // picture: a creature that has walked out of sight is not drawn,
            // and nothing else is ever left out of a frame.
            self.live
                .iter()
                .filter(|r| r.on_picture(ms))
                .map(|r| r.draw(elapsed, ms, reduced, details)),
        );
        for (at, a) in &self.spirits {
            let age = ms.saturating_sub(*at);
            if age < FAREWELL_MS {
                let mut spirit = a.clone();
                if !reduced {
                    let t = age as f32 / FAREWELL_MS as f32;
                    spirit.y -= (t * (22.0 + 20.0 * t)).round() as i32;
                    let drift = if spirit.seed & 1 == 0 { 1 } else { -1 };
                    spirit.x += drift * (t * (32.0 - 28.0 * t)).round() as i32;
                    spirit.size -= (13.0 * t * t).round() as i32;
                    spirit.frame = (age * 4 / FAREWELL_MS) as u8;
                }
                actors.push(spirit);
            }
        }
        // The feet determine depth. Bobbing and a changing group
        // representative cannot bring a body in front of its neighbour.
        actors.sort_unstable_by_key(|a| (a.ground.1, a.body, a.id));
        actors
    }
}

fn index(positions: &[(Id, usize)], id: Id) -> Option<usize> {
    let i = positions.binary_search_by_key(&id, |p| p.0).ok()?;
    Some(positions[i].1)
}

fn representative_parent(
    s: &Sample,
    process: usize,
    links: &mut Option<Vec<Option<usize>>>,
) -> Option<usize> {
    if let Some(up) = links {
        return up[process];
    }
    let child = &s.procs[process];
    let i = s
        .procs
        .binary_search_by_key(&child.parent, |p| p.id.pid)
        .ok()?;
    let candidate = &s.procs[i];
    if !plausible_parent(child, candidate) {
        return None;
    }
    if candidate.id.start == child.id.start {
        return links.get_or_insert_with(|| parents(s))[process];
    }
    Some(i)
}

fn plausible_parent(child: &Proc, candidate: &Proc) -> bool {
    child.parent != 0
        && child.id.pid != child.parent
        && candidate.id.start <= child.id.start
        && !child.stale
        && !candidate.stale
}

fn parents(s: &Sample) -> Vec<Option<usize>> {
    let mut index = HashMap::with_capacity(s.procs.len());
    for (i, p) in s.procs.iter().enumerate() {
        index
            .entry(p.id.pid)
            .and_modify(|entry| *entry = None)
            .or_insert(Some(i));
    }
    let mut up: Vec<_> = s
        .procs
        .iter()
        .map(|p| {
            let i = (*index.get(&p.parent)?)?;
            plausible_parent(p, &s.procs[i]).then_some(i)
        })
        .collect();
    let mut visited = vec![None; up.len()];
    for i in 0..up.len() {
        let mut current = Some(i);
        while let Some(j) = current {
            if let Some(origin) = visited[j] {
                if origin == i {
                    up[j] = None;
                }
                break;
            }
            visited[j] = Some(i);
            current = up[j];
        }
    }
    up
}

pub fn parent(s: &Sample, p: &Proc) -> Option<Id> {
    let i = s.procs.iter().position(|q| q.id == p.id)?;
    let child = &s.procs[i];
    let mut candidates = s.procs.iter().filter(|q| q.id.pid == child.parent);
    let candidate = candidates.next()?;
    if !plausible_parent(child, candidate) || candidates.next().is_some() {
        return None;
    }
    if candidate.id.start == child.id.start {
        return parents(s)[i].map(|j| s.procs[j].id);
    }
    Some(candidate.id)
}

pub fn tree(s: &Sample, collapsed: &HashSet<Id>) -> Vec<(usize, usize)> {
    let mut first_child = vec![None; s.procs.len()];
    let mut next_sibling = vec![None; s.procs.len()];
    let mut stack = Vec::new();
    for (i, up) in parents(s).into_iter().enumerate().rev() {
        if let Some(j) = up {
            next_sibling[i] = first_child[j].replace(i);
        } else {
            stack.push((i, 0));
        }
    }
    let mut order = Vec::with_capacity(s.procs.len());
    while let Some((i, depth)) = stack.pop() {
        order.push((i, depth));
        if let Some(j) = next_sibling[i] {
            stack.push((j, depth));
        }
        if let Some(j) = first_child[i]
            && !collapsed.contains(&s.procs[i].id)
        {
            stack.push((j, depth + 1));
        }
    }
    order
}

pub fn descendants(s: &Sample, id: Id) -> Vec<Id> {
    let ordered = tree(s, &HashSet::new());
    let mut branch = ordered
        .into_iter()
        .skip_while(|&(i, _)| s.procs[i].id != id);
    let Some((_, root)) = branch.next() else {
        return Vec::new();
    };
    branch
        .take_while(|&(_, depth)| depth > root)
        .map(|(i, _)| s.procs[i].id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32) -> Proc {
        Proc {
            id: Id {
                pid,
                start: u64::from(pid),
            },
            parent: pid.saturating_sub(1),
            state: 'R',
            kind: (pid % 7) as u8,
            ..Proc::default()
        }
    }

    fn chain(n: u32) -> Sample {
        Sample {
            procs: (1..=n).map(process).collect(),
            ..Sample::default()
        }
    }

    #[test]
    fn seeded_care_keeps_contact_and_gathering_distinct() -> std::result::Result<(), &'static str> {
        let mut s = chain(9);
        let mut w = World::default();
        let start = 1_000;
        w.update(&s, start);
        if w.live.len() < 6 {
            return Err("fixture requires six residents");
        }
        let positions = [
            (372, 381),
            (411, 374),
            (459, 383),
            (498, 375),
            (526, 394),
            (529, 326),
            (645, 360),
            (322, 405),
            (695, 407),
        ];
        for (r, at) in w.live.iter_mut().zip(positions) {
            let at = crate::terrain::settle_sprite(at.0, at.1, false, r.actor.size);
            r.at = Some(at);
            r.band = false;
            r.home = at;
            r.slot = Some(at);
            r.mind = Mind::settled(r.actor.seed, at, start);
            r.mind.next = 9_000;
        }
        let ids: Vec<_> = w.live.iter().map(|r| r.actor.id).collect();
        let aim = |w: &World, index: usize, dx: i32| {
            let (x, y) = w.live[index].drawn(start);
            (x + dx, y)
        };
        let treat = aim(&w, 1, 15);
        let ball = aim(&w, 2, 17);
        let bell = (515, 354);
        let now = start + 32;
        w.pet(ids[0], now)
            .ok_or("pet fixture cannot acquire body")?;
        assert_eq!(
            w.invite(CareKind::Treat, 1, treat, now, |id| id == ids[1]),
            1
        );
        assert_eq!(w.invite(CareKind::Ball, 2, ball, now, |id| id == ids[2]), 1);
        assert!(w.invite(CareKind::Bell, 3, bell, now, |id| ids[3..6].contains(&id)) > 0);
        let targets: std::collections::HashSet<_> = w
            .live
            .iter()
            .filter(|r| r.care.is_some_and(|c| c.kind == CareKind::Bell))
            .filter_map(|r| r.slot)
            .collect();
        assert_eq!(
            targets.len(),
            w.live
                .iter()
                .filter(|r| r.care.is_some_and(|c| c.kind == CareKind::Bell))
                .count()
        );
        let now = start + 32;
        let mut largest = 0;
        let mut overlaps = 0;
        let mut bites = 0;
        let mut playing = 0;
        let mut bells = 0;
        let mut previous: Vec<_> = w.display(now, false);
        for frame in 1..=215u64 {
            let now = now + frame * 25;
            if frame == 60 {
                let gone = ids[ids.len() - 1];
                s.procs.retain(|p| p.id != gone);
                s.time += 1;
                w.update(&s, now);
            }
            w.simulate(now);
            let actors = w.display(now, false);
            for (i, a) in actors.iter().enumerate().filter(|(_, a)| a.origin == 0) {
                if let Some(old) = previous.iter().find(|b| a.body == b.body) {
                    largest = largest.max(
                        (a.ground.0 - old.ground.0)
                            .abs()
                            .max((a.ground.1 - old.ground.1).abs()),
                    );
                }
                for b in actors.iter().skip(i + 1).filter(|b| b.origin == 0) {
                    let d = (a.ground.0 - b.ground.0)
                        .abs()
                        .max((a.ground.1 - b.ground.1).abs());
                    if d < 12 {
                        overlaps += 1;
                    }
                }
            }
            bites += usize::from(w.care_contact(CareKind::Treat, 1).is_some());
            playing += usize::from(w.care_contact(CareKind::Ball, 2).is_some());
            previous = actors;
        }
        for (_, _, message) in w.take_events() {
            if message == "care: bell arrived" {
                bells += 1;
            }
        }
        eprintln!(
            "fixture step={largest} overlap_frames={overlaps} treat={bites} ball={playing} bell={bells}"
        );
        assert!(largest <= 6);
        assert_eq!((bites, playing), (1, 1));
        assert!(bells >= 1);
        assert!(!w.care_pending(CareKind::Treat, 1));
        assert!(!w.care_pending(CareKind::Ball, 2));
        Ok(())
    }

    #[test]
    fn cosmetic_positions_follow_what_is_drawn() {
        let mut world = World::default();
        let sample = chain(8);
        world.update(&sample, 1_000);
        let id = world.live[0].actor.id;
        let home = (world.live[0].actor.x, world.live[0].actor.y);
        let walked = (home.0 + 40, home.1 - 60);
        let mut mind = crate::behaviour::Mind::settled(1, walked, 0);
        mind.from = walked;
        world.live[0].mind = mind;
        assert_eq!(
            world.cosmetic(5_000, false, id),
            Some(walked),
            "moving residents are cared for where they stand"
        );
        assert_eq!(
            world.cosmetic(5_000, true, id),
            Some(home),
            "reduced motion draws the sprite at its placement, so care aims there"
        );
    }

    #[test]
    fn residents_move_over_time_and_stay_inside_the_village() {
        let mut world = World::default();
        let sample = chain(12);
        world.update(&sample, 1_000);
        let mut previous: Vec<_> = world.visible(1_000, false);
        let mut moved = 0;
        for step in 1..=40u64 {
            let ms = 1_000 + step * 700;
            if step % 4 == 0 {
                world.update(&sample, ms);
            }
            let actors = world.visible(ms, false);
            for new in &actors {
                assert!(
                    (150..=800).contains(&new.x) && (250..=540).contains(&new.y),
                    "a resident stays inside the village: {:?}",
                    (new.x, new.y)
                );
                if let Some(old) = previous.iter().find(|old| old.id == new.id)
                    && (old.x, old.y) != (new.x, new.y)
                {
                    moved += 1;
                }
            }
            previous = actors;
        }
        assert!(moved > 0, "residents should not stand still for ever");
    }

    fn app(key: &str) -> crate::identity::AppId {
        crate::identity::AppId {
            key: key.into(),
            label: "Shared label".into(),
            verified: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_body_that_loses_its_slot_drifts_away_instead_of_vanishing() {
        let mut s = chain(160);
        for (i, p) in s.procs.iter_mut().enumerate() {
            p.kind = if i < 80 { 0 } else { 3 };
            p.app = None;
        }
        let mut world = World::default();
        world.update(&s, 0);
        let before: Vec<Actor> = world
            .visible(0, false)
            .into_iter()
            .filter(|a| a.count > 0)
            .collect();
        assert!(before.len() > 8);
        let mut busier = s.clone();
        for k in 0..40u32 {
            let mut p = s.procs[0].clone();
            p.id = Id {
                pid: 4000 + k,
                start: 4000 + u64::from(k),
            };
            p.kind = 4;
            p.app = None;
            busier.procs.push(p);
        }
        world.update(&busier, 2_000);
        let drawn: HashSet<Id> = world.visible(2_000, false).iter().map(|a| a.id).collect();
        for actor in &before {
            // Still on screen as itself, folded into a crowd body, carried by a
            // body that changed face, or drifting away: all explained.
            let still = world.carried.contains(&actor.id)
                || drawn.contains(&actor.id)
                || index(&world.positions, actor.id).is_some();
            let drifting = world.spirits.iter().any(|(_, a)| a.id == actor.id);
            assert!(
                still || drifting,
                "{:?} left the village without a transition",
                actor.id
            );
        }
    }

    #[test]
    fn every_drawn_body_is_unique() {
        let mut s = chain(120);
        for (i, p) in s.procs.iter_mut().enumerate() {
            p.kind = if i % 3 == 0 { 0 } else { 3 };
            p.app = if i % 5 == 0 {
                Some(app("shared"))
            } else {
                None
            };
        }
        let mut world = World::default();
        world.update(&s, 0);
        for step in 1..6 {
            let mut next = s.clone();
            for p in next.procs.iter_mut().take(20) {
                p.app = Some(app("newcomer"));
            }
            world.update(&next, step * 1_000);
            let bodies: HashSet<u64> = world.live.iter().map(|r| r.body).collect();
            assert_eq!(
                bodies.len(),
                world.live.len(),
                "two groups cannot share one body"
            );
            let places: HashSet<(i32, i32)> =
                world.live.iter().map(|r| (r.actor.x, r.actor.y)).collect();
            assert_eq!(
                places.len(),
                world.live.len(),
                "two bodies cannot stand in the same place"
            );
        }
    }

    #[test]
    fn a_crowd_keeps_its_place_when_its_face_changes() {
        let mut s = chain(60);
        for p in &mut s.procs {
            p.kind = 0;
            p.app = None;
        }
        let mut world = World::default();
        world.update(&s, 0);
        let first = world.visible(0, true).into_iter().find(|a| a.count > 1);
        assert!(first.is_some(), "a crowd is drawn");
        let Some(first) = first else { return };
        let (face, x, y) = (first.id, first.x, first.y);
        // The process that held the face exits while the crowd stays.
        s.procs.retain(|p| p.id != face);
        world.update(&s, 1_000);
        let crowd = world
            .visible(1_000, true)
            .into_iter()
            .find(|a| a.count > 1 && a.kind == first.kind);
        assert!(crowd.is_some(), "the crowd is still drawn");
        let Some(crowd) = crowd else { return };
        assert_ne!(crowd.id, face, "the face is a different process now");
        assert_eq!((crowd.body, crowd.seed), (first.body, first.seed));
        assert!(
            (crowd.x - x).abs() <= 150 && (crowd.y - y).abs() <= 150,
            "the creature keeps its place instead of jumping: {:?} -> {:?}",
            (x, y),
            (crowd.x, crowd.y)
        );
    }

    #[test]
    fn a_full_village_still_makes_room_for_a_new_kind() {
        let mut settled = [0; 8];
        settled[0] = LIVE;
        let kept = slots([400, 0, 0, 0, 0, 0, 0, 0], &settled);
        assert_eq!(kept.iter().sum::<usize>(), LIVE);
        assert_eq!(kept[0], LIVE, "a settled kind keeps its bodies");
        let stealed = slots([400, 0, 0, 5, 0, 0, 0, 0], &settled);
        assert_eq!(
            stealed.iter().sum::<usize>(),
            LIVE,
            "the village never grows past its places"
        );
        assert_eq!(stealed[3], 1, "the new kind is visible straight away");
    }

    #[test]
    fn a_growing_kind_does_not_evict_a_settled_crowd() {
        let mut s = chain(60);
        for (i, p) in s.procs.iter_mut().enumerate() {
            p.kind = if i < 30 { 0 } else { 3 };
            p.app = None;
        }
        let mut world = World::default();
        world.update(&s, 0);
        let settled: Vec<Id> = world
            .visible(0, true)
            .iter()
            .filter(|a| a.kind == 0)
            .map(|a| a.id)
            .collect();
        assert!(settled.len() > 4, "the ordinary kind is well represented");
        let mut busier = s.clone();
        for k in 0..20u32 {
            let mut p = s.procs[0].clone();
            p.id = Id {
                pid: 900 + k,
                start: 900 + u64::from(k),
            };
            p.kind = 3;
            p.app = None;
            busier.procs.push(p);
        }
        world.update(&busier, 2_000);
        let after = world.visible(2_000, true);
        let kept = after.iter().filter(|a| a.kind == 0).map(|a| a.id);
        for id in kept {
            assert!(
                settled.contains(&id),
                "a resident of another kind keeps the body it already had"
            );
        }
    }

    #[test]
    fn a_displayed_crowd_can_still_be_asked_what_it_contains() {
        let mut s = chain(40);
        for p in &mut s.procs {
            p.kind = 3;
            p.app = Some(app("brave"));
        }
        let mut world = World::default();
        world.update(&s, 0);
        let actors = world.display(0, true);
        assert_eq!(actors.len(), 1, "one application is one resident");
        let crowd = &actors[0];
        assert_eq!(crowd.count, 40);
        assert!(
            crowd.members.is_empty(),
            "display frames keep membership out of the hot path"
        );
        let members = world.members(crowd.id);
        assert_eq!(members.len(), crowd.count, "the world still knows them");
        assert!(members.contains(&crowd.id));
        assert!(
            s.procs.iter().all(|p| members.contains(&p.id)),
            "every member of the application is reachable from the tooltip"
        );
        assert_eq!(world.members(Id { pid: 0, start: 0 }), &[] as &[Id]);
    }

    #[test]
    fn ten_thousand_app_and_fallback_members_survive_reordering() {
        let mut s = chain(10_000);
        for p in &mut s.procs {
            p.kind = 2;
            p.app = match p.id.pid % 4 {
                0 => Some(app("one")),
                1 => Some(app("two")),
                2 => Some(app("")),
                _ => None,
            };
        }
        let mut world = World::default();
        world.update(&s, 0);
        let actors = world.visible(0, true);
        assert_eq!(actors.len(), LIVE);
        let mut seen = HashSet::new();
        for actor in &actors {
            let rep = &s.procs[actor.id.pid as usize - 1];
            let ids = if actor.count == 1 {
                std::slice::from_ref(&actor.id)
            } else {
                actor.members.as_slice()
            };
            assert_eq!(actor.count, ids.len());
            assert!(ids.contains(&actor.id));
            for &id in ids {
                let p = &s.procs[id.pid as usize - 1];
                assert!(seen.insert(id));
                assert_eq!(world.position(id), Some((actor.x, actor.y)));
                assert_eq!(app_key(p), app_key(rep));
                assert_eq!(accessory(p), accessory(rep));
            }
            if app_key(rep).is_some() {
                assert_eq!(actor.count, 2500);
                assert!(accessory(rep).is_some_and(|c| (1..=0xffffff).contains(&c)));
            } else {
                assert_eq!(accessory(rep), None);
            }
        }
        assert_eq!(seen.len(), 10_000);
        assert_ne!(accessory(&s.procs[0]), accessory(&s.procs[3]));
        let moving = world.display(350, false);
        s.procs.reverse();
        let mut reordered = World::default();
        reordered.update(&s, 0);
        assert_eq!(actors, reordered.visible(0, true));
        assert_eq!(moving, reordered.display(350, false));
        world.update(&s, 1000);
        assert_eq!(actors, world.visible(1000, true));
    }

    #[test]
    fn distinct_apps_keep_individuals_and_the_species_overflow_rule() {
        let mut s = chain(10_000);
        let mut before = World::default();
        before.update(&s, 0);
        for p in &mut s.procs {
            p.app = Some(app(&format!("worker-{}", p.id.pid)));
        }
        let mut after = World::default();
        after.update(&s, 0);
        let memberships = |w: &World| {
            w.live
                .iter()
                .map(|r| (r.actor.id, r.actor.members.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(memberships(&before), memberships(&after));
    }

    #[test]
    fn application_handover_keeps_the_anchor_but_not_a_reused_pid() {
        let mut s = chain(4);
        for p in &mut s.procs {
            p.kind = 1;
            p.app = Some(app("reader"));
        }
        s.procs[0].id.start = 10;
        let mut world = World::default();
        world.update(&s, 0);
        let original = world.visible(0, true);
        assert_eq!(original.len(), 1);
        assert_eq!(original[0].id, s.procs[1].id);
        let anchor = world.position(original[0].id);
        let reused = s.procs[0].id;
        s.procs[0].id.start += 1;
        s.procs[0].app = Some(app("other"));
        s.procs.remove(1);
        world.update(&s, 1000);
        assert_eq!(world.position(reused), None);
        assert_eq!(world.position(s.procs[1].id), anchor);
        assert_ne!(world.position(s.procs[0].id), anchor);
        let actors = world.visible(1000, true);
        assert_eq!(actors.len(), 3);
        assert!(
            actors
                .iter()
                .any(|a| a.kind == FAREWELL && a.id == original[0].id)
        );
    }

    #[test]
    fn overflowing_apps_keep_the_largest_families_and_never_cross_species() {
        let mut s = chain(10_000);
        for p in &mut s.procs {
            p.kind = if p.id.pid % 2 == 0 { MOLE } else { 3 };
            p.app = Some(app(&format!("family-{}", p.id.pid % 41)));
        }
        let mut world = World::default();
        world.update(&s, 0);
        let actors = world.visible(0, true);
        assert_eq!(actors.len(), LIVE);
        assert_eq!(actors.iter().filter(|a| a.kind == MOLE).count(), 12);
        let mut seen = HashSet::new();
        let mut anchors = HashMap::new();
        for actor in &actors {
            assert_eq!(actor.count, actor.members.len());
            for &id in &actor.members {
                assert!(seen.insert(id));
                let p = &s.procs[id.pid as usize - 1];
                assert_eq!(actor.kind, p.kind);
                let key = (p.kind, app_key(p));
                assert_eq!(*anchors.entry(key).or_insert(actor.id), actor.id);
                assert_eq!(world.position(id), Some((actor.x, actor.y)));
            }
        }
        assert_eq!(seen.len(), 10_000);
        assert_eq!(anchors.len(), 82);
        assert_eq!(actors.iter().filter(|a| a.count > 122).count(), 2);
    }

    #[test]
    fn visible_links_match_tree_including_same_tick_cycles_and_reused_pids() {
        let mut s = chain(100);
        s.procs[10].id.start = 12;
        s.procs[10].parent = 12;
        s.procs[30].stale = true;
        s.procs[50].id.start = 60;
        let mut links = None;
        for (i, expected) in parents(&s).into_iter().enumerate() {
            assert_eq!(representative_parent(&s, i, &mut links), expected);
        }
        let mut s = chain(3);
        let mut duplicate = process(1);
        duplicate.id.start = 2;
        s.procs.insert(1, duplicate);
        let mut world = World::default();
        world.update(&s, 0);
        assert_ne!(world.position(s.procs[0].id), world.position(s.procs[1].id));
        assert!(
            world
                .live
                .iter()
                .all(|r| r.actor.id.pid != 2 || r.leader.is_none())
        );
    }

    #[test]
    fn meadow_anchors_clear_landmarks_and_each_other() {
        let mut slots = MEADOW.to_vec();
        assert!(slots.len() >= LIVE);
        slots.push((480, 320));
        for (i, &(x, y)) in slots.iter().enumerate() {
            assert!(
                slots[..i]
                    .iter()
                    .all(|&(u, v)| (x - u).abs().max((y - v).abs()) >= 31)
            );
            assert!(y >= 325 || !(228..380).contains(&x));
            assert!(y >= 338 || !(620..795).contains(&x));
            let water = match y {
                ..=290 => 487..589,
                291..=333 => 522..606,
                334..=378 => 520..670,
                _ => 570..700,
            };
            assert!(!water.contains(&x));
        }
    }

    #[test]
    fn pack_tunnel_moves_and_display_cost_are_bounded() {
        let s = chain(10_000);
        let mut world = World::default();
        world.update(&s, 0);
        world.place(&s, 100, |_| MOLE);
        let display: Vec<_> = world
            .display(400, false)
            .into_iter()
            .filter(|a| a.count > 0)
            .collect();
        assert_eq!(display.len(), LIVE);
        assert_eq!(
            display.iter().map(|a| a.count).sum::<usize>(),
            s.procs.len()
        );
        let mut detailed: Vec<_> = world
            .visible(400, false)
            .into_iter()
            .filter(|a| a.count > 0)
            .collect();
        assert!(detailed.iter().any(|a| a.members.len() > 100));
        for a in &mut detailed {
            a.members.clear();
        }
        assert_eq!(display, detailed);
        // The village is reclassified as moles: the bodies keep their identity
        // and walk down to the caves rather than being rebuilt there.
        for at in (100..6_000).step_by(33) {
            world.simulate(at);
        }
        world.simulate(6_000);
        let migrated: Vec<_> = world
            .display(6_000, false)
            .into_iter()
            .filter(|a| a.count > 0)
            .collect();
        let positions: HashSet<_> = migrated.iter().map(|a| (a.x, a.y)).collect();
        assert_eq!(positions.len(), LIVE);
        assert!(
            positions
                .iter()
                .all(|p| migrated.iter().any(|a| (a.x, a.y) == *p
                    && crate::terrain::sprite_supported(a.ground.0, a.ground.1, a.size))),
            "every body stands on ground it may stand on: {positions:?}"
        );
        let arrived = positions.iter().filter(|p| p.1 >= 430).count();
        assert!(
            arrived >= LIVE - 6,
            "the village has walked down to the caves: {arrived} of {LIVE} arrived; {:?}",
            world
                .live
                .iter()
                .filter(|r| r.drawn(6_000).1 < 430)
                .map(|r| (
                    r.body,
                    r.drawn(6_000),
                    r.mind.target,
                    r.waypoints.front(),
                    r.last_progress
                ))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn handover_keeps_the_group_anchor_and_only_the_exit_becomes_a_spirit() {
        let mut s = chain(100);
        for p in &mut s.procs {
            p.kind = MOLE;
        }
        let mut world = World::default();
        world.update(&s, 0);
        let previous = s.procs.remove(0).id;
        let replacement = s.procs[0].id;
        let center = world.position(previous);
        world.update(&s, 1000);
        assert_eq!(world.position(previous), None);
        assert_eq!(world.position(replacement), center);
        let visible = world.visible(1000, false);
        let spirits: Vec<_> = visible
            .iter()
            .filter(|a| a.kind == FAREWELL)
            .map(|a| a.id)
            .collect();
        assert_eq!(spirits, [previous]);
        assert!(
            visible
                .iter()
                .any(|a| a.id == replacement && a.count == 88 && !a.members.contains(&previous))
        );
    }

    #[test]
    fn nearby_children_follow_only_fresh_links_and_spirits_dissolve()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut s = chain(12);
        for p in &mut s.procs {
            p.kind = 0;
        }
        let mut world = World::default();
        world.update(&s, 0);
        assert!(world.live.iter().any(|r| r.leader.is_some()));
        for p in &mut s.procs {
            p.stale = true;
        }
        world.update(&s, 300);
        assert!(world.live.iter().all(|r| r.leader.is_none()));
        world.update(&chain(0), 500);
        let early = world.display(500, false);
        // A village that loses its population walks out. Exits queue through a
        // bounded set of lanes, so the crowd leaves over several samples rather
        // than in one instant; every body is still drawn, still itself, and
        // heading for the edge of the meadow while it does.
        let mut ms = 500;
        let mut mid = Vec::new();
        for step in 0..8u64 {
            ms = 700 + step * 400;
            world.update(&chain(0), ms);
            if step == 2 {
                mid = world.display(ms, false);
            }
        }
        let end = world.display(ms, false);
        assert_eq!(mid.len(), early.len());
        for a in mid
            .iter()
            .filter(|a| a.kind != FAREWELL && a.life == Life::Departing)
        {
            let before = early
                .iter()
                .find(|b| b.id == a.id && b.kind != FAREWELL)
                .ok_or("every body keeps its identity while leaving")?;
            // A body on its way out keeps walking the one way until it is off
            // the picture, rather than wandering about on the way.
            let heading = (a.x - before.x).signum();
            if heading == 0 {
                // One road out per side means a body may stand in the meadow
                // waiting its turn. It is still leaving: it is on the picture
                // and it is gone by the end of the walk-out.
                assert!(
                    (0..crate::terrain::W).contains(&a.x),
                    "a waiting body is shown inside the village"
                );
                continue;
            }
            if let Some(last) = end.iter().find(|b| b.id == a.id && b.kind != FAREWELL) {
                assert!(
                    (last.x - before.x).signum() == heading || last.x == before.x,
                    "a leaving body keeps its heading: before={:?} mid={:?} last={:?}",
                    (before.x, before.y),
                    (a.x, a.y),
                    (last.x, last.y)
                );
            }
        }
        for _ in 0..300u64 {
            ms += 400;
            world.update(&chain(0), ms);
        }
        assert!(
            world.display(ms, false).iter().all(|a| a.kind == FAREWELL),
            "every body has walked off the picture"
        );
        Ok(())
    }

    #[test]
    fn ten_thousand_have_a_position_and_exactly_one_membership() {
        let mut s = chain(10_000);
        s.procs[0].kind = MASCOT;
        let mut world = World::default();
        world.update(&s, 0);
        let actors = world.visible(0, true);
        assert_eq!(actors.len(), LIVE);
        let mut seen = HashSet::new();
        for (index, a) in actors.iter().enumerate() {
            assert!(
                crate::terrain::standable(a.x, a.y),
                "x={} y={} kind={} life={:?} count={}",
                a.x,
                a.y,
                a.kind,
                a.life,
                a.count
            );
            assert!(if a.kind == MOLE {
                (crate::terrain::CAVE_TOP..=crate::terrain::CAVE_BOTTOM).contains(&a.y)
            } else {
                (crate::terrain::GRASS_TOP..crate::terrain::CAVE_TOP).contains(&a.y)
            });
            if a.kind == MASCOT {
                assert_eq!((a.x, a.y, a.count), (480, 320, 1));
            }
            assert!(
                actors[..index]
                    .iter()
                    .all(|other| (a.x - other.x).abs() >= 31 || (a.y - other.y).abs() >= 31)
            );
            let ids = if a.count == 1 {
                assert!(a.members.is_empty());
                std::slice::from_ref(&a.id)
            } else {
                assert!(a.members.contains(&a.id));
                a.members.as_slice()
            };
            assert_eq!(a.count, ids.len());
            for &id in ids {
                assert!(seen.insert(id));
                assert_eq!(s.procs[id.pid as usize - 1].kind, a.kind);
                assert_eq!(world.position(id), Some((a.x, a.y)));
            }
        }
        assert_eq!(seen.len(), s.procs.len());
        s.procs.reverse();
        world.update(&s, 1000);
        assert_eq!(actors, world.visible(1000, true));
        let mut fresh = World::default();
        fresh.update(&s, 1000);
        assert_eq!(actors, fresh.visible(1000, true));
        world.update(&chain(0), 2000);
        // Exits queue through a bounded set of lanes, so the crowd leaves over
        // several samples: every body is drawn walking out rather than dropped,
        // and the village empties only once they are all off the picture.
        let mut walked = 0;
        let mut at = 2_000;
        for step in 0..120u64 {
            at = 2_000 + step * 400;
            world.update(&chain(0), at);
            let drawn = world.visible(at, false);
            for offset in [0, 100, 200, 300] {
                world.simulate(at + offset);
            }
            walked += drawn
                .iter()
                .filter(|a| a.life == Life::Departing && a.kind != FAREWELL)
                .count();
        }
        assert!(walked > 0, "every body walks out of the village");
        assert!(
            world.visible(at, false).iter().all(|a| a.kind == FAREWELL),
            "a village that emptied walks off the picture and is gone: {:?}",
            world
                .live
                .iter()
                .map(|r| (r.body, r.drawn(at), r.mind.target, r.waypoints.front()))
                .collect::<Vec<_>>()
        );
    }

    /// A seeded random source, so a churn run is the same run every time.
    fn churn_rng(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        *state >> 33
    }

    /// Thousands of simulated updates of a village under seeded churn, with a
    /// fake clock: no sleeps, no window, and every frame checked against the
    /// rules a reader sees. This is the harness the recordings only confirm.
    #[test]
    fn churn_never_breaks_continuity() {
        // A stress probe rather than part of the default suite: it runs the
        // village through seeded churn far heavier than a desktop and checks
        // every frame. `MOCHIDA_STRESS=1 cargo test churn_never_breaks`.
        if std::env::var_os("MOCHIDA_STRESS").is_none() {
            return;
        }
        // The probe takes a starting population and a seed from the
        // environment, so the same run can be repeated at three sizes:
        // `MOCHIDA_POP=500 MOCHIDA_SEED=3 MOCHIDA_SECONDS=180`.
        let number = |key: &str, fallback: u64| {
            std::env::var(key)
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(fallback)
        };
        let seconds = number("MOCHIDA_SECONDS", 40);
        let population = number("MOCHIDA_POP", 48);
        let seed = number("MOCHIDA_SEED", 0x5eed_1234_9abc_def0);
        let frames = 5;
        let step_ms = 100;
        let samples = seconds * 1000 / step_ms;
        let mut rng = seed;
        let mut next_pid = 1u32;
        let mut procs: Vec<Proc> = Vec::new();
        for _ in 0..population {
            procs.push(process(next_pid));
            next_pid += 1;
        }
        let mut world = World::default();
        let mut ms = 0u64;
        let mut sample = Sample {
            procs: procs.clone(),
            ..Sample::default()
        };
        world.update(&sample, ms);
        let mut last_seen: std::collections::HashMap<u64, Actor> = std::collections::HashMap::new();
        let mut first_seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut close: std::collections::HashMap<(u64, u64), u64> =
            std::collections::HashMap::new();
        let mut drawn_bodies = 0;
        let mut history: std::collections::HashMap<u64, Vec<u64>> =
            std::collections::HashMap::new();
        let mut warmup = true;
        for sample_index in 0..samples {
            // Seeded churn: births, deaths and regroups, plus two storms.
            let storm = sample_index % 131 == 97;
            let births = if storm { 6 } else { churn_rng(&mut rng) % 4 };
            for _ in 0..births {
                procs.push(process(next_pid));
                next_pid += 1;
            }
            let deaths = if storm {
                (procs.len() / 4).max(1)
            } else {
                (churn_rng(&mut rng) % 3) as usize
            };
            for _ in 0..deaths.min(procs.len()) {
                let at = (churn_rng(&mut rng) as usize) % procs.len();
                procs.remove(at);
            }
            let len = procs.len().max(1);
            let pick = (churn_rng(&mut rng) as usize) % len;
            let parent = 1 + (churn_rng(&mut rng) % 12) as u32;
            if let Some(p) = procs.get_mut(pick) {
                p.parent = parent;
            }
            sample.procs = procs.clone();
            ms += 500;
            sample.time = ms / 1_000;
            world.update(&sample, ms);
            assert!(
                world.live.len() <= BODIES,
                "the village stays bounded: {} bodies at sample {sample_index}",
                world.live.len()
            );
            // Destinations are reserved only by bodies that intend to stand,
            // and every body that is walking out has given its ground back.
            for (i, r) in world.live.iter().enumerate() {
                if r.life == Life::Departing {
                    assert!(r.slot.is_none(), "a leaving body keeps no ground");
                }
                for other in world.live.iter().skip(i + 1) {
                    if let (Some(a), Some(b)) = (r.slot, other.slot) {
                        assert!(
                            (a.0 - b.0).abs() >= 20 || (a.1 - b.1).abs() >= 20,
                            "two bodies reserved the same ground: {a:?} and {b:?}"
                        );
                    }
                }
            }
            for frame in 0..frames {
                // Frames cover the whole span between two samples, so nothing
                // moves unobserved between them.
                let at = ms + frame * step_ms;
                world.simulate(at);
                let drawn = world.display(at, false);
                if warmup {
                    // The village is placed in one go when the window opens, so
                    // the first frame is the baseline rather than a change.
                    warmup = false;
                    for a in drawn.iter().filter(|a| a.kind != FAREWELL) {
                        drawn_bodies += 1;
                        first_seen.insert(a.body);
                        last_seen.insert(a.body, a.clone());
                    }
                    continue;
                }
                let mut current = std::collections::HashMap::new();
                for a in &drawn {
                    if a.kind == FAREWELL {
                        continue;
                    }
                    drawn_bodies += 1;
                    assert!(
                        current.insert(a.body, a.clone()).is_none(),
                        "a body is drawn twice in one frame"
                    );
                    let off_picture = a.x < 0 || a.x >= crate::terrain::W;
                    let grounded = crate::terrain::sprite_supported(a.ground.0, a.ground.1, a.size);
                    assert!(
                        off_picture || grounded,
                        "body {} stands off the village at {},{}, life {:?}",
                        a.body,
                        a.x,
                        a.y,
                        a.life
                    );
                    let trail = history.entry(a.body).or_default();
                    trail.push(ms);
                    if trail.len() > 4 {
                        trail.remove(0);
                    }
                    match last_seen.get(&a.body) {
                        None => {
                            if first_seen.insert(a.body) {
                                let at_edge =
                                    a.x <= 6 || a.x >= crate::terrain::W - 6 || off_picture;
                                assert!(
                                    at_edge || a.life == Life::Arriving,
                                    "body {} appeared in the middle of the village at {},{}",
                                    a.body,
                                    a.x,
                                    a.y
                                );
                            }
                        }
                        Some(old) => {
                            let step = (a.x - old.x).abs() + (a.y - old.y).abs();
                            let budget = if a.life == Life::Active && old.life == Life::Active {
                                80
                            } else {
                                200
                            };
                            assert!(
                                step <= budget,
                                "body {} jumped {step} px in {step_ms} ms ({:?} -> {:?})",
                                a.body,
                                (old.x, old.y),
                                (a.x, a.y)
                            );
                            assert!(
                                old.life != Life::Departing || a.life == Life::Departing,
                                "body {} came back from walking out",
                                a.body
                            );
                        }
                    }
                }
                // A body that disappears has walked off the picture.
                for (body, old) in last_seen.iter() {
                    if current.contains_key(body) {
                        continue;
                    }
                    let off = old.x <= 6 || old.x >= crate::terrain::W - 6;
                    assert!(
                        old.life == Life::Departing && off,
                        "body {body} vanished at {},{} while {:?} (live {}, trail {:?})",
                        old.x,
                        old.y,
                        old.life,
                        world.live.len(),
                        history.get(body)
                    );
                }
                // Two creatures never stand in one place for a whole second.
                // Only what is on the picture can be seen: two bodies crowding
                // each other off its edge are nobody's view of the village.
                let placed: Vec<(i32, i32, u64)> = current
                    .values()
                    .filter(|a| (-12..crate::terrain::W + 12).contains(&a.x))
                    .map(|a| (a.x, a.y, a.body))
                    .collect();
                let mut touching = std::collections::HashSet::new();
                for (i, (x, y, body)) in placed.iter().enumerate() {
                    for (x2, y2, body2) in placed.iter().skip(i + 1) {
                        if (x2 - x).abs() < 14 && (y2 - y).abs() < 14 {
                            touching.insert(((*body).min(*body2), (*body).max(*body2)));
                        }
                    }
                }
                for pair in &touching {
                    let since = *close.entry(*pair).or_insert(ms);
                    let one = current.get(&pair.0).map(|a| (a.x, a.y, a.life.index()));
                    let two = current.get(&pair.1).map(|a| (a.x, a.y, a.life.index()));
                    assert!(
                        ms - since < 900,
                        "bodies {} {one:?} and {} {two:?} stood on each other for {} ms, nudges {:?} {:?}",
                        pair.0,
                        pair.1,
                        ms - since,
                        world
                            .live
                            .iter()
                            .find(|r| r.body == pair.0)
                            .map(|r| r.nudge),
                        world
                            .live
                            .iter()
                            .find(|r| r.body == pair.1)
                            .map(|r| r.nudge)
                    );
                }
                close.retain(|pair, _| touching.contains(pair));
                last_seen = current;
            }
        }
        // Nothing the sample took away is left standing in the village.
        for step in 0..400u64 {
            ms += 250;
            sample.procs.clear();
            sample.time = ms / 1_000;
            world.update(&sample, ms);
            world.simulate(ms);
            world.display(ms, false);
            if world.live.is_empty() {
                break;
            }
            let _ = step;
        }
        assert!(
            world.live.is_empty(),
            "a village whose processes are all gone empties: {} bodies left",
            world.live.len()
        );
        let floor = 1_250 * seconds;
        assert!(
            drawn_bodies > floor,
            "the run drew a village: {drawn_bodies}, expected over {floor}"
        );
    }

    /// Frames do not arrive on a fixed cadence: they come fast in a burst, slow
    /// when the machine is busy, and sometimes not at all. None of that may
    /// reset a body or make it jump.
    #[test]
    fn uneven_frames_and_delayed_frames_never_move_a_body_far() {
        let mut s = chain(30);
        let mut world = World::default();
        world.update(&s, 0);
        let gaps = [16u64, 16, 16, 400, 16, 900, 33, 33, 33, 1_200];
        let mut last: std::collections::HashMap<u64, Actor> = std::collections::HashMap::new();
        let mut ms = 0u64;
        let mut identities: std::collections::HashMap<u64, u32> = std::collections::HashMap::new();
        for round in 0..40u64 {
            for gap in gaps {
                ms += gap;
                world.simulate(ms);
                let drawn = world.display(ms, false);
                for a in drawn.iter().filter(|a| a.kind != FAREWELL) {
                    if let Some(pid) = identities.get(&a.body) {
                        assert_eq!(*pid, a.id.pid, "a body changed process without leaving");
                    } else {
                        identities.insert(a.body, a.id.pid);
                    }
                    if let Some(old) = last.get(&a.body) {
                        let far = (a.x - old.x).abs().max((a.y - old.y).abs());
                        assert!(
                            far <= 80,
                            "body {} jumped {far} px across a {gap} ms frame",
                            a.body
                        );
                    }
                }
                last = drawn
                    .into_iter()
                    .filter(|a| a.kind != FAREWELL)
                    .map(|a| (a.body, a))
                    .collect();
            }
            // One process leaves every round, so exits overlap the odd frames.
            if !s.procs.is_empty() {
                s.procs.remove(round as usize % s.procs.len());
            }
            world.update(&s, ms);
        }
    }

    /// Several creatures sent out at once must not share a road, and every one
    /// of them has to be drawn leaving rather than blinking out.
    #[test]
    fn walking_budget_is_fractional_and_independent_of_redraw_count() {
        let traveled = |cadence: &[u64]| {
            let mut world = World::default();
            world.update(&chain(1), 0);
            let r = &mut world.live[0];
            r.at = Some((410, 365));
            r.mind = Mind::settled(r.actor.seed, (480, 365), 0);
            let mut ms = 0;
            for gap in cadence.iter().cycle() {
                ms = (ms + gap).min(1_000);
                world.simulate(ms);
                if ms == 1_000 {
                    break;
                }
            }
            world.live[0].drawn(ms).0 - 410
        };
        let rapid = traveled(&[16]);
        let uneven = traveled(&[16, 33, 400, 120]);
        assert!((38..=42).contains(&rapid), "{rapid} px with rapid redraws");
        assert!(
            (36..=42).contains(&uneven),
            "{uneven} px with uneven redraws"
        );
    }

    #[test]
    fn simultaneous_exits_queue_and_finish_off_the_picture() {
        let mut s = chain(24);
        let mut world = World::default();
        world.update(&s, 0);
        world.update(&s, 400);
        s.procs.clear();
        world.update(&s, 800);
        let mut ms = 800;
        let mut seen: std::collections::HashMap<u64, (i32, u8)> = std::collections::HashMap::new();
        let mut finished = 0usize;
        for step in 0..900 {
            ms += 100;
            if step % 10 == 0 {
                world.update(&s, ms);
            }
            world.simulate(ms);
            let drawn = world.display(ms, false);
            let live: std::collections::HashSet<u64> = drawn
                .iter()
                .filter(|a| a.kind != FAREWELL)
                .map(|a| a.body)
                .collect();
            for body in seen.keys() {
                if !live.contains(body) {
                    let (x, _) = seen[body];
                    assert!(
                        x <= 6 || x >= crate::terrain::W - 6,
                        "body {body} vanished at {x} instead of walking out"
                    );
                    finished += 1;
                }
            }
            seen = drawn
                .iter()
                .filter(|a| a.kind != FAREWELL)
                .map(|a| (a.body, (a.x, a.life.index())))
                .collect();
            if live.is_empty() {
                break;
            }
        }
        assert!(finished > 0, "the village emptied by walking out");
        // Every body that finished left by walking out; a straggler may still be
        // on its way, but nothing may have vanished in the meadow.
        assert!(
            finished >= 20,
            "the crowd walked out: {finished} of 24, waiting: {:?}",
            world
                .live
                .iter()
                .map(|r| (r.body, r.drawn(ms), r.mind.target, r.waypoints.front()))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn growth_and_regrouping_do_not_fake_exits() {
        let mut s = chain(35);
        let mut world = World::default();
        world.update(&s, 0);
        let old = world.visible(0, true);
        s.procs.extend((36..=100).map(process));
        // Arrivals queue through the lanes, so the village fills over a few
        // samples instead of all at once.
        let mut at = 1_000;
        for step in 0..90u64 {
            at = 1_000 + step * 400;
            world.update(&s, at);
            for offset in [0, 100, 200, 300] {
                world.simulate(at + offset);
            }
            if world
                .live
                .iter()
                .filter(|r| r.life != Life::Departing)
                .count()
                >= LIVE
            {
                break;
            }
        }
        let drawn = world.visible(at, true);
        let resident: Vec<_> = world
            .live
            .iter()
            .filter(|r| r.life != Life::Departing)
            .collect();
        assert_eq!(resident.len(), LIVE);
        assert_eq!(
            resident
                .iter()
                .map(|r| r.actor.members.len().max(1))
                .sum::<usize>(),
            100
        );
        let new: Vec<Actor> = drawn
            .iter()
            .filter(|a| a.count > 0 && a.life != Life::Departing)
            .cloned()
            .collect();
        for a in new {
            if let Some(previous) = old.iter().find(|p| p.id == a.id) {
                // A body keeps its place while the village grows; the only
                // movement allowed is the nudge that keeps two creatures from
                // standing in one spot.
                assert!(
                    (a.x - previous.x).abs() <= 20 && (a.y - previous.y).abs() <= 20,
                    "a surviving body moved from {:?} to {:?}",
                    (previous.x, previous.y),
                    (a.x, a.y)
                );
            }
        }
    }

    #[test]
    fn gathering_starts_where_the_resident_was_drawn() -> std::result::Result<(), &'static str> {
        let sample = chain(1);
        let mut world = World::default();
        world.update(&sample, 0);
        let resident = world.live.first_mut().ok_or("missing resident")?;
        let id = resident.actor.id;
        let at = (480, 365);
        resident.at = Some(at);
        resident.nudge = (8, 0);

        world.pet(id, 50).ok_or("pet rejected")?;

        let resident = world.live.first().ok_or("missing resident")?;
        assert_eq!(resident.mind.from, at);
        assert_eq!(resident.nudge, (0, 0));
        assert_eq!(resident.drawn(50), at);
        Ok(())
    }

    #[test]
    fn a_village_walking_out_never_stands_on_itself() {
        // The same rule the frame checker applies to a recording: two bodies
        // passing close is natural, but no pair may stay within a body's width
        // of each other for a whole second.
        let s = chain(36);
        let mut world = World::default();
        world.update(&s, 0);
        world.update(&s, 500);
        world.update(&chain(0), 1_000);
        let mut crowded: std::collections::HashMap<(u64, u64), u64> =
            std::collections::HashMap::new();
        let mut worst = String::new();
        for step in 1..=80u64 {
            let ms = 1_000 + step * 100;
            world.simulate(ms);
            let drawn: Vec<_> = world
                .display(ms, false)
                .into_iter()
                .filter(|a| a.kind != FAREWELL)
                .collect();
            let mut touching = std::collections::HashSet::new();
            for i in 0..drawn.len() {
                for j in (i + 1)..drawn.len() {
                    if (drawn[i].x - drawn[j].x).abs() < 14 && (drawn[i].y - drawn[j].y).abs() < 14
                    {
                        touching.insert((
                            drawn[i].body.min(drawn[j].body),
                            drawn[i].body.max(drawn[j].body),
                        ));
                    }
                }
            }
            for pair in &touching {
                let since = *crowded.entry(*pair).or_insert(ms);
                if ms - since >= 900 {
                    worst = format!(
                        "bodies {} and {} stood on each other for {} ms",
                        pair.0,
                        pair.1,
                        ms - since
                    );
                }
            }
            crowded.retain(|pair, _| touching.contains(pair));
        }
        assert!(worst.is_empty(), "{worst}");
    }

    #[test]
    fn two_bodies_walking_to_one_place_keep_apart() {
        let s = chain(2);
        let mut world = World::default();
        world.update(&s, 0);
        for r in world.live.iter_mut() {
            r.life = Life::Active;
            r.mind = Mind::settled(r.actor.seed, (480, 300), 0);
            r.mind.target = Some((480, 320));
            r.mind.pace = 40.0;
            r.mind.start = 0;
            r.mind.until = 60_000;
            r.mind.next = u64::MAX;
            r.slot = Some((480, 320));
        }
        let mut worst = i32::MAX;
        for step in 1..=60u64 {
            let ms = step * 100;
            world.simulate(ms);
            let drawn: Vec<_> = world
                .display(ms, false)
                .into_iter()
                .filter(|a| a.life != Life::Departing && a.kind != FAREWELL)
                .collect();
            if drawn.len() == 2 {
                let gap = (drawn[0].x - drawn[1].x)
                    .abs()
                    .max((drawn[0].y - drawn[1].y).abs());
                worst = worst.min(gap);
            }
        }
        assert!(worst >= 18, "two bodies stood {worst} px apart");
    }

    #[test]
    fn a_body_walking_out_survives_the_next_sample() {
        let s = chain(6);
        let mut world = World::default();
        world.update(&s, 0);
        world.update(&s, 500);
        // The whole population exits, so every body starts walking out at 1s.
        world.update(&chain(0), 1_000);
        let leaving: Vec<u64> = world
            .live
            .iter()
            .filter(|r| r.life == Life::Departing)
            .map(|r| r.body)
            .collect();
        assert!(!leaving.is_empty(), "the bodies are walking out");
        // The next sample arrives 1 s later, before the 1.5 s walk is over.
        world.update(&chain(0), 2_000);
        for body in &leaving {
            assert!(
                world.live.iter().any(|r| r.body == *body),
                "a telemetry update does not cut a departure short"
            );
        }
        // One walk out per side at a time, so a crowd leaves in a line and
        // each walk needs its own sample to start.
        let mut at = 2_000;
        for _ in 0..200 {
            at += 500;
            world.update(&chain(0), at);
        }
        for r in &world.live {
            eprintln!(
                "LEFT {:?} life {:?} target {:?} at {:?} drawn {:?}",
                r.body,
                r.life,
                r.mind.target,
                r.at,
                r.drawn(at)
            );
        }
        // A departure lasts as long as the walk to the edge takes, and no
        // longer: once every walk is over, only the farewells are left.
        assert!(
            world.visible(at, false).iter().all(|a| a.kind == FAREWELL),
            "once the walk is over, only the farewell remains"
        );
    }

    #[test]
    fn reduced_motion_shows_a_new_body_where_it_belongs() -> std::result::Result<(), &'static str> {
        let mut s = chain(4);
        let mut world = World::default();
        world.update(&s, 0);
        let mut child = process(9);
        child.kind = 0;
        s.procs.push(child.clone());
        world.update(&s, 1_000);
        let born = world
            .display(1_000, true)
            .into_iter()
            .find(|a| a.id == child.id)
            .ok_or("the new body is drawn")?;
        // With motion off, a creature stands at the place it belongs, not on
        // the lane it would have walked in along.
        assert_eq!(
            (born.x, born.y),
            world.position(child.id).ok_or("the body has a place")?,
            "reduced motion shows the placement, not the entrance"
        );
        let lane = world
            .visible(1_000, false)
            .into_iter()
            .find(|a| a.id == child.id)
            .ok_or("the body is drawn walking in")?;
        assert!(
            lane.x <= 200 || lane.x >= 768,
            "with motion on it starts at the edge of the meadow, at {}",
            lane.x
        );
        Ok(())
    }

    #[test]
    fn movement_state_survives_a_telemetry_update() -> std::result::Result<(), &'static str> {
        let mut s = chain(20);
        for p in &mut s.procs {
            p.kind = 0;
        }
        let mut world = World::default();
        world.update(&s, 0);
        world.update(&s, 1_200);
        let walking: Vec<_> = world
            .live
            .iter()
            .filter(|r| r.mind.target.is_some() && r.mind.next > 1_300)
            .map(|r| (r.body, r.mind.position(1_200, r.home), r.mind.until))
            .collect();
        assert!(!walking.is_empty(), "some resident is mid-stride");
        world.update(&s, 1_300);
        for (body, at, until) in walking {
            let r = world
                .live
                .iter()
                .find(|r| r.body == body)
                .ok_or("the body survives a sample")?;
            assert_eq!(r.mind.until, until, "a sample does not restart the walk");
            let now = r.mind.position(1_300, r.home);
            let step = (now.0 - at.0).abs() + (now.1 - at.1).abs();
            assert!(step <= 40, "100 ms of walking moves a body {step} px");
        }
        Ok(())
    }

    #[test]
    fn a_population_change_never_moves_a_body_that_stays() {
        let mut s = chain(20);
        for p in &mut s.procs {
            p.kind = 0;
        }
        let mut world = World::default();
        world.update(&s, 0);
        world.update(&s, 600);
        let before: Vec<_> = world
            .live
            .iter()
            .map(|r| (r.body, r.mind.position(600, r.home)))
            .collect();
        s.procs.extend((21..=60).map(process));
        world.update(&s, 1_000);
        let mut survived = 0;
        for (body, at) in before {
            let Some(r) = world.live.iter().find(|r| r.body == body) else {
                continue;
            };
            survived += 1;
            let now = r.mind.position(1_000, r.home);
            let step = (now.0 - at.0).abs() + (now.1 - at.1).abs();
            assert!(
                step <= 90,
                "400 ms after the village grew, a standing body moved {step} px"
            );
        }
        assert!(
            survived >= 10,
            "most bodies are untouched by a population change"
        );
    }

    #[test]
    fn a_family_keeps_its_body_when_its_oldest_member_exits()
    -> std::result::Result<(), &'static str> {
        let family = crate::identity::AppId {
            key: "browser".into(),
            label: "Browser".into(),
            evidence: "executable".into(),
            service: None,
            verified: true,
        };
        let mut s = chain(12);
        s.procs[3].kind = 0;
        s.procs[7].kind = 0;
        s.procs[3].app = Some(family.clone());
        s.procs[7].app = Some(family);
        let mut world = World::default();
        world.update(&s, 0);
        let before = world
            .visible(0, true)
            .into_iter()
            .find(|a| a.count >= 2)
            .map(|a| (a.kind, a.x, a.y));
        let (kind, x, y) = before.ok_or("the family has a body")?;
        // The oldest member exits; a younger one becomes the face of the family.
        s.procs.remove(3);
        world.update(&s, 1000);
        let after = world
            .visible(1000, true)
            .into_iter()
            .find(|a| a.kind == kind && (a.x, a.y) == (x, y));
        assert!(
            after.is_some(),
            "the family keeps the body it was already standing in"
        );
        Ok(())
    }

    #[test]
    fn a_group_keeps_the_body_it_already_had() -> std::result::Result<(), &'static str> {
        let mut world = World::default();
        let mut s = chain(35);
        // Two processes of one family: the older one stands for the family.
        s.procs[4].app = Some(crate::identity::AppId {
            key: "editor".into(),
            label: "Editor".into(),
            evidence: "executable".into(),
            service: None,
            verified: true,
        });
        world.update(&s, 0);
        let first = world.visible(0, true);
        let editor = first
            .iter()
            .find(|a| a.id == s.procs[4].id || a.count > 1)
            .map(|a| (a.kind, a.x, a.y))
            .ok_or("the family has a body")?;
        // A younger member of the same family joins later, so it sorts after the
        // oldest and the face of the group must not move.
        s.procs.push(Proc {
            app: Some(crate::identity::AppId {
                key: "editor".into(),
                label: "Editor".into(),
                evidence: "executable".into(),
                service: None,
                verified: true,
            }),
            id: Id {
                pid: 900,
                start: 900,
            },
            kind: s.procs[4].kind,
            name: "editor".into(),
            ..Proc::default()
        });
        world.update(&s, 1000);
        let later = world.visible(1000, true);
        let after = later
            .iter()
            .find(|a| (a.kind, a.x, a.y) == editor)
            .ok_or("the same body stands in the same place")?;
        assert!(after.count >= 2, "the newcomer joined that body");
        Ok(())
    }

    #[test]
    fn spawn_by_parent_reuse_and_farewell_are_distinct()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut world = World::default();
        let mut s = chain(1);
        world.update(&s, 0);
        let mut child = process(2);
        child.rss = u64::MAX;
        child.kind = 6;
        child.state = 'Z';
        s.procs.push(child.clone());
        world.update(&s, 1000);
        // A body that comes into being walks in from outside the meadow, so no
        // creature is ever created standing in the middle of the village.
        let born = world
            .visible(1000, false)
            .into_iter()
            .find(|a| a.id == child.id)
            .ok_or("the new body is drawn as soon as it is entitled")?;
        assert_eq!(born.kind, 6);
        assert_eq!(born.life, Life::Arriving);
        assert!(
            born.x <= 200 || born.x >= 766,
            "a new body starts at the edge of the meadow, not inside it"
        );
        let settled = world
            .visible(1000 + 12_000, false)
            .into_iter()
            .find(|a| a.id == child.id)
            .ok_or("the new body arrives and stays")?;
        assert_eq!(settled.life, Life::Active);
        assert!(
            (1..1280).contains(&settled.x) && (200..520).contains(&settled.y),
            "the body has walked into the meadow"
        );
        s.procs[1].id.start += 10;
        world.update(&s, 2000);
        assert_eq!(world.position(child.id), None);
        assert!(world.position(s.procs[1].id).is_some());
        let visible = world.visible(2000, false);
        assert!(
            visible
                .iter()
                .any(|a| a.id == child.id && a.kind == FAREWELL)
        );
        // The body that lost its place walks out of the village: it is still
        // drawn as it goes, and it is gone once its walk is over.
        assert!(visible.iter().any(|a| a.life == Life::Departing));
        // The body that lost its place is drawn on its way out and gone once the
        // walk is over, so the village settles back to two.
        assert_eq!(world.visible(2000 + 9_000, false).len(), 2);
        assert_eq!(world.visible(2000 + 20_000, false).len(), 2);
        Ok(())
    }

    #[test]
    fn boot_seek_and_degraded_samples_do_not_emit_false_exits() {
        for mode in 0..4 {
            let mut world = World::default();
            let mut s = chain(5);
            s.time = 100;
            world.update(&s, 1000);
            s.procs.clear();
            match mode {
                0 => s.degraded = true,
                1 => s.boot = "new".into(),
                2 => s.time = 99,
                _ => (),
            }
            world.update(&s, if mode == 3 { 0 } else { 1500 });
            let actors = world.visible(1500, false);
            if mode == 0 {
                assert_eq!(actors.len(), 5);
                assert!(
                    actors
                        .iter()
                        .all(|a| a.kind != FAREWELL && a.life == Life::Active)
                );
            } else {
                assert!(actors.is_empty());
            }
        }
    }

    #[test]
    fn a_reclassified_habitat_keeps_the_same_walk_across_samples() {
        let sample = chain(1);
        let mut world = World::default();
        world.update(&sample, 0);
        world.live[0].at = Some((460, 365));
        let body = world.live[0].body;
        world.place(&sample, 100, |_| MOLE);
        let r = &world.live[0];
        let route = (r.mind.from, r.mind.target, r.mind.start);
        assert!(r.band);
        assert_eq!(route.0, (460, 365));
        world.place(&sample, 101, |_| MOLE);
        let r = &world.live[0];
        assert_eq!(r.body, body);
        assert_eq!((r.mind.from, r.mind.target, r.mind.start), route);
    }

    #[test]
    fn incomplete_and_unreadable_samples_keep_the_pose_until_a_confirmed_exit() {
        let mut sample = chain(1);
        let id = sample.procs[0].id;
        let mut world = World::default();
        world.update(&sample, 0);
        world.live[0].at = Some((460, 366));
        let body = world.visible(0, false)[0].body;
        sample.procs.clear();
        sample.enumeration_incomplete = true;
        world.update(&sample, 100);
        assert_eq!(world.visible(100, false)[0].body, body);
        assert!(world.spirits.is_empty());
        sample.enumeration_incomplete = false;
        sample.unreadable_pids.push(id.pid);
        world.update(&sample, 200);
        assert_eq!(world.visible(200, false)[0].body, body);
        assert!(world.spirits.is_empty());
        let pose = world.cosmetic(300, false, id);
        sample.unreadable_pids.clear();
        world.update(&sample, 300);
        assert_eq!(world.cosmetic(300, false, id), None);
        assert!(
            world
                .spirits
                .iter()
                .any(|(_, a)| a.id == id && Some((a.x, a.y)) == pose)
        );
    }

    #[test]
    fn animation_uses_elapsed_time_and_observed_activity() {
        let mut s = chain(1);
        let mut world = World::default();
        world.update(&s, 0);
        let base = world.live[0].speed();
        let still = world.visible(0, true);
        assert_eq!(still, world.visible(u64::MAX, true));
        assert_ne!(world.visible(0, false), world.visible(400, false));
        assert!(!still[0].io && !still[0].gpu && !still[0].sleep);
        s.procs[0].io = Some(1);
        s.procs[0].gpu = Some(1);
        s.procs[0].cpu = Some(240.0);
        world.update(&s, 1000);
        assert!(world.live[0].speed() > base);
        assert!((0.0..240.0).contains(&world.live[0].cpu));
        let busy = &world.visible(1000, false)[0];
        assert!(busy.io && busy.gpu);
        s.procs[0].state = 'S';
        s.procs[0].stale = true;
        world.update(&s, 2000);
        let stale = &world.visible(2500, false)[0];
        assert!(!stale.io && !stale.gpu && stale.sleep);
        s.procs[0].state = 'T';
        world.update(&s, 3000);
        assert_eq!(world.visible(3000, false), world.visible(u64::MAX, false));
        s.procs[0].state = 'D';
        world.update(&s, 4000);
        assert!((4000..6000).all(|t| world.visible(t, false)[0].frame < 2));
    }

    #[test]
    fn deeply_nested_input_is_iterative_even_with_children_first() {
        let mut s = chain(10_000);
        s.procs.reverse();
        let order = tree(&s, &HashSet::new());
        assert_eq!(order.len(), 10_000);
        assert!(
            order
                .iter()
                .enumerate()
                .all(|(i, &pair)| pair == (9999 - i, i))
        );
        assert_eq!(
            tree(&s, &HashSet::from([s.procs[9998].id])),
            [(9999, 0), (9998, 1)]
        );
    }

    #[test]
    fn parent_is_snapshot_local_and_rejects_stale_reused_or_ambiguous_pids() {
        let mut s = chain(3);
        assert_eq!(parent(&s, &s.procs[2]), Some(s.procs[1].id));
        s.procs[2].parent = 1;
        assert_eq!(parent(&s, &s.procs[2]), Some(s.procs[0].id));
        s.procs[0].id.start = 4;
        assert_eq!(parent(&s, &s.procs[2]), None);
        s.procs[0].stale = true;
        s.procs[0].id.start = 1;
        assert_eq!(parent(&s, &s.procs[2]), None);
        s.procs[0].stale = false;
        s.procs.push(process(1));
        assert_eq!(parent(&s, &s.procs[2]), None);
        s.procs[2].parent = 999;
        assert_eq!(parent(&s, &s.procs[2]), None);
    }

    #[test]
    fn a_single_species_can_fill_the_meadow_and_share_activity() {
        let mut s = chain(100);
        for p in &mut s.procs {
            p.kind = 255;
            p.state = 'S';
        }
        s.procs[1].gpu = Some(10);
        s.procs[2].io = Some(2);
        s.procs[3].state = 'R';
        s.procs[4].rss = u64::MAX;
        let mut world = World::default();
        world.update(&s, u64::MAX);
        let actors = world.visible(u64::MAX, true);
        assert_eq!(actors.len(), LIVE);
        assert!(actors.iter().all(|a| a.kind == 0));
        assert!(
            actors
                .iter()
                .any(|a| a.count == 65 && a.io && a.gpu && !a.sleep && a.size == 31)
        );
        assert!(
            actors
                .iter()
                .filter(|a| a.count == 1)
                .all(|a| a.sleep && !a.io && !a.gpu)
        );
    }

    #[test]
    fn arbitrary_same_tick_forests_have_one_ordered_visit_per_process() {
        for round in 0..32 {
            let mut s = chain(128);
            for p in &mut s.procs {
                p.id.start = round;
                p.parent = (seed(p.id) % 135) as u32;
            }
            let mut path = Vec::new();
            let mut seen = HashSet::new();
            let mut previous_child = HashMap::new();
            for (i, depth) in tree(&s, &HashSet::new()) {
                assert!(seen.insert(i));
                assert!(depth <= path.len());
                path.truncate(depth);
                let p = &s.procs[i];
                let link = path.last().copied();
                assert_eq!(parent(&s, p), link);
                assert!(previous_child.insert(link, i).is_none_or(|j| j < i));
                path.push(p.id);
            }
            assert_eq!(seen.len(), s.procs.len());
        }
    }

    #[test]
    fn same_tick_cycles_do_not_escape_collapse() {
        let mut s = chain(4);
        s.procs[0].id.start = 2;
        s.procs[0].parent = 2;
        s.procs[3].parent = 4;
        assert_eq!(parent(&s, &s.procs[0]), None);
        assert_eq!(tree(&s, &HashSet::new()), [(0, 0), (1, 1), (2, 2), (3, 0)]);
        assert_eq!(tree(&s, &HashSet::from([s.procs[0].id])), [(0, 0), (3, 0)]);
    }
}

#[cfg(test)]
mod navigation_tests {
    use crate::terrain;

    #[test]
    fn the_river_is_not_walkable_but_the_bridge_is() {
        let mut blocked = 0;
        for y in 260..430 {
            let (centre, radius) = terrain::river(y);
            for x in (centre - radius)..=(centre + radius) {
                if terrain::on_bridge(x, y) {
                    assert!(terrain::standable(x, y), "the bridge is a crossing");
                    continue;
                }
                assert!(!terrain::standable(x, y), "water at {x},{y}");
                blocked += 1;
            }
        }
        assert!(blocked > 500, "the river is a real obstacle");
    }

    #[test]
    fn the_houses_are_not_walkable() {
        for (cx, ground) in [(303, 306), (719, 318)] {
            assert!(!terrain::standable(cx, ground - 20));
            assert!(terrain::building(cx + 58, ground - 36));
            assert!(terrain::building(cx, ground - 55));
            assert!(terrain::standable(cx, ground + 24));
        }
    }

    #[test]
    fn wet_bank_and_fence_contacts_fail_for_a_dry_centre() {
        assert!(terrain::standable(531, 315));
        assert!(!terrain::sprite_supported(531, 315, 31));
        assert!(terrain::standable(200, 386));
        assert!(!terrain::sprite_supported(200, 386, 24));
        assert!(terrain::sprite_supported(588, 340, 24));
    }

    #[test]
    fn a_walk_across_the_river_needs_the_bridge() {
        let west = (480, 300);
        let east = (700, 300);
        let (centre, radius) = terrain::river(300);
        let _ = (centre, radius);
        assert!(
            !terrain::reachable(west, east),
            "a straight walk that crosses water is refused"
        );
        let near_bridge = (terrain::BRIDGE_X - 60, terrain::BRIDGE_Y);
        assert!(terrain::reachable(
            near_bridge,
            (terrain::BRIDGE_X + 60, terrain::BRIDGE_Y)
        ));
    }

    #[test]
    fn leaving_the_village_happens_off_the_picture() {
        let left = terrain::offstage(320, true);
        let right = terrain::offstage(320, false);
        assert!(left.0 < 0 && right.0 > terrain::W);
    }
}
