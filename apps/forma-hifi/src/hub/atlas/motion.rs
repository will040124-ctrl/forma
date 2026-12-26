//! Motion follows the player's own clock and rests when all surfaces settle.
use super::*;

pub(super) struct Motion {
    pub page: MotionValue,
    pub drawer: MotionValue,
    pub ink: MotionValue,
    zones: [MotionValue; 8],
    // Only the last few pins under the pointer can be in flight at once.
    pins: Vec<(usize, MotionValue)>,
}

fn spring() -> MotionValue {
    crate::hub::navigation::transition(0.)
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            page: spring(),
            drawer: spring(),
            ink: spring(),
            zones: [spring(); 8],
            pins: Vec::new(),
        }
    }
}

fn tick(m: &mut MotionValue, target: bool, dt: f32, reduced: bool) -> bool {
    m.set_reduced(reduced);
    m.retarget(if target { 1. } else { 0. });
    m.step(dt)
}
impl Motion {
    pub fn hover(&self) -> [f32; 8] {
        self.zones.map(|m| m.value())
    }
    pub fn lift(&self, song: usize) -> f32 {
        self.pins
            .iter()
            .find(|p| p.0 == song)
            .map_or(0., |p| p.1.value())
    }
}

impl Atlas {
    pub(in crate::hub) fn reveal(&self) -> f32 {
        self.motion.page.value()
    }
    pub(in crate::hub) fn tick(&mut self, dt: f32, reduced: bool) -> bool {
        if !self.open && self.motion.page.value() == 0. {
            return false;
        }
        let hovered = self
            .spotlight()
            .or(self.pack.map(|p| p.0))
            .filter(|_| self.open && self.drag.is_none());
        let region = if self.open && self.drag.is_none() {
            self.over.or_else(|| {
                self.sheet
                    .as_ref()?
                    .world
                    .locate(hovered?)
                    .map(|pair| pair.0)
            })
        } else {
            None
        };
        let mut active = self.layers.tick(
            self.cloud.is_some(),
            self.sheet.is_some(),
            dt,
            reduced || !self.open,
        );
        if self.layers.blend_complete() || reduced || !self.open {
            self.finish_blend();
        }
        if !self.changing_layer()
            && let Some(old) = self.layers.other.as_mut()
        {
            old.finish_blend();
            self.retired.append(&mut old.retired);
        }
        let m = &mut self.motion;
        active |= tick(&mut m.page, self.open, dt * 1.26, reduced);
        active |= tick(&mut m.drawer, self.catalog && self.open, dt * 1.20, reduced);
        active |= tick(
            &mut m.ink,
            self.open
                && (self.sheet.is_some() || self.layers.waiting || self.layers.outgoing.is_some()),
            dt * 1.07,
            reduced,
        );
        for (k, z) in m.zones.iter_mut().enumerate() {
            active |= tick(z, Some(k) == region, dt * 1.48, reduced);
        }
        if let Some(i) = hovered
            && !m.pins.iter().any(|p| p.0 == i)
        {
            m.pins.push((i, spring()));
        }
        m.pins.retain_mut(|(i, s)| {
            let hot = Some(*i) == hovered;
            active |= tick(s, hot, dt * 1.82, reduced);
            hot || s.value() > 0.
        });
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drawer_can_reverse_in_flight_and_idle_rests() {
        let mut a = Atlas {
            open: true,
            catalog: true,
            hover: Some(3),
            over: Some(1),
            ..Default::default()
        };
        for _ in 0..5 {
            assert!(a.tick(1. / 60., false));
        }
        let halfway = a.motion.drawer.value();
        let speed = a.motion.drawer.velocity();
        assert!(halfway > 0. && halfway < 1.);
        a.catalog = false;
        a.hover = Some(7);
        a.over = None;
        a.tick(1. / 60., false);
        assert!(a.motion.drawer.velocity() < speed);
        assert!(a.motion.lift(3) > 0. && a.motion.lift(7) > 0.);
        for _ in 0..4 {
            a.tick(1. / 60., false);
        }
        assert!(a.motion.drawer.velocity() < 0.);
        assert!(a.motion.drawer.value() < halfway);
        for _ in 0..80 {
            a.tick(1. / 60., false);
        }
        assert!(!a.tick(1. / 60., false));
        assert_eq!(a.motion.pins.len(), 1);
        assert_eq!(a.motion.drawer.value(), 0.);
        assert_eq!(a.motion.hover(), [0.; 8]);
        a.catalog = true;
        assert!(!a.tick(1. / 60., true));
        assert_eq!(a.motion.drawer.value(), 1.);
    }
}
