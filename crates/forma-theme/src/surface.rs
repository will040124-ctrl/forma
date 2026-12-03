//! Basic surface specification: class, geometry, padding.
//! Surface geometry is the same superellipse used by the Aether renderer.

use forma_geometry::superellipse_points;
use crate::tokens::{SurfaceClass, geometry, space};

/// Interaction state of a surface. Lift is the design-space offset animated by
/// a spring; emphasis is how far the fill moves toward the warm highlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceState {
    Rest,
    Hover,
    Pressed,
    Focused,
}

impl SurfaceState {
    pub fn lift(self) -> f32 {
        match self {
            SurfaceState::Rest => 0.0,
            SurfaceState::Hover => 2.0,
            SurfaceState::Pressed => 1.0,
            SurfaceState::Focused => 3.0,
        }
    }

    pub fn emphasis(self) -> f32 {
        match self {
            SurfaceState::Rest => 0.0,
            SurfaceState::Hover => 0.10,
            SurfaceState::Pressed => 0.04,
            SurfaceState::Focused => 0.18,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSpec {
    pub class: SurfaceClass,
    pub width: f32,
    pub height: f32,
    pub exponent: f32,
}

impl SurfaceSpec {
    pub fn new(class: SurfaceClass, width: f32, height: f32) -> Self {
        let exponent = match class {
            SurfaceClass::Content => geometry::SURFACE,
            SurfaceClass::Floating => geometry::PANEL,
            SurfaceClass::Focus => geometry::TILE,
        };
        Self {
            class,
            width: width.max(1.0),
            height: height.max(1.0),
            exponent,
        }
    }

    /// Minimum distance from the outline to content, so content never
    /// touches the optical edge.
    pub fn padding(self) -> f32 {
        match self.class {
            SurfaceClass::Content => space(5),
            SurfaceClass::Floating => space(4),
            SurfaceClass::Focus => space(3),
        }
    }

    pub fn content_size(self) -> (f32, f32) {
        let p = self.padding() * 2.0;
        ((self.width - p).max(1.0), (self.height - p).max(1.0))
    }

    /// Closed outline centered in local coordinates `[0, width] × [0, height]`.
    pub fn outline(self, segments: usize) -> Vec<(f32, f32)> {
        superellipse_points(
            (self.width * 0.5, self.height * 0.5),
            (self.width * 0.5, self.height * 0.5),
            self.exponent,
            segments,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_stays_inside_bounds() {
        let s = SurfaceSpec::new(SurfaceClass::Floating, 320.0, 180.0);
        for (x, y) in s.outline(128) {
            assert!(x >= -0.01 && x <= s.width + 0.01, "x={x}");
            assert!(y >= -0.01 && y <= s.height + 0.01, "y={y}");
        }
    }

    #[test]
    fn content_keeps_padding() {
        let s = SurfaceSpec::new(SurfaceClass::Content, 300.0, 200.0);
        let (w, h) = s.content_size();
        assert!((w - (300.0 - 2.0 * s.padding())).abs() < 0.01);
        assert!((h - (200.0 - 2.0 * s.padding())).abs() < 0.01);
    }

    #[test]
    fn classes_have_distinct_geometry() {
        let a = SurfaceSpec::new(SurfaceClass::Content, 100.0, 100.0);
        let b = SurfaceSpec::new(SurfaceClass::Focus, 100.0, 100.0);
        assert!(a.exponent < b.exponent);
        assert!(SurfaceClass::Floating.allows_material());
    }

    #[test]
    fn states_raise_emphasis_and_lift() {
        assert!(SurfaceState::Rest.emphasis() < SurfaceState::Pressed.emphasis());
        assert!(SurfaceState::Pressed.emphasis() < SurfaceState::Hover.emphasis());
        assert!(SurfaceState::Hover.emphasis() < SurfaceState::Focused.emphasis());
        assert!(SurfaceState::Focused.lift() > SurfaceState::Hover.lift());
        assert!(SurfaceState::Hover.lift() > SurfaceState::Pressed.lift());
    }
}
