//! Geometry primitives. Pure math, no rendering dependencies.

pub mod transform;

pub use transform::Transform2D;

use std::f32::consts::TAU;

pub const CONTINUOUS_RECT_SMOOTHNESS: f32 = 0.6;

/// The exponent stays above two so curvature tends to zero at each straight
/// edge. The result is shared by the outline, hit testing and image clipping.
pub fn continuous_rect_corner_exponent(smoothness: f32) -> f32 {
    let smoothness = if smoothness.is_finite() {
        smoothness.clamp(0.0, 1.0)
    } else {
        CONTINUOUS_RECT_SMOOTHNESS
    };
    2.5 + 2.5 * smoothness
}

/// Samples a clockwise outline in `[0, width] × [0, height]`, starting where
/// the top edge meets the upper-right corner. Close the polygon when drawing.
///
/// Each corner is a quarter of a radius-sized superellipse. At its endpoints,
/// normal displacement varies as tangent displacement to a power greater
/// than two, giving a G² join with the straight sides.
pub fn continuous_rect_points(
    width: f32,
    height: f32,
    radius: f32,
    smoothness: f32,
    corner_segments: usize,
) -> Vec<(f32, f32)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let r = radius.max(0.0).min(width.min(height) * 0.5);
    if r == 0.0 {
        return vec![(width, 0.0), (width, height), (0.0, height), (0.0, 0.0)];
    }

    let segments = corner_segments.max(1);
    let power = 2.0 / continuous_rect_corner_exponent(smoothness);
    let mut points = Vec::new();
    for corner in 0..4 {
        for index in 0..=segments {
            let (u, v) = match index {
                0 => (0.0, r),
                index if index == segments => (r, 0.0),
                index => {
                    let angle = std::f32::consts::FRAC_PI_2 * (index as f32 / segments as f32);
                    let (sin, cos) = angle.sin_cos();
                    (r * sin.max(0.0).powf(power), r * cos.max(0.0).powf(power))
                }
            };
            let point = match corner {
                0 => (width - (r - u), r - v),
                1 => (width - (r - v), height - (r - u)),
                2 => (r - u, height - (r - v)),
                _ => (r - v, r - u),
            };
            if points.last() != Some(&point) {
                points.push(point);
            }
        }
    }
    if points.first() == points.last() {
        points.pop();
    }
    points
}

/// Signed distance approximation in centered coordinates. The zero contour
/// matches the sampled outline, and the distance is exact along the flat sides.
pub fn continuous_rect_sdf(
    x: f32,
    y: f32,
    half_w: f32,
    half_h: f32,
    radius: f32,
    smoothness: f32,
) -> f32 {
    if ![x, y, half_w, half_h].into_iter().all(f32::is_finite) {
        return f32::INFINITY;
    }
    let r = radius.max(0.0).min(half_w.min(half_h).max(0.0));
    let dx = x.abs() - half_w.max(0.0) + r;
    let dy = y.abs() - half_h.max(0.0) + r;
    if r == 0.0 {
        return dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0);
    }
    let major = dx.max(dy);
    let minor = dx.min(dy);
    if minor <= 0.0 {
        return major - r;
    }
    let exponent = continuous_rect_corner_exponent(smoothness);
    major * (1.0 + (minor / major).powf(exponent)).powf(exponent.recip()) - r
}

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
    fn continuous_outline_respects_bounds_and_matches_sdf() {
        for (w, h, r) in [
            (80.0, 80.0, 20.0),
            (920.0, 74.0, 22.0),
            (36.0, 210.0, 40.0),
            (60.0, 30.0, 0.0),
        ] {
            for (x, y) in continuous_rect_points(w, h, r, CONTINUOUS_RECT_SMOOTHNESS, 24) {
                assert!((0.0..=w).contains(&x) && (0.0..=h).contains(&y));
                let distance = continuous_rect_sdf(
                    x - w * 0.5,
                    y - h * 0.5,
                    w * 0.5,
                    h * 0.5,
                    r,
                    CONTINUOUS_RECT_SMOOTHNESS,
                );
                assert!(distance.abs() < 0.0001, "{distance} at ({x}, {y})");
            }
        }
    }

    #[test]
    fn long_edges_stay_flat_and_symmetric() {
        for x in [-420.0, -200.0, 0.0, 200.0, 420.0] {
            assert_eq!(continuous_rect_sdf(x, 37.0, 460.0, 37.0, 22.0, 0.6), 0.0);
            assert_eq!(continuous_rect_sdf(x, -37.0, 460.0, 37.0, 22.0, 0.6), 0.0);
            assert_eq!(continuous_rect_sdf(x, 38.0, 460.0, 37.0, 22.0, 0.6), 1.0);
        }
        let points = continuous_rect_points(920.0, 74.0, 22.0, 0.6, 12);
        assert!(points.iter().any(|&(x, y)| x < 460.0 && y == 0.0));
        assert!(points.iter().any(|&(x, y)| x > 460.0 && y == 0.0));
        for (x, y) in points.iter().copied() {
            assert!(
                points
                    .iter()
                    .any(|&(a, b)| (a - (920.0 - x)).abs() < 0.001 && (b - y).abs() < 0.001)
            );
            assert!(
                points
                    .iter()
                    .any(|&(a, b)| (a - x).abs() < 0.001 && (b - (74.0 - y)).abs() < 0.001)
            );
        }
    }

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
