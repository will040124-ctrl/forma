//! Faders edit individual band gains. Their envelope is deliberately separate
//! from the acoustic response, which also includes Q, preamp and filter type.
use forma_ui::ControlPalette;
use gpui::{
    Canvas, PathBuilder, canvas, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
    rgb,
};

pub(super) const LABEL: f32 = 17.;
pub(super) const PAD: f32 = 9.;

pub(super) fn thumb(gain: f32, height: f32) -> f32 {
    let span = (height - 2. * PAD).max(1.);
    PAD + span * (12. - gain.clamp(-12., 12.)) / 24.
}

pub(super) fn gain(y: f32, height: f32) -> f32 {
    let span = (height - 2. * PAD).max(1.);
    12. - 24. * ((y - PAD) / span).clamp(0., 1.)
}

// Keep the interpolating line between adjacent handles. This matters for
// an alternating +/-12 dB edit and for custom presets with a single band.
fn slope(a: f32, b: f32, c: f32) -> f32 {
    let l = b - a;
    let r = c - b;
    if l * r <= 0. {
        0.
    } else {
        2. * l * r / (l + r)
    }
}

pub(super) fn envelope(values: Vec<f32>, height: f32, ink: u32, enabled: bool) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, w, _| {
            if values.is_empty() || b.is_empty() {
                return;
            }
            let ox = f32::from(b.origin.x);
            let oy = f32::from(b.origin.y);
            let width = f32::from(b.size.width);
            let height = f32::from(b.size.height);
            let n = values.len();
            let dx = width / n as f32;
            let shade = if enabled { 1. } else { 0.61 };
            let mut heights = [0.; 10];
            for (h, value) in heights.iter_mut().zip(&values) {
                *h = thumb(*value, height);
            }
            let draw = |path: &mut PathBuilder, depth: f32| {
                let pos = |x: f32, y: f32| {
                    point(
                        px(ox + dx * x),
                        px(oy + y * (1. - depth) + (height - 2.) * depth),
                    )
                };
                path.move_to(pos(0., heights[0]));
                path.line_to(pos(0.5, heights[0]));
                for i in 0..n - 1 {
                    let x = i as f32 + 0.5;
                    let a = heights[i];
                    let z = heights[i + 1];
                    let da = slope(heights[i.saturating_sub(1)], a, z) / 3.;
                    let dz = slope(a, z, heights[(i + 2).min(n - 1)]) / 3.;
                    path.cubic_bezier_to(
                        pos(x + 1., z),
                        pos(x + 1. / 3., a + da),
                        pos(x + 2. / 3., z - dz),
                    );
                }
                path.line_to(pos(n as f32, heights[n - 1]));
            };
            let mut area = PathBuilder::fill();
            draw(&mut area, 0.);
            area.line_to(point(px(ox + width), px(oy + height)));
            area.line_to(point(px(ox), px(oy + height)));
            area.close();
            let color = rgb(ink);
            if let Ok(path) = area.build() {
                w.paint_path(
                    path,
                    linear_gradient(
                        180.,
                        linear_color_stop(color.opacity(0.17 * shade), 0.),
                        linear_color_stop(color.opacity(0.), 1.),
                    ),
                );
            }
            let mut texture = PathBuilder::stroke(px(0.65));
            for i in 1..9 {
                draw(&mut texture, i as f32 / 9.5);
            }
            if let Ok(path) = texture.build() {
                w.paint_path(path, color.opacity(0.075 * shade));
            }
            let mut line = PathBuilder::stroke(px(1.7));
            draw(&mut line, 0.);
            if let Ok(path) = line.build() {
                w.paint_path(path, color.opacity(0.95 * shade));
            }
        },
    )
    .absolute()
    .top(px(LABEL + 1.))
    .left_0()
    .right_0()
    .h(px(height - 2.))
}

pub(super) fn handle(y: f32, p: ControlPalette, active: bool, down: bool) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, w, _| {
            let color = if active { p.accent } else { p.text_muted };
            let center = point(b.center().x, b.top() + px(y));
            let cap = gpui::Bounds::new(
                center - point(px(6.), px(8.5)),
                gpui::size(px(12.), px(17.)),
            );
            forma_ui::paint_keycap(cap, 5., p, if down { 0.93 } else { 0. }, w);
            let notch = gpui::Bounds::new(
                center - point(px(3.5), px(0.8)),
                gpui::size(px(7.), px(1.6)),
            );
            w.paint_quad(fill(notch, rgb(color)).corner_radii(px(0.8)));
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gain_and_pointer_use_the_same_track_even_at_the_stops() {
        for height in [51., 84., 122.] {
            for i in -24..=24 {
                let db = i as f32 / 2.;
                assert!((db - gain(thumb(db, height), height)).abs() < 1e-4);
            }
            assert_eq!(gain(-10., height), 12.);
            assert_eq!(gain(height + 10., height), -12.);
        }
        assert_eq!(slope(0., -12., 0.), 0.);
        assert_eq!(slope(-12., 12., -12.), 0.);
        assert_eq!(slope(2., 2., 2.), 0.);
    }
}
