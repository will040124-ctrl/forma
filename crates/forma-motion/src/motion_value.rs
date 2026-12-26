//! Animated scalar values for components: retargetable, interruptible and
//! reduced-motion aware.

use crate::motion::{MotionPreset, Spring};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionValue {
    spring: Spring,
    reduced: bool,
    bounded: bool,
}

impl MotionValue {
    pub fn new(value: f32, preset: MotionPreset) -> Self {
        Self {
            spring: preset.spring_from(value),
            reduced: false,
            bounded: false,
        }
    }

    pub fn value(&self) -> f32 {
        self.spring.position
    }

    /// Uses a non-oscillating spring for layout and camera-linked transitions.
    pub fn with_critical_damping(mut self) -> Self {
        self.spring = self.spring.with_critical_damping();
        self
    }

    /// Constrains motion to the interval between the current value and target.
    pub fn with_bounded_spring(mut self) -> Self {
        self.spring = self.spring.with_critical_damping();
        self.bounded = true;
        self
    }

    pub fn velocity(&self) -> f32 {
        self.spring.velocity
    }

    pub fn target(&self) -> f32 {
        self.spring.target
    }

    pub fn is_reduced(&self) -> bool {
        self.reduced
    }

    pub fn set_reduced(&mut self, reduced: bool) {
        self.reduced = reduced;
        if reduced {
            self.spring.position = self.spring.target;
            self.spring.velocity = 0.0;
        }
    }

    pub fn jump_to(&mut self, target: f32) {
        self.spring.position = target;
        self.spring.target = target;
        self.spring.velocity = 0.0;
    }

    /// Exchange the endpoints of a unit interval without a visible stop.
    pub fn complement(&mut self) {
        self.spring.position = 1. - self.spring.position;
        self.spring.target = 1. - self.spring.target;
        self.spring.velocity = -self.spring.velocity;
    }

    /// Redirects to a new value according to the chosen spring behavior.
    pub fn retarget(&mut self, target: f32) {
        if self.reduced {
            self.jump_to(target);
        } else if self.bounded {
            self.spring.retarget_bounded(target);
        } else {
            self.spring.retarget(target);
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if self.reduced {
            return false;
        }
        // Even an unbounded spring needs an exact terminal frame. A tiny
        // residual used to leave invisible hit targets and stale velocity.
        self.spring.step_to_rest(dt, 0.0005, 0.005)
    }

    pub fn is_settled(&self) -> bool {
        self.spring.is_settled(0.0005, 0.005)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchanging_two_layers_keeps_screen_position_and_speed() {
        let mut value = MotionValue::new(0., MotionPreset::Natural).with_critical_damping();
        value.retarget(1.);
        value.step(0.05);
        let (x, v) = (value.value(), value.velocity());
        assert!(v > 0.);
        value.complement();
        assert_eq!(
            (value.value(), value.velocity(), value.target()),
            (1. - x, -v, 0.)
        );
        value.retarget(1.);
        assert_eq!(value.velocity(), -v);
        for _ in 0..120 {
            value.step(1. / 120.);
            assert!((0.0..=1.0).contains(&value.value()));
        }
        assert_eq!((value.value(), value.velocity()), (1., 0.));
    }

    #[test]
    fn retarget_keeps_velocity() {
        let mut value = MotionValue::new(0.0, MotionPreset::Natural);
        value.retarget(100.0);
        for _ in 0..6 {
            value.step(1.0 / 60.0);
        }
        let velocity = value.velocity();
        assert!(velocity > 0.0);
        value.retarget(0.0);
        assert_eq!(value.velocity(), velocity);
        assert_eq!(value.target(), 0.0);
    }

    #[test]
    fn reduced_motion_snaps() {
        let mut value = MotionValue::new(0.0, MotionPreset::Natural);
        value.set_reduced(true);
        value.retarget(50.0);
        assert_eq!(value.value(), 50.0);
        assert_eq!(value.velocity(), 0.0);
        assert!(!value.step(1.0 / 60.0));
    }

    #[test]
    fn settles_after_motion() {
        let mut value = MotionValue::new(0.0, MotionPreset::Focus);
        value.retarget(10.0);
        let mut steps = 0;
        while value.step(1.0 / 60.0) && steps < 600 {
            steps += 1;
        }
        assert!(steps < 600);
        assert!((value.value() - 10.0).abs() < 0.01);
        assert!(value.is_settled());
    }

    #[test]
    fn interruption_reverses_direction() {
        let mut value = MotionValue::new(0.0, MotionPreset::Natural);
        value.retarget(100.0);
        for _ in 0..10 {
            value.step(1.0 / 60.0);
        }
        let forward = value.velocity();
        value.retarget(0.0);
        for _ in 0..10 {
            value.step(1.0 / 60.0);
        }
        assert!(forward > 0.0);
        assert!(value.velocity() < forward);
    }

    #[test]
    fn critical_turns_retain_velocity_and_arrive_at_an_exact_endpoint() {
        for hz in [60., 120., 144., 240.] {
            let mut p = MotionValue::new(0., MotionPreset::Precision).with_critical_damping();
            for target in [1., 0., 1., 0., 1.] {
                let before = (p.value(), p.velocity());
                p.retarget(target);
                assert_eq!(before, (p.value(), p.velocity()));
                for _ in 0..(hz * 0.08) as usize {
                    p.step(1. / hz);
                    assert!((0.0..=1.0).contains(&p.value()));
                }
            }
            for _ in 0..hz as usize {
                p.step(1. / hz);
            }
            assert_eq!((p.value(), p.velocity()), (1., 0.));
            assert!(!p.step(1. / hz));
            p.retarget(0.);
            p.set_reduced(true);
            assert_eq!((p.value(), p.velocity()), (0., 0.));
        }
    }

    #[test]
    fn bounded_motion_finishes_exactly_even_inside_rest_tolerance() {
        let mut value = MotionValue::new(1.0, MotionPreset::Focus).with_bounded_spring();
        value.retarget(1.0001);
        assert!(value.step(1.0 / 60.0));
        assert_eq!(value.value(), value.target());
        assert_eq!(value.velocity(), 0.0);
        assert!(!value.step(1.0 / 60.0));
    }
}
