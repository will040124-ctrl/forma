//! Geometry primitives. Pure math, no rendering dependencies.

pub mod transform;

pub use transform::Transform2D;

use std::f32::consts::TAU;

/// Approximate superellipse exponent for a rounded-rectangle corner radius.
///
/// This is a visual fit, not an exact rounded rectangle: larger radius ratios
/// move the exponent toward an ellipse, smaller ones toward a rectangle.
pub fn exponent_for_corner_radius(width: f32, height: f32, radius: f32) -> f32 {
    let min = width.min(height).max(1.0);
    let r = radius.clamp(0.0, min * 0.5);
    let squareness = 1.0 - 2.0 * r / min;
    (2.0 + 10.0 * squareness.clamp(0.0, 1.0).powf(1.5)).clamp(2.0, 12.0)
}

/// Samples a superellipse outline into a closed polygon.
///
/// `|x/a|^n + |y/b|^n = 1`; `n = 2` yields an ellipse, larger `n` approaches a rectangle.
pub fn superellipse_points(
    center: (f32, f32),
    radii: (f32, f32),
    exponent: f32,
    segments: usize,
) -> Vec<(f32, f32)> {
    let n = exponent.max(0.01);
    let exp = 2.0 / n;
    let (cx, cy) = center;
    let (a, b) = radii;
    (0..segments.max(3))
        .map(|i| {
            let t = TAU * (i as f32) / (segments.max(3) as f32);
            let c = t.cos();
            let s = t.sin();
            let x = a * c.signum() * c.abs().powf(exp);
            let y = b * s.signum() * s.abs().powf(exp);
            (cx + x, cy + y)
        })
        .collect()
}

/// A superellipse centered at the origin of its own local space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Superellipse {
    pub half_width: f32,
    pub half_height: f32,
    pub exponent: f32,
}

impl Superellipse {
    pub fn new(half_width: f32, half_height: f32, exponent: f32) -> Self {
        Self {
            half_width: half_width.max(1e-3),
            half_height: half_height.max(1e-3),
            exponent: exponent.max(0.01),
        }
    }

    /// Normalized radial coordinate: `< 1` inside, `1` on the outline.
    pub fn radial(&self, x: f32, y: f32) -> f32 {
        let n = self.exponent;
        let fx = (x / self.half_width).abs().powf(n);
        let fy = (y / self.half_height).abs().powf(n);
        (fx + fy).powf(1.0 / n)
    }

    /// Approximate signed distance in pixels, negative inside.
    pub fn sdf(&self, x: f32, y: f32) -> f32 {
        (self.radial(x, y) - 1.0) * self.half_width.min(self.half_height)
    }

    /// Outward unit normal of the implicit surface at a local point.
    ///
    /// Uses the analytic gradient of the superellipse radial coordinate. At the
    /// exact center the gradient vanishes; returns `(0, 0)` so refraction
    /// contributes no displacement there (a lens is flat at its center).
    pub fn normal(&self, x: f32, y: f32) -> (f32, f32) {
        let n = self.exponent;
        let ax = (x / self.half_width).abs();
        let ay = (y / self.half_height).abs();
        let p = (ax.powf(n) + ay.powf(n)).powf(1.0 / n);
        if p < 1e-4 {
            return (0.0, 0.0);
        }
        // d/dx of (ax^n + ay^n)^(1/n) = ax^(n-1) * sign(x)/a * p^(1-n)
        let scale = p.powf(1.0 - n);
        let gx = ax.powf(n - 1.0) * x.signum() / self.half_width * scale;
        let gy = ay.powf(n - 1.0) * y.signum() / self.half_height * scale;
        let len = (gx * gx + gy * gy).sqrt();
        if len < 1e-6 {
            (0.0, 0.0)
        } else {
            (gx / len, gy / len)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipse_matches_circle_radius() {
        let s = Superellipse::new(10.0, 10.0, 2.0);
        assert!((s.radial(10.0, 0.0) - 1.0).abs() < 1e-4);
        assert!((s.radial(0.0, -10.0) - 1.0).abs() < 1e-4);
        assert!(s.sdf(0.0, 0.0) < 0.0);
    }

    #[test]
    fn squircle_stays_inside_bounds() {
        for &n in &[2.0, 3.5, 5.0, 10.0] {
            for (x, y) in superellipse_points((5.0, 5.0), (5.0, 5.0), n, 256) {
                assert!(x >= -1e-3 && x <= 10.0 + 1e-3);
                assert!(y >= -1e-3 && y <= 10.0 + 1e-3);
            }
        }
    }

    #[test]
    fn normal_points_outward() {
        let s = Superellipse::new(100.0, 60.0, 3.5);
        let (nx, ny) = s.normal(80.0, 30.0);
        assert!(nx > 0.0 && ny > 0.0);
        let len = (nx * nx + ny * ny).sqrt();
        assert!((len - 1.0).abs() < 1e-4);
    }
}
