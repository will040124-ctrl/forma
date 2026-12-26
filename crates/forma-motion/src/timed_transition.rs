//! An interruptible 0..1 transition. A complete stroke has the designer's
//! duration. An interrupted stroke carries velocity into the new segment.

#[derive(Default, Debug, Clone, Copy)]
pub struct TimedTransition {
    value: f32,
    velocity: f32,
    target: f32,
    origin: f32,
    initial_speed: f32,
    elapsed: f32,
    brake: f32,
    duration: f32,
}

impl TimedTransition {
    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    /// A pointer has taken over. Discard inertia without moving the target
    /// underneath the pointer. Release starts a fresh segment at this value.
    pub fn hold(&mut self) {
        *self = Self {
            value: self.value,
            target: self.value,
            ..Self::default()
        };
    }

    /// Durations and frame interval are in seconds. Return true while another
    /// animation frame is needed. No spring integration or per-frame allocation.
    pub fn step(&mut self, on: bool, seconds: f32, dt: f32, reduced: bool) -> bool {
        let target = if on { 1. } else { 0. };
        if reduced || !seconds.is_finite() || seconds <= 0. {
            *self = Self {
                value: target,
                target,
                ..Self::default()
            };
            return false;
        }
        if self.target != target {
            self.target = target;
            self.elapsed = 0.;
            self.origin = self.value;
            self.initial_speed = self.velocity;
            let distance = target - self.value;
            // Stop before the old endpoint even if the user reverses at 99%.
            self.brake = if distance * self.velocity < 0. {
                let room = if self.velocity > 0. {
                    1. - self.value
                } else {
                    self.value
                };
                (1.8 * room / self.velocity.abs()).min(0.032)
            } else {
                0.
            };
            let start = self.origin + self.initial_speed * self.brake * 0.5;
            let travel = (target - start).abs();
            self.duration = seconds * travel;
            // Cubic Hermite with zero final slope stays monotone if the
            // incoming tangent is at most three times the average speed.
            if self.brake == 0. && self.velocity != 0. {
                self.duration = self.duration.min(3. * travel / self.velocity.abs());
            }
        }
        if self.value == target && self.velocity == 0. {
            return false;
        }
        self.elapsed += dt.max(0.);
        let t = self.elapsed;
        if t < self.brake {
            self.value = self.origin + self.initial_speed * t * (1. - 0.5 * t / self.brake);
            self.velocity = self.initial_speed * (1. - t / self.brake);
        } else if t < self.brake + self.duration && self.duration > 0. {
            let start = self.origin + self.initial_speed * self.brake * 0.5;
            let u = (t - self.brake) / self.duration;
            let tangent = if self.brake > 0. {
                0.
            } else {
                self.initial_speed * self.duration
            };
            self.value =
                (start + (target - start) * u * u * (3. - 2. * u) + tangent * u * (1. - u).powi(2))
                    .clamp(0., 1.);
            self.velocity = ((target - start) * 6. * u * (1. - u)
                + tangent * (1. - u) * (1. - 3. * u))
                / self.duration;
        } else {
            self.value = target;
            self.velocity = 0.;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_and_rapidly_retargeted_strokes_stay_in_range() {
        for fps in [30., 60., 120., 144., 240.] {
            let mut p = TimedTransition::default();
            let dt = 1. / fps;
            for i in 0..400 {
                let on = (i * 43 % 23) < 12;
                let before = (p.value(), p.velocity());
                p.step(on, 0.22, 0., false);
                assert!((p.value() - before.0).abs() < 1e-5);
                assert!((p.velocity() - before.1).abs() < 1e-4);
                p.step(on, 0.22, dt, false);
                assert!((0.0..=1.0).contains(&p.value()) && p.velocity().is_finite());
            }
            let frozen = p.value();
            p.hold();
            assert_eq!((p.value(), p.velocity()), (frozen, 0.));
            assert!(!p.step(true, 0.22, 0., true));
            assert_eq!((p.value(), p.velocity()), (1., 0.));
        }
    }

    #[test]
    fn turning_point_is_independent_of_frame_partition() {
        let run = |steps: u32| {
            let mut p = TimedTransition::default();
            p.step(true, 0.22, 0.11, false);
            assert_eq!(p.value(), 0.5);
            for _ in 0..steps {
                p.step(false, 0.30, 0.075 / steps as f32, false);
            }
            p.value()
        };
        for steps in [2, 5, 10, 18] {
            assert!((run(steps) - run(1)).abs() < 1e-5);
        }
    }
}
