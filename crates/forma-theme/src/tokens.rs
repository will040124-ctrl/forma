//! Design tokens: neutral palette, spacing, type scale, geometry defaults.
//! Values are data, not GPUI types, so Studio and apps share one source.

/// Neutral palette anchors. Hex values are sRGB.
pub mod neutral {
    pub const INK: u32 = 0x0a0c0f;
    pub const GRAPHITE: u32 = 0x15181d;
    pub const SLATE: u32 = 0x252a32;
    pub const SILVER: u32 = 0x8c939e;
    pub const FOG: u32 = 0xc9ced6;
    pub const WARM_WHITE: u32 = 0xf4f2ec;
}

/// 4 px base spacing scale.
pub fn space(steps: u8) -> f32 {
    4.0 * steps as f32
}

pub use forma_typography::type_scale;

/// Default superellipse exponents per surface family.
pub mod geometry {
    pub const PILL: f32 = 2.0;
    pub const SURFACE: f32 = 3.5;
    pub const PANEL: f32 = 4.0;
    pub const TILE: f32 = 5.0;
}

/// Corner radii in logical pixels for compact chrome. Cards, viewports and
/// overlays keep using `ControlMetrics::card_radius`; these are for the small
/// surfaces inside them (chips, icon boxes, inline media).
pub mod radius {
    pub const SMALL: f32 = 4.0;
    pub const MEDIUM: f32 = 6.0;
    pub const LARGE: f32 = 8.0;
}

/// Concentric corner radii for the glass and tactile surface families.
pub struct RadiusScale;

impl RadiusScale {
    pub const CHIP: f32 = 8.0;
    pub const CONTROL: f32 = 10.0;
    pub const TILE: f32 = 14.0;
    pub const SHEET: f32 = 28.0;
    pub const DOCK: f32 = Self::SHEET;
    pub const PILL: f32 = 999.0;
}

/// Icon box sizes in logical pixels. The glyph is drawn inside this box, so a
/// control's hit area stays independent of the icon's optical weight.
pub mod icon_size {
    pub const SMALL: f32 = 14.0;
    pub const MEDIUM: f32 = 16.0;
    pub const LARGE: f32 = 18.0;
}

/// Surface classes define how much material presence a region may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceClass {
    /// Ordinary content: clean, opaque enough for reading.
    Content,
    /// Floating panel, toolbar, menu.
    Floating,
    /// Focused spatial object.
    Focus,
}

impl SurfaceClass {
    /// Whether an Aether material may be applied.
    pub fn allows_material(self) -> bool {
        !matches!(self, SurfaceClass::Content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_is_linear() {
        assert_eq!(space(0), 0.0);
        assert_eq!(space(4), 16.0);
    }

    #[test]
    fn radius_and_icon_ladders_are_ordered() {
        assert!(radius::SMALL < radius::MEDIUM && radius::MEDIUM < radius::LARGE);
        assert!(icon_size::SMALL < icon_size::MEDIUM && icon_size::MEDIUM < icon_size::LARGE);
    }

    #[test]
    fn radii_sit_below_card_radius() {
        assert!(radius::LARGE < crate::ControlMetrics::DEFAULT.card_radius);
    }

    #[test]
    fn content_stays_opaque() {
        assert!(!SurfaceClass::Content.allows_material());
        assert!(SurfaceClass::Floating.allows_material());
    }
}
