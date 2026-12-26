use std::time::Instant;

use forma_layout::MorphLayout;
use gpui::Window;

mod face;
pub(crate) use face::morph_face;

/// Frame clock for caller-owned spring state such as `MorphLayout`.
///
/// Components are stateless, so the host owns the layout and must advance it.
/// `tick` advances once and requests the next frame while the springs are
/// unsettled; `advance` is the window-free variant for tests.
pub struct MotionClock {
    last: Instant,
}

impl Default for MotionClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MotionClock {
    pub fn new() -> Self {
        Self {
            last: Instant::now(),
        }
    }

    /// A long idle period before the user clicks is not part of a morph.
    /// With motion suppressed, callers may inspect the final geometry even
    /// before GPUI renders the next frame.
    pub(crate) fn retargeted(&mut self, morph: &mut MorphLayout, reduced: bool) {
        self.last = Instant::now();
        if reduced {
            morph.finish();
        }
    }

    pub(crate) fn tick_morph(&mut self, morph: &mut MorphLayout, window: &mut Window, reduced: bool) {
        if reduced {
            morph.finish();
        } else {
            self.tick(morph, window, MorphLayout::step);
        }
    }

    pub fn advance<T>(&mut self, target: &mut T, dt: f32, step: impl FnOnce(&mut T, f32) -> bool) -> bool {
        step(target, dt.max(1.0 / 240.0))
    }

    pub fn tick<T>(
        &mut self,
        target: &mut T,
        window: &mut Window,
        step: impl FnOnce(&mut T, f32) -> bool,
    ) -> bool {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last = now;
        let active = self.advance(target, dt, step);
        if active {
            window.request_animation_frame();
        }
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_layout::MorphRect;

    #[test]
    fn advances_morph_springs() {
        let mut layout = MorphLayout::new();
        layout.add(1, MorphRect::new(0.0, 0.0, 10.0, 10.0), 4.0);
        layout.retarget(1, MorphRect::new(100.0, 0.0, 20.0, 20.0), 8.0, 1.0);

        let mut clock = MotionClock::new();
        let before = layout.element(1).unwrap().rect().x;
        assert!(clock.advance(&mut layout, 1.0 / 60.0, |layout, dt| layout.step(dt)));
        assert!(layout.element(1).unwrap().rect().x > before);
    }
}
