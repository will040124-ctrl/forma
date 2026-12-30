//! Dimensions in logical pixels. The rail always occupies its own lane,
//! including the frames in which it is completely transparent.
pub(crate) const RAIL: f32 = 32.;
pub(crate) const EDGE: f32 = 4.;
pub(crate) const CHROME: f32 = RAIL + 2. * EDGE;
pub(crate) const LEADING: f32 = 1.32;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Rows {
    pub lead: f32,
    pub sub: f32,
    pub gap: f32,
}

/// Use the song, not the individual cue, to reserve the support lines.
/// A duet or a preview can use an otherwise vacant translation row.
pub(crate) fn support_rows(translation: bool, romanization: bool, preview: bool) -> usize {
    (usize::from(translation) + usize::from(romanization)).max(usize::from(preview))
}

impl Rows {
    pub fn fit(width: f32, height: f32, rows: usize, scale: f32) -> Self {
        let room = (height - CHROME).max(1.);
        let gap = ((room - 40.) * 0.09).clamp(1., 6.).round();
        let n = rows as f32;
        let budget = (room - gap * n) / LEADING;
        let desired = (width * 0.041 * scale).clamp(14., 52.);
        let lead = desired
            .min(budget / (1. + n * 0.62))
            .min(budget - n * 11.)
            .max(14.);
        let sub = (lead * 0.62).clamp(11., 27.);
        Self { lead, sub, gap }
    }

    pub fn height(self, rows: usize) -> f32 {
        self.lead * LEADING + rows as f32 * (self.sub * LEADING + self.gap)
    }
}

/// At a syllable gap, the clock already points at the next grapheme,
/// but the reader should still see the end of the previous page.
pub(crate) fn active_page(starts: &[usize], from: usize, progress: f32) -> usize {
    let byte = if progress > 0. {
        from
    } else {
        from.saturating_sub(1)
    };
    starts.partition_point(|&s| s <= byte).saturating_sub(1)
}

/// A soft, symmetric edge wholly inside the currently sounding cluster.
pub(crate) fn feather(left: f32, right: f32, progress: f32, font: f32) -> [f32; 2] {
    let width = (right - left).max(0.);
    let edge = left + width * progress.clamp(0., 1.);
    let half = (font * 0.13)
        .min(width * 0.35)
        .min(edge - left)
        .min(left + width - edge);
    [edge - half, edge + half]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_track_stays_on_the_same_baseline() {
        assert_eq!(support_rows(true, false, false), 1);
        assert_eq!(support_rows(true, false, true), 1);
        assert_eq!(support_rows(false, true, true), 1);
        assert_eq!(support_rows(true, true, false), 2);
        assert_eq!(support_rows(true, true, true), 2);
        assert_eq!(support_rows(false, false, false), 0);
    }

    #[test]
    fn fit_all_three_rows_with_extreme_size_and_window_settings() {
        for (w, h) in [
            (380., 96.),
            (500., 98.),
            (780., 152.),
            (1440., 96.),
            (1280., 260.),
        ] {
            for n in 0..=2 {
                for scale in [0.7, 1., 1.5] {
                    let layout = Rows::fit(w, h, n, scale);
                    assert!(layout.lead >= 14. && layout.sub >= 11.);
                    assert!(layout.sub < layout.lead);
                    assert!(
                        layout.height(n) <= h - CHROME + 0.01,
                        "{layout:?} in {w} x {h}"
                    );
                }
            }
        }
    }

    #[test]
    fn pages_hold_while_word_is_waiting_and_handle_seeks_and_end() {
        let starts = [0, 6, 15];
        assert_eq!(active_page(&starts, 0, 0.), 0);
        assert_eq!(active_page(&starts, 6, 0.), 0);
        assert_eq!(active_page(&starts, 6, 0.01), 1);
        assert_eq!(active_page(&starts, 14, 1.), 1);
        assert_eq!(active_page(&starts, 15, 0.5), 2);
        assert_eq!(active_page(&starts, 100, 0.), 2);
        assert_eq!(active_page(&starts, 4, 0.8), 0);
    }

    #[test]
    fn a_late_glide_never_lights_the_next_syllable() {
        for p in [0., 0.05, 0.5, 0.9, 1.] {
            let [a, b] = feather(9., 19., p, 32.);
            assert!(a >= 9. && b <= 19. && a <= b);
            assert!(((a + b) * 0.5 - (9. + 10. * p)).abs() < 0.001);
        }
        assert_eq!(feather(9., 19., 0., 32.), [9., 9.]);
        assert_eq!(feather(9., 19., 1., 32.), [19., 19.]);
        assert_eq!(feather(5., 5., 0.4, 28.), [5., 5.]);
    }
}
