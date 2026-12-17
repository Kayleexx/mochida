use crate::{paint::Canvas, world::Actor};

struct Field<'a> {
    canvas: &'a mut Canvas,
    origin: (i32, i32),
    zoom: i32,
}

impl Field<'_> {
    fn mark(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let z = self.zoom;
        self.canvas.fill(
            self.origin.0 + x * z,
            self.origin.1 + y * z,
            w * z,
            h * z,
            color,
        );
    }

    fn glow(&mut self, x: i32, y: i32, radii: (i32, i32), color: u32, strength: i32) {
        let z = self.zoom;
        let cx = self.origin.0 + x * z + z / 2;
        let cy = self.origin.1 + y * z + z / 2;
        let (rx, ry) = (radii.0 * z, radii.1 * z);
        if rx <= 0 || ry <= 0 {
            return;
        }
        // One reciprocal per axis replaces a division per pixel, which is what
        // made a lantern heavy enough to show up in the frame budget.
        self.canvas.touch(cx - rx, cy - ry, rx * 2, ry * 2);
        let (rx2, ry2) = ((rx * rx) as i64, (ry * ry) as i64);
        let (mx, my) = ((256i64 << 32) / rx2, (256i64 << 32) / ry2);
        let b = &mut self.canvas;
        for j in (cy - ry).max(0)..(cy + ry).min(b.h) {
            let dy = (j - cy) as i64;
            let row = 256 - ((dy * dy * my) >> 32) as i32;
            if row <= 0 {
                continue;
            }
            for i in (cx - rx).max(0)..(cx + rx).min(b.w) {
                let dx = (i - cx) as i64;
                let d = row - ((dx * dx * mx) >> 32) as i32;
                if d <= 0 {
                    continue;
                }
                let t = (d * strength / 256).clamp(0, 256) as u32;
                let p = &mut b.data[(j * b.w + i) as usize];
                let mix = |shift: u32| {
                    (((*p >> shift & 255) * (256 - t) + (color >> shift & 255) * t) >> 8) << shift
                };
                *p = mix(0) | mix(8) | mix(16);
            }
        }
    }
}

fn sway(t: i32, amplitude: i32) -> i32 {
    ((t % 24 - 12).abs() - 6) * amplitude / 6
}

