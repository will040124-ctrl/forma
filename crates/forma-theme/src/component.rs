//! Component-level design tokens: state surfaces, text hierarchy and the
//! minimum contrast needed for dense controls.

use forma_motion::{MotionPreset, Spring};
use forma_typography::type_scale;

/// Glass palette. Colors use sRGB `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassTokens {
    pub plate_tint: u32,
    pub plate_rim: u32,
    pub plate_sub_tint: u32,
    pub saturate: f32,
    pub blur_level: f32,
}

/// Recessed wells, elevated caps and their boundaries. Colors use sRGB `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElevationTokens {
    pub well_bg: u32,
    pub well_hover: u32,
    pub cap_bg: u32,
    pub cap_hover: u32,
    pub cap_border: u32,
    pub hairline: u32,
    pub shadow: u32,
}

/// Colors for one component theme. Values are sRGB `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlPalette {
    pub canvas: u32,
    /// Card/panel surface, one step above `surface`.
    pub card: u32,
    pub card_hover: u32,
    pub surface: u32,
    pub surface_hover: u32,
    pub surface_pressed: u32,
    pub border: u32,
    pub text: u32,
    pub text_muted: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_pressed: u32,
    pub on_accent: u32,
    pub focus_ring: u32,
    pub error: u32,
}

impl ControlPalette {
    pub fn is_dark(self) -> bool {
        relative_luminance(self.text) >= relative_luminance(self.canvas)
    }

    pub fn glass(self) -> GlassTokens {
        let (plate_tint, plate_rim, plate_sub_tint) = if self.is_dark() {
            (0x161a22dc, 0x00000000, 0xffffff14)
        } else {
            (0xf4f6f8e2, 0x00000000, 0x1a1d220f)
        };
        GlassTokens {
            plate_tint,
            plate_rim,
            plate_sub_tint,
            saturate: 1.45,
            blur_level: 3.5,
        }
    }

    pub fn elevation(self) -> ElevationTokens {
        if self.is_dark() {
            ElevationTokens {
                well_bg: 0xffffff14,
                well_hover: 0xffffff21,
                cap_bg: 0x2b313cf0,
                cap_hover: 0x363d49ff,
                cap_border: 0xffffff0e,
                hairline: 0xffffff0c,
                shadow: 0x0000005c,
            }
        } else {
            ElevationTokens {
                well_bg: 0x1a1d2211,
                well_hover: 0x1a1d221c,
                cap_bg: 0xffffffff,
                cap_hover: 0xf7f9fcff,
                cap_border: 0x1a1d2214,
                hairline: 0x1a1d2214,
                shadow: 0x0a0c0f24,
            }
        }
    }

    /// Secondary text on a translucent plate, including at the brightest and darkest backdrop extremes.
    pub fn glass_text_muted(self) -> u32 {
        if self.is_dark() { 0xe5e9f2 } else { 0x353d47 }
    }

    pub const DARK: Self = Self {
        canvas: 0x0b0d10,
        card: 0x1d222a,
        card_hover: 0x262c35,
        surface: 0x15181d,
        surface_hover: 0x1c2129,
        surface_pressed: 0x252a32,
        border: 0x252a32,
        text: 0xf4f2ec,
        // Raised from 0x6b717a (3.87:1) so 9.5 px metadata passes 4.5:1.
        text_muted: 0x8a919b,
        accent: 0xf4f2ec,
        accent_hover: 0xe8e4da,
        accent_pressed: 0xd8d3c8,
        on_accent: 0x0b0d10,
        focus_ring: 0xc9ced6,
        error: 0xffb4ab,
    };

    pub const LIGHT: Self = Self {
        canvas: 0xf2f0ea,
        card: 0xffffff,
        card_hover: 0xf4f1e9,
        surface: 0xfaf8f2,
        surface_hover: 0xefebe2,
        surface_pressed: 0xe4dfd5,
        border: 0xd7d1c6,
        text: 0x1a1d22,
        text_muted: 0x5d646e,
        accent: 0x1a1d22,
        accent_hover: 0x30343a,
        accent_pressed: 0x3d424a,
        on_accent: 0xf7f5ef,
        focus_ring: 0x2a2f37,
        error: 0xb3261e,
    };
}

/// Shared geometry and type metrics for control surfaces. Values are logical
/// pixels; exponents feed the same superellipse used by Aether surfaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlMetrics {
    pub card_radius: f32,
    pub control_radius: f32,
    pub card_gap: f32,
    pub card_padding: f32,
    pub title_size: f32,
    pub body_size: f32,
    pub meta_size: f32,
}

impl ControlMetrics {
    pub const DEFAULT: Self = Self {
        card_radius: 12.0,
        control_radius: 7.0,
        // 4 px spacing scale: 4 × 4. Literals keep the const constructor.
        card_gap: 16.0,
        card_padding: 16.0,
        // Modular type scale: body = 15, small = 13, caption = 11.
        title_size: type_scale::BODY,
        body_size: type_scale::BODY_SMALL,
        meta_size: type_scale::CAPTION,
    };
}

/// Motion presets shared by component states and overlays. `reduce_motion`
/// asks callers to snap to the target instead of animating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlMotion {
    pub state: MotionPreset,
    pub overlay: MotionPreset,
    pub overlay_offset: f32,
    pub reduce_motion: bool,
}

