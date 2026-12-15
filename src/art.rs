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
    let points = [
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
    for pair in points.windows(2) {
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
    fn bridge(&mut self, x: i32, y: i32) {
        for j in -49i32..=49 {
            let v = y + j * j / 240;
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
            for j in -49i32..=49 {
                let h = v + j * j / 240;
                self.rect(x + j, h - 10, 1, 4, 0x8f3231);
                self.rect(x + j, h - 10, 1, 2, 0xf17743);
                self.put(x + j, h - 4, 0xb83b2e);
            }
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
        for (x, y, n) in [
            (50, 289, 7),
            (209, 289, 4),
            (352, 296, 5),
            (671, 306, 6),
            (818, 303, 8),
            (171, 394, 6),
            (457, 408, 5),
            (758, 391, 7),
        ] {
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
            self.rect(x + 21, y - 68, 13, 35, 0x803f36);
            for i in 0..8 {
                self.rect(x + 22, y - 67 + i * 4, 11, 3, 0xb76344);
                self.rect(x + 24 + i % 2 * 4, y - 67 + i * 4, 2, 3, 0x803f36);
            }
            self.rect(x + 19, y - 71, 17, 5, WOOD);
            self.rect(x + 19, y - 71, 17, 2, 0xd99363);
            for i in 0..6 {
                self.oval(x + 26 + i * 3, y - 76 - i * 6, i + 2, i + 2, 0xf9eace);
            }
        }
        for j in -60i32..=60 {
            let top = y - 58 + (j.abs() - 37).max(0);
            let base = y - 31 - (j.abs() - 46).max(0) / 2;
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
        self.oval(x, y - 34, 5, 5, WOOD);
        self.oval(x, y - 34, 3, 3, LAMP);
        self.rect(x - 4, y - 34, 9, 1, WOOD);
        self.rect(x, y - 38, 1, 9, WOOD);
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
        self.house(303, 306, false);
        self.house(719, 318, true);
        self.bridge(589, 348);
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
    }
    fn caves(&mut self) {
        for y in 435..H {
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
        for i in 0..8 {
            let x = 49 + i * 121;
            let y = 505 + wave(x, 63, 15);
            let c = if i % 2 == 0 { 0x6be4d1 } else { 0xeb8ae5 };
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
        for (i, p) in self.p.iter_mut().enumerate() {
            let y = i as i32 / W;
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
    fn face(&mut self, y: i32, style: u64, sleep: bool, kind: u8) {
        for s in [-1, 1] {
            let u = 12 + 4 * s;
            self.rect(11 + s * 6, y + 2, 3, 2, ROSE);
            if sleep {
                self.rect(u - 1, y + 1, 3, 1, INK);
                self.put(u + s * 2, y, INK);
            } else if kind == 6 {
                self.line(u - 1, y - 1, u + 1, y + 1, INK);
                self.line(u - 1, y + 1, u + 1, y - 1, INK);
            } else {
                let c = [0x694254, 0x366074, 0x654677, 0x3a6253][style as usize & 3];
                self.rect(u - 1, y - 1, 3, 3, INK);
                self.rect(u, y - 2, 1, 5, INK);
                self.put(u, y + 1, c);
                self.put(u - 1, y - 1, WHITE);
                if style & 4 != 0 {
                    self.put(u + s * 2, y - 1, INK);
                }
            }
        }
        if sleep || kind == 6 {
            self.rect(11, y + 2, 3, 1, INK);
        } else if kind == 5 {
            self.oval(12, y + 1, 2, 1, 0xc65565);
            self.put(11, y, 0xffcaca);
        } else if matches!(kind, 3 | 4 | 7) {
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
    fn buddy(&mut self, kind: u8, style: u64, frame: u8, sleep: bool) {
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
        let cap = if kind == 2 { CREAM } else { coat };
        if kind < 6 || kind == 7 {
            for s in [-1, 1] {
                self.oval(
                    12 + s * 4,
                    20 + s * stride,
                    2,
                    1,
                    if kind == 1 { shade } else { cap },
                );
            }
        }
        for s in [-1, 1] {
            match kind {
                0 | 7 => {
                    let x = 12 + s * (5 + ear);
                    self.oval(x, y - h + 1, 2, 2 + ear, shade);
                    self.oval(x, y - h, 1, 1 + ear, ROSE);
                }
                1 => {
                    let x = if s < 0 { 3 } else { 20 };
                    let v = y - 5 + s * stride * 2;
                    self.rect(x - 1, v, 3, y - v + 3, shade);
                    self.oval(x, v, 2, 3, coat);
                    self.rect(x, v - 3, 1, 3, INK);
                    self.rect(x - 1, v - 2, 1, 2, light);
                    self.line(x, y + 5, 12, y - 1, shade);
                    self.line(x - 2 * s, y + 6, 12, y, shade);
                }
                3 | 4 => {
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
                                if kind == 3 { ROSE } else { GOLD },
                            );
                        }
                    }
                    if kind == 3 {
                        for j in 0..2 {
                            self.line(12 + s * 6, y + 5 + j, 12 + s * 10, y + 1 + j, shade);
                            self.rect(11 + s * 10, y - 1, 2, 4, coat);
                            self.rect(11 + s * 10, y - 1, 2, 1, CREAM);
                        }
                    } else {
                        for j in 0..6 {
                            self.rect(
                                12 + s * (10 - j / 2) - 1,
                                y - 4 + stride * s + j,
                                3,
                                3,
                                if j < 2 { shade } else { coat },
                            );
                        }
                    }
                }
                5 => {
                    self.oval(12 + s * 8, y + 4 + s * stride, 2, 2, ROSE);
                    self.rect(11 + s * 8, y + 5 + s * stride, 1, 2, CREAM);
                    self.rect(13 + s * 8, y + 5 + s * stride, 1, 2, CREAM);
                }
                6 | 8 => {
                    self.oval(12 + s * 8, y + stride * s, 2, 1, shade);
                    self.oval(12 + s * 5 + stride, y + 4, 3, 3, shade);
                }
                _ => {}
            }
        }
        let w = if kind == 2 { 6 } else { width };
        let h = if kind == 1 { 5 } else { h };
        self.oval(12, y, w, h, if kind == 2 { 0xe3ac8f } else { shade });
        self.oval(12, y - 1, w - 1, h - 1, cap);
        if matches!(kind, 0 | 7 | 8) {
            self.oval(11, y - 2, w - 2, h - 2, light);
            self.rect(8, y - h + 2, 3, 1, WHITE);
            self.put(7, y - h + 3, WHITE);
        }
        if matches!(kind, 3..=5) {
            self.oval(12, y + 2, 6, 3, CREAM);
            self.oval(12, y + 4, 4, 2, CREAM);
        }
        match kind {
            0 | 7 => {
                if kind == 7 {
                    self.rect(6, y + 5, 13, 2, 0xdf4359);
                    self.rect(6, y + 5, 4, 4, 0xdf4359);
                    self.put(8, y + 6, 0xff9f72);
                    self.oval(12, y + 6, 1, 1, GOLD);
                }
                if kind == 7 || style & 32 != 0 {
                    self.line(12, y - h, 12, y - h - 3, 0x4d8f50);
                    self.oval(10, y - h - 3, 2, 1, 0x75b952);
                    self.oval(14, y - h - 4, 2, 1, 0x8ccc52);
                    self.rect(13, y - h - 5, 2, 1, 0xcdf881);
                }
            }
            1 => {
                self.rect(8, y - 4, 3, 1, light);
                self.rect(13, y - 4, 2, 1, light);
                for s in [-1, 1] {
                    self.oval(12 + s * 4, y, 2, 3, CREAM);
                }
            }
            2 => {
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
            3 => {
                for x in [9, 12, 15] {
                    self.rect(x, y - h + 1, 1, if x == 12 { 4 } else { 2 }, shade);
                }
                self.rect(3, y + 1, 3, 1, INK);
                self.rect(19, y + 1, 3, 1, INK);
                self.rect(8, y + 5, 9, 2, 0xbd4958);
                self.oval(12, y + 6, 1, 1, GOLD);
            }
            4 => {
                for x in [10, 14] {
                    self.oval(x, y - h, 1, 2, shade);
                }
                self.oval(12, y - h - 1, 1, 3, GOLD);
                self.put(12, y - h - 3, CREAM);
                self.rect(9, y + 4, 1, 2, WHITE);
                self.rect(15, y + 4, 1, 2, WHITE);
            }
            5 => {
                self.oval(12, y - h + 1, 7, 3, 0xe79034);
                self.rect(4, y - h + 2, 17, 2, GOLD);
                self.oval(12, y - h + 1, 2, 2, INK);
                self.oval(12, y - h + 1, 1, 1, WHITE);
            }
            6 => {
                self.line(9, y - h + 1, 14, y - h + 4, INK);
                self.rect(11, y - h + 1, 1, 3, INK);
                self.rect(13, y - h + 2, 1, 3, INK);
            }
            8 => {
                self.oval(12, y - h - 3, 5, 1, GOLD);
                self.rect(9, y - h - 3, 7, 1, 0);
                self.rect(9, y - h - 4, 4, 1, CREAM);
            }
            _ => {}
        }
        if (style >> 6) & 3 == 1 && kind < 6 {
            self.oval(17, y - 5, 2, 1, 0xff507b);
            self.oval(17, y - 5, 1, 2, 0xfa7992);
            self.put(17, y - 5, GOLD);
        }
        self.face(y, style >> 8, sleep, kind);
    }
}

pub fn sprite(kind: u8, seed: u64, frame: u8, sleep: bool) -> [u32; 24 * 24] {
    let mut pixels = [0; 24 * 24];
    let kind = if kind < 9 { kind } else { 0 };
    let style = (seed ^ (seed >> 32)).wrapping_mul(0x9e3779b97f4a7c15);
    let mut c = Canvas {
        p: &mut pixels,
        width: 24,
        rng: Dice(1),
    };
    c.buddy(kind, style, frame, sleep);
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
