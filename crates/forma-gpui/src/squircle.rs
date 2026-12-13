use std::sync::Arc;

use forma_geometry::{continuous_rect_corner_exponent, continuous_rect_points};
use gpui::{Bounds, BoxShadow, Corners, Path, PathBuilder, Pixels, RenderImage, Window, point, px, size};

// The image, fill, border and shadow must agree even on a shrinking plate.
pub(crate) fn fitted_radius(bounds: Bounds<Pixels>, radius: f32) -> f32 {
    let side = f32::from(bounds.size.width.min(bounds.size.height)).max(0.0);
    radius.max(0.0).min(side * 0.5)
}

/// Paint a shadow using the same continuous corners as the surface.
pub fn paint_squircle_shadow(window: &mut Window, bounds: Bounds<Pixels>, radius: f32, smoothness: f32, shadows: &[BoxShadow]) {
    let radius = fitted_radius(bounds, radius);
    window.paint_exterior_superellipse_shadows(bounds, px(radius), continuous_rect_corner_exponent(smoothness), shadows);
}

fn outline(
    bounds: Bounds<Pixels>,
    radius: f32,
    smoothness: f32,
    mut builder: PathBuilder,
) -> Option<Path> {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let r = fitted_radius(bounds, radius);
    let samples = (r * 0.65).ceil().clamp(12.0, 48.0) as usize;
    let points = continuous_rect_points(w, h, r, smoothness, samples);
    let mut vertices = points
        .into_iter()
        .map(|(x, y)| bounds.origin + point(px(x), px(y)));
    builder.move_to(vertices.next()?);
    for vertex in vertices {
        builder.line_to(vertex);
    }
    builder.close();
    builder.build().ok()
}

/// Closed continuous rectangle in window-space logical pixels.
pub fn squircle_fill_path(bounds: Bounds<Pixels>, radius: f32, smoothness: f32) -> Option<Path> {
    outline(bounds, radius, smoothness, PathBuilder::fill())
}

/// Stroke centered on the continuous outline, with width in logical pixels.
pub fn squircle_stroke_path(
    bounds: Bounds<Pixels>,
    radius: f32,
    smoothness: f32,
    stroke_width: f32,
) -> Option<Path> {
    if !stroke_width.is_finite() || stroke_width <= 0.0 {
        return None;
    }
    outline(
        bounds,
        radius,
        smoothness,
        PathBuilder::stroke(px(stroke_width)),
    )
}

/// Stroke inset by half its width so its outer edge sits on the plate.
pub fn squircle_inner_stroke_path(
    bounds: Bounds<Pixels>,
    radius: f32,
    smoothness: f32,
    stroke_width: f32,
) -> Option<Path> {
    let inset = px(stroke_width * 0.5);
    let r = fitted_radius(bounds, radius);
    squircle_stroke_path(
        Bounds {
            origin: bounds.origin + point(inset, inset),
            size: size(
                bounds.size.width - inset * 2.0,
                bounds.size.height - inset * 2.0,
            ),
        },
        r - stroke_width * 0.5,
        smoothness,
        stroke_width,
    )
}

/// Clips a shared image to a continuous rectangle. The atlas placement follows
/// `image_bounds`, so moving a glass plate keeps the stage fixed behind it.
pub fn paint_squircle_image(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    image_bounds: Bounds<Pixels>,
    radius: f32,
    smoothness: f32,
    image: Arc<RenderImage>,
) -> anyhow::Result<()> {
    if image.frame_count() == 0 {
        return Ok(());
    }
    let radius = fitted_radius(bounds, radius);
    window.paint_image_with_corner_exponent(
        bounds,
        image_bounds,
        Corners::all(px(radius)),
        continuous_rect_corner_exponent(smoothness),
        image,
    )
}

/// Paints a filled continuous squircle analytically on the GPU via `Quad`
/// (zero CPU path tessellation or `Path::bin()` overhead).
pub fn paint_squircle_fill(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    smoothness: f32,
    background: impl Into<gpui::Background>,
) {
    let r = fitted_radius(bounds, radius);
    window.paint_quad_with_corner_exponent(
        gpui::quad(
            bounds,
            Corners::all(px(r)),
            background,
            gpui::Edges::all(px(0.0)),
            gpui::transparent_black(),
            gpui::BorderStyle::Solid,
        ),
        continuous_rect_corner_exponent(smoothness),
    );
}

/// Paints an inner continuous squircle rim stroke analytically on the GPU via `Quad`
/// (zero `tiny_skia_path::stroke` or `Path::bin()` overhead).
pub fn paint_squircle_border(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    smoothness: f32,
    stroke_width: f32,
    color: impl Into<gpui::Hsla>,
) {
    if !stroke_width.is_finite() || stroke_width <= 0.0 {
        return;
    }
    let r = fitted_radius(bounds, radius);
    window.paint_quad_with_corner_exponent(
        gpui::quad(
            bounds,
            Corners::all(px(r)),
            gpui::transparent_black(),
            gpui::Edges::all(px(stroke_width)),
            color,
            gpui::BorderStyle::Solid,
        ),
        continuous_rect_corner_exponent(smoothness),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_corners_to_the_short_side_during_collapse() {
        let bounds = Bounds::new(point(px(5.), px(3.)), size(px(440.), px(26.)));
        assert_eq!(fitted_radius(bounds, 28.), 13.);
        assert_eq!(fitted_radius(bounds, 10.), 10.);
        assert_eq!(fitted_radius(bounds, -2.), 0.);
    }

    #[test]
    fn builds_fill_and_strokes_for_a_wide_dock() {
        let bounds = Bounds {
            origin: point(px(17.0), px(9.0)),
            size: size(px(920.0), px(70.0)),
        };
        assert!(squircle_fill_path(bounds, 22.0, 0.6).is_some());
        assert!(squircle_inner_stroke_path(bounds, 22.0, 0.6, 1.0).is_some());
        assert!(squircle_stroke_path(bounds, 22.0, 0.6, 1.0).is_some());
        assert!(squircle_stroke_path(bounds, 22.0, 0.6, 0.0).is_none());
    }
}
