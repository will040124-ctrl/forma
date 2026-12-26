//! A recess cut into an existing finish. Only the light lost or reflected
//! at the cut is composited, so the parent remains the sole backdrop owner.
use crate::SurfaceMaterial;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceInset {
    pub floor: u32,
    pub coverage: f32,
    pub shade: u32,
    pub occlusion: f32,
    pub reflection: f32,
    /// Penumbra width in logical pixels, independent of panel dimensions.
    pub softness: f32,
    /// A transparent control can rise slightly before it enters the seat.
    pub lift: f32,
    /// Amount of clear polished edge, zero for a matte seat.
    pub polish: f32,
}

fn unit(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0., 1.) } else { 0. }
}

impl SurfaceInset {
    /// A continuous guide cut into a transparent substrate. Keep the middle
    /// transmissive and make the seat legible through its two facing walls.
    pub fn selector_channel(light: bool) -> Self {
        Self {
            floor: if light { 0x68615c } else { 0x040508 },
            coverage: if light { 0.16 } else { 0.28 },
            shade: if light { 0x372d28 } else { 0x000104 },
            occlusion: if light { 0.34 } else { 0.63 },
            reflection: if light { 0.92 } else { 0.25 },
            softness: 2.6,
            lift: 0.,
            polish: 0.52,
        }
    }

    /// A flat label settles into the surface. At rest an unselected label
    /// has no visible geometry, and hover alone cannot simulate a selection.
    pub fn choice(light: bool, depth: f32, hover: f32) -> Self {
        let d = unit(depth);
        let h = unit(hover);
        // A pointer casts a soft patch on ivory and catches a reflection
        // on graphite. Lose the bright patch as the well sinks.
        let hovered = h * (1. - d);
        let shadow = if light { 0.146 } else { 0.32 } * d;
        let wash = if light { 0.055 } else { 0.062 } * hovered;
        let grey = ((10. * shadow + 240. * wash) / (shadow + wash).max(1e-4)) as u32;
        Self {
            floor: if light { 0x736965 } else { grey * 0x010101 },
            coverage: shadow + wash,
            shade: if light { 0x3d3430 } else { 0x030305 },
            occlusion: if light { 0.235 } else { 0.56 } * d,
            reflection: if light { 0.84 } else { 0.28 } * d,
            softness: 1.25 + 2.1 * d,
            lift: h * (1. - 1.85 * d).max(0.).powi(2),
            polish: 0.78,
        }
    }

    /// A long row transmits the surrounding sheet. Keep its semantic ink
    /// (including destructive actions), with a shallow cut under the pointer.
    pub fn row(ink: u32, depth: f32, hover: f32) -> Self {
        let d = unit(depth);
        let h = unit(hover) * (1. - d);
        Self {
            floor: ink,
            coverage: 0.078 * d + 0.052 * h,
            shade: 0x100f15,
            occlusion: 0.175 * d,
            reflection: 0.26 * d,
            softness: 1.4 + 2.2 * d,
            lift: 0.50 * h,
            polish: 0.76,
        }
    }

    /// Preserve the actual colour and finish at the centre of a swatch.
    pub fn sample(light: bool, depth: f32, hover: f32) -> Self {
        let d = unit(depth);
        let h = unit(hover) * (1. - d);
        Self {
            coverage: 0.,
            occlusion: if light { 0.31 } else { 0.65 } * d + 0.042 * h,
            reflection: if light { 0.94 } else { 0.41 } * d + 0.13 * h,
            softness: 1.75 + 2.1 * d,
            lift: 0.,
            ..Self::choice(light, d, 0.)
        }
    }

    /// A broad shallow seat for an instrument or device list. Its floor
    /// inherits most of the light transmitted by the surrounding shell.
    pub fn instrument(light: bool, material: SurfaceMaterial) -> Self {
        let ceramic = material == SurfaceMaterial::CeramicMatte;
        Self {
            floor: match (light, ceramic) {
                (true, true) => 0xb1a397,
                (true, false) => 0x9796a1,
                (false, true) => 0x0c0a09,
                (false, false) => 0x090d16,
            },
            coverage: if light { 0.095 } else { 0.20 },
            occlusion: if light { 0.105 } else { 0.36 },
            reflection: if light { 0.68 } else { 0.13 },
            softness: 5.25,
            polish: if ceramic { 0.12 } else { 0.74 },
            ..Self::choice(light, 0., 0.)
        }
    }

    pub fn visible(self) -> bool {
        self.coverage.max(self.occlusion).max(self.reflection).max(self.lift) > 0.001
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_selector_channel_only_attenuates_the_existing_backdrop() {
        for light in [true, false] {
            let cut = SurfaceInset::selector_channel(light);
            assert!(cut.visible() && cut.coverage < 0.3);
            assert!(cut.occlusion > 0. && cut.reflection > 0.);
            assert_eq!(cut.lift, 0.);
        }
    }
    #[test]
    fn a_long_row_is_clear_at_rest_and_does_not_float_after_selection() {
        assert!(!SurfaceInset::row(0x123456, 0., 0.).visible());
        let hovering = SurfaceInset::row(0x123456, 0., 1.);
        let pressed = SurfaceInset::row(0x123456, 1., 1.);
        assert!(hovering.lift > 0. && hovering.occlusion == 0.);
        assert!(pressed.lift == 0. && pressed.occlusion > 0.);
        assert_eq!(pressed.floor, 0x123456);
        assert!(pressed.coverage < 0.10);
    }
    #[test]
    fn a_hover_has_no_cavity_and_an_inset_never_hides_the_sample() {
        for light in [true, false] {
            assert!(!SurfaceInset::choice(light, 0., 0.).visible());
            assert_eq!(SurfaceInset::choice(light, 0., 1.).occlusion, 0.);
            for hover in [0., 0.25, 1., f32::NAN] {
                let a = SurfaceInset::choice(light, 0.44, hover);
                let b = SurfaceInset::choice(light, 0.9, hover);
                assert!(b.occlusion > a.occlusion && b.reflection > a.reflection);
                assert_eq!(SurfaceInset::sample(light, 1., hover).coverage, 0.);
                assert!(
                    SurfaceInset::instrument(light, SurfaceMaterial::DichroicOpal).coverage < 0.25
                );
            }
        }
    }
}
