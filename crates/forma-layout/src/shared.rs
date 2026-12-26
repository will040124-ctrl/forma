//! Stable object identity and shared-element morphing.
//!
//! A `SharedElement` owns a stable id and spring-driven geometry, exponent and
//! material progress. Retargeting never clears position or velocity, so an
//! object can jump between layouts (collection ↔ detail) while its identity,
//! silhouette and momentum stay continuous.

use forma_motion::{MotionPreset, Spring};
use forma_theme::SurfaceState;

pub type ObjectId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MorphRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl MorphRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }
}

/// A card transition whose two screen-space endpoints stay fixed while the
/// camera moves. Sampling one progress value keeps all four edges in sync.
#[derive(Clone, Copy, Debug)]
pub struct AnchoredRectMorph {
    from: [f32; 4],
    to: [f32; 4],
}

impl AnchoredRectMorph {
    pub const fn new(from: [f32; 4], to: [f32; 4]) -> Self {
        Self { from, to }
    }

    pub fn sample(self, progress: f32) -> [f32; 4] {
        let t = progress.clamp(0.0, 1.0);
        if t == 0.0 { return self.from; }
        if t == 1.0 { return self.to; }
        std::array::from_fn(|axis| self.from[axis] + (self.to[axis] - self.from[axis]) * t)
    }
}

#[cfg(test)]
#[test]
fn anchored_rect_morph_can_reverse_without_changing_its_current_bounds() {
    let first = [60.0, 30.0, 320.0, 220.0];
    let last = [12.0, 20.0, 860.0, 520.0];
    let current = AnchoredRectMorph::new(first, last).sample(0.4);
    let reverse = AnchoredRectMorph::new(current, first);
    assert_eq!(reverse.sample(0.0), current);
    assert_eq!(reverse.sample(1.0), first);
    assert!(reverse.sample(0.5)[2] < current[2]);
}

fn spring(value: f32, preset: MotionPreset) -> Spring {
    let (k, c, m) = preset.spring();
    Spring::new(value, k, c, m)
}

/// One identity-bearing object that can morph between layouts.
#[derive(Clone, Debug)]
pub struct SharedElement {
    pub id: ObjectId,
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    exponent: Spring,
    material: Spring,
    state: SurfaceState,
}

impl SharedElement {
    pub fn new(id: ObjectId, rect: MorphRect, exponent: f32) -> Self {
        Self {
            id,
            // Layout geometry is critically damped so text and edges do not
            // overshoot through each other during a shared-element morph.
            x: spring(rect.x, MotionPreset::Precision),
            y: spring(rect.y, MotionPreset::Precision),
            w: spring(rect.w, MotionPreset::Precision),
            h: spring(rect.h, MotionPreset::Precision),
            exponent: spring(exponent, MotionPreset::Precision),
            material: spring(0.0, MotionPreset::Focus),
            state: SurfaceState::Rest,
        }
    }

    /// Changes the target geometry, exponent and material blend without
    /// touching current position, size or velocity.
    pub fn retarget(&mut self, rect: MorphRect, exponent: f32, material: f32) {
        self.x.retarget(rect.x);
        self.y.retarget(rect.y);
        self.w.retarget(rect.w);
        self.h.retarget(rect.h);
        self.exponent.retarget(exponent);
        self.material.retarget(material.clamp(0.0, 1.0));
    }

    /// Steps every unsettled spring. Returns true while the element is still
    /// moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut active = false;
        for spring in [&mut self.x, &mut self.y, &mut self.w, &mut self.h] {
            if !spring.is_settled(0.02, 0.3) {
                spring.step(dt);
                active = true;
            }
        }
        for spring in [&mut self.exponent, &mut self.material] {
            if !spring.is_settled(0.0005, 0.005) {
                spring.step(dt);
                active = true;
            }
        }
        active
    }

    pub fn rect(&self) -> MorphRect {
        MorphRect::new(
            self.x.position,
            self.y.position,
            self.w.position,
            self.h.position,
        )
    }

    pub fn exponent(&self) -> f32 {
        self.exponent.position
    }

    /// 0 = collection look, 1 = detail look.
    pub fn material(&self) -> f32 {
        self.material.position
    }

    /// Current positional velocity, carried across retargets.
    pub fn velocity(&self) -> [f32; 2] {
        [self.x.velocity, self.y.velocity]
    }

    pub fn state(&self) -> SurfaceState {
        self.state
    }

    pub fn set_state(&mut self, state: SurfaceState) {
        self.state = state;
    }
}

/// A set of shared elements retargeted as one layout transition.
#[derive(Clone, Debug, Default)]
pub struct MorphLayout {
    pub elements: Vec<SharedElement>,
}

