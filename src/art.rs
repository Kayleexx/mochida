#![forbid(unsafe_code)]

const W: i32 = 960;
const H: i32 = 540;
const LAMP: u32 = 0xffda78;
const WOOD: u32 = 0x623e44;
const BARK: u32 = 0x543849;
const PETALS: [u32; 5] = [0x944e72, 0xcf6688, 0xf389a1, 0xffb6bf, 0xffd7d0];
const LEAVES: [u32; 5] = [0x234d50, 0x286354, 0x418256, 0x71ab55, 0xb3d55d];
const GRASS: [u32; 5] = [0x397e57, 0x519b52, 0x78b84e, 0x9dcc53, 0xcce572];

struct Dice(u32);
impl Dice {
    fn n(&mut self, m: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 % m as u32) as i32
    }
}

fn mix(a: u32, b: u32, t: i32) -> u32 {
    let t = t.clamp(0, 256) as u32;
    let channel = |s: u32| (((a >> s & 255) * (256 - t) + (b >> s & 255) * t) >> 8) << s;
    channel(0) | channel(8) | channel(16)
}

fn wave(x: i32, scale: i32, amplitude: i32) -> i32 {
    ((x as f64 / scale as f64).sin() * amplitude as f64).round() as i32
}

fn river(y: i32) -> (i32, i32) {
    crate::terrain::river(y)
}

fn trail(y: i32) -> i32 {
    398 + wave(y - 328, 25, 79) + wave(y, 13, 16)
}

struct Canvas<'a> {
    p: &'a mut [u32],
    width: i32,
    rng: Dice,
}

