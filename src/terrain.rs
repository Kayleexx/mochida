//! Where a creature may stand and walk.
//!
//! The village is drawn from authored coordinates in `art.rs`, so navigation is
//! derived from the same numbers instead of being guessed at: the river has a
//! centre and a half-width for every row, the two houses and their porches are
//! rectangles, the bridge is the only dry crossing, and the caves are the band
//! below the grass. Nothing here allocates and nothing reads the clock.

pub const W: i32 = 960;
/// The lowest row of open meadow.
pub const GRASS_TOP: i32 = 252;
/// The first row of the caves, below the grass and its fence line.
pub const CAVE_TOP: i32 = 444;
pub const CAVE_ART_TOP: i32 = 435;
pub const CAVE_BOTTOM: i32 = 528;

/// Artwork origins for the two houses (centre x, ground y, shop).
pub const HOUSES: [(i32, i32, bool); 2] = [(303, 306, false), (719, 318, true)];
/// The deck is the only dry crossing. The painter uses this same arch.
pub const FENCES: [(i32, i32, i32); 8] = [
    (50, 289, 7),
    (209, 289, 4),
    (352, 296, 5),
    (671, 306, 6),
    (818, 303, 8),
    (171, 394, 6),
    (457, 408, 5),
    (758, 391, 7),
];
pub const BRIDGE_X: i32 = 589;
pub const BRIDGE_Y: i32 = 348;
pub const BRIDGE_HALF: i32 = 49;

pub const fn bridge_arch(dx: i32) -> i32 {
    dx * dx / 240
}

pub fn on_bridge(x: i32, y: i32) -> bool {
    let dx = x - BRIDGE_X;
    dx.abs() <= BRIDGE_HALF && {
        let deck = BRIDGE_Y + bridge_arch(dx);
        (deck - 8..deck + 8).contains(&y)
    }
}

/// Pixels drawn by the lower railing, in front of the deck.
pub fn front_rail(x: i32, y: i32) -> bool {
    let dx = x - BRIDGE_X;
    if dx.abs() <= BRIDGE_HALF {
        let rail = BRIDGE_Y + bridge_arch(dx);
        if (rail - 1..rail + 3).contains(&y) || y == rail + 5 {
            return true;
        }
    }
    (-4i32..=4).any(|post| {
        let top = BRIDGE_Y + 9 + post * post * 3 / 5 - 12;
        (dx - post * 12).abs() <= 2 && (top - 3..top + 14).contains(&y)
    })
}

pub fn roof(dx: i32, ground: i32) -> (i32, i32) {
    (
        ground - 58 + (dx.abs() - 37).max(0),
        ground - 31 - (dx.abs() - 46).max(0) / 2,
    )
}

/// The river's centre column and half width at this row. It is drawn from these
/// numbers and navigated from these numbers, so the water a reader sees is the
/// water a creature avoids.
pub fn river(y: i32) -> (i32, i32) {
    const POINTS: [(i32, i32, i32); 11] = [
        (250, 494, 4),
        (267, 505, 7),
        (280, 538, 12),
        (295, 571, 17),
        (312, 553, 20),
        (329, 554, 23),
        (356, 591, 26),
        (372, 615, 29),
        (392, 616, 33),
        (416, 671, 42),
        (441, 785, 53),
    ];
    for pair in POINTS.windows(2) {
        let [(a, x, r), (b, u, s)] = [pair[0], pair[1]];
        if y <= b {
            let t = (y - a) as f64 / (b - a) as f64;
            return (
                x + ((u - x) as f64 * t).round() as i32,
                r + (s - r) * (y - a) / (b - a),
            );
        }
    }
    (785, 53)
}

/// True where the river runs.
pub fn water(x: i32, y: i32) -> bool {
    if !(240..540).contains(&y) {
        return false;
    }
    let (centre, radius) = river(y);
    (x - centre).abs() <= radius + 1
}

pub fn building(x: i32, y: i32) -> bool {
    HOUSES.iter().any(|&(cx, ground, shop)| {
        let dx = x - cx;
        let (top, bottom) = roof(dx, ground);
        (dx.abs() <= 60 && (top..=bottom + 4).contains(&y))
            || (dx.abs() <= 53 && (ground - 40..=ground + 3).contains(&y))
            || (dx.abs() <= 17 && (ground + 3..ground + 6).contains(&y))
            || (shop && (-35..=-19).contains(&dx) && (ground - 71..ground - 33).contains(&y))
    })
}

