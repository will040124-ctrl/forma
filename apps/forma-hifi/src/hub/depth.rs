//! All poses are in the canvas's local coordinates. Neither the camera nor
//! the scroll handles are moved to fake the depth of the neighbouring cards.
use super::{ENTITY_COUNT, MotionValue, navigation::transition, smooth_progress};

pub(super) fn depth(reveal: f32) -> f32 {
    smooth_progress(reveal, 0., 0.62)
}

/// Move a neighbour away from the picked card and slightly behind the plane.
/// The distance is bounded even with a zoomed or customised workspace.
pub(super) fn recede(rect: [f32; 4], anchor: [f32; 4], remaining: f32) -> [f32; 4] {
    let [x, y, w, h] = rect;
    let dx = x + w * 0.5 - anchor[0] - anchor[2] * 0.5;
    let dy = y + h * 0.5 - anchor[1] - anchor[3] * 0.5;
    let len = dx.hypot(dy).max(1.);
    let travel = (len * 0.075).min(36.) * remaining;
    let shrink = 0.064 * remaining;
    [
        x + w * shrink * 0.5 + travel * dx / len,
        y + h * shrink * 0.5 + travel * dy / len,
        w * (1. - shrink),
        h * (1. - shrink),
    ]
}

/// Switching two already expanded pages has no remaining camera zoom to
/// animate. Keep their layout widths fixed and transfer weight between their
/// original directions. Retargeting preserves every visible layer's velocity.
pub(crate) struct PageExchange {
    layers: [MotionValue; ENTITY_COUNT],
    order: [usize; ENTITY_COUNT],
    origin: [f32; 4],
    start: f32,
    pub(super) departing_songs: bool,
}

impl PageExchange {
    pub(super) fn new(
        from: usize,
        origin: [f32; 4],
        start: f32,
        anchors: [[f32; 2]; ENTITY_COUNT],
    ) -> Self {
        let mut order = std::array::from_fn(|i| i);
        order.sort_unstable_by(|&a, &b| {
            anchors[a][0]
                .total_cmp(&anchors[b][0])
                .then_with(|| anchors[a][1].total_cmp(&anchors[b][1]))
                .then_with(|| a.cmp(&b))
        });
        Self {
            layers: std::array::from_fn(|i| transition(f32::from(i == from))),
            order,
            origin,
            start,
            departing_songs: false,
        }
    }

    pub(super) fn retarget(&mut self, index: usize) {
        if index == 1 {
            self.departing_songs = false;
        }
        for (i, layer) in self.layers.iter_mut().enumerate() {
            layer.retarget(f32::from(i == index));
        }
    }

    pub(super) fn step(&mut self, dt: f32) -> bool {
        let mut moving = false;
        for layer in &mut self.layers {
            moving |= layer.step(dt);
        }
        moving
    }

    pub(super) fn weight(&self, index: usize) -> f32 {
        let sum = self.layers.iter().map(|l| l.value().max(0.)).sum::<f32>();
        self.layers[index].value().max(0.) / sum.max(f32::EPSILON)
    }

    /// Clip instead of cross-fading two pages of type. Order remains constant
    /// through reversals, so both neighbours always share the same seam.
    pub(super) fn band(&self, index: usize) -> [f32; 2] {
        let mut at = 0.;
        for &other in &self.order {
            let end = (at + self.weight(other)).min(1.);
            if other == index {
                return [at, end];
            }
            at = end;
        }
        [0.; 2]
    }

    pub(super) fn rect(&self, index: usize, reveal: f32, page: [f32; 4]) -> [f32; 4] {
        let mut rect = if self.start < 0.9999 {
            forma_ui::AnchoredRectMorph::new(self.origin, page)
                .sample((reveal - self.start) / (1. - self.start))
        } else {
            page
        };
        let [left, right] = self.band(index);
        let travel = (rect[2] * 0.025).min(rect[0].max(0.) * 0.82);
        rect[0] += (left + right - 1.) * travel;
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn third_destination_conserves_light_and_stops_on_the_final_page() {
        let rect = [12., 12., 812., 612.];
        for hz in [30, 60, 120, 165] {
            let mut exchange = PageExchange::new(1, rect, 1., [[100., -60.]; ENTITY_COUNT]);
            for i in [0, 3, 1, 2, 3] {
                let before = exchange.layers.map(|s| (s.value(), s.velocity()));
                exchange.retarget(i);
                assert_eq!(exchange.layers.map(|s| (s.value(), s.velocity())), before);
                for _ in 0..hz / 12 {
                    exchange.step(1. / hz as f32);
                    let sum = (0..ENTITY_COUNT).map(|k| exchange.weight(k)).sum::<f32>();
                    assert!((sum - 1.).abs() < 1e-5);
                    let mut seam = 0.;
                    for k in exchange.order {
                        let [left, right] = exchange.band(k);
                        assert_eq!(seam, left);
                        assert!(left <= right && right <= 1.);
                        seam = right;
                    }
                    assert!((seam - 1.).abs() < 1e-5);
                }
            }
            for _ in 0..hz * 2 {
                exchange.step(1. / hz as f32);
            }
            assert!(!exchange.step(1. / hz as f32));
            assert_eq!(exchange.weight(3), 1.);
            assert_eq!(exchange.rect(3, 1., rect), rect);
        }
    }
}