impl Canvas<'_> {
    fn put(&mut self, x: i32, y: i32, c: u32) {
        if (0..self.width).contains(&x)
            && let Some(p) = self.p.get_mut((y * self.width + x) as usize)
        {
            *p = c;
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let left = x.max(0);
        let right = (x + w).min(self.width);
        if left >= right {
            return;
        }
        for j in y.max(0)..(y + h).min(self.p.len() as i32 / self.width) {
            self.p[(j * self.width + left) as usize..(j * self.width + right) as usize].fill(c);
        }
    }

    fn oval(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for j in -h..=h {
            let r =
                (w as f64 * (1. - (j as f64 / (h as f64 + 0.45)).powi(2)).sqrt()).round() as i32;
            self.rect(x - r, y + j, 2 * r + 1, 1, c);
        }
    }

    fn line(&mut self, x: i32, y: i32, u: i32, v: i32, c: u32) {
        let n = (x - u).abs().max((y - v).abs()).max(1);
        for i in 0..=n {
            self.put(x + (u - x) * i / n, y + (v - y) * i / n, c);
        }
    }

    fn sky(&mut self) {
        for y in 0..270 {
            self.rect(0, y, W, 1, mix(0x4598df, 0xfff6cf, (y - 64) / 3 * 4));
        }
        self.glow(363, 162, 48, 0xfff5cc, 192);
        self.oval(363, 162, 14, 14, 0xfffee5);
        for i in 0..32 {
            let x = self.rng.n(W);
            let y = if i < 20 {
                20 + self.rng.n(105)
            } else {
                132 + self.rng.n(64)
            };
            if (330..510).contains(&x) && y > 124 {
                continue;
            }
            let s = 4 + self.rng.n(11);
            for _ in 0..12 {
                let u = self.rng.n(s * 7) - s * 3;
                let r = s - u.abs() / 5 + self.rng.n(5);
                let v = y - self.rng.n(r);
                self.oval(x + u, v, r + 4, r, 0xfff9e6);
            }
            self.oval(x, y + 4, s * 5, 4, 0xfff9e6);
            self.oval(x + 10, y + 7, 4 * s, 3, 0xfcecd9);
            self.rect(x - 5 * s, y + 12, s * 4, 1, 0xfff9e6);
        }
        for x in 0..W {
            let d = (x - 483).abs();
            let edge =
                148 + (d - 12).max(0) * 3 / 4 - (d * d / 800) + wave(x, 5, 1) + self.rng.n(2);
            if d > 193 {
                continue;
            }
            for y in edge..253 {
                let depth = y - edge;
                let ridge = wave(x + (y - 150) * (483 - x).signum(), 4, 5)
                    + wave(2 * x + y, 3, 3)
                    + self.rng.n(3);
                let lit = x < 480 + wave(y, 6, 4) + ridge;
                let rock = if lit { 0x8db6d1 } else { 0x7195bd };
                let snow = if lit { 0xfff9ed } else { 0xd6e5f3 };
                let c = if y <= 181 + ridge + depth / 7 - d / 6 {
                    snow
                } else if ridge > 5 {
                    mix(rock, snow, 65)
                } else {
                    rock
                };
                self.put(x, y, mix(c, 0xd5efed, (y - 176) * 3));
            }
        }
        for (x, y, w) in [
            (437, 192, 62),
            (545, 182, 38),
            (400, 198, 31),
            (529, 211, 91),
        ] {
            self.oval(x, y, w, 2, 0xfff5e2);
            self.oval(x - w / 3, y - 3, w / 4, 3, 0xfff5e2);
        }
        for i in 0..3 {
            let c = [0x91bcc7, 0x68a5ac, 0x478890][i as usize];
            for x in 0..W {
                let y = 215
                    + i * 17
                    + wave(x + i * 61, 46, 13)
                    + wave(x + i * 10, 14, 5)
                    + wave(x, 6, 2)
                    - (x - 480).abs() / 10
                    + self.rng.n(4);
                self.rect(x, y, 1, 280 - y, mix(c, 0xc1e6dd, 18));
                let h = 7 + self.rng.n(11) + wave(x, 17, 5);
                self.rect(x, y + h, 1, 270 - y - h, c);
            }
        }
        for x in 420..559 {
            let y = 245 + wave(x, 18, 6) + wave(x, 5, 1) + self.rng.n(3);
            self.rect(x, y, 1, 265 - y, 0x528f82);
        }
        for (x, y) in [(410, 159), (399, 153), (390, 160), (541, 143), (550, 138)] {
            self.line(x - 3, y - 1, x, y + 1, 0x536884);
            self.line(x, y + 1, x + 3, y - 2, 0x536884);
        }
    }

    fn crown(&mut self, x: i32, y: i32, r: i32, p: [u32; 5]) {
        self.oval(x, y, r, r * 2 / 3, p[0]);
        for i in 0..4 {
            let h = r * 2 / 3 - i * r / 10;
            let w = r - i * r / 11;
            let v = y - i * r / 5;
            let u = x - i * r / 11;
            let c = p[i as usize + 1];
            self.oval(u, v, w, h, c);
            for _ in 0..r * 2 {
                let a = self.rng.n(628);
                let j = u + wave(a, 100, w) + self.rng.n(5) - 2;
                let k = v + wave(a + 157, 100, h) + self.rng.n(5) - 2;
                let d = 1 + self.rng.n(3);
                self.oval(j, k, d, d - 1, c);
                self.put(j + 3, k + 2, c);
            }
        }
    }

    fn tree(&mut self, x: i32, y: i32, r: i32, p: [u32; 5]) {
        self.oval(x, y, 3 * r / 2, r / 4, 0x458a50);
        self.oval(x, y, r, r / 6, 0x356b4e);
        for s in [-1, 1] {
            for k in 0..r / 3 {
                self.line(x, y - k, x + s * r / 2, y + 2 - k / 4, BARK);
            }
            self.line(x + s * r / 7, y - r / 4, x + s * r / 2, y + 1, 0x97554d);
        }
        for (u, v, a, b) in [
            (0, 0, -3, -11),
            (-3, -11, 4, -24),
            (-2, -9, -15, -17),
            (-15, -17, -18, -26),
            (-13, -16, -26, -18),
            (0, -14, 15, -19),
            (14, -19, 23, -25),
            (13, -19, 14, -26),
            (1, -19, -6, -28),
        ] {
            let w = if v == 0 { r / 5 } else { r / 10 };
            for j in -w..=w {
                let c = if j < -w / 2 {
                    0x97604d
                } else if j > 0 {
                    BARK
                } else {
                    0x70404a
                };
                self.line(
                    x + u * r / 10 + j,
                    y + v * r / 10,
                    x + a * r / 10 + j * 2 / 3,
                    y + b * r / 10,
                    c,
                );
            }
        }
        for (u, v, s) in [
            (-22, -19, 9),
            (24, -22, 8),
            (13, -24, 9),
            (-11, -22, 9),
            (0, -23, 8),
            (-21, -25, 9),
            (19, -28, 10),
            (-9, -30, 12),
            (6, -28, 10),
            (2, -34, 10),
            (-6, -33, 7),
        ] {
            self.crown(x + u * r / 10, y + v * r / 10, r * s / 10, p);
        }
        if r >= 30 {
            let mut texture = Dice(x as u32 + 721);
            for _ in 0..r * 14 {
                let u = x + texture.n(6 * r) - 3 * r;
                let v = y - texture.n(3 * r) - r;
                if !(0..W).contains(&u) || !(0..H).contains(&v) {
                    continue;
                }
                let c = self.p[(v * W + u) as usize];
                if let Some(index) = p.iter().position(|color| *color == c) {
                    let shade = if texture.n(3) == 0 {
                        index.saturating_sub(1)
                    } else {
                        (index + 1).min(4)
                    };
                    self.rect(u, v, texture.n(3) + 1, 1, p[shade]);
                    self.put(u + 2, v - 1, p[shade]);
                    if shade == 4 && p == PETALS {
                        self.put(u - 1, v - 1, 0xffefe1);
                        self.put(u, v - 2, 0xffefe1);
                    }
                }
            }
        }
        for _ in 0..r * 2 {
            let u = x + self.rng.n(r * 6) - r * 3;
            let v = y - self.rng.n(r * 3);
            if p == PETALS {
                self.rect(u, v, 2, 1, p[3]);
            }
        }
    }

    fn pine(&mut self, x: i32, y: i32, h: i32) {
        self.rect(x - 1, y - h, 3, h, BARK);
        for i in 0..h * 9 / 10 {
            let r = i / 7 + self.rng.n(3) + i % (h / 5) / 3;
            let c = if i % (h / 5) < 4 { 0x296253 } else { 0x33765b };
            self.rect(x - r, y - h + i, r * 2 + 1, 1, c);
            self.rect(x - r, y - h + i, r / 2, 1, 0x549662);
        }
    }

    fn pagoda(&mut self, x: i32, y: i32) {
        self.rect(x - 1, y - 99, 2, 32, WOOD);
        for i in 0..6 {
            self.rect(x - 2, y - 94 + 3 * i, 5, 1, 0xc28145);
        }
        for i in 0..4 {
            let v = y - 16 * i;
            let w = 20 - 3 * i;
            self.rect(x - w, v - 15, w * 2 + 1, 15, 0x933e3a);
            for j in -2..=2 {
                let u = x + j * w / 3;
                self.rect(u - 1, v - 11, 3, 9, LAMP);
                self.rect(u + 2, v - 10, 2, 9, 0xc66442);
            }
            self.rect(x - w - 3, v - 4, 2 * w + 7, 2, 0xd47347);
            for j in -w - 9..=w + 9 {
                let v = v - 13 - (11 - j.abs()).max(0) * 2 / 3 - (j.abs() - w - 3).max(0) / 2;
                self.rect(x + j, v - 3, 1, 6, 0x373f55);
                self.put(x + j, v - 3, 0x84969a);
                self.put(x + j, v + 3, 0xd88c59);
            }
        }
    }

    fn ground(&mut self) {
        for y in 256..436 {
            self.rect(0, y, W, 1, mix(0xb6dc70, 0x86c456, (y - 270) * 2));
        }
        for _ in 0..3100 {
            let x = self.rng.n(W);
            let y = 258 + self.rng.n(175);
            let w = 5 + self.rng.n(29);
            let c = [0x96cd56, 0xa1d25c, 0xadd862, 0x8ac555, 0xa1d25c, 0xb8df6b]
                [self.rng.n(6) as usize];
            let h = self.rng.n(4);
            self.oval(x, y, w, h, c);
        }
        for _ in 0..3800 {
            let x = self.rng.n(W);
            let y = 261 + self.rng.n(173);
            let c = if self.rng.n(2) == 1 {
                0xd4e878
            } else {
                0x78b24d
            };
            self.rect(x, y, 3, 1, c);
            if self.rng.n(3) == 1 {
                self.put(x + 2, y - 1, c);
                self.put(x - 1, y - 1, c);
            }
        }
        for x in 0..W {
            let center = if x < 325 {
                303 + wave(x, 38, 9)
            } else if x < 591 {
                306 + (x - 325) * 5 / 27 + wave(x, 31, 5) + (x - 497).max(0) / 4
            } else {
                356 - (x - 591) * 2 / 7 + wave(x, 24, 4) + (x - 730).max(0) / 3
            };
            let r = if x < 320 { 6 } else { 9 };
            let h = r + self.rng.n(4);
            self.rect(x, center - h, 1, h * 2, 0xc0bc5d);
            self.rect(x, center - h + 2, 1, h * 2 - 4, 0xe9c57a);
            self.rect(x, center - h + 4, 1, h * 2 - 9, 0xf6d589);
        }
        for y in 313..436 {
            let r = 16 + (y - 313) / 10 + self.rng.n(5);
            let x = trail(y);
            self.rect(x - r, y, 2 * r, 1, 0xe9c57a);
            self.rect(x - r + 4, y, 2 * r - 8, 1, 0xf6d589);
        }
        for _ in 0..4500 {
            let x = self.rng.n(W - 5);
            let y = 290 + self.rng.n(145);
            let c = self.p[(W * y + x) as usize];
            if matches!(c, 0xf6d589 | 0xe9c57a) {
                let w = 2 + self.rng.n(4);
                let ink = if self.rng.n(2) == 1 {
                    0xffe6a2
                } else {
                    0xdbb46c
                };
                self.rect(x, y, w, 1, ink);
            }
        }
        for y in 256..436 {
            let (x, r) = river(y);
            let r = r + self.rng.n(3);
            for (padding, c) in [
                (6, 0x6baa50),
                (4, 0xa7d554),
                (3, 0x8f694b),
                (0, 0x316774),
                (-2, 0x369994),
                (-5, 0x53c7bd),
                (-8, 0x68d3cf),
            ] {
                self.rect(x - r - padding, y, (r + padding) * 2, 1, c);
            }
            for _ in 0..3 {
                let u = x - r + self.rng.n(2 * r);
                let w = 1 + self.rng.n(9);
                let c = [0x39b7b3, 0x9ee9d6, 0x55c8c6, 0xfff9cc][self.rng.n(4) as usize];
                self.rect(u, y, w.min(x + r - u), 1, c);
            }
        }
        for y in [281, 296, 316, 321, 335, 366, 379, 384, 398, 417, 430] {
            let (x, r) = river(y);
            let u = x + if self.rng.n(2) == 0 { r - 2 } else { 2 - r };
            self.rock(u, y, 5);
            self.rock(u - 6, y + 2, 3);
            self.rect(u - 6, y + 4, 12, 1, 0xe3f9d8);
        }
    }

    fn rock(&mut self, x: i32, y: i32, r: i32) {
        self.oval(x, y, r, r / 2, 0x485862);
        self.oval(x - 1, y - 2, r - 1, r / 2, 0x7d8990);
        self.oval(x - 2, y - r / 2 - 1, r - 2, 1, 0xb9b5a1);
    }

    fn bridge(&mut self) {
        use crate::terrain::{BRIDGE_HALF, BRIDGE_X, BRIDGE_Y, bridge_arch};
        let (x, y) = (BRIDGE_X, BRIDGE_Y);
        for j in -BRIDGE_HALF..=BRIDGE_HALF {
            let v = y + bridge_arch(j);
            self.rect(x + j, v - 8, 1, 22, 0x5e3b40);
            self.rect(x + j, v + 9, 1, 2, 0xbb5a39);
            self.rect(
                x + j,
                v - 8,
                1,
                16,
                if j % 6 == 0 { 0xa35d43 } else { 0xd99255 },
            );
            if j % 6 == 1 || j % 6 == -5 {
                self.rect(x + j, v - 7, 1, 14, 0xffc47a);
            }
        }
        for v in [y - 9, y + 9] {
            for j in -4i32..=4 {
                let u = x + j * 12;
                let top = v + j * j * 3 / 5 - 12;
                self.rect(u - 2, top, 5, 14, 0x793333);
                self.rect(u - 1, top, 2, 13, 0xd84e2f);
                self.rect(u - 2, top - 3, 5, 4, 0x453744);
                self.rect(u - 1, top - 3, 3, 2, 0xffc365);
            }
            for j in -BRIDGE_HALF..=BRIDGE_HALF {
                let h = v + bridge_arch(j);
                self.rect(x + j, h - 10, 1, 4, 0x8f3231);
                self.rect(x + j, h - 10, 1, 2, 0xf17743);
                self.put(x + j, h - 4, 0xb83b2e);
            }
        }
    }

    fn lantern(&mut self, x: i32, y: i32) {
        self.oval(x, y, 7, 2, 0x58824f);
        self.rect(x - 4, y - 3, 9, 4, 0x49505c);
        self.rect(x - 3, y - 4, 7, 3, 0x818d83);
        self.rect(x - 2, y - 13, 5, 10, 0x48555d);
        self.rect(x - 2, y - 13, 2, 9, 0x84938b);
        self.rect(x - 4, y - 18, 9, 9, 0x424755);
        self.rect(x - 3, y - 16, 7, 5, LAMP);
        self.rect(x, y - 16, 1, 5, 0xb35f39);
        self.rect(x - 6, y - 18, 13, 2, 0x424757);
        self.oval(x, y - 19, 5, 2, 0x64736d);
        self.oval(x - 1, y - 20, 3, 1, 0x98b575);
        self.rect(x - 1, y - 23, 3, 3, 0x475255);
        self.rect(x - 1, y - 23, 2, 1, 0xb0bd8f);
    }

    fn torii(&mut self, x: i32, y: i32) {
        self.oval(x, y, 39, 6, 0x528f4b);
        for s in [-1, 1] {
            let u = x + 23 * s;
            self.rect(u - 4, y - 52, 9, 52, 0x712e3c);
            self.rect(u - 3, y - 50, 6, 49, 0xba3b30);
            self.rect(u - 3, y - 50, 2, 49, 0xf46b3d);
            self.rect(u - 6, y - 10, 13, 11, 0x3a3345);
            self.rect(u - 5, y - 9, 3, 10, 0x575164);
            self.rect(u - 6, y - 10, 13, 1, 0xd7a255);
        }
        self.rect(x - 33, y - 43, 67, 6, 0x782d37);
        self.rect(x - 33, y - 43, 67, 3, 0xe04f2e);
        for j in -40i32..=40 {
            let v = y - 55 - (j.abs() - 24).max(0).pow(2) / 42;
            self.rect(x + j, v, 1, 7, 0x422f40);
            self.rect(x + j, v, 1, 2, 0x6f6270);
            if j.abs() < 36 {
                self.rect(x + j, v + 6, 1, 4, 0xc2432b);
            }
            if j.abs() < 23 {
                self.rect(x + j, y - 31 - j * j / 85, 1, 2, 0xb9774b);
                if j % 7 == 0 {
                    self.rect(x + j, y - 30 - j * j / 85, 2, 5, CREAM);
                }
            }
        }
        self.rect(x - 5, y - 48, 11, 14, 0xd99549);
        self.rect(x - 4, y - 47, 9, 12, 0x393544);
        self.rect(x - 2, y - 44, 5, 1, CREAM);
        self.rect(x, y - 45, 1, 8, CREAM);
        self.rect(x - 2, y - 40, 5, 1, CREAM);
        self.lantern(x - 37, y + 3);
        self.lantern(x + 37, y + 3);
    }

    fn bank(&mut self) {
        for y in [291, 310, 317, 329, 371, 376, 391, 404, 411, 423] {
            let (x, r) = river(y);
            let u = if y % 2 != 0 { x - r - 5 } else { x + r + 4 };
            for _ in 0..6 {
                let a = u + self.rng.n(9) - 4;
                let h = 5 + self.rng.n(10);
                self.line(a, y, a - 2, y - h, 0x357551);
                self.line(a + 1, y, a + 3, y - h * 2 / 3, 0x598f44);
                self.line(a + 1, y, a + 4, y - h * 2 / 3, 0xd6dd68);
                if h > 12 {
                    self.rect(a - 3, y - h - 1, 2, 5, 0xb16139);
                }
            }
        }
        for (x, y) in [(563, 299), (549, 326), (617, 378), (612, 389), (657, 412)] {
            self.oval(x, y, 4, 2, 0x359f9f);
            self.oval(x, y - 1, 3, 1, 0xf97744);
            self.rect(x - 2, y - 2, 2, 1, 0xfff0c4);
            self.rect(x + 2, y - 1, 2, 1, 0xffd892);
            self.rect(x + 4, y - 2, 1, 3, 0xff9454);
        }
    }

    fn village_details(&mut self) {
        for (x, y) in [(230, 310), (524, 367), (650, 361), (774, 326)] {
            self.lantern(x, y);
        }
        for (x, y) in [(376, 333), (734, 338)] {
            self.oval(x, y, 9, 2, 0x649249);
            self.rect(x - 2, y - 20, 5, 21, WOOD);
            self.rect(x - 2, y - 19, 2, 18, 0xc47a43);
            self.rect(x - 10, y - 19, 21, 11, WOOD);
            self.rect(x - 9, y - 18, 19, 9, 0xde9052);
            self.rect(x - 9, y - 18, 19, 1, 0xffce78);
            self.rect(x - 6, y - 14, 12, 2, WOOD);
            self.line(x + 3, y - 16, x + 6, y - 13, WOOD);
            self.line(x + 3, y - 11, x + 6, y - 14, WOOD);
            self.crown(x + 5, y + 1, 4, GRASS);
        }
        for (x, y) in [(628, 304), (641, 304), (634, 296)] {
            self.rect(x - 6, y - 5, 13, 12, WOOD);
            self.rect(x - 5, y - 4, 11, 10, 0xaa603c);
            for i in -2..=2 {
                self.rect(x - 5, y + 2 * i, 11, 1, 0xe49b55);
            }
            self.line(x - 4, y + 4, x + 4, y - 4, WOOD);
            self.line(x - 5, y + 4, x + 3, y - 4, 0xf2ac61);
        }
        self.flowers(629, 313, 5);
        self.torii(886, 360);
        for _ in 0..300 {
            let x = self.rng.n(W);
            let y = self.rng.n(210) + 195;
            if (281..738).contains(&x) {
                continue;
            }
            self.rect(x, y, 2, 1, 0xffc3cb);
            self.put(x + 1, y - 1, 0xffedf0);
        }
    }

    fn fence(&mut self, x: i32, y: i32, n: i32) {
        for v in [y - 9, y - 4] {
            self.rect(x, v, n * 13, 3, WOOD);
            self.rect(x, v, n * 13, 1, 0xefad67);
        }
        for i in 0..=n {
            let u = x + 13 * i;
            self.rect(u - 2, y - 12, 5, 14, WOOD);
            self.rect(u - 2, y - 12, 3, 13, 0xb87548);
            self.rect(u - 2, y - 12, 5, 2, 0xffce80);
        }
    }

    fn flowers(&mut self, x: i32, y: i32, n: i32) {
        let petal = [0xfffdeb, 0xffcb3d, 0xff7997, 0xfffdeb, 0xcda5ed][self.rng.n(5) as usize];
        for _ in 0..n {
            let u = x + self.rng.n(33) - 16;
            let v = y + self.rng.n(12) - 6;
            let h = 2 + self.rng.n(5);
            self.rect(u - 2, v, 6, 1, 0x78a34c);
            self.line(u - 3, v - 2, u, v, 0x53934c);
            self.line(u + 3, v - 3, u, v, 0x4d8b4b);
            self.rect(u, v - h, 1, h, 0x518546);
            self.put(u - 1, v - 2, 0xcfe858);
            if self.rng.n(3) != 0 {
                self.rect(u - 1, v - h, 3, 1, petal);
                self.rect(u, v - h - 1, 1, 3, petal);
                self.put(u, v - h, 0xf89432);
            }
        }
    }

    fn garden(&mut self) {
        for i in 0..130 {
            let x = self.rng.n(W);
            let y = 276 + self.rng.n(150);
            let (u, r) = river(y);
            if (x - u).abs() < r + 18 || (y > 310 && (x - trail(y)).abs() < 39) {
                continue;
            }
            let c = self.p[(y * W + x) as usize];
            if c >> 16 > 200 {
                continue;
            }
            self.flowers(x, y, if i % 3 == 0 { 9 } else { 3 });
        }
        for (x, y, n) in crate::terrain::FENCES {
            self.fence(x, y, n);
            self.flowers(x + 8, y, 8);
            self.flowers(x + n * 13 - 4, y, 7);
        }
        for x in (0..W).step_by(12) {
            let y = 433 + self.rng.n(7);
            let r = 6 + self.rng.n(6);
            self.crown(x, y, r, GRASS);
            if self.rng.n(3) == 0 {
                self.flowers(x, y - 6, 4);
            }
        }
    }

    fn house(&mut self, x: i32, y: i32, shop: bool) {
        let roof = if shop {
            [0x303347, 0x41465d, 0x526880, 0x7795a3, 0xadd1be]
        } else {
            [0x662f39, 0x943a38, 0xc34b30, 0xe66b39, 0xffa557]
        };
        self.oval(x, y + 1, 67, 8, 0x65974b);
        self.oval(x, y, 58, 5, 0x476749);
        self.rect(x - 49, y - 40, 98, 40, WOOD);
        self.rect(x - 46, y - 36, 92, 29, 0xffd590);
        self.rect(x - 46, y - 34, 92, 6, 0xb56e4b);
        self.rect(x - 46, y - 28, 92, 4, 0xeaa465);
        for dx in [-47, -15, 15, 47] {
            self.rect(x + dx - 2, y - 32, 5, 32, WOOD);
            self.rect(x + dx - 2, y - 29, 2, 28, 0xb87244);
        }
        for dx in [-31, 31] {
            let u = x + dx;
            self.rect(u - 12, y - 25, 25, 16, WOOD);
            for j in 0..4 {
                self.rect(u - 10 + 6 * j, y - 23, 4, 12, LAMP);
                self.rect(u - 10 + 6 * j, y - 23, 4, 4, 0xfff1ab);
            }
            self.rect(u - 12, y - 18, 25, 1, 0x975239);
            self.rect(u - 13, y - 10, 27, 2, 0x99503b);
            self.rect(u - 13, y - 10, 27, 1, 0xf2ae67);
        }
        self.rect(x - 53, y - 6, 106, 4, 0xa2593c);
        self.rect(x - 53, y - 6, 106, 1, 0xffbd71);
        self.rect(x - 11, y - 26, 23, 26, 0x412f3a);
        for i in -2..=2 {
            self.rect(x + i * 4 - 1, y - 24, 3, 22, 0x8e4938);
            self.rect(x + i * 4 - 1, y - 23, 3, 9, LAMP);
        }
        self.rect(x - 10, y - 20, 21, 1, 0x663934);
        self.rect(x - 15, y - 1, 31, 4, WOOD);
        self.rect(x - 15, y - 1, 31, 2, 0xeaab63);
        self.rect(x - 17, y + 3, 35, 3, 0x996546);
        self.rect(x - 17, y + 3, 35, 1, 0xffcc80);
        if shop {
            self.rect(x - 33, y - 68, 13, 35, 0x803f36);
            for i in 0..8 {
                self.rect(x - 32, y - 67 + i * 4, 11, 3, 0xb76344);
                self.rect(x - 30 + i % 2 * 4, y - 67 + i * 4, 2, 3, 0x803f36);
            }
            self.rect(x - 35, y - 71, 17, 5, WOOD);
            self.rect(x - 35, y - 71, 17, 2, 0xd99363);
            for i in 0..6 {
                self.oval(x - 27 - i * 3, y - 74 - i * 6, i + 2, i + 2, 0xf9eace);
            }
        }
        for j in -60i32..=60 {
            let (top, base) = crate::terrain::roof(j, y);
            self.rect(x + j, base, 1, 5, roof[0]);
            for v in top..=base {
                let k = (v - y + 60) % 5;
                let seam = (j - (v - y) * j / 90) % 6 == 0;
                let shade = if k == 4 {
                    1
                } else if seam {
                    2
                } else if k == 0 {
                    4
                } else {
                    3
                };
                self.put(x + j, v, roof[shade]);
            }
            self.put(x + j, base + 1, roof[4]);
            if j % 5 == 0 {
                self.rect(x + j, base + 3, 2, 3, roof[2]);
            }
        }
        self.rect(x - 42, y - 61, 85, 5, roof[0]);
        self.rect(x - 42, y - 61, 85, 2, roof[4]);
        for j in [-43, 43] {
            self.oval(x + j, y - 60, 3, 3, roof[0]);
            self.put(x + j, y - 61, roof[4]);
        }
        for j in -22i32..=22 {
            let top = y - 48 + j.abs() * 4 / 5;
            self.rect(x + j, top, 1, (y - 26 - top).max(0), 0xffd886);
            self.rect(x + j, top - 3, 1, 6, roof[0]);
            self.rect(x + j, top - 4, 1, 3, roof[3]);
            self.put(x + j, top - 4, roof[4]);
        }
        if shop {
            self.rect(x - 6, y - 36, 12, 3, roof[0]);
            self.rect(x - 4, y - 33, 7, 1, roof[0]);
            self.rect(x - 2, y - 32, 4, 2, roof[0]);
            self.rect(x - 4, y - 30, 8, 1, roof[0]);
        } else {
            self.oval(x, y - 34, 5, 5, WOOD);
            self.oval(x, y - 34, 3, 3, LAMP);
            self.rect(x - 4, y - 34, 9, 1, WOOD);
            self.rect(x, y - 38, 1, 9, WOOD);
        }
        self.rect(x - 22, y - 28, 45, 3, WOOD);
        for i in -1..=1 {
            let u = x + i * 9;
            let c = if shop { 0xa43433 } else { 0x2b6068 };
            self.rect(u - 4, y - 26, 8, 9, c);
            self.rect(u - 4, y - 26, 8, 2, mix(c, 0xffffff, 60));
            self.rect(u - 1, y - 23, 2, 4, 0xffedbf);
            self.rect(u - 2, y - 22, 4, 2, 0xffedbf);
        }
        for dx in [-48, 48] {
            let u = x + dx;
            self.rect(u - 2, y - 27, 5, 16, WOOD);
            self.oval(u, y - 19, 4, 6, 0xaf3033);
            self.oval(u - 1, y - 19, 3, 5, 0xff6434);
            self.rect(u - 2, y - 22, 1, 6, LAMP);
            self.crown(u, y, 9, LEAVES);
            self.flowers(u, y + 3, 11);
        }
        if shop {
            let u = x - 56;
            let v = y - 11;
            for i in 0..10 {
                let a = wave(i * 628 / 10, 100, 18);
                let b = wave(i * 628 / 10 + 157, 100, 18);
                self.line(u, v, u + a, v + b, WOOD);
                self.line(u + 1, v, u + a + 1, v + b, 0xd28846);
                self.rect(u + a - 2, v + b - 2, 5, 5, WOOD);
            }
            for i in 0..128 {
                let a = wave(i * 628 / 128, 100, 16);
                let b = wave(i * 628 / 128 + 157, 100, 16);
                self.rect(u + a - 2, v + b - 2, 5, 5, WOOD);
                self.rect(u + a - 1, v + b - 1, 3, 3, 0xbb7345);
            }
            self.oval(u, v, 5, 5, WOOD);
            self.oval(u, v, 3, 3, 0xe7a04e);
        }
    }

    fn valley(&mut self) {
        self.sky();
        self.ground();
        self.pagoda(626, 254);
        for x in (0..W).step_by(6) {
            if (459..522).contains(&x) {
                continue;
            }
            let y = 258 + wave(x, 37, 4) + self.rng.n(6);
            let h = 22 + self.rng.n(20) + (x - 480).abs() / 10;
            self.pine(x, y, if (581..661).contains(&x) { h / 3 } else { h });
        }
        for x in (0..W).step_by(12) {
            if (472..519).contains(&x) {
                continue;
            }
            let y = 259 + self.rng.n(8);
            let r = 7 + self.rng.n(9);
            self.crown(x, y, r, if x % 120 < 36 { PETALS } else { LEAVES });
        }
        for (x, y, r) in [
            (90, 278, 22),
            (247, 270, 16),
            (385, 275, 14),
            (563, 266, 8),
            (671, 270, 13),
            (868, 271, 24),
        ] {
            self.tree(x, y, r, PETALS);
        }
        self.garden();
        for (x, y, shop) in crate::terrain::HOUSES {
            self.house(x, y, shop);
        }
        self.bank();
        self.bridge();
        for (x, y, r) in [
            (28, 311, 38),
            (929, 328, 31),
            (183, 323, 36),
            (821, 316, 37),
            (92, 387, 28),
            (876, 398, 23),
        ] {
            self.tree(
                x,
                y,
                r,
                if (160..=822).contains(&x) {
                    PETALS
                } else {
                    LEAVES
                },
            );
            self.crown(x - 15, y, 10, LEAVES);
            self.crown(x + 13, y + 1, 7, LEAVES);
            self.flowers(x + 6, y + 4, 7);
        }
        for x in (0..W).step_by(15) {
            if !(130..830).contains(&x) {
                let y = 414 + self.rng.n(26);
                let r = 11 + self.rng.n(10);
                self.crown(x, y, r, LEAVES);
            }
        }
        self.village_details();
    }

    fn caves(&mut self) {
        for y in crate::terrain::CAVE_ART_TOP..H {
            self.rect(0, y, W, 1, mix(0x68404a, 0x352c42, (y - 435) * 3));
        }
        for _ in 0..1700 {
            let x = self.rng.n(W);
            let y = 440 + self.rng.n(100);
            let r = 1 + self.rng.n(7);
            self.oval(x, y, r, r / 2, if x % 3 == 0 { 0x472e42 } else { 0x563343 });
        }
        for x in 0..W {
            let r = wave(x, 36, 7) + wave(x, 14, 6) + self.rng.n(3);
            let v = 489 + wave(x, 63, 15);
            self.rect(x, v - 19 - r, 1, 42 + r, 0x352339);
            self.rect(x, v - 14 - r, 1, 33 + r, 0x271e34);
            self.rect(x, v + 16, 1, 3, 0x8c5151);
            let d = self.rng.n(5) + wave(x, 7, 3);
            self.rect(x, 435, 1, 12 + d, 0x482f42);
            self.rect(x, 435, 1, 7 + d, 0x824448);
            self.rect(x, 435, 1, 4 + d, 0x467640);
            self.rect(x, 433, 1, 3 + d, 0x92c34d);
        }
        for x in (7..W).step_by(13) {
            let y = 448 + self.rng.n(6);
            let d = 3 + self.rng.n(10);
            self.line(x, y - 7, x - 4, y + d - 2, 0x492a35);
            self.line(x - 1, y, x + 4, y + d, 0x402535);
            self.line(x + 2, y, x + 4, y + d - 1, 0x9a5442);
            self.line(x - 3, y + 2, x - 7, y + 5, 0x492a35);
        }
        for i in 0..8 {
            let x = 49 + i * 121;
            let y = 505 + wave(x, 63, 15);
            let c = if i % 2 == 0 { 0x6be4d1 } else { 0xeb8ae5 };
            self.glow(x, y - 10, 32, c, 66);
            for j in -2i32..=2 {
                let u = x + j * 6;
                let h = 7 + self.rng.n(10);
                for k in 0..h {
                    let w = (h - k).min(3);
                    self.rect(u - w, y - k, w * 2, 1, mix(c, 0x281832, k * 8 + 35));
                    self.rect(u - w, y - k, w, 1, c);
                    self.put(u - w, y - k, 0xffecd7);
                }
            }
            self.rock(x + 10, y, 7);
            self.rock(x - 8, y + 2, 5);
        }
        for x in (102..W).step_by(121) {
            let y = 505 + wave(x, 63, 15);
            let top = y - 38;
            self.rect(x - 4, top, 9, 41, 0x241c30);
            self.rect(x - 3, top, 6, 39, 0x713e39);
            self.rect(x - 3, top, 2, 39, 0xad6341);
            for s in [-1, 1] {
                for dx in -2..=2 {
                    self.line(x + dx, top + 16, x + s * 15 + dx, top + 2, 0x754139);
                }
            }
            self.rect(x - 19, top, 39, 7, 0x2f1f32);
            self.rect(x - 18, top + 1, 37, 4, 0x904e3b);
            self.rect(x - 18, top + 1, 37, 1, 0xc17e52);
            self.rect(x - 4, y - 5, 9, 3, 0x303043);
            self.rect(x - 4, y - 5, 9, 1, 0x655672);
            self.rect(x + 15, top + 6, 1, 8, 0xaa784b);
            self.rect(x + 12, top + 13, 7, 11, 0x19182b);
            self.rect(x + 13, top + 15, 5, 7, LAMP);
            self.rect(x + 14, top + 16, 2, 4, WHITE);
            self.glow(x + 15, top + 18, 24, 0xff9139, 105);
        }
    }

    fn glow(&mut self, x: i32, y: i32, r: i32, c: u32, alpha: i32) {
        for v in (y - r).max(0)..=(y + r).min(H - 1) {
            for u in (x - r).max(0)..=(x + r).min(W - 1) {
                let distance = ((v - y).pow(2) + (u - x).pow(2)) as f64;
                let weight = (r - distance.sqrt().round() as i32).max(0);
                let p = &mut self.p[(v * W + u) as usize];
                *p = mix(*p, c, alpha * weight / r);
            }
        }
    }

    fn twilight(&mut self) {
        for (i, p) in self.p[..(450 * W) as usize].iter_mut().enumerate() {
            let y = i as i32 / W;
            if y >= 435 && !matches!(*p, 0x92c34d | 0x467640) {
                continue;
            }
            *p = match *p {
                LAMP | 0xfff1ab => 0xffc35d,
                0xfffee5 => 0xfff8cc,
                _ => {
                    let l = ((*p >> 16) * 2 + (*p >> 8 & 255) * 3 + (*p & 255)) / 6;
                    let blue = mix(0x151934, 0x415ba7, l as i32);
                    let cool = mix(*p, blue, 168);
                    mix(cool, 0x080f30, if y < 110 { 155 } else { (260 - y).max(0) })
                }
            };
        }
        self.glow(363, 162, 44, 0xdfeeff, 99);
        for x in [303, 719] {
            let y = if x == 303 { 288 } else { 300 };
            for dx in [-47, -31, 0, 31, 47] {
                self.glow(x + dx, y, 22, 0xffad56, 71);
            }
            self.glow(x, y + 18, 33, 0xffb469, 48);
        }
        self.glow(626, 212, 39, 0xffbb68, 37);
        for (x, y) in [
            (230, 310),
            (524, 367),
            (650, 361),
            (774, 326),
            (849, 363),
            (923, 363),
        ] {
            self.glow(x, y - 14, 16, 0xffc45d, 99);
        }
        for _ in 0..385 {
            let x = self.rng.n(W);
            let y = self.rng.n(175);
            self.put(x, y, 0xfff5ce);
            if self.rng.n(18) == 0 {
                self.rect(x - 1, y, 3, 1, 0xfce9b2);
                self.rect(x, y - 2, 1, 5, 0xfce9b2);
            }
        }
        for _ in 0..85 {
            let x = self.rng.n(W);
            let y = 259 + self.rng.n(170);
            self.glow(x, y, 5, 0xffe15b, 110);
            self.rect(x, y, 1, 2, 0xdadc78);
            self.put(x, y, 0xfffbc2);
        }
    }
}

