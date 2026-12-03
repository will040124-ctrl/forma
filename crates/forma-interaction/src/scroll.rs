//! Scroll and virtual-list math: offset clamping, scrollbar thumbs, row windows.
//!
//! Everything here is pure arithmetic on logical (unscaled) coordinates, so it
//! can drive GPUI views, native scrollbars and hit testing from one source.

/// Geometry tolerance expressed in *index* units, used when a viewport edge
/// lands exactly on a row boundary and float noise would drop that row.
const INDEX_EPSILON: f32 = 1e-4;

/// Non-negative finite extent; non-finite input collapses to `0` so no
/// downstream ratio can become NaN.
fn extent(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Clamps a scroll offset into `[0, max]`.
fn clamp_offset(offset: f32, max: f32) -> f32 {
    if offset.is_nan() {
        return 0.0;
    }
    offset.clamp(0.0, max.max(0.0))
}

/// 1D scroll state: a `viewport`-tall window over `content` of logical height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollModel {
    pub viewport: f32,
    pub content: f32,
    pub offset: f32,
    pub velocity: f32,
}

impl ScrollModel {
    pub fn new(viewport: f32, content: f32) -> Self {
        Self {
            viewport: extent(viewport),
            content: extent(content),
            offset: 0.0,
            velocity: 0.0,
        }
    }

    pub fn max_offset(&self) -> f32 {
        (self.content - self.viewport).max(0.0)
    }

    pub fn set_viewport(&mut self, viewport: f32) {
        self.viewport = extent(viewport);
        self.clamp();
    }

    pub fn set_content(&mut self, content: f32) {
        self.content = extent(content);
        self.clamp();
    }

    pub fn scroll_to(&mut self, offset: f32) {
        self.offset = clamp_offset(offset, self.max_offset());
        self.velocity = 0.0;
    }

    pub fn scroll_by(&mut self, delta: f32) {
        self.scroll_to(self.offset + delta);
    }

    /// Applies a flick. Offset may overscroll; `step` springs it back.
    pub fn scroll_with_velocity(&mut self, delta: f32, velocity: f32) {
        if delta.is_finite() {
            self.offset += delta;
        }
        if velocity.is_finite() {
            self.velocity = velocity;
        }
    }

    /// Advances inertia and edge resistance. Returns true while moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        let mut active = false;
        if self.velocity.abs() > 0.5 {
            self.offset += self.velocity * dt;
            self.velocity *= (-8.0 * dt).exp();
            active = true;
        }
        let max = self.max_offset();
        if self.offset < 0.0 || self.offset > max {
            let target = if self.offset < 0.0 { 0.0 } else { max };
            self.offset += (target - self.offset) * (dt * 18.0).min(1.0);
            self.velocity *= (-12.0 * dt).exp();
            if (self.offset - target).abs() < 0.2 {
                self.offset = target;
                self.velocity = 0.0;
            }
            active = true;
        } else if self.velocity.abs() < 1.0 {
            self.velocity = 0.0;
        }
        active
    }

    /// Fraction scrolled, `0.0` when the content already fits.
    pub fn progress(&self) -> f32 {
        let max = self.max_offset();
        if max <= 0.0 {
            0.0
        } else {
            (self.offset / max).clamp(0.0, 1.0)
        }
    }

    /// Returns `(thumb_start, thumb_len)` for a scrollbar track of `track`
    /// length, keeping the thumb at least `min_len` long.
    pub fn thumb(&self, track: f32, min_len: f32) -> (f32, f32) {
        let track = extent(track);
        if track <= 0.0 {
            return (0.0, 0.0);
        }
        // Nothing to scroll: the thumb spans the whole track.
        if self.content <= self.viewport || self.content <= 0.0 {
            return (0.0, track);
        }
        let min_len = extent(min_len).min(track);
        let len = (track * (self.viewport / self.content)).clamp(min_len, track);
        let start = self.progress() * (track - len);
        (start, len)
    }

    fn clamp(&mut self) {
        self.offset = clamp_offset(self.offset, self.max_offset());
    }
}

/// Uniform-height row list with a fixed gap between rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualList {
    pub count: usize,
    pub item_extent: f32,
    pub gap: f32,
}

