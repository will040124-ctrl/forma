//! Geometry shared by the library shelf, the detail transition and scroll bounds.
//! All dimensions are logical pixels. Reserving every gap here avoids a clipped
//! last row at the minimum supported window height.

use super::{lerp, smooth_progress};

#[derive(Clone, Copy, Debug)]
pub(super) struct CollectionLayout {
    pub pad_x: f32,
    pub pad_y: f32,
    pub heading: f32,
    pub heading_gap: f32,
    pub controls: f32,
    pub controls_gap: f32,
    pub controls_opacity: f32,
    pub heading_opacity: f32,
    pub shelf_width: f32,
    pub shelf_height: f32,
    pub compact_heading: bool,
}

impl CollectionLayout {
    const CONTROL_HEIGHT: f32 = 76.;

    pub fn new(w: f32, h: f32, page_height: f32, page: f32, detail: f32) -> Self {
        let roomy = smooth_progress(page_height, 300., 500.);
        let compact_pad = (w * 0.06).clamp(10., 24.);
        let pad_x = lerp(compact_pad, lerp(14., 24., roomy), page);
        let pad_y = lerp(compact_pad, lerp(11., 24., roomy), page);
        let gap = lerp(compact_pad * 0.65, lerp(6., 13., roomy), page);
        // Give the track list priority in short windows. The drawer has its
        // own Back button and can restore the same filters and scroll position.
        let focus = smooth_progress(detail, 0., 0.87);
        let header = 1. - focus;
        let toolbar = 1. - focus;
        let reveal = smooth_progress(page, 0.42, 0.90) * toolbar;
        let compact_heading = page_height < 410. && page > 0.5;
        let title_h = if page_height < 410. { 36. } else { 54. };
        let heading = lerp(44., title_h, page) * header;
        let heading_gap = gap * header;
        let controls = Self::CONTROL_HEIGHT * reveal;
        let controls_gap = gap * reveal;
        let reserved = 2. * pad_y + heading + heading_gap + controls + controls_gap;
        Self {
            pad_x,
            pad_y,
            heading,
            heading_gap,
            controls,
            controls_gap,
            controls_opacity: smooth_progress(reveal, 0.32, 0.96),
            heading_opacity: smooth_progress(header, 0.36, 0.95),
            shelf_width: (w - 2. * pad_x).max(1.),
            shelf_height: (h - reserved).max(0.),
            compact_heading,
        }
    }

    pub(super) fn with_filter_wrap(mut self, wrap: bool) -> Self {
        if wrap {
            // The extra row follows the existing toolbar reveal. The drawer
            // recovers its full height as soon as the toolbar is hidden.
            let extra = (super::FILTER_HEIGHT + super::collection_filters::ROW_GAP)
                * (self.controls / Self::CONTROL_HEIGHT);
            let extra = extra.min(self.shelf_height);
            self.controls += extra;
            self.shelf_height -= extra;
        }
        self
    }

    pub fn page_grid(&self) -> ShelfGrid {
        let width = self.shelf_width;
        let height = self.shelf_height;
        let gap = 12.;
        // A short shelf has room for a row of sleeves and their text side by
        // side. At larger heights the same artwork moves above the captions.
        let list = height < 170.;
        let columns = if list {
            2 * ((width + gap) / 490.).floor().clamp(1., 3.) as usize
        } else {
            let ideal = (height - 66.).clamp(110., 204.);
            // Keep pairs from the compact two-column shelf together. An odd
            // wrap makes the last pair swap sides and cross during expansion.
            2 * ((width + gap) / (2. * (ideal + gap))).ceil().clamp(1., 4.) as usize
        };
        let pitch = (width + gap) / columns as f32;
        let tile = (pitch - gap).max(1.);
        let cover = if list {
            (height - 6.).clamp(1., 76.).min(tile)
        } else {
            tile.min((height - 62.).max(1.)).min(228.)
        };
        ShelfGrid {
            columns,
            pitch,
            cover,
            list,
            row: cover + if list { 10. } else { 76. },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ShelfGrid {
    pub columns: usize,
    pub pitch: f32,
    pub cover: f32,
    pub row: f32,
    pub list: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct DetailLayout {
    pub stacked: bool,
    pub cover: f32,
    pub inset: f32,
    pub actions_width: f32,
    pub tracks_width: f32,
}

impl DetailLayout {
    pub fn new(width: f32, height: f32) -> Self {
        let stacked = width < 825. || height < 280.;
        let inset = if stacked { 10. } else { (width * 0.024).clamp(16., 34.) };
        let cover = if stacked {
            82.
        } else {
            (width * 0.315).min((height - inset * 2.).max(1.) * 0.79).min(410.).min(width - inset * 2. - 540.)
        };
        let tracks_width = if stacked {
            width - inset * 2.
        } else {
            width - cover - 2. * inset - 28.
        };
        let actions_width = if stacked {
            tracks_width - cover - 12.
        } else {
            tracks_width
        };
        Self {
            stacked,
            cover,
            inset,
            actions_width,
            tracks_width,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_window_keeps_the_shelf_and_album_playable() {
        let page = CollectionLayout::new(584., 228., 228., 1., 0.);
        let grid = page.page_grid();
        assert!(grid.list);
        assert!(page.shelf_height >= 80.);
        assert!(grid.cover >= 64.);
        let detail = CollectionLayout::new(584., 228., 228., 1., 1.);
        let drawer = DetailLayout::new(detail.shelf_width, detail.shelf_height);
        assert!(drawer.stacked);
        assert!(drawer.actions_width > 400.);
        assert!(detail.shelf_height - 2. * drawer.inset - drawer.cover - 8. >= 2. * 46.);
    }

    #[test]
    fn shelf_layout_respects_panel_bounds_and_keeps_detail_accessible() {
        for h in (222..=960).step_by(5) {
            for w in [584., 720., 960., 1280., 1480.] {
                let h = h as f32;
                let page = CollectionLayout::new(w, h, h, 1., 0.);
                let grid = page.page_grid();
                assert_eq!(grid.columns % 2, 0);
                assert!(grid.cover <= page.shelf_height);
                assert!(
                    (grid.columns - 1) as f32 * grid.pitch + grid.cover <= page.shelf_width + 0.001
                );
                assert!(grid.list || grid.cover + 60. <= page.shelf_height);
                let detail = CollectionLayout::new(w, h, h, 1., 1.);
                assert!(detail.shelf_height >= 187., "{detail:?}");
                let drawer = DetailLayout::new(detail.shelf_width, detail.shelf_height);
                assert!(drawer.actions_width >= 400.);
                assert!(drawer.tracks_width >= 510.);
                for n in 0..=16 {
                    let step = n as f32 / 16.;
                    let d = CollectionLayout::new(w, h, h, 1., step);
                    let total = d.pad_y * 2.
                        + d.heading
                        + d.heading_gap
                        + d.controls
                        + d.controls_gap
                        + d.shelf_height;
                    assert!((total - h).abs() < 0.01);
                }
            }
        }
    }
}
