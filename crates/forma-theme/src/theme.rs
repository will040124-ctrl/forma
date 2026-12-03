//! Neutral dark theme built from design tokens. Pure data, GPUI-free.

use forma_core::color::{LinearRgba, oklab_mix};
use crate::surface::SurfaceState;
use crate::tokens::{SurfaceClass, neutral};

/// A minimal, deliberate theme. No gradients, no accent color by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub background: u32,
    pub surface_content: u32,
    pub surface_floating: u32,
    pub surface_focus: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_tertiary: u32,
    pub hairline: u32,
}

impl Theme {
    pub const DARK: Theme = Theme {
        background: neutral::INK,
        surface_content: neutral::GRAPHITE,
        surface_floating: 0x1c2129,
        surface_focus: neutral::SLATE,
        text_primary: neutral::FOG,
        text_secondary: neutral::SILVER,
        text_tertiary: 0x5d636c,
        hairline: 0x2a2f37,
    };

    pub fn surface_fill(&self, class: SurfaceClass) -> u32 {
        match class {
            SurfaceClass::Content => self.surface_content,
            SurfaceClass::Floating => self.surface_floating,
            SurfaceClass::Focus => self.surface_focus,
        }
    }

    /// Fill for an interaction state: the class base moved toward warm white in
    /// Oklab by the state's emphasis. No borders or glow are added.
    pub fn surface_fill_state(&self, class: SurfaceClass, state: SurfaceState) -> u32 {
        let base = self.surface_fill(class);
        let emphasis = state.emphasis();
        if emphasis <= 0.0 {
            return base;
        }
        let mixed = oklab_mix(
            LinearRgba::from_srgb_hex(base, 1.0),
            LinearRgba::from_srgb_hex(neutral::WARM_WHITE, 1.0),
            emphasis,
        );
        let [r, g, b, _] = mixed.to_srgb8();
        ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_are_distinct() {
        let t = Theme::DARK;
        assert_ne!(
            t.surface_fill(SurfaceClass::Content),
            t.surface_fill(SurfaceClass::Floating)
        );
        assert_ne!(
            t.surface_fill(SurfaceClass::Floating),
            t.surface_fill(SurfaceClass::Focus)
        );
    }

    fn luma(hex: u32) -> f32 {
        let c = LinearRgba::from_srgb_hex(hex, 1.0);
        c.luminance()
    }

    #[test]
    fn interaction_states_lighten_monotonically() {
        let t = Theme::DARK;
        for class in [
            SurfaceClass::Content,
            SurfaceClass::Floating,
            SurfaceClass::Focus,
        ] {
            let rest = luma(t.surface_fill_state(class, SurfaceState::Rest));
            let pressed = luma(t.surface_fill_state(class, SurfaceState::Pressed));
            let hover = luma(t.surface_fill_state(class, SurfaceState::Hover));
            let focused = luma(t.surface_fill_state(class, SurfaceState::Focused));
            assert!(rest < pressed, "{class:?}: rest {rest} pressed {pressed}");
            assert!(pressed < hover, "{class:?}: pressed {pressed} hover {hover}");
            assert!(hover < focused, "{class:?}: hover {hover} focused {focused}");
        }
    }
}