pub fn decorate(
    b: &mut Canvas,
    origin: (i32, i32),
    zoom: i32,
    ms: u64,
    night: bool,
    weather: Option<&str>,
    detail: bool,
) {
    let mut field = Field {
        canvas: b,
        origin,
        zoom,
    };
    let t = (ms / 110 % 1_000_000) as i32;
    let glint = if night { 0x85acda } else { 0xd8ffef };
    if detail {
        for (x, y) in [
            (505, 268),
            (538, 281),
            (575, 295),
            (548, 307),
            (564, 316),
            (544, 325),
            (609, 375),
            (628, 384),
            (602, 394),
            (629, 400),
            (652, 407),
            (681, 415),
            (704, 421),
        ] {
            let cycle = (t + x) % 18;
            let w = (9 - cycle).abs();
            let left = x + cycle / 3 - w / 2;
            field.mark(left, y, w, 1, glint);
            field.mark(left + 4, y + 2, w / 2, 1, glint);
        }
        let windy = weather == Some("Wind");
        let leaf = if night { 0x729b96 } else { 0xd0e874 };
        for (x, y) in [
            (535, 317),
            (527, 329),
            (579, 384),
            (574, 391),
            (586, 404),
            (626, 418),
            (654, 378),
            (658, 393),
            (223, 370),
            (334, 346),
            (401, 366),
            (486, 391),
            (698, 370),
            (814, 403),
        ] {
            let dx = sway(t + x / 8, if windy { 4 } else { 2 });
            for i in 0..3 {
                field.mark(x + i * 3 + dx / 2, y - 3 + i, 1, 3, leaf);
                field.mark(x + i * 3 + dx, y - 5 + i, 2, 2, leaf);
            }
        }
        if night {
            for (x, y) in [
                (230, 296),
                (524, 353),
                (650, 347),
                (774, 312),
                (849, 349),
                (923, 349),
            ] {
                field.glow(x, y, (12, 12), 0xffba56, 62 + sway(t + x, 24));
                field.mark(x - 2, y - 1, 2, 3, 0xffed9a);
            }
            for i in 0..14 {
                let x = 22 + (i * 197) % 910 + sway(t / 2 + i * 5, 9);
                let y = 266 + (i * i * 43) % 146 + sway(t / 3 + i * 7, 6);
                let pulse = sway(t + i * 7, 65);
                field.glow(x, y, (5, 5), 0xffdf56, 80 + pulse);
                if pulse > -30 {
                    field.mark(x, y, 2, 1, 0xfffbbb);
                }
            }
        } else {
            for i in 0..22 {
                let age = (t + i * 47) % 201;
                let x = (i * 173 + age * if windy { 3 } else { 1 } + sway(t / 2 + i, 6)) % 960;
                let y = 124 + (i * 73) % 98 + age;
                field.mark(x, y, 2, 1, 0xffadc1);
                field.mark(x + 1, y + 1, 1 + (age / 4) % 2, 1, 0xffe1d9);
            }
        }
    }
    let tick = (ms / 40 % 1_000_000) as i32;
    match weather {
        Some("Rain") => {
            for i in 0..240 {
                let x = (i * 223 + tick) % 960;
                let y = (i * i * 41 + tick * 6) % 422;
                // The sky is pale, so daylight rain has to be darker than it
                // is bright to read as rain at all.
                let c = if night { 0x9fb7d8 } else { 0x7d9fc4 };
                field.mark(x, y, 1, 4, c);
                field.mark(x + 1, y + 4, 1, 3, c);
            }
        }
        Some("Wind") => {
            for i in 0..36 {
                let x = (i * 151 + tick * 4) % 960;
                let y = 95 + (i * i * 19) % 310 + sway(t + i, 3);
                let c = if night { 0xa9bed8 } else { 0xc9ac86 };
                field.mark(x, y, 8 + i % 9, 1, c);
                field.mark(x - 5, y + 1, 4, 1, c);
            }
        }
        Some("Fog") => {
            for i in 0..23 {
                let x = (i * 173 + tick / 2) % 1200 - 120;
                let y = 180 + (i * i * 47) % 209 + sway(t / 3 + i, 3);
                field.glow(x, y, (68 + i % 4 * 13, 7 + i % 6), 0xcfdcdd, 86);
                field.glow(x + 19, y - 6, (38, 9), 0xcfdcdd, 44);
            }
        }
        _ => {}
    }
}