/// Bake the sky's own reading into the landscape, so the ground and trees
/// answer to Rain, Fog and Wind as clearly as the marks above them do. The
/// landscape is rebuilt on the change and cached, so this costs nothing per
/// frame.
pub fn tint(land: &mut [u32], weather: &str) {
    let (r, g, b, w) = match weather {
        "Rain" => (98u32, 120, 142, 46),
        "Fog" => (214, 221, 221, 60),
        "Wind" => (226, 206, 176, 20),
        _ => return,
    };
    let width = crate::terrain::W as usize;
    for (i, pixel) in land.iter_mut().enumerate() {
        // The sky takes a heavier veil than the ground, which is what makes an
        // overcast read as weather rather than a colour cast.
        let weight = if i / width < 300 { w + w / 2 } else { w };
        let mix = |shift: u32, target: u32| {
            (((*pixel >> shift & 255) * (256 - weight) + target * weight) >> 8) << shift
        };
        *pixel = mix(0, b) | mix(8, g) | mix(16, r);
    }
}

#[cfg(test)]
mod tint_tests {
    use super::{landscape, tint};

    #[test]
    fn overcast_reaches_the_ground_and_clear_leaves_it_alone() {
        let clear = landscape(false);
        for weather in ["Rain", "Fog", "Wind"] {
            let mut land = clear.clone();
            tint(&mut land, weather);
            let changed = clear.iter().zip(&land).filter(|(a, b)| a != b).count();
            assert!(
                changed * 100 > clear.len() * 95,
                "{weather} only repainted {changed} of {} pixels",
                clear.len()
            );
        }
        let mut land = clear.clone();
        tint(&mut land, "Clear");
        assert_eq!(land, clear, "a clear sky must not tint the village");
    }
}

