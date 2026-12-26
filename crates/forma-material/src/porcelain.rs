//! Mechanical surfaces belonging to the CeramicMatte family. Positions and
//! depth are dimensionless so one profile works at any display scale.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PorcelainShape {
    Segment { first: bool, last: bool },
    Command,
    Floating,
    Fader,
    Switch { position: f32 },
}

#[derive(Debug, Clone, Copy)]
pub struct Porcelain {
    pub shape: PorcelainShape,
    /// Zero at full lift, one at the mechanical stop.
    pub depth: f32,
    pub hover: f32,
    pub opacity: f32,
}

impl Porcelain {
    /// The bank crosses the plane of the deck at 0.80 of the measured stroke.
    /// A latched key sits below it, leaving the last part for another press.
    pub const LATCH: f32 = 0.90;

    /// Travel follows either a held key or a retained selection. Only a
    /// finger can supply the last tenth, beyond the detent.
    pub fn choice_depth(travel: f32, pressure: f32) -> f32 {
        Self::LATCH * travel.clamp(0., 1.) + (1. - Self::LATCH) * pressure.clamp(0., 1.)
    }

    pub fn new(shape: PorcelainShape, depth: f32, hover: f32, opacity: f32) -> Self {
        let unit = |x: f32| if x.is_finite() { x.clamp(0., 1.) } else { 0. };
        let shape = match shape {
            PorcelainShape::Switch { position } => PorcelainShape::Switch {
                position: unit(position),
            },
            _ => shape,
        };
        Self {
            shape,
            depth: unit(depth),
            hover: unit(hover),
            opacity: unit(opacity),
        }
    }

    /// Padding in multiples of the opening height. Adjacent keys share
    /// an occlusion seam and must never draw over one another.
    pub fn padding(self) -> [f32; 4] {
        match self.shape {
            PorcelainShape::Segment { first, last } => [
                if first { 0.2 } else { 0. },
                0.2,
                if last { 0.2 } else { 0. },
                0.2,
            ],
            PorcelainShape::Switch { .. } => [0.1875; 4],
            _ => [0.2; 4],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbouring_keys_share_a_seam_with_no_shadow_overlap() {
        let key = |first, last| {
            Porcelain::new(PorcelainShape::Segment { first, last }, 0., 0., 1.).padding()
        };
        assert_eq!(key(true, false), [0.2, 0.2, 0., 0.2]);
        assert_eq!(key(false, false), [0., 0.2, 0., 0.2]);
        assert_eq!(key(false, true), [0., 0.2, 0.2, 0.2]);
    }

    #[test]
    fn overshoot_and_invalid_values_cannot_read_an_unrelated_profile() {
        let value = Porcelain::new(
            PorcelainShape::Switch { position: 1.05 },
            -1.,
            f32::NAN,
            1.3,
        );
        assert_eq!(value.shape, PorcelainShape::Switch { position: 1. });
        assert_eq!((value.depth, value.hover, value.opacity), (0., 0., 1.));
    }
}