/// Open grass: inside the village, above the caves and clear of obstacles.
pub fn grass(x: i32, y: i32) -> bool {
    (0..W).contains(&x) && (GRASS_TOP..CAVE_TOP).contains(&y) && !building(x, y) && !water(x, y)
}

/// A creature may stand here, above ground or underground.
pub fn standable(x: i32, y: i32) -> bool {
    if grass(x, y) || ((0..W).contains(&x) && (CAVE_TOP..CAVE_BOTTOM).contains(&y)) {
        return true;
    }
    on_bridge(x, y)
}

/// The support under a 24px sprite comes from its paws at rows 19–21.
pub fn sprite_supported(x: i32, y: i32, size: i32) -> bool {
    if !(0..W).contains(&x) {
        return (GRASS_TOP..=CAVE_BOTTOM).contains(&y);
    }
    if (CAVE_TOP..CAVE_BOTTOM).contains(&y) {
        return true;
    }
    if !(GRASS_TOP..CAVE_TOP).contains(&y) || building(x, y) {
        return false;
    }
    let half = size * 5 / 24;
    let foot = y + size / 3;
    if FENCES.iter().any(|&(fx, fy, posts)| {
        (fy - 2..=fy + 3).contains(&foot) && x + half >= fx - 2 && x - half <= fx + posts * 13 + 2
    }) {
        return false;
    }
    if foot >= CAVE_ART_TOP {
        return true;
    }
    let (bank, radius) = river(foot);
    let left = (x - half).max(bank - radius - 1);
    let right = (x + half).min(bank + radius + 1);
    left > right || (on_bridge(left, foot) && on_bridge(right, foot))
}

/// Recover a destination whose projected feet overhang the ground.
pub fn settle_sprite(x: i32, y: i32, underground: bool, size: i32) -> (i32, i32) {
    let (x, y) = settle(x, y, underground);
    if sprite_supported(x, y, size) {
        return (x, y);
    }
    let (top, bottom) = if underground {
        (CAVE_TOP, CAVE_BOTTOM - 1)
    } else {
        (GRASS_TOP, CAVE_TOP - 2)
    };
    for distance in 1i32..=40 {
        for dy in -distance..=distance {
            if !(top..=bottom).contains(&(y + dy)) {
                continue;
            }
            let dx = distance - dy.abs();
            for u in [x - dx, x + dx] {
                if (4..W - 4).contains(&u) && sprite_supported(u, y + dy, size) {
                    return (u, y + dy);
                }
            }
        }
    }
    (x, y)
}

/// A walk from `a` to `b` that never crosses water, a house or the sky.
pub fn reachable(a: (i32, i32), b: (i32, i32)) -> bool {
    if !standable(b.0, b.1) {
        return false;
    }
    let steps = (a.0 - b.0).abs().max((a.1 - b.1).abs()).max(1);
    for step in 1..=steps {
        let x = a.0 + (b.0 - a.0) * step / steps;
        let y = a.1 + (b.1 - a.1) * step / steps;
        if !standable(x, y) {
            return false;
        }
        let above = y < CAVE_TOP;
        let started_above = a.1 < CAVE_TOP;
        let ends_above = b.1 < CAVE_TOP;
        if above != started_above && above != ends_above {
            return false;
        }
    }
    true
}

/// Pull a point back onto the nearest standable row or column, out of water and
/// out of the houses.
pub fn settle(x: i32, y: i32, underground: bool) -> (i32, i32) {
    settle_toward(x, y, underground, true)
}

