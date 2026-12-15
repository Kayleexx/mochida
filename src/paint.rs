use font8x8::{BASIC_FONTS, UnicodeFonts};
pub const INK: u32 = 0x392f3c;
pub const MILK: u32 = 0xfff4d7;
pub const GOLD: u32 = 0xffcf77;
pub const MOSS: u32 = 0x315952;
pub const PINK: u32 = 0xffaca3;
pub const SHADE: u32 = 0x674959;
pub const PAPER: u32 = 0xefd6ad;
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u32>,
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            data: vec![0; (w * h) as usize],
        }
    }
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let left = x.max(0);
        let right = (x + w).min(self.w);
        if left >= right {
            return;
        }
        for row in y.max(0)..(y + h).min(self.h) {
            let i = row * self.w;
            self.data[(i + left) as usize..(i + right) as usize].fill(c);
        }
    }
    pub fn panel(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(x + 3, y, w - 6, h + 2, INK);
        self.fill(x, y + 3, w, h - 5, INK);
        self.fill(x + 3, y + 1, w - 6, h - 2, c);
        self.fill(x + 1, y + 3, w - 2, h - 6, c);
    }
    pub fn text(&mut self, x: i32, y: i32, s: &str, c: u32) {
        self.label(x, y, s, c, 1, self.w - x)
    }
    pub fn label(&mut self, mut x: i32, y: i32, s: &str, c: u32, k: i32, width: i32) {
        let edge = x + width;
        for ch in s.chars() {
            if x + 8 * k > edge {
                break;
            }
            if let Some(g) = BASIC_FONTS.get(if ch.is_ascii_graphic() || ch == ' ' {
                ch
            } else {
                '?'
            }) {
                for (j, line) in g.iter().enumerate() {
                    for i in 0..8 {
                        if (line >> i) & 1 != 0 {
                            self.fill(x + i * k, y + j as i32 * k, k, k, c)
                        }
                    }
                }
            }
            x += 8 * k;
        }
    }
    pub fn stamp(&mut self, x: i32, y: i32, size: i32, pixels: &[u32; 576]) {
        for dy in 0..size {
            for dx in 0..size {
                let c = pixels[((dy * 24 / size) * 24 + dx * 24 / size) as usize];
                if c != 0 {
                    self.fill(x + dx, y + dy, 1, 1, c)
                }
            }
        }
    }
    pub fn expand(&self, dest: &mut [u32], stride: usize, k: usize) {
        for (src, rows) in self
            .data
            .chunks_exact(self.w as usize)
            .zip(dest.chunks_mut(stride * k))
        {
            let Some((top, rest)) = rows.split_at_mut_checked(stride) else {
                break;
            };
            match k {
                1 => top.copy_from_slice(&src[..stride]),
                2 => {
                    for (d, c) in top.as_chunks_mut::<2>().0.iter_mut().zip(src) {
                        d.copy_from_slice(&[*c, *c])
                    }
                    if stride % 2 == 1 {
                        top[stride - 1] = src[stride / 2]
                    }
                }
                _ => {
                    for (d, c) in top.chunks_mut(k).zip(src) {
                        d.fill(*c)
                    }
                }
            }
            for line in rest.chunks_exact_mut(stride) {
                line.copy_from_slice(top)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn odd_dimensions() {
        let mut c = Canvas::new(3, 2);
        c.fill(-2, -1, 4, 4, 1);
        let mut dest = [0; 15];
        c.expand(&mut dest, 5, 2);
        assert_eq!(dest, [1, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1, 1, 1, 0]);
    }
}
