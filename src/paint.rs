use font8x8::{BASIC_FONTS, UnicodeFonts};
#[path = "letters.rs"]
mod letters;
use letters::{ADVANCE, ELLIPSIS, HEIGHT, LINE_STEP, glyph};

pub const INK: u32 = 0x392f3c;
pub const MILK: u32 = 0xfff4d7;
pub const GOLD: u32 = 0xffcf77;
pub const MOSS: u32 = 0x315952;
pub const PINK: u32 = 0xffaca3;
pub const SHADE: u32 = 0x674959;
pub const PAPER: u32 = 0xefd6ad;
/// Side of the square cells a frame records its damage in. Twenty pixels keeps
/// the band list short without widening what has to be re-presented.
const CELL: i32 = 20;

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u32>,
    /// One bit per 20-pixel column, one word per row of cells, for this frame
    /// and for the previous one: a sprite that moves has to repaint both where
    /// it was and where it went.
    marks: Vec<u64>,
    previous: Vec<u64>,
    rows: i32,
    wide: bool,
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        let rows = (h.max(1) / CELL + 2).max(1);
        let wide = w.max(1) / CELL + 2 > 64;
        Self {
            w,
            h,
            data: vec![0; (w * h) as usize],
            marks: vec![0; rows as usize],
            previous: vec![0; rows as usize],
            rows,
            wide,
        }
    }
    /// Record the cells a draw touched, so the frame can present only them.
    fn mark(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if self.wide {
            // A canvas too wide for one word of columns presents whole frames
            // rather than losing the right-hand side.
            self.marks.fill(u64::MAX);
            return;
        }
        let cells = self.w.max(1) / CELL + 2;
        let x0 = (x.max(0) / CELL).clamp(0, cells - 1);
        let x1 = ((x + w - 1).max(0) / CELL).clamp(0, cells - 1);
        let y0 = (y.max(0) / CELL).clamp(0, self.rows - 1);
        let y1 = ((y + h - 1).max(0) / CELL).clamp(0, self.rows - 1);
        let width = (x1 - x0 + 1).max(1) as u32;
        let mask = if width >= 64 {
            u64::MAX
        } else {
            ((1u64 << width) - 1) << x0 as u32
        };
        for row in y0..=y1 {
            if let Some(slot) = self.marks.get_mut(row as usize) {
                *slot |= mask;
            }
        }
    }
    /// Record damage for a region drawn straight into the pixels.
    pub fn touch(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.mark(x, y, w, h)
    }
    /// Start a frame: last frame's damage becomes the damage to repair.
    pub fn next_frame(&mut self) {
        std::mem::swap(&mut self.marks, &mut self.previous);
        self.marks.fill(0);
    }
    /// Damage as horizontal bands in canvas coordinates, one per touched row of
    /// cells, so a frame that only moved sprites presents a small region.
    pub fn bands(&self) -> Vec<(i32, i32, i32, i32)> {
        if self.wide {
            return vec![(0, 0, self.w, self.h)];
        }
        let mut out: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(8);
        let cells = self.w.max(1) / CELL + 2;
        for (row, (now, was)) in self.marks.iter().zip(&self.previous).enumerate() {
            let bits = now | was;
            if bits == 0 {
                continue;
            }
            let first = bits.trailing_zeros() as i32;
            let last = (63 - bits.leading_zeros() as i32).min(cells - 1);
            let y0 = row as i32 * CELL;
            if y0 >= self.h {
                continue;
            }
            let band = (first * CELL, y0, (last + 1) * CELL, (y0 + CELL).min(self.h));
            match out.last_mut() {
                Some(open) if open.1 == band.1 && open.0 == band.0 && open.2 == band.2 => {
                    open.3 = band.3
                }
                _ => out.push(band),
            }
        }
        out
    }
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.mark(x, y, w, h);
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
    pub fn bold(&mut self, x: i32, y: i32, s: &str, c: u32) {
        self.scaled(x, y, s, c, 1, self.w - x)
    }
    pub fn label(&mut self, x: i32, y: i32, s: &str, c: u32, k: i32, width: i32) {
        self.mark(x, y, width.min(self.w - x).max(0), HEIGHT);
        if k != 1 {
            return self.scaled(x, y, s, c, k, width);
        }
        let columns = width.min(self.w - x) / ADVANCE;
        let mut chars = s.chars().peekable();
        for col in 0..columns {
            let Some(ch) = chars.next() else {
                break;
            };
            let rows = if col + 1 == columns && chars.peek().is_some() {
                ELLIPSIS
            } else {
                glyph(ch)
            };
            for (dy, mut bits) in rows.into_iter().enumerate() {
                let py = y + dy as i32;
                if !(0..self.h).contains(&py) {
                    continue;
                }
                while bits != 0 {
                    let px = x + col * ADVANCE + 4 - bits.trailing_zeros() as i32;
                    if px >= 0 {
                        self.data[(py * self.w + px) as usize] = c;
                    }
                    bits &= bits - 1;
                }
            }
        }
    }
    pub fn wrap(&mut self, x: i32, y: i32, s: &str, c: u32, width: i32, rows: usize) -> i32 {
        let width = width.min(self.w - x);
        if width < ADVANCE {
            return y;
        }
        let columns = (width / ADVANCE) as usize;
        let mut rest = s.trim();
        let mut bottom = y;
        for row in 0..rows {
            if rest.is_empty() {
                break;
            }
            let end = if row + 1 == rows {
                rest.len()
            } else if let Some((i, next)) = rest.char_indices().nth(columns) {
                if next.is_whitespace() {
                    i
                } else {
                    rest[..i].rfind(char::is_whitespace).unwrap_or(i)
                }
            } else {
                rest.len()
            };
            let top = y + row as i32 * LINE_STEP;
            self.label(x, top, rest[..end].trim_end(), c, 1, width);
            bottom = top + HEIGHT;
            rest = rest[end..].trim_start();
        }
        bottom
    }
    fn scaled(&mut self, mut x: i32, y: i32, s: &str, c: u32, k: i32, width: i32) {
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
        self.mark(x, y, size, size);
        if size <= 0 {
            return;
        }
        let left = x.max(0);
        let right = (x + size).min(self.w);
        if left >= right {
            return;
        }
        for dy in 0..size {
            let py = y + dy;
            if !(0..self.h).contains(&py) {
                continue;
            }
            let source = (dy * 24 / size) as usize * 24;
            let row = &mut self.data[(py * self.w) as usize..][..self.w as usize];
            for px in left..right {
                let c = pixels[source + ((px - x) * 24 / size) as usize];
                if c != 0 {
                    row[px as usize] = c
                }
            }
        }
    }
    /// Expand one band of rows, which is what a damaged frame needs.
    pub fn expand_band(
        &self,
        dest: &mut [u32],
        stride: usize,
        k: usize,
        (x0, y0, x1, y1): (i32, i32, i32, i32),
    ) {
        let width = self.w as usize;
        let first = y0.max(0) as usize;
        let last = y1.clamp(0, self.h) as usize;
        let left = x0.clamp(0, self.w) as usize;
        let right = x1.clamp(0, self.w) as usize;
        let x = left * k;
        let end = (right * k).min(stride);
        if first >= last || x >= end {
            return;
        }
        let source = &self.data[first * width..last * width];
        let offset = (first * k * stride).min(dest.len());
        for (src, rows) in source
            .chunks_exact(width)
            .zip(dest[offset..].chunks_mut(stride * k))
        {
            let visible = rows.len().min(stride);
            let (top, rest) = rows.split_at_mut(visible);
            let end = end.min(visible);
            if x >= end {
                break;
            }
            let top = &mut top[x..end];
            let src = &src[left..right];
            match k {
                1 => top.copy_from_slice(&src[..top.len()]),
                2 => stretch::<2>(src, top),
                3 => stretch::<3>(src, top),
                4 => stretch::<4>(src, top),
                _ => {
                    for (d, c) in top.chunks_mut(k).zip(src) {
                        d.fill(*c)
                    }
                }
            }
            for line in rest.chunks_exact_mut(stride) {
                line[x..end].copy_from_slice(top);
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
                2 => stretch::<2>(src, top),
                3 => stretch::<3>(src, top),
                4 => stretch::<4>(src, top),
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
fn stretch<const K: usize>(src: &[u32], dest: &mut [u32]) {
    let (groups, tail) = dest.as_chunks_mut::<K>();
    for (group, pixel) in groups.iter_mut().zip(src) {
        group.fill(*pixel);
    }
    if !tail.is_empty() {
        tail.fill(src[groups.len()]);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_distinct_ascii() {
        let mut seen = std::collections::HashSet::new();
        for ch in ' '..='~' {
            let rows = glyph(ch);
            assert!(rows.iter().all(|&row| row < 32));
            assert!(seen.insert(rows), "duplicate glyph {ch}");
        }
        assert_eq!(glyph(' '), [0; 8]);
        assert_eq!(glyph('雪'), glyph('?'));
        assert_eq!(glyph('\0'), glyph('?'));
    }

    #[test]
    fn label_overflow_reserves_one_cell() {
        let mut b = Canvas::new(24, 8);
        b.label(0, 0, "é猫x", INK, 1, 13);
        let mut expected = Canvas::new(24, 8);
        expected.text(0, 0, "?", INK);
        for x in [6, 8, 10] {
            expected.fill(x, 6, 1, 1, INK);
        }
        assert_eq!(b.data, expected.data);
        b.data.fill(0);
        expected.data.fill(0);
        b.label(0, 0, "01", INK, 1, 12);
        expected.text(0, 0, "01", INK);
        assert_eq!(b.data, expected.data);
    }

    #[test]
    fn bold_preserves_eight_pixel_cells() {
        let mut b = Canvas::new(16, 8);
        b.bold(0, 0, "Ag", INK);
        let mut large = Canvas::new(32, 16);
        large.label(0, 0, "Ag", INK, 2, 32);
        let mut scaled = [0; 32 * 16];
        b.expand(&mut scaled, 32, 2);
        assert_eq!(large.data, scaled);
    }

    #[test]
    fn wrap_moves_words_and_splits_long_names() {
        let mut b = Canvas::new(40, 40);
        let bottom = b.wrap(3, 1, "  one  two 猫abcdXYZ  ", MOSS, 31, 3);
        let mut expected = Canvas::new(40, 40);
        expected.text(3, 1, "one", MOSS);
        expected.text(3, 12, "two", MOSS);
        expected.label(3, 23, "?abcdXYZ", MOSS, 1, 30);
        assert_eq!(b.data, expected.data);
        assert_eq!(bottom, 31);
        b.data.fill(0);
        expected.data.fill(0);
        assert_eq!(b.wrap(0, 0, "a猫bc", INK, 12, 3), 19);
        expected.text(0, 0, "a?", INK);
        expected.text(0, 11, "bc", INK);
        assert_eq!(b.data, expected.data);
    }

    #[test]
    fn empty_wrap_does_not_advance() {
        let mut b = Canvas::new(25, 25);
        assert_eq!(b.wrap(0, 2, " ", MILK, 12, 1), 2);
        assert_eq!(b.wrap(0, 2, "abc", MILK, 12, 0), 2);
        assert_eq!(b.wrap(0, 2, "abc", MILK, 5, 1), 2);
        assert!(b.data.iter().all(|&c| c == 0));
    }

    #[test]
    fn expansion_matches_nearest_pixel_at_partial_edges() {
        let mut b = Canvas::new(5, 3);
        b.data = (1..=15).collect();
        for k in 1..=4 {
            for stride in 4 * k + 1..=5 * k {
                for h in 2 * k + 1..=3 * k {
                    let mut dst = vec![0; stride * h];
                    b.expand(&mut dst, stride, k);
                    for (i, &pixel) in dst.iter().enumerate() {
                        assert_eq!(pixel, b.data[(i / stride / k) * 5 + i % stride / k]);
                    }
                }
            }
        }
    }

    #[test]
    fn odd_dimensions() {
        let mut c = Canvas::new(3, 2);
        c.fill(-2, -1, 4, 4, 1);
        let mut dest = [0; 15];
        c.expand(&mut dest, 5, 2);
        assert_eq!(dest, [1, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1, 1, 1, 0]);
    }

    #[test]
    fn a_band_never_writes_past_the_presented_buffer() {
        // A rounded-up canvas row can reach past a buffer that only has room for
        // the window, which must clip instead of panicking.
        let mut c = Canvas::new(3, 3);
        c.fill(0, 0, 3, 3, 7);
        let mut dest = [0; 10];
        c.expand_band(&mut dest, 3, 2, (0, 0, 3, 3));
        assert_eq!(
            dest,
            [7, 7, 7, 7, 7, 7, 7, 7, 7, 0],
            "every row that has a source is written, and nothing past the buffer"
        );
    }

    #[test]
    fn a_band_updates_only_the_damaged_columns() {
        let mut canvas = Canvas::new(4, 3);
        canvas.data = (1..=12).collect();
        for scale in 1..=4 {
            let stride = 4 * scale - 1;
            let mut dest = vec![0; stride * scale * 3];
            canvas.expand_band(&mut dest, stride, scale, (1, 1, 4, 2));
            for (i, &pixel) in dest.iter().enumerate() {
                let (x, y) = (i % stride / scale, i / stride / scale);
                assert_eq!(
                    pixel,
                    if y == 1 && x >= 1 {
                        canvas.data[4 + x]
                    } else {
                        0
                    }
                );
            }
        }
    }

    #[test]
    fn marks_report_this_frame_and_the_one_before() {
        let mut c = Canvas::new(64, 64);
        c.fill(10, 10, 4, 4, 1);
        assert_eq!(c.bands(), vec![(0, 0, 20, 20)], "one cell holds the mark");
        c.next_frame();
        assert_eq!(
            c.bands(),
            vec![(0, 0, 20, 20)],
            "the frame after a move still repairs where the draw was"
        );
        c.next_frame();
        assert!(
            c.bands().is_empty(),
            "two quiet frames leave nothing to send"
        );
    }

    #[test]
    fn a_full_width_span_marks_the_whole_row() {
        let mut c = Canvas::new(1250, 64);
        c.fill(0, 10, 1250, 4, 1);
        assert_eq!(
            c.bands(),
            vec![(0, 0, 1260, 20)],
            "every 20-pixel column of the span is in the band"
        );
    }

    #[test]
    fn rows_past_the_canvas_do_not_skew_the_damage() {
        let mut c = Canvas::new(64, 40);
        c.fill(0, 60, 10, 10, 1);
        assert!(c.bands().iter().all(|(_, y0, _, y1)| y1 > y0));
    }

    #[test]
    fn a_tall_canvas_keeps_its_lower_rows() {
        let mut c = Canvas::new(64, 900);
        c.fill(10, 700, 4, 4, 1);
        assert_eq!(c.bands(), vec![(0, 700, 20, 720)]);
    }

    #[test]
    fn a_wide_canvas_presents_whole_frames_instead_of_dropping_columns() {
        let mut c = Canvas::new(1400, 200);
        c.fill(1300, 100, 10, 10, 1);
        assert_eq!(c.bands(), vec![(0, 0, 1400, 200)]);
    }
}
