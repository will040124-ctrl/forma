//! Cohesive optical states for interactive materials.
//!
//! States are derived from one base spec with bounded, directional changes:
//! hover tightens diffusion and increases refraction, press deepens the path,
//! focus brightens the inner field. They are design starting points, not
//! physical measurements.

use crate::material::MaterialSpec;
use crate::optics::{AetherParams, AetherPreset, AetherQuality};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractionSpecs {
    pub idle: MaterialSpec,
    pub hover: MaterialSpec,
    pub press: MaterialSpec,
    pub focus: MaterialSpec,
}

fn shift(
    base: &AetherParams,
    refraction: f32,
    diffusion: f32,
    absorption: f32,
    optical_depth: f32,
    scattering: f32,
    transmission: f32,
) -> AetherParams {
    let mut params = *base;
    params.refraction = (params.refraction + refraction).clamp(0.0, 0.6);
    params.diffusion = (params.diffusion + diffusion).clamp(0.0, 1.0);
    params.absorption = (params.absorption + absorption).clamp(0.0, 1.0);
    params.optical_depth = (params.optical_depth + optical_depth).clamp(0.0, 1.0);
    params.light_scattering = (params.light_scattering + scattering).clamp(0.0, 1.0);
    params.transmission = (params.transmission + transmission).clamp(0.05, 1.0);
    params.clamped()
}

impl InteractionSpecs {
    pub fn from_base(idle: MaterialSpec) -> Self {
        let base = idle.params;
        Self {
            idle,
            hover: MaterialSpec::new(
                shift(&base, 0.005, -0.004, -0.005, 0.04, 0.02, 0.0),
                idle.quality,
            ),
            press: MaterialSpec::new(
                shift(&base, 0.01, -0.008, 0.02, 0.07, 0.0, -0.03),
                idle.quality,
            ),
            focus: MaterialSpec::new(
                shift(&base, 0.005, 0.008, 0.01, 0.05, 0.02, 0.0),
                idle.quality,
            ),
        }
    }

    pub fn from_preset(preset: AetherPreset, quality: AetherQuality) -> Self {
        Self::from_base(MaterialSpec::preset(preset, quality))
    }

    pub fn with_quality(self, quality: AetherQuality) -> Self {
        Self {
            idle: MaterialSpec::new(self.idle.params, quality),
            hover: MaterialSpec::new(self.hover.params, quality),
            press: MaterialSpec::new(self.press.params, quality),
            focus: MaterialSpec::new(self.focus.params, quality),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_ordered_and_bounded() {
        let specs = InteractionSpecs::from_preset(AetherPreset::Nebula, AetherQuality::Standard);
        assert!(specs.idle.params.refraction <= specs.hover.params.refraction);
        assert!(specs.hover.params.refraction <= specs.press.params.refraction);
        assert!(specs.idle.params.diffusion >= specs.hover.params.diffusion);
        assert!(specs.idle.params.optical_depth <= specs.focus.params.optical_depth);
        for spec in [specs.idle, specs.hover, specs.press, specs.focus] {
            for value in [
                spec.params.transmission,
                spec.params.refraction,
                spec.params.diffusion,
                spec.params.absorption,
                spec.params.optical_depth,
                spec.params.light_scattering,
            ] {
                assert!((0.0..=1.0).contains(&value));
            }
            assert!(spec.params.tint.iter().all(|c| (0.0..=1.0).contains(c)));
        }
        assert_ne!(specs.idle, specs.hover);
    }

    #[test]
    fn quality_replaces_without_changing_optics() {
        let specs = InteractionSpecs::from_preset(AetherPreset::Clear, AetherQuality::Lite)
            .with_quality(AetherQuality::Ultra);
        assert_eq!(specs.idle.quality, AetherQuality::Ultra);
        assert_eq!(specs.press.quality, AetherQuality::Ultra);
        assert_eq!(
            specs
                .idle
                .params,
            InteractionSpecs::from_preset(AetherPreset::Clear, AetherQuality::Lite)
                .idle
                .params
        );
    }
}