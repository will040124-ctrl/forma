//! A morph's outline can change every frame. Sample it once and light the
//! same contour at every depth. The contact shade follows the moving silhouette.
use crate::relief::{Cap, blend};
use forma_geometry::superellipse_points;
use forma_theme::ControlPalette;
use gpui::{
    Bounds, PathBuilder, Pixels, Window, linear_color_stop, linear_gradient, point, px, rgb,
};

pub(crate) fn morph_face(
    palette: ControlPalette,
    exponent: f32,
    pressure: f32,
    hover: f32,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    if bounds.is_empty() {
        return;
    }
    let pressure = pressure.clamp(0., 1.);
    let hover = hover.clamp(0., 1.);
    let dark = palette.is_dark();
    let light = rgb(0xffffff);
    let shade = if dark { rgb(0x080706) } else { rgb(0x453727) };
    let body = blend(
        Cap::neutral(palette).base,
        light,
        hover * if dark { 0.045 } else { 0.35 },
    );
    let body = blend(body, shade, pressure * if dark { 0.17 } else { 0.06 });
    let lit = blend(body, light, if dark { 0.13 } else { 0.92 });
    let dim = blend(body, shade, if dark { 0.29 } else { 0.105 });
    let half_w = f32::from(bounds.size.width) * 0.5;
    let half_h = f32::from(bounds.size.height) * 0.5;
    let rim = 1.65_f32.min(half_w.min(half_h) * 0.2);
    let center = bounds.center();
    let unit = superellipse_points((0., 0.), (1., 1.), exponent.clamp(1., 16.), 128);
    let mut points = Vec::with_capacity(unit.len());
    let mut layer = |inset: f32, drop: f32, from, to| {
        points.clear();
        points.extend(unit.iter().map(|(x, y)| {
            point(
                center.x + px(x * (half_w - inset)),
                center.y + px(y * (half_h - inset) + drop),
            )
        }));
        let mut path = PathBuilder::fill();
        path.add_polygon(&points, true);
        if let Ok(path) = path.build() {
            window.paint_path(
                path,
                linear_gradient(151., linear_color_stop(from, 0.), linear_color_stop(to, 1.)),
            );
        }
    };
    // The light stays fixed as a pressed shoulder sinks below the face.
    let lift = (1. - pressure) * (1. + 0.2 * hover);
    let alpha = lift * if dark { 0.38 } else { 0.13 };
    if alpha > 0.003 {
        layer(
            -0.52 * rim,
            lift * rim,
            shade.opacity(0.),
            shade.opacity(alpha * 0.4),
        );
        layer(
            -0.18 * rim,
            0.73 * lift * rim,
            shade.opacity(0.),
            shade.opacity(alpha),
        );
    }
    layer(0., 0., blend(lit, dim, pressure), blend(dim, lit, pressure));
    layer(rim, 0., blend(body, lit, 0.36), blend(body, dim, 0.20));
}
