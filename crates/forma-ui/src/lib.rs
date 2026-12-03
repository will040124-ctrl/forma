//! Forma UI umbrella crate.
//!
//! The framework is split by responsibility: geometry, typography, motion,
//! theme, layout, spatial interaction, material optics, interaction state,
//! GPUI integration and components. This crate re-exports all public layers so
//! apps can depend on one coordinate without hiding where each piece lives.

pub use forma_components::*;
pub use forma_core::*;
pub use forma_geometry::*;
pub use forma_gpui::*;
pub use forma_interaction::*;
pub use forma_layout::*;
pub use forma_material::*;
pub use forma_motion::*;
pub use forma_spatial::*;
pub use forma_theme::*;
pub use forma_typography::*;