/// The same pull back onto valid ground, looking to one side of the water first:
/// two bodies that would otherwise leave the river by the same column go
/// opposite ways.
pub fn settle_toward(x: i32, y: i32, underground: bool, right_first: bool) -> (i32, i32) {
    if on_bridge(x, y) {
        return (x, y);
    }
    let x = x.clamp(4, W - 5);
    let mut y = if underground {
        y.clamp(CAVE_TOP, CAVE_BOTTOM)
    } else {
        y.clamp(GRASS_TOP, CAVE_TOP - 2)
    };
    if water(x, y) {
        // Step along the row to the nearest dry column, looking to the side the
        // caller prefers first.
        for step in 1..=48 {
            let (first, second) = if right_first {
                (x + step, x - step)
            } else {
                (x - step, x + step)
            };
            if !water(first, y) && first < W - 4 && first > 4 {
                return settle_toward(first, y, underground, right_first);
            }
            if !water(second, y) && second < W - 4 && second > 4 {
                return settle_toward(second, y, underground, right_first);
            }
        }
    }
    if building(x, y) {
        // Step out of the house towards the nearest clear ground.
        for step in 1..=48 {
            if !building(x, y + step) && (y + step) < CAVE_TOP {
                y += step;
                break;
            }
            if !building(x, y - step) && (y - step) >= GRASS_TOP {
                y -= step;
                break;
            }
        }
    }
    (x, y)
}

/// Terrain detours for a walk whose direct route is blocked. The grid only proposes waypoints. Every link is swept against
/// the continuous scene coordinates before the resident follows it.
pub fn route(
    from: (i32, i32),
    exit: (i32, i32),
    size: i32,
    free: impl Fn((i32, i32)) -> bool,
) -> Vec<(i32, i32)> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    const GRID: i32 = 8;
    const COLS: usize = W as usize / GRID as usize + 1;
    const ROWS: usize = ((CAVE_BOTTOM - GRASS_TOP) / GRID + 1) as usize;
    const NODES: usize = COLS * ROWS;
    let point = |i: usize| {
        (
            (i % COLS) as i32 * GRID,
            GRASS_TOP + (i / COLS) as i32 * GRID,
        )
    };
    let distance = |a: (i32, i32), b: (i32, i32)| {
        let dx = (a.0 - b.0).unsigned_abs();
        let dy = (a.1 - b.1).unsigned_abs();
        10 * dx.max(dy) + 4 * dx.min(dy)
    };
    let stands = |x, y| sprite_supported(x, y, size);
    let clear = |a: (i32, i32), b: (i32, i32)| {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let n = dx.abs().max(dy.abs()).max(1);
        (1..=n).all(|i| {
            let p = (a.0 + dx * i / n, a.1 + dy * i / n);
            stands(p.0, p.1) && free(p)
        })
    };
    if clear(from, exit) {
        return vec![exit];
    }
    let mut cost = [u32::MAX; NODES];
    let mut parent = [NODES; NODES];
    let mut open = BinaryHeap::new();
    for (i, score) in cost.iter_mut().enumerate() {
        let at = point(i);
        let first = distance(from, at);
        if first <= 280 && clear(from, at) {
            *score = first;
            open.push(Reverse((first + distance(at, exit), first, i)));
        }
    }
    while let Some(Reverse((_, spent, i))) = open.pop() {
        if spent != cost[i] {
            continue;
        }
        let at = point(i);
        if distance(at, exit) <= 560 && clear(at, exit) {
            let mut trail = vec![exit, at];
            let mut cursor = i;
            while parent[cursor] != NODES {
                cursor = parent[cursor];
                trail.push(point(cursor));
            }
            let mut route = Vec::new();
            let mut last = from;
            while !trail.is_empty() {
                let Some(next) = trail.iter().position(|&p| clear(last, p)) else {
                    return Vec::new();
                };
                last = trail[next];
                route.push(last);
                trail.truncate(next);
            }
            return route;
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                let col = (i % COLS) as i32 + dx;
                let row = (i / COLS) as i32 + dy;
                if !(0..COLS as i32).contains(&col) || !(0..ROWS as i32).contains(&row) {
                    continue;
                }
                let j = row as usize * COLS + col as usize;
                let next = point(j);
                let score = spent + distance(at, next);
                if score < cost[j] && clear(at, next) {
                    cost[j] = score;
                    parent[j] = i;
                    open.push(Reverse((score + distance(next, exit), score, j)));
                }
            }
        }
    }
    Vec::new()
}

/// The spot where a creature enters or leaves the village: off the edge of the
/// picture, so nothing appears or vanishes in view.
pub fn offstage(y: i32, left: bool) -> (i32, i32) {
    (
        if left { -34 } else { W + 33 },
        y.clamp(GRASS_TOP + 6, CAVE_BOTTOM - 6),
    )
}