pub fn landscape(night: bool) -> Vec<u32> {
    let mut pixels = vec![0; (W * H) as usize];
    let mut c = Canvas {
        p: &mut pixels,
        width: W,
        rng: Dice(928472),
    };
    c.valley();
    c.caves();
    if night {
        c.twilight();
    }
    pixels
}

const INK: u32 = 0x3c2c43;
const CREAM: u32 = 0xfff1ce;
const WHITE: u32 = 0xfffdf5;
const ROSE: u32 = 0xf38d92;
const GOLD: u32 = 0xffca52;
const MOCHI: u8 = 0;
const CRABBIE: u8 = 1;
const SHROOMIE: u8 = 2;
const NEKOMATA: u8 = 3;
const DORAMI: u8 = 4;
const MOGURA: u8 = 5;
const GHOST: u8 = 6;
const MOCHIDA: u8 = 7;
const SPIRIT: u8 = 8;
const COATS: [[u32; 4]; 9] = [
    [0xffdce3, 0xc7f3db, 0xffe4af, 0xddd6ff],
    [0xff7759, 0xff916b, 0xf67789, 0xf59751],
    [0xe85e5c, 0xb982d4, 0xe78e45, 0xea7894],
    [0xffba70, 0xc7b7ea, 0xfba38f, 0xa8c6e0],
    [0x71dab0, 0x84c6ef, 0xc4a0ee, 0x87d6cb],
    [0xad766e, 0x987685, 0x917c87, 0xb38c72],
    [0xb198d5, 0xb097dc, 0xa89eda, 0xba9bce],
    [0xfff2d2, 0xffebc4, 0xffe7cc, 0xffe6c2],
    [0xc8f5fa, 0xc8fff7, 0xe3f7ff, 0xe8ffed],
];