impl VirtualList {
    pub fn new(count: usize, item_extent: f32, gap: f32) -> Self {
        Self {
            count,
            item_extent: extent(item_extent),
            gap: extent(gap),
        }
    }

    /// Full logical height of the list, gaps included; `0.0` when empty.
    pub fn total_extent(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        let rows = self.count as f32 * self.item_extent;
        rows + (self.count - 1) as f32 * self.gap
    }

    /// Distance between adjacent row tops.
    fn stride(&self) -> f32 {
        self.item_extent + self.gap
    }

    /// Top edge of `index` in content coordinates. Indices past the end clamp
    /// to `count`, i.e. one step beyond the last row.
    pub fn offset_for(&self, index: usize) -> f32 {
        index.min(self.count) as f32 * self.stride()
    }

    /// Smallest contiguous index range whose row rectangles meet
    /// `[offset, offset + viewport]`. Rows that only touch the band edge are
    /// included, so a row straddling the boundary is never culled.
    pub fn visible(&self, scroll: &ScrollModel) -> std::ops::Range<usize> {
        if self.count == 0 {
            return 0..0;
        }
        let stride = self.stride();
        let top = scroll.offset.max(0.0);
        let bottom = top + scroll.viewport.max(0.0);
        if stride <= 0.0 {
            // Degenerate rows all sit on y = 0.
            return if top <= 0.0 && bottom >= 0.0 {
                0..self.count
            } else {
                self.count..self.count
            };
        }
        let first = (((top - self.item_extent) / stride) - INDEX_EPSILON)
            .ceil()
            .max(0.0) as usize;
        let last = ((bottom / stride) + INDEX_EPSILON).floor().max(0.0) as usize;
        let start = first.min(self.count);
        let end = last.saturating_add(1).clamp(start, self.count);
        start..end
    }

    /// Row under a content-space `content_y`. `None` in gaps, above the list
    /// or past the last row.
    pub fn index_at(&self, content_y: f32) -> Option<usize> {
        if self.count == 0 || !content_y.is_finite() || content_y < 0.0 {
            return None;
        }
        let stride = self.stride();
        if stride <= 0.0 {
            return if content_y == 0.0 { Some(0) } else { None };
        }
        let index = (content_y / stride).floor() as usize;
        if index >= self.count {
            return None;
        }
        let local = content_y - index as f32 * stride;
        if local < self.item_extent {
            Some(index)
        } else {
            None
        }
    }

