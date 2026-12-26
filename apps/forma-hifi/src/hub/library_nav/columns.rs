//! Width budget for the virtual song list. The order and the two queue
//! actions remain available in the smallest supported Windows window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Columns {
    pub number: f32,
    pub cover: f32,
    pub artist: f32,
    pub album: f32,
    pub quality: f32,
    pub duration: f32,
    pub actions: f32,
    pub gap: f32,
}
impl Columns {
    /// UniformList retains its pixel offset while metadata reflows. Keep the
    /// first visible recording and the fraction scrolled into it unchanged.
    pub(super) const fn row_height(self) -> f32 {
        54.
    }

    /// Anchor fixed columns to the right edge. Hidden slots cost no gaps.
    pub(super) fn text_starts(self, width: f32) -> [f32; 5] {
        let slot = |w: f32| if w > 0. { w + self.gap } else { 0. };
        let time = width - self.duration;
        let quality = time - slot(self.quality);
        let album = quality - slot(self.album);
        let artist = album - slot(self.artist);
        [0., artist, album, quality, time]
    }

    pub(crate) fn new(width: f32, count: usize) -> Self {
        let spacious = width >= 990.;
        let cover = if width >= 670. { 36. } else { 0. };
        let number = ((count.max(1).ilog10() + 1) as f32 * 6.6).clamp(24., 60.);
        Self {
            number,
            cover,
            gap: if width < 670. { 6. } else { 10. },
            artist: if spacious {
                (width * 0.144).min(230.)
            } else {
                0.
            },
            album: if width >= 865. {
                (width * 0.179).min(270.)
            } else {
                0.
            },
            quality: if width >= 645. { 96. } else { 0. },
            duration: 48.,
            actions: 136.,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_band_has_no_phantom_gaps_for_hidden_columns() {
        for w in 540..=1640 {
            let c = Columns::new(w as f32, 20_000);
            assert_eq!(c.row_height(), 54.);
            let text = w as f32
                - 16.
                - c.number
                - c.actions
                - 2. * c.gap
                - if c.cover > 0. { c.cover + c.gap } else { 0. };
            let [name, artist, album, quality, time] = c.text_starts(text);
            assert_eq!(name, 0.);
            assert!(artist >= 192. + c.gap);
            assert_eq!(artist == album, c.artist == 0.);
            assert_eq!(album == quality, c.album == 0.);
            assert_eq!(quality == time, c.quality == 0.);
            assert!((time + c.duration - text).abs() < 0.001);
        }
    }

    #[test]
    fn long_titles_keep_room_at_dpi_breakpoints() {
        for w in 540..=1550 {
            let c = Columns::new(w as f32, 20_000);
            let extras = [
                c.number, c.cover, c.artist, c.album, c.quality, c.duration, c.actions,
            ];
            let title = w as f32
                - 16.
                - extras
                    .into_iter()
                    .filter(|v| *v > 0.)
                    .map(|v| v + c.gap)
                    .sum::<f32>();
            assert!(title >= 192., "{w}: {c:?} {title}");
            assert!(c.number >= 32. && c.duration >= 42. && c.actions >= 128.);
            if w < 590 {
                assert_eq!(c.quality, 0.);
            }
            if w >= 1000 {
                assert!(c.album >= 134. && c.artist >= 100.);
            }
        }
    }
}
