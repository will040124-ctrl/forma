//! Stable spring integration. Continuous-time, frame-rate independent.

/// Damped harmonic oscillator driven toward a movable target.
///
/// Equation: `m·x'' + c·x' + k·(x − target) = 0`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub position: f32,
    pub velocity: f32,
    pub target: f32,
    /// Stiffness `k`.
    pub stiffness: f32,
    /// Damping coefficient `c`.
    pub damping: f32,
    /// Mass `m`.
    pub mass: f32,
}

impl Spring {
    pub fn new(position: f32, stiffness: f32, damping: f32, mass: f32) -> Self {
        Self {
            position,
            velocity: 0.0,
            target: position,
            stiffness: stiffness.max(1e-4),
            damping: damping.max(0.0),
            mass: mass.max(1e-4),
        }
    }

    pub fn damping_ratio(&self) -> f32 {
        self.damping / (2.0 * (self.stiffness * self.mass).sqrt())
    }

    /// Removes oscillation while preserving the spring's stiffness and mass.
    pub fn with_critical_damping(mut self) -> Self {
        self.damping = 2.0 * (self.stiffness * self.mass).sqrt();
        self
    }

    /// Retargets without discarding current position or velocity, so motion
    /// stays continuous and can be redirected mid-flight.
    pub fn retarget(&mut self, target: f32) {
        self.target = target;
    }

    /// Retargets a critically damped layout spring without a turn away from
    /// the new target or an overshoot. Forward momentum is kept up to the
    /// velocity that can still stop within the remaining distance.
    pub fn retarget_bounded(&mut self, target: f32) {
        if target == self.target {
            return;
        }
        let distance = target - self.position;
        let direction = distance.signum();
        let rate = (self.stiffness / self.mass).sqrt();
        self.velocity = direction * (direction * self.velocity).clamp(0.0, rate * distance.abs());
        self.target = target;
    }

    /// Solves critical springs exactly. Other damping profiles use the
    /// existing sub-stepped integrator and retain their momentum behavior.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let dt = dt.min(0.25);
        if (self.damping_ratio() - 1.0).abs() <= 0.00001 {
            let rate = (self.stiffness / self.mass).sqrt();
            let displacement = self.position - self.target;
            let coefficient = self.velocity + rate * displacement;
            let decay = (-rate * dt).exp();
            self.position = self.target + (displacement + coefficient * dt) * decay;
            self.velocity = (self.velocity - rate * coefficient * dt) * decay;
            return;
        }
        let max_step = 1.0 / 240.0;
        let mut remaining = dt;
        while remaining > 0.0 {
            let h = remaining.min(max_step);
            let accel =
                (self.stiffness * (self.target - self.position) - self.damping * self.velocity)
                    / self.mass;
            self.velocity += accel * h;
            self.position += self.velocity * h;
            remaining -= h;
        }
    }

    pub fn is_settled(&self, position_epsilon: f32, velocity_epsilon: f32) -> bool {
        (self.target - self.position).abs() < position_epsilon
            && self.velocity.abs() < velocity_epsilon
    }

    /// Advances the spring and clears any subpixel residual at rest.
    pub fn step_to_rest(&mut self, dt: f32, position_epsilon: f32, velocity_epsilon: f32) -> bool {
        let moving = !self.is_settled(position_epsilon, velocity_epsilon);
        if moving {
            self.step(dt);
        }
        if self.is_settled(position_epsilon, velocity_epsilon) {
            let changed = self.position != self.target;
            self.position = self.target;
            self.velocity = 0.0;
            return moving || changed;
        }
        moving
    }
}

/// Hyperbolic rubber-band resistance for overscroll and pre-threshold gesture feedback.
pub fn rubber_band(offset: f32, dimension: f32, coeff: f32) -> f32 {
    if dimension <= 0.0 || coeff <= 0.0 || !offset.is_finite() {
        return 0.0;
    }
    let abs = offset.abs();
    let resisted = (1.0 - 1.0 / (abs * coeff / dimension + 1.0)) * dimension;
    resisted.copysign(offset)
}

/// Named motion voices. Values are quality starting points, not physics claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionPreset {
    /// Fast, precise, minimal overshoot.
    Precision,
    /// Calm, continuous.
    Natural,
    /// Weighty, low overshoot, inherited momentum.
    Orbital,
    /// Converges visual focus.
    Focus,
    /// Gradually restores balance.
    Release,
    /// Crisp button/chip press and release.
    Tactile,
    /// Tab slide, accordion reveal, and fluid EQ morph.
    Snappy,
    /// Cover breathing, crossfade, and OKLCH palette flow.
    Gentle,
}

impl MotionPreset {
    /// Returns `(stiffness, damping, mass)`.
    pub fn spring(self) -> (f32, f32, f32) {
        match self {
            MotionPreset::Precision => (520.0, 46.0, 1.0),
            MotionPreset::Natural => (240.0, 22.0, 1.0),
            MotionPreset::Orbital => (120.0, 19.0, 1.35),
            MotionPreset::Focus => (300.0, 30.0, 0.9),
            MotionPreset::Release => (90.0, 15.0, 1.2),
            MotionPreset::Tactile => (580.0, 34.0, 0.85),
            MotionPreset::Snappy => (420.0, 34.0, 1.0),
            MotionPreset::Gentle => (160.0, 24.0, 1.0),
        }
    }

    pub fn spring_from(self, position: f32) -> Spring {
        let (k, c, m) = self.spring();
        Spring::new(position, k, c, m)
    }
}