impl Canvas<'_> {
    fn face(&mut self, y: i32, style: u64, sleep: bool, kind: u8, mood: u8) {
        // 1: eyes closed (blink, contentment), 2: nibbling, 3: surprised.
        let closed = sleep || mood == 1;
        for s in [-1, 1] {
            let u = 12 + 4 * s;
            self.rect(11 + s * 6, y + 2, 3, 2, ROSE);
            if closed {
                self.rect(u - 1, y + 1, 3, 1, INK);
                if mood != 1 {
                    self.put(u + s * 2, y, INK);
                }
            } else if kind == GHOST {
                self.line(u - 1, y - 1, u + 1, y + 1, INK);
                self.line(u - 1, y + 1, u + 1, y - 1, INK);
            } else {
                let c = [0x694254, 0x366074, 0x654677, 0x3a6253][style as usize & 3];
                self.rect(u - 1, y - 1, 3, 3, INK);
                self.rect(u, y - 2, 1, 5, INK);
                self.put(u, y + 1, c);
                self.put(u - 1, y - 1, WHITE);
                if mood == 3 {
                    self.put(u + 1, y + 2, WHITE);
                }
                if style & 4 != 0 {
                    self.put(u + s * 2, y - 1, INK);
                }
            }
        }
        if mood == 2 {
            self.rect(11, y + 2, 3, 2, INK);
            self.put(12, y + 3, ROSE);
        } else if sleep || kind == GHOST {
            self.rect(11, y + 2, 3, 1, INK);
        } else if kind == MOGURA {
            self.oval(12, y + 1, 2, 1, 0xc65565);
            self.put(11, y, 0xffcaca);
        } else if matches!(kind, NEKOMATA | DORAMI | MOCHIDA) {
            self.put(12, y + 1, INK);
            self.put(10, y + 1, INK);
            self.put(14, y + 1, INK);
            self.put(11, y + 2, INK);
            self.put(13, y + 2, INK);
        } else {
            self.rect(11, y + 1, 3, 2, INK);
            self.put(12, y + 2, ROSE);
            self.put(12, y + 3, INK);
        }
    }

    fn buddy(&mut self, kind: u8, style: u64, frame: u8, sleep: bool, mood: u8) {
        let phase = frame as usize & 3;
        let stride: i32 = if sleep { 0 } else { [0, 1, 0, -1][phase] };
        let y = if sleep {
            15 + (phase / 2) as i32
        } else {
            14 - stride.abs()
        };
        let coat = COATS[kind as usize][style as usize & 3];
        let shade = mix(coat, 0x742e4e, 76);
        let light = mix(coat, WHITE, 98);
        let ear = (style >> 3 & 1) as i32;
        let shape = (style >> 4 & 1) as i32;
        let h = if sleep { 5 } else { 6 + shape };
        let width = if sleep { 9 } else { 8 };
        let cap = if kind == SHROOMIE { CREAM } else { coat };
        if kind < GHOST || kind == MOCHIDA {
            for s in [-1, 1] {
                self.oval(
                    12 + s * 4,
                    20 + s * stride,
                    2,
                    1,
                    if kind == CRABBIE { shade } else { cap },
                );
            }
        }
        for s in [-1, 1] {
            match kind {
                MOCHI | MOCHIDA => {
                    let x = 12 + s * (5 + ear);
                    self.oval(x, y - h + 1, 2, 2 + ear, shade);
                    self.oval(x, y - h, 1, 1 + ear, ROSE);
                }
                CRABBIE => {
                    let x = if s < 0 { 3 } else { 20 };
                    let v = y - 5 + s * stride * 2;
                    self.rect(x - 1, v, 3, y - v + 3, shade);
                    self.oval(x, v, 2, 3, coat);
                    self.rect(x, v - 3, 1, 3, INK);
                    self.rect(x - 1, v - 2, 1, 2, light);
                    self.line(x, y + 5, 12, y - 1, shade);
                    self.line(x - 2 * s, y + 6, 12, y, shade);
                }
                NEKOMATA | DORAMI => {
                    let x = 12 + 5 * s;
                    for k in 0..8 {
                        let w = k / 2;
                        let u = x + s * (2 - k / 3);
                        self.rect(u - w, y - 11 + ear + k, 2 * w + 1, 1, shade);
                        if k >= 2 {
                            self.rect(
                                u - w + 1,
                                y - 11 + ear + k,
                                2 * w - 1,
                                1,
                                if kind == NEKOMATA { ROSE } else { GOLD },
                            );
                        }
                    }
                    if kind == NEKOMATA {
                        for j in 0..2 {
                            self.line(12 + s * 6, y + 5 + j, 12 + s * 10, y + 1 + j, shade);
                        }
                        self.rect(11 + s * 10, y - 1, 2, 4, coat);
                        self.rect(11 + s * 10, y - 1, 2, 1, CREAM);
                    } else {
                        for j in 0..6 {
                            self.rect(
                                11 + s * (10 - j / 2) - i32::from(s > 0),
                                y - 4 + stride * s + j,
                                3,
                                3,
                                if j < 2 { shade } else { coat },
                            );
                        }
                    }
                }
                MOGURA => {
                    self.oval(12 + s * 8, y + 4 + s * stride, 2, 2, ROSE);
                    self.rect(11 + s * 8, y + 5 + s * stride, 1, 2, CREAM);
                    self.rect(13 + s * 8, y + 5 + s * stride, 1, 2, CREAM);
                }
                GHOST | SPIRIT => {
                    self.oval(12 + s * 8, y + stride * s, 2, 1, shade);
                    self.oval(
                        12 + s * 5 + stride,
                        y + 4,
                        3,
                        if sleep { 2 } else { 3 },
                        shade,
                    );
                }
                _ => {}
            }
        }
        let w = if kind == SHROOMIE { 6 } else { width };
        let h = if kind == CRABBIE { 5 } else { h };
        self.oval(12, y, w, h, if kind == SHROOMIE { 0xe3ac8f } else { shade });
        self.oval(12, y - 1, w - 1, h - 1, cap);
        if matches!(kind, MOCHI | MOCHIDA | SPIRIT) {
            self.oval(11, y - 2, w - 2, h - 2, light);
            self.rect(8, y - h + 2, 3, 1, WHITE);
            self.put(7, y - h + 3, WHITE);
        }
        if matches!(kind, NEKOMATA..=MOGURA) {
            self.oval(12, y + 2, 6, 3, CREAM);
            self.oval(12, y + 4, 4, 2, CREAM);
        }
        match kind {
            MOCHI | MOCHIDA => {
                if kind == MOCHIDA {
                    let scarf = (y + 5).min(19);
                    self.rect(6, scarf, 13, 2, 0xdf4359);
                    self.rect(6, scarf, 4, 4, 0xdf4359);
                    self.put(8, scarf + 1, 0xff9f72);
                    self.oval(12, scarf + 1, 1, 1, GOLD);
                }
                if kind == MOCHIDA || style & 32 != 0 {
                    self.line(12, y - h, 12, y - h - 3, 0x4d8f50);
                    self.oval(10, y - h - 3, 2, 1, 0x75b952);
                    self.oval(14, y - h - 4, 2, 1, 0x8ccc52);
                    self.rect(13, y - h - 5, 2, 1, 0xcdf881);
                }
            }
            CRABBIE => {
                self.rect(8, y - 4, 3, 1, light);
                self.rect(13, y - 4, 2, 1, light);
                for s in [-1, 1] {
                    self.oval(12 + s * 4, y, 2, 3, CREAM);
                }
            }
            SHROOMIE => {
                self.oval(12, y - 5, 10, 3, 0x844356);
                self.oval(12, y - 7, 8 + ear, 5, shade);
                self.oval(11, y - 7, 7 + ear, 5, coat);
                self.oval(12, y - 6, 10, 2, coat);
                self.oval(9, y - 9, 2, 2, WHITE);
                self.oval(16, y - 8, 1, 1, CREAM);
                self.oval(5, y - 6, 1, 1, CREAM);
                self.oval(19, y - 6, 1, 1, CREAM);
                self.rect(8, y - 4, 8, 1, shade);
            }
            NEKOMATA => {
                for x in [9, 12, 15] {
                    self.rect(x, y - h + 1, 1, if x == 12 { 4 } else { 2 }, shade);
                }
                self.rect(3, y + 1, 3, 1, INK);
                self.rect(19, y + 1, 3, 1, INK);
                self.rect(8, y + 5, 9, 2, 0xbd4958);
                self.oval(12, (y + 6).min(21), 1, 1, GOLD);
            }
            DORAMI => {
                for x in [10, 14] {
                    self.oval(x, y - h, 1, 2, shade);
                }
                self.oval(12, y - h - 1, 1, 3, GOLD);
                self.put(12, y - h - 3, CREAM);
                self.rect(9, y + 4, 1, 2, WHITE);
                self.rect(15, y + 4, 1, 2, WHITE);
            }
            MOGURA => {
                self.oval(12, y - h + 1, 7, 3, 0xe79034);
                self.rect(4, y - h + 2, 17, 2, GOLD);
                self.oval(12, y - h + 1, 2, 2, INK);
                self.oval(12, y - h + 1, 1, 1, WHITE);
            }
            GHOST => {
                self.line(9, y - h + 1, 14, y - h + 4, INK);
                self.rect(11, y - h + 1, 1, 3, INK);
                self.rect(13, y - h + 2, 1, 3, INK);
            }
            SPIRIT => {
                self.oval(12, y - h - 3, 5, 1, GOLD);
                self.rect(9, y - h - 3, 7, 1, 0);
                self.rect(9, y - h - 4, 4, 1, CREAM);
            }
            _ => {}
        }
        if (style >> 6) & 3 == 1 && kind < GHOST {
            self.oval(17, y - 5, 2, 1, 0xff507b);
            self.oval(17, y - 5, 1, 2, 0xfa7992);
            self.put(17, y - 5, GOLD);
        }
        if phase == 2 && !sleep {
            for s in [-1, 1] {
                let x = if kind == SHROOMIE {
                    12 + 5 * s
                } else {
                    12 + s * 7
                };
                self.oval(x, y + 4, 2, 1, shade);
                self.rect(x - 1, y + 3, 3, 1, cap);
            }
        }
        self.face(y, style >> 8, sleep, kind, mood);
    }
}

