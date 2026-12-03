//! Elastic layout: min/max/weight constraints along one axis.
//!
//! When one region expands, the remaining space is redistributed among the
//! others by weight, clamped by their min/max. Regions never disappear; they
//! shrink to their minimum and their content collapses instead.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElasticItem {
    pub min: f32,
    pub max: f32,
    pub weight: f32,
}

impl ElasticItem {
    pub fn new(min: f32, max: f32, weight: f32) -> Self {
        Self {
            min: min.max(0.0),
            max: max.max(min.max(0.0)),
            weight: weight.max(0.0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ElasticLayout {
    pub items: Vec<ElasticItem>,
    pub gap: f32,
    pub focus: Option<usize>,
    /// Weight multiplier applied to the focused region.
    pub focus_boost: f32,
    /// Width at which the label-only layout becomes compact.
    pub compact_at: f32,
    /// Width at which the compact layout becomes full detail.
    pub detail_at: f32,
}

impl ElasticLayout {
    pub fn new(items: Vec<ElasticItem>, gap: f32) -> Self {
        Self {
            items,
            gap: gap.max(0.0),
            focus: None,
            focus_boost: 4.0,
            compact_at: 100.0,
            detail_at: 230.0,
        }
    }

    /// Returns true when the focus actually changed.
    pub fn set_focus(&mut self, focus: Option<usize>) -> bool {
        if let Some(index) = focus {
            if index >= self.items.len() {
                return false;
            }
        }
        if self.focus == focus {
            return false;
        }
        self.focus = focus;
        true
    }

    /// Allocates `total` among the items.
    ///
    /// Space is first reserved at every item's minimum, then the remainder is
    /// distributed by weight and clamped by maximums. When the minimums do not
    /// fit, they are returned unchanged (the caller reports the overflow)
    /// instead of dropping any region.
    pub fn solve(&self, total: f32) -> Vec<f32> {
        let n = self.items.len();
        if n == 0 {
            return Vec::new();
        }
        let gaps = self.gap * (n as f32 - 1.0);
        let free = (total - gaps).max(0.0);
        let mut sizes: Vec<f32> = self.items.iter().map(|item| item.min).collect();
        let min_sum: f32 = sizes.iter().sum();
        if free <= min_sum {
            return sizes;
        }
        let mut extra = free - min_sum;
        for _ in 0..(n + 2) {
            if extra <= 1e-3 {
                break;
            }
            let mut active_weight = 0.0;
            for i in 0..n {
                if sizes[i] < self.items[i].max - 1e-3 && self.weight_of(i) > 0.0 {
                    active_weight += self.weight_of(i);
                }
            }
            if active_weight <= 0.0 {
                break;
            }
            let mut added = 0.0;
            for i in 0..n {
                let room = (self.items[i].max - sizes[i]).max(0.0);
                let weight = self.weight_of(i);
                if room <= 0.0 || weight <= 0.0 {
                    continue;
                }
                let add = (extra * weight / active_weight).min(room);
                sizes[i] += add;
                added += add;
            }
            if added <= 1e-3 {
                break;
            }
            extra = (extra - added).max(0.0);
        }
        sizes
    }

    fn weight_of(&self, index: usize) -> f32 {
        let weight = self.items[index].weight;
        if self.focus == Some(index) {
            (weight * self.focus_boost.max(1.0)).max(1e-3)
        } else {
            weight
        }
    }

    /// 0 = label only, 1 = compact, 2 = full detail.
    pub fn content_stage(&self, width: f32) -> u8 {
        if width >= self.detail_at {
            2
        } else if width >= self.compact_at {
            1
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> ElasticLayout {
        ElasticLayout::new(
            vec![
                ElasticItem::new(90.0, 400.0, 1.0),
                ElasticItem::new(90.0, 400.0, 1.0),
                ElasticItem::new(90.0, 400.0, 1.0),
                ElasticItem::new(90.0, 400.0, 1.0),
            ],
            12.0,
        )
    }

    #[test]
    fn balanced_split_fills_the_row() {
        let sizes = layout().solve(760.0);
        for size in &sizes {
            assert!((size - 181.0).abs() < 0.01);
        }
        let used: f32 = sizes.iter().sum::<f32>() + 3.0 * 12.0;
        assert!((used - 760.0).abs() < 0.01);
    }

    #[test]
    fn focus_expands_at_the_expense_of_the_rest() {
        let mut l = layout();
        l.set_focus(Some(0));
        let sizes = l.solve(760.0);
        assert!((sizes[0] - 298.0).abs() < 0.5);
        for size in &sizes[1..] {
            assert!((size - 142.0).abs() < 0.5);
        }
        assert!(sizes[0] > sizes[1]);
    }

    #[test]
    fn minimums_survive_a_cramped_row() {
        let sizes = layout().solve(300.0);
        for size in &sizes {
            assert!((size - 90.0).abs() < 0.01);
        }
        let used: f32 = sizes.iter().sum::<f32>() + 3.0 * 12.0;
        assert!(used > 300.0);
    }

    #[test]
    fn maximums_clamp_and_leave_space_unused() {
        let mut l = ElasticLayout::new(
            vec![
                ElasticItem::new(90.0, 200.0, 1.0),
                ElasticItem::new(90.0, 200.0, 1.0),
                ElasticItem::new(90.0, 200.0, 1.0),
                ElasticItem::new(90.0, 200.0, 1.0),
            ],
            12.0,
        );
        l.focus = None;
        let sizes = l.solve(1000.0);
        for size in &sizes {
            assert!((size - 200.0).abs() < 0.01);
        }
    }

    #[test]
    fn focus_boost_can_be_adjusted() {
        let mut l = layout();
        l.set_focus(Some(1));
        l.focus_boost = 8.0;
        let sizes = l.solve(760.0);
        assert!(sizes[1] > 300.0);
        for (i, size) in sizes.iter().enumerate() {
            if i != 1 {
                assert!(*size < 150.0);
            }
        }
    }

    #[test]
    fn focus_change_reports_and_clears() {
        let mut l = layout();
        assert!(l.set_focus(Some(2)));
        assert!(!l.set_focus(Some(2)));
        assert!(!l.set_focus(Some(99)));
        assert_eq!(l.focus, Some(2));
        let focused = l.solve(760.0);
        assert!(l.set_focus(None));
        let balanced = l.solve(760.0);
        assert!(focused[2] > balanced[2]);
    }

    #[test]
    fn content_stages_follow_width() {
        let l = layout();
        assert_eq!(l.content_stage(90.0), 0);
        assert_eq!(l.content_stage(142.0), 1);
        assert_eq!(l.content_stage(298.0), 2);
    }
}