impl MorphLayout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, id: ObjectId, rect: MorphRect, exponent: f32) {
        self.elements.push(SharedElement::new(id, rect, exponent));
    }

    pub fn element(&self, id: ObjectId) -> Option<&SharedElement> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn element_mut(&mut self, id: ObjectId) -> Option<&mut SharedElement> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    /// Retargets one element. Returns false when the id is unknown.
    pub fn retarget(&mut self, id: ObjectId, rect: MorphRect, exponent: f32, material: f32) -> bool {
        match self.element_mut(id) {
            Some(element) => {
                element.retarget(rect, exponent, material);
                true
            }
            None => false,
        }
    }

    /// Land at the current destinations without simulating any frames.
    /// A later retarget starts from rest, with identity and state intact.
    pub fn finish(&mut self) {
        for element in &mut self.elements {
            for spring in [
                &mut element.x,
                &mut element.y,
                &mut element.w,
                &mut element.h,
                &mut element.exponent,
                &mut element.material,
            ] {
                spring.position = spring.target;
                spring.velocity = 0.;
            }
        }
    }

    /// Steps every element. Returns true while any element is still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut active = false;
        for element in &mut self.elements {
            active |= element.step(dt);
        }
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_lands_each_channel_and_does_not_disable_later_motion() {
        let mut layout = MorphLayout::new();
        let from = MorphRect::new(2., 3., 40., 60.);
        let to = MorphRect::new(150., 180., 120., 190.);
        layout.add(7, from, 6.);
        layout.add(8, to, 9.);
        layout.retarget(7, to, 9., 1.);
        layout.retarget(8, from, 6., 0.25);
        assert!(layout.step(1. / 60.));
        layout.finish();
        assert!(!layout.step(1. / 60.));
        for (id, rect, exponent, material) in [(7, to, 9., 1.), (8, from, 6., 0.25)] {
            let element = layout.element(id).unwrap();
            assert_eq!(element.rect(), rect);
            assert_eq!(element.velocity(), [0., 0.]);
            assert_eq!(element.exponent(), exponent);
            assert_eq!(element.material(), material);
        }
        layout.retarget(7, from, 6., 0.);
        assert!(layout.step(1. / 60.));
        assert!(layout.element(7).unwrap().rect().x < to.x);
    }

    fn element() -> SharedElement {
        SharedElement::new(7, MorphRect::new(0.0, 0.0, 100.0, 80.0), 2.6)
    }

    #[test]
    fn retarget_keeps_identity_and_position() {
        let mut e = element();
        e.retarget(MorphRect::new(200.0, 100.0, 300.0, 200.0), 4.4, 1.0);
        for _ in 0..12 {
            e.step(1.0 / 60.0);
        }
        let before = e.rect();
        let velocity = e.velocity();
        assert!(velocity[0] > 0.0);

        e.retarget(MorphRect::new(0.0, 0.0, 100.0, 80.0), 2.6, 0.0);
        assert_eq!(e.id, 7);
        assert_eq!(e.rect(), before);
        assert_eq!(e.velocity(), velocity);
    }

    #[test]
    fn geometry_and_material_reach_targets() {
        let mut e = element();
        let target = MorphRect::new(40.0, 30.0, 400.0, 260.0);
        e.retarget(target, 4.4, 1.0);
        for _ in 0..240 {
            e.step(1.0 / 60.0);
        }
        let rect = e.rect();
        assert!((rect.x - target.x).abs() < 0.1);
        assert!((rect.w - target.w).abs() < 0.1);
        assert!((e.exponent() - 4.4).abs() < 0.01);
        assert!((e.material() - 1.0).abs() < 1e-3);
        assert!(!e.step(1.0 / 60.0));
    }

    #[test]
    fn step_reports_activity_until_settled() {
        let mut e = element();
        e.retarget(MorphRect::new(200.0, 0.0, 100.0, 80.0), 2.6, 0.0);
        assert!(e.step(1.0 / 60.0));
        for _ in 0..240 {
            e.step(1.0 / 60.0);
        }
        assert!(!e.step(1.0 / 60.0));
    }

    #[test]
    fn layout_retargets_by_id_only() {
        let mut layout = MorphLayout::new();
        layout.add(1, MorphRect::new(0.0, 0.0, 10.0, 10.0), 2.0);
        layout.add(2, MorphRect::new(20.0, 0.0, 10.0, 10.0), 2.0);
        assert!(layout.retarget(2, MorphRect::new(50.0, 0.0, 20.0, 20.0), 3.0, 1.0));
        assert!(!layout.retarget(99, MorphRect::default(), 2.0, 0.0));
        assert!(layout.step(1.0 / 60.0));
        assert_eq!(layout.element(1).unwrap().id, 1);
        assert_eq!(layout.element(2).unwrap().id, 2);
    }

    #[test]
    fn interaction_state_survives_retarget() {
        let mut e = element();
        e.set_state(SurfaceState::Hover);
        e.retarget(MorphRect::new(200.0, 0.0, 300.0, 200.0), 4.6, 1.0);
        for _ in 0..30 {
            e.step(1.0 / 60.0);
        }
        assert_eq!(e.state(), SurfaceState::Hover);
        assert_eq!(e.id, 7);
    }

    #[test]
    fn velocity_is_carried_across_multiple_redirects() {
        let mut e = element();
        let a = MorphRect::new(300.0, 0.0, 100.0, 80.0);
        let b = MorphRect::new(0.0, 0.0, 100.0, 80.0);
        e.retarget(a, 2.6, 0.0);
        for _ in 0..6 {
            e.step(1.0 / 60.0);
        }
        let v1 = e.velocity();
        e.retarget(b, 2.6, 0.0);
        assert_eq!(e.velocity(), v1);
        for _ in 0..3 {
            e.step(1.0 / 60.0);
        }
        assert!(e.velocity()[0] < v1[0]);
    }
}
