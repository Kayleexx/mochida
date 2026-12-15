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
pub const CAVE_BOTTOM: i32 = 528;

/// The two houses: (centre x, ground y, half width, height).
const HOUSES: [(i32, i32, i32, i32); 2] = [(303, 306, 56, 46), (719, 318, 56, 46)];
/// The bridge deck, the only place a creature may be over the water.
const BRIDGE: (i32, i32, i32, i32) = (540, 334, 50, 30);
/// Where the bridge can be crossed from.
pub const BRIDGE_X: i32 = 540;
pub const BRIDGE_Y: i32 = 334;

pub fn on_bridge(x: i32, y: i32) -> bool {
    let (bx, by, half, drop) = BRIDGE;
    (x - bx).abs() <= half && (y - by).abs() <= drop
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
    HOUSES.iter().any(|&(cx, ground, half, height)| {
        (x - cx).abs() <= half && (ground - height..=ground + 3).contains(&y)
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

/// A walk from `a` to `b` that never crosses water, a house or the sky.
pub fn reachable(a: (i32, i32), b: (i32, i32)) -> bool {
    if !standable(b.0, b.1) {
        return false;
    }
    let steps = ((a.0 - b.0).abs().max((a.1 - b.1).abs()) / 6).clamp(2, 64);
    let mut crossed = false;
    for step in 1..=steps {
        let x = a.0 + (b.0 - a.0) * step / steps;
        let y = a.1 + (b.1 - a.1) * step / steps;
        if on_bridge(x, y) {
            crossed = true;
            continue;
        }
        if water(x, y) || building(x, y) {
            return false;
        }
        let above = y < CAVE_TOP;
        let started_above = a.1 < CAVE_TOP;
        let ends_above = b.1 < CAVE_TOP;
        if above != started_above && above != ends_above {
            return false;
        }
    }
    let _ = crossed;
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

/// The spot where a creature enters or leaves the village: off the edge of the
/// picture, so nothing appears or vanishes in view.
pub fn offstage(y: i32, left: bool) -> (i32, i32) {
    (
        if left { -34 } else { W + 33 },
        y.clamp(GRASS_TOP + 6, CAVE_BOTTOM - 6),
    )
}
