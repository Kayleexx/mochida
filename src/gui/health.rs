use super::*;
use crate::diagnostics::{PSI, assess, table};

impl Stage {
    pub(super) fn health(&mut self, b: &mut Canvas, x: i32, y: i32, width: i32) {
        let l = x + 10;
        let w = width - 20;
        let compact = b.h < 350;
        let step = if compact { 13 } else { 16 };
        let stale = self.stale && !self.historical();
        let status = if self.historical() {
            "Recorded"
        } else if stale {
            "Stale"
        } else {
            ""
        };
        b.text(x + width - 173, y + 11, status, SHADE);
        self.button(
            b,
            x + width - 117,
            y + 6,
            if self.health_details {
                "- Evidence"
            } else {
                "+ Evidence"
            },
            Action::Key('i'),
            MINT,
        );

        let a = assess(&self.sample);
        let mut top = y + 30;
        b.fill(l, top, w, 3 * step, PAPER);
        b.fill(l, top, 3, 3 * step, SHADE);
        let baseline = top + (step - 8) / 2;
        if a.conclusion.len() as i32 * 8 <= w - 10 {
            b.bold(l + 8, baseline, &a.conclusion, INK);
        } else {
            b.label(l + 8, baseline, &a.conclusion, INK, 1, w - 10);
        }
        b.text(
            l + 8,
            baseline + step,
            &format!("Confidence: {}", a.confidence),
            SHADE,
        );
        b.label(l + 8, baseline + step * 2, a.advice, INK, 1, w - 10);
        top += 3 * step + 5;
        // The waiting-time definition is what keeps a busy machine from
        // reading as a slow one, so it gets two lines instead of an ellipsis.
        let columns = (w / 6).max(8) as usize;
        let cut = PSI
            .char_indices()
            .take(columns)
            .filter(|&(_, c)| c == ' ')
            .last()
            .map(|(i, _)| i);
        match cut {
            Some(at) => {
                b.label(l, top, &PSI[..at], MOSS, 1, w);
                b.label(l, top + step - 3, &PSI[at + 1..], MOSS, 1, w);
                top += step * 2 - 3;
            }
            None => {
                b.label(l, top, PSI, MOSS, 1, w);
                top += step;
            }
        }
        let visible = if self.health_details { 5 } else { 2 };
        let figure_x = l + 46;
        for row in table(&self.sample).into_iter().take(visible) {
            b.text(l + 3, top, row.label, MOSS);
            // A bold glyph is eight pixels wide, a plain one six.
            let figure_w = row.figure.chars().count() as i32 * 8;
            b.bold(figure_x, top, &row.figure, INK);
            let detail_x = figure_x + figure_w.max(48) + 12;
            b.label(detail_x, top, &row.detail, SHADE, 1, w - (detail_x - l));
            top += step;
        }

        let first = self.links.iter().position(|f| f.id.is_some());
        let Some(first) = first else {
            self.row = 0;
            b.text(l, top + 4, "No positive task readings available.", SHADE);
            return;
        };
        let n = self.links.len() - first;
        self.row = self.row.clamp(first, self.links.len() - 1);
        let row_height = if compact { 16 } else { 18 };
        b.text(
            l,
            top + 3,
            "Top visible tasks  /  Select a row to inspect",
            MOSS,
        );
        top += 16;
        let per = ((b.h - 41 - top) / row_height).max(1) as usize;
        let start = (self.row - first)
            .saturating_sub(per / 2)
            .min(n.saturating_sub(per));
        if n > per {
            b.text(
                l + w - 28,
                top - 13,
                &format!("{}/{}", self.row - first + 1, n),
                SHADE,
            );
        }
        for (j, i) in (first + start..self.links.len()).take(per).enumerate() {
            let hit = Hit {
                i: l,
                j: top + j as i32 * row_height,
                w,
                h: row_height,
                action: Action::Row(i),
            };
            let color = if hit.contains(self.cursor) {
                MINT
            } else if self.row == i {
                GOLD
            } else {
                PAPER
            };
            b.fill(l, hit.j, w, row_height - 2, color);
            let baseline = hit.j + (row_height - 8) / 2;
            b.label(l + 5, baseline, &self.links[i].text, INK, 1, w - 22);
            b.text(l + w - 12, baseline, ">", MOSS);
            self.hits.push(hit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_contributors_are_actionable_even_when_scrolled() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut ui = initial_stage(
            Config {
                history: false,
                ..Default::default()
            },
            temp.path().into(),
            false,
            true,
        )?;
        ui.open(Tab::Diagnosis);
        let mut b = Canvas::new(450, 285);
        ui.health(&mut b, 16, 34, 418);
        assert!(!ui.hits.iter().any(|h| matches!(h.action, Action::Row(_))));
        let sample = Sample {
            procs: (1..=4)
                .map(|pid| Proc {
                    id: Id { pid, start: 10 },
                    cpu: Some(pid as f32),
                    io: Some(pid as u64),
                    rss: 100,
                    gpu: Some(20),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        ui.apply(Arc::new(sample), true);
        for (w, h) in [(450, 285), (640, 360)] {
            let mut b = Canvas::new(w, h);
            for expanded in [false, true] {
                ui.health_details = expanded;
                for row in 0..ui.links.len() {
                    ui.row = row;
                    ui.hits.clear();
                    ui.health(&mut b, 16, 34, w - 32);
                    let mut selected = false;
                    for hit in &ui.hits {
                        assert!(hit.i + hit.w <= w - 16 && hit.j + hit.h <= h - 35);
                        if let Action::Row(i) = hit.action {
                            assert!(ui.links[i].id.is_some());
                            selected |= i == ui.row;
                        }
                    }
                    assert!(selected);
                    if ui.links[row].id.is_some() {
                        assert_eq!(row, ui.row);
                    }
                }
            }
        }
        Ok(())
    }
}