/// Computes a smooth staggered entrance progress (`0.0..=1.0`) for item `index`
/// out of `count` driven by a single reversible `master` progress (`0.0..=1.0`).
pub fn stagger_progress(
    master: f32,
    index: usize,
    count: usize,
    max_delay: f32,
    item_span: f32,
) -> f32 {
    if !master.is_finite() {
        return 0.0;
    }
    let m = master.clamp(0.0, 1.0);
    let delay = if count <= 1 {
        0.0
    } else {
        (index.min(count - 1) as f32 / (count - 1) as f32) * max_delay.clamp(0.0, 0.85)
    };
    let span = item_span.max(0.05);
    let t = ((m - delay) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_damping_approaches_a_fixed_target_without_crossing_it() {
        let mut spring = MotionPreset::Natural.spring_from(2.0).with_critical_damping();
        spring.retarget(1.0);
        let mut previous = spring.position;
        for _ in 0..90 {
            spring.step(1.0 / 60.0);
            assert!((1.0..=previous).contains(&spring.position));
            previous = spring.position;
        }
        assert!(spring.is_settled(0.001, 0.01));
    }

    #[test]
    fn bounded_retarget_survives_rapid_reversals_and_short_stops() {
        let mut spring = MotionPreset::Natural.spring_from(0.0).with_critical_damping();
        spring.retarget_bounded(1.0);
        spring.step(0.07);
        let nearby = spring.position + 0.001;
        let forward_speed = spring.velocity;
        spring.retarget_bounded(nearby);
        assert!(spring.velocity > 0.0 && spring.velocity < forward_speed);
        for (target, frames) in [(nearby, 4), (0.15, 3), (0.82, 2), (0.19, 45)] {
            spring.retarget_bounded(target);
            for frame in 0..frames {
                let previous = spring.position;
                spring.step([0.009, 0.023, 0.016, 0.030][frame % 4]);
                assert!((previous.min(target)..=previous.max(target)).contains(&spring.position));
            }
        }
        assert!(spring.is_settled(0.0005, 0.005));
    }

    #[test]
    fn critical_solution_is_independent_of_frame_partition() {
        let mut single = MotionPreset::Focus.spring_from(0.0).with_critical_damping();
        single.retarget(1.0);
        let mut split = single;
        single.step(0.12);
        for dt in [0.013, 0.027, 0.040, 0.040] {
            split.step(dt);
        }
        assert!((single.position - split.position).abs() < 1e-5);
        assert!((single.velocity - split.velocity).abs() < 1e-5);
    }

    #[test]
    fn converges_to_target() {
        let mut s = Spring::new(0.0, 240.0, 26.0, 1.0);
        s.retarget(100.0);
        for _ in 0..240 {
            s.step(1.0 / 60.0);
        }
        assert!((s.position - 100.0).abs() < 0.1, "pos={}", s.position);
    }

    #[test]
    fn stable_with_long_frame_gap() {
        let mut s = Spring::new(0.0, 500.0, 10.0, 0.5);
        s.retarget(50.0);
        for _ in 0..30 {
            s.step(0.1);
        }
        assert!(s.position.is_finite());
        assert!((s.position - 50.0).abs() < 0.5);
    }

    #[test]
    fn retarget_keeps_velocity() {
        let mut s = Spring::new(0.0, 200.0, 20.0, 1.0);
        s.retarget(100.0);
        for _ in 0..6 {
            s.step(1.0 / 60.0);
        }
        let v = s.velocity;
        s.retarget(-100.0);
        assert_eq!(s.velocity, v);
        assert!(v > 0.0);
    }

    #[test]
    fn frame_rate_independent() {
        let mut a = Spring::new(0.0, 240.0, 24.0, 1.0);
        let mut b = Spring::new(0.0, 240.0, 24.0, 1.0);
        a.retarget(10.0);
        b.retarget(10.0);
        for _ in 0..60 {
            a.step(1.0 / 60.0);
        }
        for _ in 0..120 {
            b.step(1.0 / 120.0);
        }
        assert!((a.position - b.position).abs() < 0.05);
    }

    #[test]
    fn rubber_band_is_symmetric_monotone_and_bounded() {
        assert_eq!(rubber_band(0.0, 100.0, 0.55), 0.0);
        let a = rubber_band(20.0, 100.0, 0.55);
        let b = rubber_band(200.0, 100.0, 0.55);
        assert!(a > 0.0 && a < b && b < 100.0);
        assert!((rubber_band(-20.0, 100.0, 0.55) + a).abs() < 1e-6);
    }

    #[test]
    fn new_presets_settle_cleanly_and_stagger_is_monotonic() {
        for preset in [MotionPreset::Tactile, MotionPreset::Snappy, MotionPreset::Gentle] {
            let mut s = preset.spring_from(0.0).with_critical_damping();
            s.retarget(1.0);
            for _ in 0..180 {
                s.step(1.0 / 60.0);
            }
            assert!(s.is_settled(0.001, 0.01), "preset {preset:?} did not settle");
        }
        assert_eq!(stagger_progress(0.0, 3, 6, 0.35, 0.65), 0.0);
        assert_eq!(stagger_progress(1.0, 5, 6, 0.35, 0.65), 1.0);
        let early = stagger_progress(0.35, 0, 6, 0.35, 0.65);
        let late = stagger_progress(0.35, 5, 6, 0.35, 0.65);
        assert!(early > late && early <= 1.0 && late >= 0.0);
    }
}
