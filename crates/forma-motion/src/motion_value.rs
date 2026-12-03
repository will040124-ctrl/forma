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
        if self.bounded {
            return self.spring.step_to_rest(dt, 0.0005, 0.005);
        }
        if self.spring.is_settled(0.0005, 0.005) {
            return false;
        }
        self.spring.step(dt);
        true
    }

    pub fn is_settled(&self) -> bool {
        self.spring.is_settled(0.0005, 0.005)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn bounded_motion_finishes_exactly_even_inside_rest_tolerance() {
        let mut value = MotionValue::new(1.0, MotionPreset::Focus).with_bounded_spring();
        value.retarget(1.0001);
        assert!(value.step(1.0 / 60.0));
        assert_eq!(value.value(), value.target());
        assert_eq!(value.velocity(), 0.0);
        assert!(!value.step(1.0 / 60.0));
    }
}
