use forma_motion::{MotionPreset, MotionValue};

/// Delay and fade state for a tooltip. The host reports hover/focus, ticks
/// this each frame, and passes `progress()` to `Tooltip`.
pub struct TooltipState {
    show_delay: f32,
    hide_delay: f32,
    pending: Option<(bool, f32)>,
    progress: MotionValue,
}

impl Default for TooltipState {
    fn default() -> Self {
        Self::new()
    }
}

impl TooltipState {
    pub fn new() -> Self {
        Self {
            show_delay: 0.35,
            hide_delay: 0.12,
            pending: None,
            progress: MotionValue::new(0.0, MotionPreset::Focus),
        }
    }

    pub fn set_delays(&mut self, show: f32, hide: f32) {
        self.show_delay = show.max(0.0);
        self.hide_delay = hide.max(0.0);
    }

    pub fn progress(&self) -> f32 {
        self.progress.value().clamp(0.0, 1.0)
    }

    pub fn is_visible(&self) -> bool {
        self.progress.value() > 0.001
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.progress.set_reduced(reduced);
    }

    pub fn request(&mut self, show: bool) {
        let current = self.progress.target() > 0.5;
        if show == current && self.pending.is_none() {
            return;
        }
        if let Some((pending, _)) = self.pending
            && pending == show
        {
            return;
        }
        self.pending = Some((show, if show { self.show_delay } else { self.hide_delay }));
    }

    /// Advances delays and the fade. Returns `true` while another frame is needed.
    pub fn tick(&mut self, dt: f32) -> bool {
        let dt = dt.max(1.0 / 240.0);
        if let Some((show, remaining)) = self.pending {
            let remaining = remaining - dt;
            if remaining <= 0.0 {
                self.pending = None;
                self.progress.retarget(if show { 1.0 } else { 0.0 });
            } else {
                self.pending = Some((show, remaining));
            }
        }
        let active = self.progress.step(dt);
        active || self.pending.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_then_fades_in_and_out() {
        let mut tip = TooltipState::new();
        tip.request(true);
        tip.tick(0.1);
        assert_eq!(tip.progress(), 0.0);
        tip.tick(0.3);
        for _ in 0..30 {
            tip.tick(1.0 / 60.0);
        }
        assert!(tip.progress() > 0.9);

        tip.request(false);
        tip.tick(0.1);
        assert!(tip.progress() > 0.9);
        tip.tick(0.1);
        for _ in 0..30 {
            tip.tick(1.0 / 60.0);
        }
        assert!(tip.progress() < 0.1);
    }
}