pub fn pose(a: &Actor, tile: &mut [u32; 576], ms: u64) {
    if matches!(a.kind, 6 | 8) {
        return;
    }
    let y = 14 - usize::from(a.frame & 1);
    let period = 3300 + a.seed % 2600;
    let clock = ms.wrapping_add(a.seed.rotate_left(19));
    let ink = 0x3c2c43;
    if !a.sleep
        && clock % period < 170
        && [7, 15].iter().all(|x| tile[(y - 1) * 24 + x] == 0xfffdf5)
    {
        for x in [8, 16] {
            let coat = tile[y * 24 + if x == 8 { 10 } else { 14 }];
            for row in y - 2..=y + 2 {
                let i = row * 24 + x;
                let r = usize::from(row.abs_diff(y) < 2);
                tile[i - r..=i + r].fill(if row == y { ink } else { coat });
            }
        }
    }
    if a.gpu || a.io {
        let phase = (clock / 180 % 5) as usize;
        let center = (5 - phase) * 24 + 22;
        let c = if a.gpu { 0x8bf2ff } else { 0xffce58 };
        for i in [center - 24, center - 1, center, center + 1, center + 24] {
            if tile[i] == 0 && (i == center || (1..4).contains(&phase)) {
                tile[i] = if i == center { 0xfff7ce } else { c };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        art,
        model::{Proc, Sample},
        world::World,
    };

    #[test]
    fn every_weather_reads_in_daylight_and_at_night() {
        for night in [false, true] {
            for weather in ["Rain", "Wind", "Fog"] {
                for zoom in [1, 2] {
                    let mut clear = Canvas::new(960, 430);
                    let mut sky = Canvas::new(960, 430);
                    decorate(&mut clear, (0, 0), zoom, 7300, night, None, true);
                    decorate(&mut sky, (0, 0), zoom, 7300, night, Some(weather), true);
                    let changed = clear
                        .data
                        .iter()
                        .zip(&sky.data)
                        .filter(|(a, b)| {
                            let (a, b) = (*a, *b);
                            let d = |shift: u32| a >> shift & 255;
                            let e = |shift: u32| b >> shift & 255;
                            (d(0) as i32 - e(0) as i32).abs()
                                + (d(8) as i32 - e(8) as i32).abs()
                                + (d(16) as i32 - e(16) as i32).abs()
                                > 24
                        })
                        .count();
                    assert!(
                        changed > 150,
                        "{weather} at zoom {zoom} night {night} only changed {changed} pixels"
                    );
                    // A failing contrast reading is only debuggable next to the
                    // picture, so set MOCHIDA_WEATHER_SHOTS to keep them.
                    if let Some(dir) = std::env::var_os("MOCHIDA_WEATHER_SHOTS") {
                        let name = format!(
                            "{}-{}-z{zoom}.ppm",
                            weather.to_lowercase(),
                            if night { "night" } else { "day" }
                        );
                        let mut ppm = format!("P6\n{} {}\n255\n", sky.w, sky.h).into_bytes();
                        for c in &sky.data {
                            ppm.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, *c as u8]);
                        }
                        std::fs::create_dir_all(&dir).ok();
                        std::fs::write(std::path::Path::new(&dir).join(name), ppm).ok();
                    }
                }
            }
        }
    }

    #[test]
    fn effects_are_world_anchored_and_clip_at_zoom() {
        for weather in [None, Some("Wind"), Some("Fog"), Some("Rain")] {
            let mut full = Canvas::new(1920, 1080);
            let mut crop = Canvas::new(263, 175);
            decorate(&mut full, (0, 0), 2, 7100, true, weather, true);
            decorate(&mut crop, (-991, -633), 2, 7100, true, weather, true);
            assert!(crop.data.iter().any(|&c| c != 0));
            for (i, row) in crop.data.chunks_exact(crop.w as usize).enumerate() {
                let start = (i + 633) * 1920 + 991;
                assert_eq!(row, &full.data[start..start + 263]);
            }
        }
    }

    #[test]
    fn pressure_is_opt_in_and_caves_are_sheltered() {
        let render = |weather| {
            let mut b = Canvas::new(960, 540);
            decorate(&mut b, (0, 0), 1, u64::MAX, false, weather, true);
            assert!(b.data[430 * 960..].iter().all(|&c| c == 0));
            b.data
        };
        let calm = render(None);
        assert_eq!(calm, render(Some("Unknown")));
        for weather in ["Wind", "Rain", "Fog"] {
            assert!(calm != render(Some(weather)));
        }
    }

    #[test]
    fn blinks_preserve_silhouettes_and_work_sparks_only_fill_empty_pixels() {
        let mut world = World::default();
        world.update(
            &Sample {
                procs: vec![Proc::default()],
                ..Sample::default()
            },
            0,
        );
        let mut a = world.display(0, true).remove(0);
        a.seed = 0;
        for kind in 0..=8 {
            a.kind = kind;
            for frame in 0..4 {
                a.frame = frame;
                let original = art::sprite(kind, 0, frame, false, 0);
                let mut blink = original;
                pose(&a, &mut blink, 0);
                assert_eq!(blink == original, matches!(kind, 6 | 8));
                assert_eq!(blink.map(|c| c == 0), original.map(|c| c == 0));
                let mut sleeping = art::sprite(kind, 0, frame, true, 0);
                let asleep = sleeping;
                a.sleep = true;
                pose(&a, &mut sleeping, 0);
                assert_eq!(sleeping, asleep);
                a.sleep = false;
                a.io = true;
                let mut work = original;
                pose(&a, &mut work, 540);
                assert_eq!(work == original, matches!(kind, 6 | 8));
                assert!(
                    original
                        .iter()
                        .zip(work)
                        .all(|(&old, new)| old == 0 || old == new)
                );
                a.io = false;
            }
        }
    }
}
