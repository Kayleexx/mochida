use crate::behaviour::{self, Mind, Personality, Routine, Situation};
use crate::model::*;
use std::collections::{HashMap, HashSet, VecDeque};

const LIVE: usize = 36;
const SPIRITS: usize = 32;
const MOLE: u8 = 5;
const MASCOT: u8 = 7;
const FAREWELL: u8 = 8;
const ARRIVAL_MS: u64 = 650;
const FAREWELL_MS: u64 = 1500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub id: Id,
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
    pub members: Vec<Id>,
}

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
    arrival: Option<(u64, i32, i32)>,
    mind: Mind,
    home: (i32, i32),
    personality: Personality,
}

#[derive(Default)]
pub struct World {
    last: Option<(String, u64, u64)>,
    live: Vec<Resident>,
    positions: Vec<(Id, usize)>,
    /// Counter for bodies, so each one has an identity of its own.
    bodies: u64,
    /// Bodies reused from the last update, so a face change is not a new body.
    carried: HashSet<Id>,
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

fn pick_spot(kind: u8, seed: u64, taken: &HashSet<(i32, i32)>) -> (i32, i32) {
    let (cx, cy) = match kind {
        1 => (660, 330),
        2 => (260, 300),
        3 => (590, 285),
        4 => (710, 375),
        MOLE => (480, 480),
        6 => (260, 380),
        MASCOT if !taken.contains(&(480, 320)) => return (480, 320),
        _ => (440, 330),
    };
    let target = (
        cx + (seed % 301) as i32 - 150,
        cy + ((seed >> 16) % 171) as i32 - 85,
    );
    let distance = |&(x, y): &(i32, i32)| (x - target.0).pow(2) + (y - target.1).pow(2);
    if kind == MOLE {
        return (0..2)
            .flat_map(|row| (0..18).map(move |col| (194 + col * 33 + row * 16, 462 + row * 42)))
            .filter(|p| !taken.contains(p))
            .min_by_key(distance)
            .unwrap_or((cx, cy));
    }
    MEADOW
        .iter()
        .copied()
        .filter(|p| !taken.contains(p))
        .min_by_key(distance)
        .unwrap_or((cx, cy))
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
            arrival: None,
            mind: Mind::settled(seed, (x, y), 0),
            home: (x, y),
            personality: Personality::of(seed),
        }
    }

    fn continue_from(&mut self, prev: &Self, elapsed: u64, ms: u64) {
        let blend = elapsed as f32 / (elapsed as f32 + 700.0);
        self.cpu = prev.cpu + (self.cpu - prev.cpu) * blend;
        self.actor.size = self
            .actor
            .size
            .clamp(prev.actor.size - 1, prev.actor.size + 1);
        self.phase = prev.phase_at(elapsed);
        self.arrival = prev.arrival.filter(|(at, _, _)| ms - at < ARRIVAL_MS);
    }

    /// Cosmetic state survives a telemetry update. A process update is not a
    /// reason to teleport a resident or restart its routine.
    fn carry(&mut self, prev: &Self) {
        let same_body = prev.actor.id == self.actor.id && prev.actor.kind == self.actor.kind;
        // A family keeps its body when its oldest member exits: the new face is
        // a different process, but the resident a reader is watching has not
        // moved, woken up or changed character.
        let same_family = prev.actor.kind == self.actor.kind
            && prev.family.is_some()
            && prev.family == self.family;
        if same_body || same_family {
            self.mind = prev.mind;
            self.home = prev.home;
            self.personality = prev.personality;
        }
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
            _ => (if self.actor.sleep { 0.45 } else { 1.25 }) + self.cpu.sqrt() * 0.22,
        }
    }

    fn phase_at(&self, elapsed: u64) -> f32 {
        (self.phase + elapsed as f32 * 0.001 * self.speed()).fract()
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
        if reduced {
            return a;
        }
        let phase = self.phase_at(elapsed);
        a.frame = (phase * 4.0) as u8;
        let wave = (phase - 0.5).abs() * 4.0 - 1.0;
        let at = self.mind.position(ms, self.home);
        a.x = at.0;
        a.y = at.1;
        a.routine = self.mind.routine as u8;
        let blink = (ms.wrapping_add(a.seed % 3_600)) % 4_300 < 140;
        a.mood = match self.mind.current_mood(ms) {
            0 if blink && !a.sleep && !matches!(self.state, 'T' | 't' | 'Z') => 1,
            other => other,
        };
        match self.state {
            'T' | 't' => a.frame = 0,
            'D' => a.frame %= 2,
            _ if a.sleep => a.y += (wave * 0.8).round() as i32,
            _ if self.mind.walking(ms) => {
                a.frame = ((ms / 170) % 4) as u8;
                a.y -= (wave.abs() * 1.4).round() as i32;
            }
            _ => a.y += (wave * 0.6).round() as i32,
        }
        if let Some((born, x, y)) = self.arrival {
            let t = ms.saturating_sub(born).min(ARRIVAL_MS) as f32 / ARRIVAL_MS as f32;
            let remaining = 1.0 - t * t * (3.0 - 2.0 * t);
            a.x += ((x - a.x) as f32 * remaining).round() as i32;
            a.y += ((y - a.y) as f32 * remaining - 36.0 * t * (1.0 - t)).round() as i32;
            a.size -= ((a.size - 20) as f32 * remaining).round() as i32;
        }
        a
    }
}