pub fn sprite(kind: u8, seed: u64, frame: u8, sleep: bool, mood: u8) -> [u32; 24 * 24] {
    let mut pixels = [0; 24 * 24];
    let kind = if kind <= SPIRIT { kind } else { MOCHI };
    let style = crate::world::sprite_style(seed);
    let mut c = Canvas {
        p: &mut pixels,
        width: 24,
        rng: Dice(1),
    };
    c.buddy(kind, style, frame, sleep, mood);
    let base = pixels;
    for (i, &color) in base.iter().enumerate() {
        if color != 0 {
            continue;
        }
        if (i % 24 != 0 && base[i - 1] != 0)
            || (i % 24 != 23 && base[i + 1] != 0)
            || (i >= 24 && base[i - 24] != 0)
            || (i < 24 * 23 && base[i + 24] != 0)
        {
            pixels[i] = INK;
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landscape_is_repeatable_and_completely_painted() {
        let day = landscape(false);
        assert_eq!(day.len(), 960 * 540);
        assert!(day.iter().all(|p| (1..=0xffffff).contains(p)));
        assert!(day == landscape(false));
        let night = landscape(true);
        assert_eq!(night.len(), day.len());
        assert!(night.iter().all(|p| (1..=0xffffff).contains(p)));
        assert_ne!(day[162 * 960 + 363], night[162 * 960 + 363]);
        assert_eq!(day[450 * 960..], night[450 * 960..]);
        assert!(day.iter().zip(&night).filter(|(a, b)| a != b).count() > 960 * 400);
    }

    #[test]
    fn animation_frames_share_one_baseline() {
        for kind in 0..=8u8 {
            let mut feet = Vec::new();
            for frame in 0..4u8 {
                let image = sprite(kind, 7, frame, false, 0);
                let mut bottom = 0;
                let mut top = 24;
                for y in 0..24 {
                    for x in 0..24 {
                        if image[(y * 24 + x) as usize] != 0 {
                            bottom = bottom.max(y);
                            top = top.min(y);
                        }
                    }
                }
                feet.push((top, bottom));
            }
            let lowest = feet.iter().map(|f| f.1).max().unwrap_or(0);
            for (frame, (top, bottom)) in feet.iter().enumerate() {
                assert!(
                    lowest - bottom <= 2,
                    "kind {kind} frame {frame} stands {top}..{bottom} with the rest at {feet:?}"
                );
            }
        }
    }

    #[test]
    fn species_and_farewell_spirit_are_distinguishable() {
        for kind in 0..=8 {
            let image = sprite(kind, 15, 0, false, 0);
            for other in 0..kind {
                assert_ne!(image, sprite(other, 15, 0, false, 0));
            }
            assert!(image.contains(&0));
            assert!(image.contains(&INK));
            assert!(image.iter().filter(|&&p| p != 0).count() > 120);
            assert_ne!(image, sprite(kind, 16, 0, false, 0));
        }
    }

    #[test]
    fn animation_loops_and_sleep_breathes() {
        for kind in 0..=8 {
            for seed in [0, 42, u64::MAX] {
                let awake = sprite(kind, seed, 0, false, 0);
                assert_eq!(awake, sprite(kind, seed, 4, false, 0));
                for frame in 1..=3 {
                    assert_ne!(awake, sprite(kind, seed, frame, false, 0));
                }
                let resting = sprite(kind, seed, 0, true, 0);
                assert_ne!(awake, resting);
                assert_ne!(resting, sprite(kind, seed, 2, true, 0));
            }
        }
    }

    #[test]
    fn unknown_species_use_the_generic_mochi() {
        for kind in 9..=u8::MAX {
            assert_eq!(
                sprite(kind, 777, 255, false, 0),
                sprite(0, 777, 3, false, 0)
            );
        }
    }

    #[test]
    fn poses_fit_their_tile_including_the_outline() {
        for kind in MOCHI..=SPIRIT {
            for seed in 0..16 {
                for phase in 0..8 {
                    let image = sprite(kind, seed, phase, phase >= 4, 0);
                    for (i, &color) in image.iter().enumerate() {
                        if i % 24 == 0 || i % 24 == 23 || i / 24 == 0 || i / 24 == 23 {
                            assert!(
                                matches!(color, 0 | INK),
                                "kind={kind} seed={seed} phase={phase} index={i}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn drawing_outside_the_canvas_does_not_wrap_rows() {
        let mut pixels = [0; 16];
        let mut c = Canvas {
            p: &mut pixels,
            width: 4,
            rng: Dice(1),
        };
        c.rect(-1, -1, 3, 3, 1);
        c.rect(3, 3, 3, 3, 2);
        c.put(-1, 2, 3);
        c.put(4, 2, 3);
        c.put(2, -1, 3);
        c.put(2, 4, 3);
        assert_eq!(pixels, [1, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
    }
}