impl ControlMotion {
    pub const DEFAULT: Self = Self {
        state: MotionPreset::Focus,
        overlay: MotionPreset::Natural,
        overlay_offset: 8.0,
        reduce_motion: false,
    };

    pub const REDUCED: Self = Self {
        state: MotionPreset::Focus,
        overlay: MotionPreset::Natural,
        overlay_offset: 0.0,
        reduce_motion: true,
    };

    pub fn state_spring(&self, position: f32) -> Spring {
        self.state.spring_from(position)
    }

    pub fn overlay_spring(&self, position: f32) -> Spring {
        self.overlay.spring_from(position)
    }
}

/// WCAG relative luminance of an sRGB color.
pub fn relative_luminance(color: u32) -> f32 {
    fn channel(value: u32) -> f32 {
        let c = value as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    let r = channel((color >> 16) & 0xff);
    let g = channel((color >> 8) & 0xff);
    let b = channel(color & 0xff);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio between two sRGB colors.
pub fn contrast_ratio(a: u32, b: u32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_anchors_stay_readable_over_backdrop_extremes() {
        for (palette, min_alpha) in [(ControlPalette::LIGHT, 0.70), (ControlPalette::DARK, 0.66)] {
            let glass = palette.glass();
            let elevation = palette.elevation();
            let alpha = (glass.plate_tint & 255) as f32 / 255.0;
            assert!(alpha >= min_alpha);
            assert!((1.35..=1.55).contains(&glass.saturate));
            assert!((0.0..=5.0).contains(&glass.blur_level));
            assert!((elevation.well_bg & 255) < (elevation.well_hover & 255));
            for backdrop in [0, 255] {
                let plate = [24, 16, 8].into_iter().fold(0, |color, shift| {
                    let tint = ((glass.plate_tint >> shift) & 255) as f32;
                    (color << 8) | (alpha * tint + (1.0 - alpha) * backdrop as f32).round() as u32
                });
                assert!(contrast_ratio(palette.text, plate) >= 4.5);
                assert!(contrast_ratio(palette.glass_text_muted(), plate) >= 4.5);
            }
        }
    }

    #[test]
    fn body_text_passes_aaa_on_surfaces() {
        for palette in [ControlPalette::DARK, ControlPalette::LIGHT] {
            for surface in [
                palette.surface,
                palette.surface_hover,
                palette.surface_pressed,
            ] {
                assert!(contrast_ratio(palette.text, surface) >= 7.0);
            }
        }
    }

    #[test]
    fn muted_text_passes_aa_for_small_text() {
        for palette in [ControlPalette::DARK, ControlPalette::LIGHT] {
            assert!(contrast_ratio(palette.text_muted, palette.surface) >= 4.5);
            assert!(contrast_ratio(palette.text_muted, palette.canvas) >= 4.5);
            assert!(contrast_ratio(palette.text_muted, palette.card) >= 4.5);
            assert!(contrast_ratio(palette.text, palette.card) >= 7.0);
        }
    }

    #[test]
    fn accent_labels_are_readable() {
        for palette in [ControlPalette::DARK, ControlPalette::LIGHT] {
            assert!(contrast_ratio(palette.on_accent, palette.accent) >= 4.5);
            assert!(contrast_ratio(palette.on_accent, palette.accent_hover) >= 4.5);
            assert!(contrast_ratio(palette.on_accent, palette.accent_pressed) >= 4.5);
        }
    }

    #[test]
    fn corner_radii_stay_in_a_component_range() {
        let m = ControlMetrics::DEFAULT;
        assert!(m.card_radius >= 8.0 && m.card_radius <= 24.0);
        assert!(m.control_radius >= 4.0 && m.control_radius <= m.card_radius);
        assert!(m.card_gap > 0.0 && m.card_padding > 0.0);
    }

    #[test]
    fn type_scale_is_readable() {
        let m = ControlMetrics::DEFAULT;
        assert!(m.meta_size >= 11.0);
        assert!(m.body_size >= m.meta_size);
        assert!(m.title_size >= m.body_size);
    }

    #[test]
    fn motion_presets_stay_in_a_calm_range() {
        for motion in [ControlMotion::DEFAULT, ControlMotion::REDUCED] {
            for preset in [motion.state, motion.overlay] {
                let (k, c, m) = preset.spring();
                let ratio = c / (2.0 * (k * m).sqrt());
                assert!(ratio >= 0.5 && ratio <= 1.2);
            }
        }
    }

    #[test]
    fn reduced_motion_disables_overlay_offset() {
        assert_eq!(ControlMotion::DEFAULT.overlay_offset, 8.0);
        assert_eq!(ControlMotion::REDUCED.overlay_offset, 0.0);
        assert!(ControlMotion::REDUCED.reduce_motion);
        assert!(!ControlMotion::DEFAULT.reduce_motion);
    }

    #[test]
    fn error_color_is_visible_on_surfaces() {
        for palette in [ControlPalette::DARK, ControlPalette::LIGHT] {
            assert!(contrast_ratio(palette.error, palette.surface) >= 3.0);
            assert!(contrast_ratio(palette.error, palette.card) >= 3.0);
        }
    }

    #[test]
    fn focus_ring_is_visible_on_surfaces() {
        for palette in [ControlPalette::DARK, ControlPalette::LIGHT] {
            assert!(contrast_ratio(palette.focus_ring, palette.surface) >= 3.0);
        }
    }
}