impl World {
    pub fn update(&mut self, s: &Sample, ms: u64) {
        self.place(s, ms, |p| p.kind)
    }
    pub fn place(&mut self, s: &Sample, ms: u64, habitat: impl Fn(&Proc) -> u8) {
        if self
            .last
            .as_ref()
            .is_some_and(|(boot, time, at)| boot != &s.boot || s.time < *time || ms < *at)
        {
            *self = Self::default();
        }
        let elapsed = self.last.as_ref().map_or(0, |last| ms - last.2);
        let mut occupied = HashSet::with_capacity(LIVE);
        let mut taken: HashSet<u64> = HashSet::with_capacity(LIVE);
        let mut batches = Vec::with_capacity(LIVE);
        let previous: [usize; 8] = std::array::from_fn(|k| {
            self.live
                .iter()
                .filter(|r| usize::from(r.actor.kind) == k)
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
        let band = |r: &Resident, home: u8| (r.actor.y > 430) == (home == MOLE);
        let mut matched: Vec<Option<usize>> = vec![None; batches.len()];
        let mut taken: HashSet<u64> = HashSet::with_capacity(LIVE);
        for (bi, (kind, home, ps)) in batches.iter().enumerate() {
            let face = s.procs[ps[0]].id;
            if let Some(at) = (0..self.live.len()).find(|&i| {
                let r = &self.live[i];
                !taken.contains(&r.body)
                    && r.actor.kind == *kind
                    && r.actor.id == face
                    && band(r, *home)
            }) {
                matched[bi] = Some(at);
                taken.insert(self.live[at].body);
            }
        }
        for (bi, (kind, home, ps)) in batches.iter().enumerate() {
            if matched[bi].is_some() {
                continue;
            }
            let Some(key) = app_key(&s.procs[ps[0]]) else {
                continue;
            };
            if let Some(at) = (0..self.live.len()).find(|&i| {
                let r = &self.live[i];
                !taken.contains(&r.body)
                    && r.actor.kind == *kind
                    && r.family.as_deref() == Some(key)
                    && band(r, *home)
            }) {
                matched[bi] = Some(at);
                taken.insert(self.live[at].body);
            }
        }
        // A crowd of unresolved processes has no family to follow, so it follows
        // the members it shares with a body already drawn: the face can change
        // without the creature moving.
        for (bi, (kind, home, ps)) in batches.iter().enumerate() {
            if matched[bi].is_some() || ps.len() > 512 {
                continue;
            }
            let mut best: Option<(usize, usize)> = None;
            for (i, r) in self.live.iter().enumerate() {
                if taken.contains(&r.body)
                    || r.actor.kind != *kind
                    || !band(r, *home)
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
        let mut carried = HashSet::with_capacity(LIVE);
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
                    pick_spot(home, target, &occupied)
                });
            occupied.insert((x, y));
            for &i in &ps {
                positions[i] = (s.procs[i].id, live.len());
            }
            let mut resident = Resident::new(s, kind, &ps, (x, y));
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
            }
            representatives.push(ps[0]);
            live.push(resident);
        }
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
            if self.last.is_some() && self.position(a.id).is_none() {
                let offset = if a.y > 490 { -6 } else { 6 };
                let start = parent
                    .map(|(_, p)| p)
                    .map_or((a.x, a.y + offset), |(px, py)| {
                        (px + if px < a.x { 24 } else { -24 }, py)
                    });
                resident.arrival = Some((ms, start.0, start.1));
            }
        }
        self.behave(&mut live, ms);
        self.farewells(&positions, ms, s.degraded);
        // A body can lose its place to regrouping while every process behind it
        // is still alive. That is a change of what the village shows, not a
        // death, so it drifts away over the same bounded farewell instead of
        // blinking out between two frames.
        for prev in self.live.iter().filter(|_| !s.degraded) {
            // A body survives if the same body is still drawn, whatever process
            // now stands behind it. Otherwise it drifts away, even when the
            // processes it stood for simply joined another crowd.
            if carried.contains(&prev.actor.id) || live.iter().any(|r| r.body == prev.body) {
                continue;
            }
            if self.spirits.iter().any(|(_, a)| a.id == prev.actor.id) {
                continue;
            }
            if self.spirits.len() == SPIRITS {
                self.spirits.pop_front();
            }
            let mut leaving = prev.actor.clone();
            let (x, y) = prev.mind.position(ms, prev.home);
            leaving.x = x;
            leaving.y = y;
            leaving.count = 0;
            self.spirits.push_back((ms, leaving));
        }
        self.positions = positions;
        self.live = live;
        self.carried = carried;
        self.trace(s.time, ms);
        self.last = Some((s.boot.clone(), s.time, ms));
    }

    /// One JSON line per update when MOCHIDA_TRACE names a file: which bodies
    /// are drawn, which members they stand for, and which are drifting away.
    /// Only diagnostics; nothing in the village reads it.
    fn trace(&self, time: u64, ms: u64) {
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
        line.push_str("]}\n");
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
        let mut settled = [(0, 0); LIVE];
        let count = live.len().min(LIVE);
        for (slot, resident) in live.iter().take(count).enumerate() {
            settled[slot] = resident
                .mind
                .target
                .unwrap_or_else(|| resident.mind.position(ms, resident.home));
        }
        for (i, resident) in live.iter_mut().enumerate() {
            if ms < resident.mind.next {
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
            if let Some(target) = mind.target {
                mind.until = ms.saturating_add(behaviour::travel_ms(at, target));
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

    fn farewells(&mut self, positions: &[(Id, usize)], ms: u64, degraded: bool) {
        self.spirits
            .retain(|(at, a)| ms - at < FAREWELL_MS && index(positions, a.id).is_none());
        if !degraded {
            let mut current = positions.iter().peekable();
            let mut departures: [Option<Id>; LIVE] = [None; LIVE];
            for &(id, group) in &self.positions {
                while current.peek().is_some_and(|p| p.0 < id) {
                    current.next();
                }
                if current.peek().is_none_or(|p| p.0 != id)
                    && departures[group].is_none_or(|old| id.start < old.start)
                {
                    departures[group] = Some(id);
                }
            }
            for (r, departed) in self.live.iter().zip(departures) {
                let a = &r.actor;
                if let Some(id) = departed {
                    if self.spirits.len() == SPIRITS {
                        self.spirits.pop_front();
                    }
                    self.spirits.push_back((
                        ms,
                        Actor {
                            id,
                            kind: FAREWELL,
                            x: a.x,
                            y: a.y,
                            mood: 1,
                            routine: 8,
                            size: 20,
                            frame: 0,
                            sleep: false,
                            seed: seed(id),
                            count: 1,
                            io: false,
                            gpu: false,
                            members: Vec::new(),
                        },
                    ));
                }
            }
        }
    }

    /// A cosmetic reaction (content, nibbling, delight) for one resident.
    /// Returns false when the identity is no longer on the map.
    pub fn react(&mut self, id: Id, mood: u8, now: u64, hold_ms: u64) -> bool {
        let Some(index) = index(&self.positions, id) else {
            return false;
        };
        if let Some(resident) = self.live.get_mut(index) {
            resident.mind.react(mood, now, hold_ms);
            return true;
        }
        false
    }

    /// Send a bounded set of residents towards one point (the village bell).
    pub fn gather(&mut self, ids: &[Id], at: (i32, i32), now: u64) {
        for (n, id) in ids.iter().enumerate() {
            let Some(index) = index(&self.positions, *id) else {
                continue;
            };
            let Some(resident) = self.live.get_mut(index) else {
                continue;
            };
            let from = resident.mind.position(now, resident.home);
            let underground = from.1 > 430;
            let mut ring = (
                at.0 + (n as i32 - 2) * 14,
                at.1 + if n < 3 { -8 } else { 8 },
            );
            if underground {
                ring.1 = ring.1.max(455);
            } else if ring.1 > 420 {
                ring.1 = 415;
            }
            resident.mind.routine = Routine::Greet;
            resident.mind.from = from;
            resident.mind.target = Some(ring);
            resident.mind.start = now;
            resident.mind.until = now.saturating_add(behaviour::travel_ms(from, ring));
            resident.mind.next = resident
                .mind
                .until
                .saturating_add(behaviour::stagger(resident.actor.seed, now / 1_000));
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
        Some(resident.mind.position(ms, resident.home))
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
            self.live
                .iter()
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
        actors.sort_unstable_by_key(|a| (a.y, a.id));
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
        let standing: Vec<_> = world
            .display(400, true)
            .into_iter()
            .filter(|a| a.count > 0)
            .collect();
        let positions: HashSet<_> = standing.iter().map(|a| (a.x, a.y)).collect();
        assert_eq!(positions.len(), LIVE);
        assert!(positions.iter().all(|p| p.1 > 430));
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
    fn nearby_children_follow_only_fresh_links_and_spirits_dissolve() {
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
        let late = world.display(1800, false);
        assert!(late.iter().all(|a| {
            early
                .iter()
                .any(|b| a.id == b.id && a.y < b.y && a.size < b.size)
        }));
        assert_eq!(early, world.display(1800, true));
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
            assert!((190..=775).contains(&a.x));
            assert!(if a.kind == MOLE {
                (455..=510).contains(&a.y)
            } else {
                (232..=407).contains(&a.y)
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
        assert_eq!(world.visible(2000, false).len(), SPIRITS);
        assert!(world.visible(2000 + FAREWELL_MS, false).is_empty());
    }

    #[test]
    fn growth_and_regrouping_do_not_fake_exits() {
        let mut s = chain(35);
        let mut world = World::default();
        world.update(&s, 0);
        let old = world.visible(0, true);
        s.procs.extend((36..=100).map(process));
        world.update(&s, 1000);
        let new: Vec<_> = world
            .visible(1000, true)
            .into_iter()
            .filter(|a| a.count > 0)
            .collect();
        assert_eq!(new.len(), LIVE);
        assert_eq!(new.iter().map(|a| a.count).sum::<usize>(), 100);
        for a in new {
            if let Some(previous) = old.iter().find(|p| p.id == a.id) {
                assert_eq!((a.x, a.y), (previous.x, previous.y));
            }
        }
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
    fn spawn_by_parent_reuse_and_farewell_are_distinct() {
        let mut world = World::default();
        let mut s = chain(1);
        world.update(&s, 0);
        let p = &world.visible(0, true)[0];
        let mut child = process(2);
        child.rss = u64::MAX;
        child.kind = 6;
        child.state = 'Z';
        s.procs.push(child.clone());
        world.update(&s, 1000);
        assert!(world.visible(1000, false).iter().any(|a| a.id == child.id
            && a.kind == 6
            && a.size == 20
            && (a.x - p.x).abs() == 24
            && a.y == p.y));
        assert!(
            world
                .visible(1000 + ARRIVAL_MS, false)
                .iter()
                .any(|a| a.id == child.id && a.size == 31)
        );
        s.procs[1].id.start += 10;
        world.update(&s, 2000);
        assert_eq!(world.position(child.id), None);
        assert!(world.position(s.procs[1].id).is_some());
        let visible = world.visible(2000, false);
        assert_eq!(visible.len(), 3);
        assert!(
            visible
                .iter()
                .any(|a| a.id == child.id && a.kind == FAREWELL)
        );
        assert_eq!(world.visible(3500, false).len(), 2);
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
            assert!(world.visible(1500, false).is_empty());
        }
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
