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
    actor: Actor,
    state: char,
    cpu: f32,
    phase: f32,
    leader: Option<(u64, i32)>,
    arrival: Option<(u64, i32, i32)>,
}

#[derive(Default)]
pub struct World {
    last: Option<(String, u64, u64)>,
    live: Vec<Resident>,
    positions: HashMap<Id, (i32, i32)>,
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

fn groups(sample: &Sample) -> Vec<(u8, Vec<usize>)> {
    let mut species: [Vec<usize>; 8] = std::array::from_fn(|_| Vec::new());
    for (index, p) in sample.procs.iter().enumerate() {
        let i = usize::from(p.kind);
        species[if i < 8 { i } else { 0 }].push(index);
    }
    let mut slots = species.each_ref().map(|ps| usize::from(!ps.is_empty()));
    for _ in slots.iter().sum::<usize>()..LIVE {
        let Some(i) = (0..8)
            .filter(|&i| slots[i] < species[i].len() && (i != usize::from(MOLE) || slots[i] < 12))
            .max_by_key(|&i| species[i].len().saturating_mul(100) / (slots[i] + 1))
        else {
            break;
        };
        slots[i] += 1;
    }
    let mut result = Vec::with_capacity(LIVE);
    for (i, mut ps) in species.into_iter().enumerate() {
        if ps.is_empty() {
            continue;
        }
        ps.sort_unstable_by_key(|&j| {
            let id = sample.procs[j].id;
            (id.start, id.pid)
        });
        for _ in 1..slots[i] {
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
        let mut members = Vec::new();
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
            members,
        };
        Self {
            actor,
            state,
            cpu,
            phase: (seed % 1000) as f32 / 1000.0,
            leader: None,
            arrival: None,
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
        match self.state {
            'T' | 't' => a.frame = 0,
            'D' => a.frame %= 2,
            _ if a.sleep => a.y += (wave * 0.8).round() as i32,
            _ => {
                let (pace, direction) = self.leader.unwrap_or((a.seed, 0));
                let delay = if direction == 0 { 0 } else { 360 };
                let step = (ms.saturating_sub(delay) % 6400 + pace % 6400) % 6400;
                let walk = (step as i32 - 3200).abs() - 1600;
                a.x += walk / 400 + direction;
                a.y -= (1.0 - wave.abs()).round() as i32;
            }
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
        let mut batches = Vec::with_capacity(LIVE);
        for (kind, ps) in groups(s) {
            let home = habitat(&s.procs[ps[0]]);
            let old = self.live.iter().find(|r| {
                r.actor.kind == kind
                    && r.actor.id == s.procs[ps[0]].id
                    && (r.actor.y > 430) == (home == MOLE)
            });
            if let Some(r) = old {
                occupied.insert((r.actor.x, r.actor.y));
            }
            batches.push((kind, home, ps, old));
        }
        let mut positions = HashMap::with_capacity(s.procs.len());
        let mut live = Vec::with_capacity(batches.len());
        let mut representatives = Vec::with_capacity(batches.len());
        for (kind, home, ps, old) in batches {
            let id = s.procs[ps[0]].id;
            let (x, y) = old
                .map(|r| (r.actor.x, r.actor.y))
                .or_else(|| {
                    self.position(id).filter(|p| {
                        !occupied.contains(p)
                            && (p.1 > 430) == (home == MOLE)
                            && (*p != (480, 320) || home == MASCOT)
                    })
                })
                .unwrap_or_else(|| pick_spot(home, seed(id), &occupied));
            occupied.insert((x, y));
            for &i in &ps {
                positions.insert(s.procs[i].id, (x, y));
            }
            let mut resident = Resident::new(s, kind, &ps, (x, y));
            if let Some(prev) = old {
                resident.continue_from(prev, elapsed, ms);
            }
            representatives.push(ps[0]);
            live.push(resident);
        }
        let links = parents(s);
        for (resident, process) in live.iter_mut().zip(representatives) {
            let a = &resident.actor;
            let parent = links[process]
                .map(|i| s.procs[i].id)
                .and_then(|id| positions.get(&id).map(|&p| (id, p)))
                .filter(|&(_, (px, py))| (px, py) != (a.x, a.y) && (py > 430) == (a.y > 430));
            if let Some((id, (px, py))) = parent
                && (px - a.x).abs() <= 100
                && (py - a.y).abs() <= 50
            {
                resident.leader = Some((seed(id), (px - a.x).signum()));
            }
            if self.last.is_some() && !self.positions.contains_key(&a.id) {
                let offset = if a.y > 490 { -6 } else { 6 };
                let start = parent
                    .map(|(_, p)| p)
                    .map_or((a.x, a.y + offset), |(px, py)| {
                        (px + if px < a.x { 24 } else { -24 }, py)
                    });
                resident.arrival = Some((ms, start.0, start.1));
            }
        }
        self.farewells(&positions, ms, s.degraded);
        self.positions = positions;
        self.live = live;
        self.last = Some((s.boot.clone(), s.time, ms));
    }

    fn farewells(&mut self, positions: &HashMap<Id, (i32, i32)>, ms: u64, degraded: bool) {
        self.spirits
            .retain(|(at, a)| ms - at < FAREWELL_MS && !positions.contains_key(&a.id));
        if !degraded {
            for r in &self.live {
                let a = &r.actor;
                let departed = std::iter::once(a.id)
                    .chain(a.members.iter().copied())
                    .find(|id| !positions.contains_key(id));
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

    pub fn position(&self, id: Id) -> Option<(i32, i32)> {
        self.positions.get(&id).copied()
    }

    pub fn visible(&self, ms: u64, reduced: bool) -> Vec<Actor> {
        self.frame(ms, reduced, true)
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
        let display = world.display(400, false);
        assert_eq!(display.len(), LIVE);
        assert_eq!(
            display.iter().map(|a| a.count).sum::<usize>(),
            s.procs.len()
        );
        let positions: HashSet<_> = world
            .display(400, true)
            .iter()
            .map(|a| (a.x, a.y))
            .collect();
        assert_eq!(positions.len(), LIVE);
        assert!(positions.iter().all(|p| p.1 > 430));
        let mut detailed = world.visible(400, false);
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
        let new = world.visible(1000, true);
        assert_eq!(new.len(), LIVE);
        assert_eq!(new.iter().map(|a| a.count).sum::<usize>(), 100);
        for a in new {
            if let Some(previous) = old.iter().find(|p| p.id == a.id) {
                assert_eq!((a.x, a.y), (previous.x, previous.y));
            }
        }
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