    /// Offset that shows `index` fully when it is not taller than `viewport`.
    /// Without a current offset the result is `row_top` when the row fits, else
    /// the row's bottom aligned to the viewport, clamped into the legal range.
    pub fn scroll_to_item(&self, index: usize, viewport: f32) -> f32 {
        let viewport = extent(viewport);
        let max = (self.total_extent() - viewport).max(0.0);
        let top = self.offset_for(index);
        let bottom = top + self.item_extent;
        top.min(bottom - viewport).clamp(0.0, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> VirtualList {
        // 100 rows of 40 with a 10 gap, so a stride of 50 and total 4990.
        VirtualList::new(100, 40.0, 10.0)
    }

    #[test]
    fn scroll_to_clamps_to_the_legal_range() {
        let mut s = ScrollModel::new(100.0, 1000.0);
        assert_eq!(s.max_offset(), 900.0);
        s.scroll_to(-50.0);
        assert_eq!(s.offset, 0.0);
        s.scroll_to(400.0);
        assert_eq!(s.offset, 400.0);
        s.scroll_to(5000.0);
        assert_eq!(s.offset, 900.0);
    }

    #[test]
    fn scroll_by_stays_in_bounds() {
        let mut s = ScrollModel::new(100.0, 1000.0);
        s.scroll_by(120.0);
        assert_eq!(s.offset, 120.0);
        s.scroll_by(-500.0);
        assert_eq!(s.offset, 0.0);
        s.scroll_by(100.0);
        s.scroll_by(10_000.0);
        assert_eq!(s.offset, 900.0);
    }

    #[test]
    fn shrinking_content_pulls_the_offset_back() {
        let mut s = ScrollModel::new(100.0, 1000.0);
        s.scroll_to(500.0);
        s.set_content(300.0);
        assert_eq!(s.max_offset(), 200.0);
        assert_eq!(s.offset, 200.0);
        s.set_viewport(400.0);
        assert_eq!(s.max_offset(), 0.0);
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn growing_viewport_clamps_the_offset() {
        let mut s = ScrollModel::new(100.0, 1000.0);
        s.scroll_to(900.0);
        s.set_viewport(550.0);
        assert_eq!(s.max_offset(), 450.0);
        assert_eq!(s.offset, 450.0);
    }

    #[test]
    fn progress_is_zero_when_the_content_fits() {
        let mut s = ScrollModel::new(500.0, 200.0);
        assert_eq!(s.max_offset(), 0.0);
        assert_eq!(s.progress(), 0.0);
        // Even a corrupted offset must not divide by zero.
        s.offset = 50.0;
        assert_eq!(s.progress(), 0.0);
    }

    #[test]
    fn progress_tracks_the_offset() {
        let mut s = ScrollModel::new(250.0, 1000.0);
        assert_eq!(s.progress(), 0.0);
        s.scroll_to(375.0);
        assert!((s.progress() - 0.5).abs() < 1e-6);
        s.scroll_to(750.0);
        assert_eq!(s.progress(), 1.0);
    }

    #[test]
    fn thumb_spans_the_track_when_nothing_overflows() {
        let s = ScrollModel::new(500.0, 200.0);
        assert_eq!(s.thumb(100.0, 10.0), (0.0, 100.0));
    }

    #[test]
    fn thumb_length_follows_the_viewport_ratio() {
        let mut s = ScrollModel::new(250.0, 1000.0);
        assert_eq!(s.thumb(100.0, 10.0), (0.0, 25.0));
        s.scroll_to(375.0);
        let (start, len) = s.thumb(100.0, 10.0);
        assert!((len - 25.0).abs() < 1e-5);
        assert!((start - 37.5).abs() < 1e-4);
    }

    #[test]
    fn thumb_keeps_the_minimum_length() {
        let s = ScrollModel::new(100.0, 10_000.0);
        let (start, len) = s.thumb(200.0, 24.0);
        assert_eq!(len, 24.0);
        assert_eq!(start, 0.0);
        // A minimum longer than the track collapses to the track.
        assert_eq!(s.thumb(10.0, 50.0), (0.0, 10.0));
        assert_eq!(s.thumb(0.0, 10.0), (0.0, 0.0));
    }

    #[test]
    fn zero_sized_viewport_stays_finite() {
        let s = ScrollModel::new(0.0, 0.0);
        assert_eq!(s.max_offset(), 0.0);
        assert_eq!(s.progress(), 0.0);
        assert_eq!(s.thumb(100.0, 10.0), (0.0, 100.0));

        let tall = ScrollModel::new(0.0, 500.0);
        let (start, len) = tall.thumb(100.0, 10.0);
        assert!(start.is_finite() && len.is_finite());
        assert_eq!(len, 10.0);
    }

    #[test]
    fn total_extent_counts_gaps() {
        assert_eq!(VirtualList::new(3, 40.0, 10.0).total_extent(), 140.0);
        assert_eq!(VirtualList::new(1, 40.0, 10.0).total_extent(), 40.0);
        assert_eq!(VirtualList::new(0, 40.0, 10.0).total_extent(), 0.0);
        assert_eq!(list().total_extent(), 4990.0);
    }

    #[test]
    fn offset_for_clamps_the_index() {
        let l = VirtualList::new(3, 40.0, 10.0);
        assert_eq!(l.offset_for(0), 0.0);
        assert_eq!(l.offset_for(1), 50.0);
        assert_eq!(l.offset_for(2), 100.0);
        assert_eq!(l.offset_for(3), 150.0);
        assert_eq!(l.offset_for(usize::MAX), 150.0);
    }

    #[test]
    fn visible_range_at_the_top() {
        let l = list();
        let s = ScrollModel::new(110.0, l.total_extent());
        assert_eq!(l.visible(&s), 0..3);
    }

    #[test]
    fn visible_range_in_the_middle() {
        let l = list();
        let mut s = ScrollModel::new(110.0, l.total_extent());
        s.scroll_to(500.0);
        // Rows 10..=12 span 500..690; row 9 ends at 490 and row 13 starts at 650.
        assert_eq!(l.visible(&s), 10..13);
    }

    #[test]
    fn visible_range_at_the_end() {
        let l = list();
        let mut s = ScrollModel::new(110.0, l.total_extent());
        s.scroll_to(f32::MAX);
        assert_eq!(s.offset, 4880.0);
        assert_eq!(l.visible(&s), 97..100);
    }

    #[test]
    fn visible_range_when_scrolled_past_the_end() {
        let l = list();
        let mut s = ScrollModel::new(110.0, l.total_extent());
        s.offset = 9000.0;
        assert_eq!(l.visible(&s), 100..100);
    }

    #[test]
    fn visible_range_of_an_empty_list() {
        let l = VirtualList::new(0, 40.0, 10.0);
        let s = ScrollModel::new(110.0, 0.0);
        assert_eq!(l.visible(&s), 0..0);
    }

    #[test]
    fn visible_range_clamps_a_short_list() {
        let l = VirtualList::new(3, 40.0, 10.0);
        let s = ScrollModel::new(500.0, l.total_extent());
        assert_eq!(l.visible(&s), 0..3);
    }

    #[test]
    fn visible_range_with_a_zero_sized_viewport() {
        let l = list();
        let s = ScrollModel::new(0.0, l.total_extent());
        // The band collapses to a point, so only the row on it is kept.
        assert_eq!(l.visible(&s), 0..1);
    }

    #[test]
    fn index_at_resolves_the_first_item() {
        let l = list();
        assert_eq!(l.index_at(0.0), Some(0));
        assert_eq!(l.index_at(39.9), Some(0));
        assert_eq!(l.index_at(50.0), Some(1));
    }

    #[test]
    fn index_at_resolves_the_last_item() {
        let l = VirtualList::new(3, 40.0, 10.0);
        assert_eq!(l.index_at(100.0), Some(2));
        assert_eq!(l.index_at(139.9), Some(2));
        assert_eq!(l.index_at(140.0), None);
        assert_eq!(l.index_at(1000.0), None);
    }

    #[test]
    fn index_at_rejects_gaps_and_negative_values() {
        let l = list();
        assert_eq!(l.index_at(40.0), None);
        assert_eq!(l.index_at(45.0), None);
        assert_eq!(l.index_at(-0.1), None);
        assert_eq!(VirtualList::new(0, 40.0, 10.0).index_at(0.0), None);
    }

    #[test]
    fn scroll_to_item_aligns_the_bottom_when_the_row_is_below() {
        let l = list();
        assert_eq!(l.scroll_to_item(20, 200.0), 840.0);
    }

    #[test]
    fn scroll_to_item_aligns_the_top_when_the_row_is_above() {
        let l = list();
        assert_eq!(l.scroll_to_item(0, 200.0), 0.0);
        assert_eq!(l.scroll_to_item(1, 200.0), 0.0);
        // A row taller than the viewport shows its top instead.
        assert_eq!(l.scroll_to_item(20, 30.0), 1000.0);
    }

    #[test]
    fn scroll_to_item_makes_the_row_fully_visible() {
        let l = list();
        let viewport = 300.0;
        for index in [0usize, 7, 42, 99] {
            let offset = l.scroll_to_item(index, viewport);
            let top = l.offset_for(index);
            assert!(offset >= 0.0 && offset <= l.total_extent() - viewport);
            assert!(offset <= top);
            assert!(offset + viewport >= top + l.item_extent);
        }
        assert_eq!(l.scroll_to_item(50, viewport), 2240.0);
        assert_eq!(
            VirtualList::new(0, 40.0, 10.0).scroll_to_item(3, 300.0),
            0.0
        );
    }

    #[test]
    fn inertia_advances_and_rubber_band_returns() {
        let mut model = ScrollModel::new(200.0, 1000.0);
        model.scroll_with_velocity(20.0, 1800.0);
        let before = model.offset;
        assert!(model.step(1.0 / 60.0));
        assert!(model.offset > before);

        model.offset = model.max_offset() + 80.0;
        model.velocity = 0.0;
        for _ in 0..120 {
            model.step(1.0 / 60.0);
        }
        assert!((model.offset - model.max_offset()).abs() < 0.5);

        model.offset = -80.0;
        model.velocity = 0.0;
        for _ in 0..120 {
            model.step(1.0 / 60.0);
        }
        assert!((model.offset - 0.0).abs() < 0.5, "offset={}", model.offset);
    }
}
